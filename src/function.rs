//! PDF functions (ISO 32000 7.10), used by shadings and tint transforms.

use lopdf::{Document, Object};

use crate::decode;
use crate::obj::{num, nums};
use crate::psfunc;

#[derive(Debug, Clone, PartialEq)]
pub enum Function {
    /// type 2: C0 + x^N * (C1 - C0)
    Exponential { domain: [f64; 2], c0: Vec<f64>, c1: Vec<f64>, n: f64 },
    /// type 3: one sub-function per interval between bounds
    Stitching { domain: [f64; 2], funcs: Vec<Function>, bounds: Vec<f64>, encode: Vec<f64> },
    /// an array of 1-out functions, one per colour component
    Multi(Vec<Function>),
    /// type 4: PostScript calculator
    PostScript { domain: Vec<f64>, range: Vec<f64>, prog: Vec<psfunc::Op> },
    /// type 0: a table of samples, interpolated (multilinear)
    Sampled(Box<Sampled>),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Sampled {
    domain: Vec<f64>,
    range: Vec<f64>,
    size: Vec<usize>,
    encode: Vec<f64>,
    decode: Vec<f64>,
    /// raw sample values, n outputs per grid point
    samples: Vec<u32>,
    max: f64,
}

/// nobody needs more than this many inputs or samples for a colour function
const MAX_SAMPLED_INPUTS: usize = 4;
const MAX_SAMPLES: usize = 1 << 22;

fn interp(x: f64, x0: f64, x1: f64, y0: f64, y1: f64) -> f64 {
    if x1 == x0 { y0 } else { y0 + (x - x0) * (y1 - y0) / (x1 - x0) }
}

impl Sampled {
    fn parse(s: &lopdf::Stream, domain: Vec<f64>) -> Option<Sampled> {
        let d = &s.dict;
        let range = nums(d, b"Range")?;
        let size: Vec<usize> = nums(d, b"Size")?.iter().map(|&v| v.max(1.0) as usize).collect();
        let m = size.len();
        let n = range.len() / 2;
        if m == 0 || m > MAX_SAMPLED_INPUTS || domain.len() < 2 * m || n == 0 {
            return None;
        }
        let bps = d.get(b"BitsPerSample").and_then(Object::as_i64).ok()? as usize;
        if !matches!(bps, 1 | 2 | 4 | 8 | 12 | 16 | 24 | 32) {
            return None;
        }
        let count = size.iter().try_fold(n, |acc, &s| acc.checked_mul(s))?;
        if count > MAX_SAMPLES {
            return None;
        }
        let encode = nums(d, b"Encode").unwrap_or_else(|| size.iter().flat_map(|&s| [0.0, (s - 1) as f64]).collect());
        let decode = nums(d, b"Decode").unwrap_or_else(|| range.clone());
        let data = decode::decode_all(s, (count * bps).div_ceil(8) + 1024)?;
        if data.len() * 8 < count * bps {
            return None;
        }
        // samples are packed big-endian with no row padding
        let mut samples = Vec::with_capacity(count);
        let mut bit = 0usize;
        for _ in 0..count {
            let mut v = 0u32;
            for _ in 0..bps {
                v = v << 1 | ((data[bit / 8] >> (7 - bit % 8)) & 1) as u32;
                bit += 1;
            }
            samples.push(v);
        }
        let max = ((1u64 << bps) - 1) as f64;
        Some(Sampled { domain, range, size, encode, decode, samples, max })
    }

    fn eval(&self, input: &[f64]) -> Vec<f64> {
        let m = self.size.len();
        let n = self.range.len() / 2;
        // position in the sample grid, per input
        let mut lo = vec![0usize; m];
        let mut frac = vec![0.0; m];
        for i in 0..m {
            let x = input.get(i).copied().unwrap_or(0.0).clamp(self.domain[2 * i], self.domain[2 * i + 1]);
            let (e0, e1) =
                (self.encode.get(2 * i).copied().unwrap_or(0.0), self.encode.get(2 * i + 1).copied().unwrap_or(0.0));
            let e = interp(x, self.domain[2 * i], self.domain[2 * i + 1], e0, e1).clamp(0.0, (self.size[i] - 1) as f64);
            lo[i] = (e.floor() as usize).min(self.size[i].saturating_sub(2));
            frac[i] = e - lo[i] as f64;
            if self.size[i] == 1 {
                (lo[i], frac[i]) = (0, 0.0);
            }
        }
        let mut out = vec![0.0; n];
        // multilinear: weighted sum over the 2^m corners of the cell
        for corner in 0..(1usize << m) {
            let mut w = 1.0;
            let mut idx = 0usize;
            let mut stride = 1usize;
            for i in 0..m {
                let up = corner >> i & 1 == 1;
                if up && self.size[i] == 1 {
                    w = 0.0;
                }
                w *= if up { frac[i] } else { 1.0 - frac[i] };
                idx += (lo[i] + up as usize) * stride;
                stride *= self.size[i];
            }
            if w == 0.0 {
                continue;
            }
            for (j, o) in out.iter_mut().enumerate() {
                *o += w * self.samples.get(idx * n + j).copied().unwrap_or(0) as f64;
            }
        }
        for (j, o) in out.iter_mut().enumerate() {
            let v = interp(*o, 0.0, self.max, self.decode[2 * j], self.decode[2 * j + 1]);
            *o = v.clamp(self.range[2 * j], self.range[2 * j + 1]);
        }
        out
    }
}

impl Function {
    pub fn parse(doc: &Document, obj: &Object) -> Option<Function> {
        Self::parse_depth(doc, obj, 0)
    }

    fn parse_depth(doc: &Document, obj: &Object, depth: usize) -> Option<Function> {
        // stitching functions can nest; a reference loop would recurse forever
        if depth > 8 {
            return None;
        }
        let obj = doc.dereference(obj).ok()?.1;
        let dict = match obj {
            Object::Dictionary(d) => d,
            Object::Stream(s) => &s.dict,
            Object::Array(a) => {
                let fs: Option<Vec<Function>> = a.iter().map(|f| Self::parse_depth(doc, f, depth + 1)).collect();
                return Some(Function::Multi(fs?));
            }
            _ => return None,
        };
        let full_domain = nums(dict, b"Domain").unwrap_or_default();
        let domain = Some(&full_domain).filter(|d| d.len() >= 2).map(|d| [d[0], d[1]]).unwrap_or([0.0, 1.0]);
        match dict.get(b"FunctionType").and_then(Object::as_i64).ok()? {
            2 => {
                let c0 = nums(dict, b"C0").unwrap_or(vec![0.0]);
                let c1 = nums(dict, b"C1").unwrap_or(vec![1.0]);
                let n = dict.get(b"N").map(num).unwrap_or(1.0);
                Some(Function::Exponential { domain, c0, c1, n })
            }
            3 => {
                let arr = dict.get_deref(b"Functions", doc).ok()?.as_array().ok()?;
                let funcs: Option<Vec<Function>> = arr.iter().map(|f| Self::parse_depth(doc, f, depth + 1)).collect();
                let funcs = funcs?;
                let bounds = nums(dict, b"Bounds").unwrap_or_default();
                let encode = nums(dict, b"Encode").unwrap_or_default();
                if funcs.is_empty() || bounds.len() + 1 != funcs.len() || encode.len() < 2 * funcs.len() {
                    return None;
                }
                Some(Function::Stitching { domain, funcs, bounds, encode })
            }
            0 => {
                let Object::Stream(s) = obj else { return None };
                Some(Function::Sampled(Box::new(Sampled::parse(s, full_domain)?)))
            }
            4 => {
                let Object::Stream(s) = obj else { return None };
                let src = decode::decode_all(s, 1 << 20)?;
                let prog = psfunc::parse(&src)?;
                let range = nums(dict, b"Range").unwrap_or_default();
                Some(Function::PostScript { domain: full_domain, range, prog })
            }
            _ => None,
        }
    }

    /// inputs -> outputs; the 1-in functions only look at the first input
    pub fn eval(&self, input: &[f64]) -> Vec<f64> {
        let x = input.first().copied().unwrap_or(0.0);
        match self {
            Function::Exponential { domain, c0, c1, n } => {
                let x = x.clamp(domain[0], domain[1]);
                let t = x.powf(*n);
                c0.iter().zip(c1).map(|(a, b)| a + t * (b - a)).collect()
            }
            Function::Stitching { domain, funcs, bounds, encode } => {
                let x = x.clamp(domain[0], domain[1]);
                let k = bounds.iter().position(|&b| x < b).unwrap_or(bounds.len());
                let lo = if k == 0 { domain[0] } else { bounds[k - 1] };
                let hi = if k == bounds.len() { domain[1] } else { bounds[k] };
                let (e0, e1) = (encode[2 * k], encode[2 * k + 1]);
                let t = if hi > lo { e0 + (x - lo) * (e1 - e0) / (hi - lo) } else { e0 };
                funcs[k].eval(&[t])
            }
            Function::Multi(fs) => fs.iter().map(|f| f.eval(input).first().copied().unwrap_or(0.0)).collect(),
            Function::PostScript { domain, range, prog } => {
                let clipped: Vec<f64> = input
                    .iter()
                    .enumerate()
                    .map(|(i, &v)| match (domain.get(2 * i), domain.get(2 * i + 1)) {
                        (Some(&lo), Some(&hi)) => v.clamp(lo.min(hi), hi.max(lo)),
                        _ => v,
                    })
                    .collect();
                // a broken program gives black-ish zeros rather than an error
                let mut out = psfunc::run(prog, &clipped).unwrap_or_default();
                let n = range.len() / 2;
                if n > 0 {
                    out.resize(n, 0.0);
                    for (i, v) in out.iter_mut().enumerate() {
                        *v = v.clamp(range[2 * i], range[2 * i + 1]);
                    }
                }
                out
            }
            Function::Sampled(s) => s.eval(input),
        }
    }

    /// Points worth sampling at, besides the ends: the stitching bounds.
    pub fn breaks(&self) -> Vec<f64> {
        match self {
            Function::Stitching { bounds, .. } => bounds.clone(),
            _ => vec![],
        }
    }

    /// linear in x? then two stops are enough
    pub fn is_linear(&self) -> bool {
        match self {
            Function::Exponential { n, .. } => *n == 1.0,
            Function::Stitching { funcs, .. } => funcs.iter().all(Function::is_linear),
            Function::Multi(fs) => fs.iter().all(Function::is_linear),
            Function::PostScript { .. } | Function::Sampled(_) => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lopdf::dictionary;

    #[test]
    fn exponential() {
        let f = Function::Exponential { domain: [0.0, 1.0], c0: vec![1.0, 0.0], c1: vec![0.0, 1.0], n: 1.0 };
        assert_eq!(f.eval(&[0.25]), [0.75, 0.25]);
        assert_eq!(f.eval(&[7.0]), [0.0, 1.0]);
    }

    #[test]
    fn sampled() {
        // 1 in, 1 out, three 8-bit samples: 0, 255, 0 (a tent)
        let st = lopdf::Stream::new(
            dictionary! {
                "FunctionType" => 0, "Domain" => vec![0.into(), 1.into()], "Range" => vec![0.into(), 1.into()],
                "Size" => vec![3.into()], "BitsPerSample" => 8,
            },
            vec![0, 255, 0],
        );
        let doc = Document::new();
        let f = Function::parse(&doc, &Object::Stream(st)).unwrap();
        assert_eq!(f.eval(&[0.0]), [0.0]);
        assert_eq!(f.eval(&[0.25]), [0.5]);
        assert_eq!(f.eval(&[0.5]), [1.0]);
        assert_eq!(f.eval(&[1.0]), [0.0]);

        // 2 in, 1 out, 4-bit 2x2 grid; centre is the average of the corners
        let st = lopdf::Stream::new(
            dictionary! {
                "FunctionType" => 0, "Domain" => vec![0.into(), 1.into(), 0.into(), 1.into()],
                "Range" => vec![0.into(), 1.into()], "Size" => vec![2.into(), 2.into()], "BitsPerSample" => 4,
            },
            vec![0x0f, 0xf0],
        );
        let f = Function::parse(&doc, &Object::Stream(st)).unwrap();
        assert_eq!(f.eval(&[1.0, 0.0]), [1.0]);
        assert_eq!(f.eval(&[0.0, 1.0]), [1.0]);
        assert_eq!(f.eval(&[0.5, 0.5]), [0.5]);
    }

    #[test]
    fn stitching() {
        let up = Function::Exponential { domain: [0.0, 1.0], c0: vec![0.0], c1: vec![1.0], n: 1.0 };
        let f = Function::Stitching {
            domain: [0.0, 1.0],
            funcs: vec![up.clone(), up],
            bounds: vec![0.5],
            // second half runs backwards
            encode: vec![0.0, 1.0, 1.0, 0.0],
        };
        assert_eq!(f.eval(&[0.25]), [0.5]);
        assert_eq!(f.eval(&[0.5]), [1.0]);
        assert_eq!(f.eval(&[0.75]), [0.5]);
        assert_eq!(f.eval(&[1.0]), [0.0]);
    }
}

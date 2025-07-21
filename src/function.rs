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
            Function::PostScript { .. } => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exponential() {
        let f = Function::Exponential { domain: [0.0, 1.0], c0: vec![1.0, 0.0], c1: vec![0.0, 1.0], n: 1.0 };
        assert_eq!(f.eval(&[0.25]), [0.75, 0.25]);
        assert_eq!(f.eval(&[7.0]), [0.0, 1.0]);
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

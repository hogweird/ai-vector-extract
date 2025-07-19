use lopdf::{Dictionary, Document, Object};

use crate::function::Function;
use crate::obj::nums;

/// gray = 1 - tint
fn invert() -> Function {
    Function::Exponential { domain: [0.0, 1.0], c0: vec![1.0], c1: vec![0.0], n: 1.0 }
}

/// Naive CMYK -> RGB. No ICC profiles, so print-heavy .ai files will look a bit off.
pub fn cmyk_to_rgb(c: f64, m: f64, y: f64, k: f64) -> [f64; 3] {
    [(1.0 - c) * (1.0 - k), (1.0 - m) * (1.0 - k), (1.0 - y) * (1.0 - k)]
}

fn lab_to_rgb(l: f64, a: f64, b: f64, white: [f64; 3]) -> [f64; 3] {
    let f = |t: f64| if t > 6.0 / 29.0 { t * t * t } else { 3.0 * (6.0f64 / 29.0).powi(2) * (t - 4.0 / 29.0) };
    let fy = (l + 16.0) / 116.0;
    let (x, y, z) = (white[0] * f(fy + a / 500.0), white[1] * f(fy), white[2] * f(fy - b / 200.0));
    // XYZ (D65-ish) -> linear sRGB -> gamma
    let lin = [
        3.2406 * x - 1.5372 * y - 0.4986 * z,
        -0.9689 * x + 1.8758 * y + 0.0415 * z,
        0.0557 * x - 0.2040 * y + 1.0570 * z,
    ];
    lin.map(|c| if c <= 0.0031308 { 12.92 * c } else { 1.055 * c.powf(1.0 / 2.4) - 0.055 })
}

#[derive(Debug, Clone, PartialEq)]
pub enum ColorSpace {
    Gray,
    Rgb,
    Cmyk,
    Lab {
        white: [f64; 3],
        range: [f64; 4],
    },
    Indexed {
        base: Box<ColorSpace>,
        hival: usize,
        lookup: Vec<u8>,
    },
    /// Separation (n = 1) and DeviceN: tints go through `tint` into `alt`.
    /// tint = None when the function couldn't be parsed: fall back to a grey ramp.
    Tint {
        n: usize,
        alt: Box<ColorSpace>,
        tint: Option<Function>,
    },
    Pattern,
}

impl ColorSpace {
    pub fn components(&self) -> usize {
        match self {
            ColorSpace::Gray | ColorSpace::Indexed { .. } => 1,
            ColorSpace::Tint { n, .. } => *n,
            ColorSpace::Rgb | ColorSpace::Lab { .. } => 3,
            ColorSpace::Cmyk => 4,
            ColorSpace::Pattern => 0,
        }
    }

    /// colour you get right after `cs`
    pub fn initial(&self) -> Vec<f64> {
        match self {
            ColorSpace::Cmyk => vec![0.0, 0.0, 0.0, 1.0],
            ColorSpace::Lab { .. } => vec![0.0, 0.0, 0.0],
            // full tint
            ColorSpace::Tint { n, .. } => vec![1.0; *n],
            cs => vec![0.0; cs.components()],
        }
    }

    pub fn to_rgb(&self, c: &[f64]) -> [f64; 3] {
        let g = |i: usize| c.get(i).copied().unwrap_or(0.0);
        match self {
            ColorSpace::Gray => [g(0); 3],
            ColorSpace::Rgb => [g(0), g(1), g(2)],
            ColorSpace::Cmyk => cmyk_to_rgb(g(0), g(1), g(2), g(3)),
            ColorSpace::Lab { white, .. } => lab_to_rgb(g(0), g(1), g(2), *white),
            ColorSpace::Indexed { base, hival, lookup } => {
                let i = (g(0).round().max(0.0) as usize).min(*hival);
                let n = base.components();
                let raw = lookup.get(i * n..(i + 1) * n).unwrap_or(&[]);
                let comps: Vec<f64> = match &**base {
                    // lookup bytes are scaled over the Lab ranges
                    ColorSpace::Lab { range, .. } => raw
                        .iter()
                        .enumerate()
                        .map(|(k, &v)| {
                            let (lo, hi) = if k == 0 { (0.0, 100.0) } else { (range[k * 2 - 2], range[k * 2 - 1]) };
                            lo + (v as f64 / 255.0) * (hi - lo)
                        })
                        .collect(),
                    _ => raw.iter().map(|&v| v as f64 / 255.0).collect(),
                };
                base.to_rgb(&comps)
            }
            ColorSpace::Tint { alt, tint: Some(f), .. } => alt.to_rgb(&f.eval(c)),
            ColorSpace::Tint { tint: None, .. } => [1.0 - g(0).clamp(0.0, 1.0); 3],
            ColorSpace::Pattern => [0.5; 3],
        }
    }

    /// Resolve a colour space operand (a name, maybe from the resources, or an array).
    pub fn resolve(doc: &Document, resources: Option<&Dictionary>, obj: &Object) -> Option<ColorSpace> {
        let obj = doc.dereference(obj).ok()?.1;
        match obj {
            Object::Name(n) => match n.as_slice() {
                b"DeviceGray" | b"G" | b"CalGray" => Some(ColorSpace::Gray),
                b"DeviceRGB" | b"RGB" | b"CalRGB" => Some(ColorSpace::Rgb),
                b"DeviceCMYK" | b"CMYK" => Some(ColorSpace::Cmyk),
                b"Pattern" => Some(ColorSpace::Pattern),
                name => {
                    let cs = resources?.get_deref(b"ColorSpace", doc).ok()?.as_dict().ok()?;
                    let o = cs.get(name).ok()?;
                    // guard against a name that resolves to itself
                    if matches!(doc.dereference(o).ok()?.1, Object::Name(m) if m == name) {
                        return None;
                    }
                    ColorSpace::resolve(doc, None, o)
                }
            },
            Object::Array(arr) => {
                let family = arr.first()?.as_name().ok()?;
                let param = |i: usize| arr.get(i).and_then(|o| doc.dereference(o).ok()).map(|(_, o)| o);
                match family {
                    b"CalGray" => Some(ColorSpace::Gray),
                    b"CalRGB" => Some(ColorSpace::Rgb),
                    b"Lab" => {
                        let d = param(1)?.as_dict().ok()?;
                        let wp = nums(d, b"WhitePoint").filter(|v| v.len() == 3).unwrap_or(vec![0.9505, 1.0, 1.089]);
                        let r =
                            nums(d, b"Range").filter(|v| v.len() == 4).unwrap_or(vec![-100.0, 100.0, -100.0, 100.0]);
                        Some(ColorSpace::Lab { white: [wp[0], wp[1], wp[2]], range: [r[0], r[1], r[2], r[3]] })
                    }
                    b"ICCBased" => {
                        // no ICC handling, use the component count
                        let s = param(1)?.as_stream().ok()?;
                        match s.dict.get(b"N").and_then(Object::as_i64).unwrap_or(3) {
                            1 => Some(ColorSpace::Gray),
                            4 => Some(ColorSpace::Cmyk),
                            _ => Some(ColorSpace::Rgb),
                        }
                    }
                    b"Indexed" | b"I" => {
                        let base = ColorSpace::resolve(doc, resources, param(1)?)?;
                        let hival = param(2)?.as_i64().ok()?.clamp(0, 255) as usize;
                        let lookup = match param(3)? {
                            Object::String(s, _) => s.clone(),
                            Object::Stream(s) => s.decompressed_content().unwrap_or_else(|_| s.content.clone()),
                            _ => return None,
                        };
                        Some(ColorSpace::Indexed { base: Box::new(base), hival, lookup })
                    }
                    b"Separation" | b"DeviceN" => {
                        let n = if family == b"Separation" {
                            // /All is registration colour (prints on every plate): call it black
                            if param(1)?.as_name().ok() == Some(b"All") {
                                return Some(ColorSpace::Tint {
                                    n: 1,
                                    alt: Box::new(ColorSpace::Gray),
                                    tint: Some(invert()),
                                });
                            }
                            1
                        } else {
                            param(1)?.as_array().ok()?.len().max(1)
                        };
                        let alt = ColorSpace::resolve(doc, resources, param(2)?)?;
                        let tint = param(3).and_then(|f| Function::parse(doc, f));
                        Some(ColorSpace::Tint { n, alt: Box::new(alt), tint })
                    }
                    b"Pattern" => Some(ColorSpace::Pattern),
                    _ => None,
                }
            }
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cmyk() {
        assert_eq!(cmyk_to_rgb(0.0, 0.0, 0.0, 0.0), [1.0, 1.0, 1.0]);
        assert_eq!(cmyk_to_rgb(0.0, 0.0, 0.0, 1.0), [0.0, 0.0, 0.0]);
        assert_eq!(cmyk_to_rgb(1.0, 0.0, 0.0, 0.0), [0.0, 1.0, 1.0]);
    }

    #[test]
    fn indexed() {
        let cs = ColorSpace::Indexed { base: Box::new(ColorSpace::Rgb), hival: 1, lookup: vec![255, 0, 0, 0, 0, 255] };
        assert_eq!(cs.to_rgb(&[0.0]), [1.0, 0.0, 0.0]);
        assert_eq!(cs.to_rgb(&[1.0]), [0.0, 0.0, 1.0]);
        // out of range clamps to hival
        assert_eq!(cs.to_rgb(&[7.0]), [0.0, 0.0, 1.0]);
    }

    #[test]
    fn separation() {
        let orange =
            Function::Exponential { domain: [0.0, 1.0], c0: vec![0.0; 4], c1: vec![0.0, 0.5, 1.0, 0.0], n: 1.0 };
        let cs = ColorSpace::Tint { n: 1, alt: Box::new(ColorSpace::Cmyk), tint: Some(orange) };
        assert_eq!(cs.to_rgb(&[1.0]), [1.0, 0.5, 0.0]);
        assert_eq!(cs.to_rgb(&[0.0]), [1.0, 1.0, 1.0]);
        let unknown = ColorSpace::Tint { n: 1, alt: Box::new(ColorSpace::Cmyk), tint: None };
        assert_eq!(unknown.to_rgb(&[0.25]), [0.75; 3]);
    }

    #[test]
    fn lab_white_is_white() {
        let c = lab_to_rgb(100.0, 0.0, 0.0, [0.9505, 1.0, 1.089]);
        for v in c {
            assert!((v - 1.0).abs() < 0.01, "{:?}", c);
        }
    }
}

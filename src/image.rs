//! Image XObjects -> something an <image> can show.

use lopdf::{Dictionary, Document, Object, Stream};

use crate::color::ColorSpace;
use crate::png::{self, ColorType};

pub struct Embedded {
    pub mime: &'static str,
    pub data: Vec<u8>,
}

fn int(d: &Dictionary, k: &[u8]) -> Option<i64> {
    d.get(k).ok()?.as_i64().ok()
}

/// Decode an image XObject to PNG. Only 8 bits per component for now.
pub fn decode(doc: &Document, resources: Option<&Dictionary>, s: &Stream) -> Option<Embedded> {
    let d = &s.dict;
    let w = int(d, b"Width")? as usize;
    let h = int(d, b"Height")? as usize;
    let bpc = int(d, b"BitsPerComponent").unwrap_or(8);
    if bpc != 8 || w == 0 || h == 0 {
        return None;
    }
    let cs = ColorSpace::resolve(doc, resources, d.get(b"ColorSpace").ok()?)?;
    let data = if d.has(b"Filter") { s.decompressed_content().ok()? } else { s.content.clone() };
    let n = cs.components();
    if n == 0 || data.len() < w * h * n {
        return None;
    }
    let data = &data[..w * h * n];
    let (ct, px) = match cs {
        ColorSpace::Gray => (ColorType::Gray, data.to_vec()),
        ColorSpace::Rgb => (ColorType::Rgb, data.to_vec()),
        _ => {
            let mut px = Vec::with_capacity(w * h * 3);
            let mut comps = vec![0.0; n];
            for p in data.chunks_exact(n) {
                for (c, &v) in comps.iter_mut().zip(p) {
                    // indexed values are palette indices, not intensities
                    *c = if matches!(cs, ColorSpace::Indexed { .. }) { v as f64 } else { v as f64 / 255.0 };
                }
                let rgb = cs.to_rgb(&comps);
                px.extend(rgb.iter().map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as u8));
            }
            (ColorType::Rgb, px)
        }
    };
    Some(Embedded { mime: "image/png", data: png::encode(w as u32, h as u32, ct, &px) })
}

pub fn is_image(s: &Stream) -> bool {
    s.dict.get(b"Subtype").and_then(Object::as_name).ok() == Some(b"Image")
}

const B64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

pub fn base64(data: &[u8]) -> String {
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for c in data.chunks(3) {
        let b = [c[0], *c.get(1).unwrap_or(&0), *c.get(2).unwrap_or(&0)];
        let v = (b[0] as u32) << 16 | (b[1] as u32) << 8 | b[2] as u32;
        for i in 0..4 {
            if i <= c.len() {
                out.push(B64[(v >> (18 - 6 * i) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::base64;

    #[test]
    fn b64() {
        assert_eq!(base64(b""), "");
        assert_eq!(base64(b"f"), "Zg==");
        assert_eq!(base64(b"fo"), "Zm8=");
        assert_eq!(base64(b"foo"), "Zm9v");
        assert_eq!(base64(b"foobar"), "Zm9vYmFy");
    }
}

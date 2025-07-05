//! Image XObjects -> something an <image> can show.

use lopdf::{Dictionary, Document, Object, Stream};

use crate::color::ColorSpace;
use crate::decode;
use crate::Limits;
use crate::png::{self, ColorType};

pub struct Embedded {
    pub mime: &'static str,
    pub data: Vec<u8>,
}

fn int(d: &Dictionary, k: &[u8]) -> Option<i64> {
    d.get(k).ok()?.as_i64().ok()
}

fn flag(d: &Dictionary, k: &[u8]) -> bool {
    d.get(k).and_then(Object::as_bool).unwrap_or(false)
}

/// Expand packed samples to one byte each. Values stay as-is for bpc 8,
/// 16-bit keeps the high byte, 1/2/4 stay small (callers scale them).
fn unpack(data: &[u8], w: usize, h: usize, n: usize, bpc: usize) -> Option<Vec<u8>> {
    if bpc == 8 {
        return data.get(..w * h * n).map(|d| d.to_vec());
    }
    if bpc == 16 {
        return Some(data.get(..w * h * n * 2)?.chunks_exact(2).map(|c| c[0]).collect());
    }
    if !matches!(bpc, 1 | 2 | 4) {
        return None;
    }
    // rows are padded to whole bytes
    let row_bytes = (w * n * bpc).div_ceil(8);
    if data.len() < row_bytes * h {
        return None;
    }
    let mask = (1u16 << bpc) as u8 - 1;
    let mut out = Vec::with_capacity(w * h * n);
    for row in data.chunks(row_bytes).take(h) {
        for i in 0..w * n {
            let bit = i * bpc;
            out.push((row[bit / 8] >> (8 - bpc - bit % 8)) & mask);
        }
    }
    Some(out)
}

/// `/Decode [1 0]` and friends, applied to 0..=max samples, result scaled to 0..=255
fn scale(samples: &mut [u8], n: usize, bpc: usize, decode: Option<Vec<f64>>) {
    let max = ((1u32 << bpc.min(8)) - 1) as f64;
    for (i, s) in samples.iter_mut().enumerate() {
        let v = *s as f64 / max;
        let v = match &decode {
            Some(d) if d.len() >= 2 * n => d[2 * (i % n)] + v * (d[2 * (i % n) + 1] - d[2 * (i % n)]),
            _ => v,
        };
        *s = (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    }
}

fn nums(d: &Dictionary, k: &[u8]) -> Option<Vec<f64>> {
    Some(d.get(k).ok()?.as_array().ok()?.iter().map(crate::interp::num).collect())
}

/// Grayscale soft mask, resampled (nearest) to w x h if it has another size.
fn soft_mask(doc: &Document, s: &Stream, w: usize, h: usize, limits: &Limits) -> Option<Vec<u8>> {
    let d = &s.dict;
    let (mw, mh) = (int(d, b"Width")? as usize, int(d, b"Height")? as usize);
    let bpc = int(d, b"BitsPerComponent").unwrap_or(8) as usize;
    let _ = doc;
    if mw.saturating_mul(mh) > limits.max_image_pixels {
        return None;
    }
    let data = decode::decode_all(s, limits.max_stream)?;
    let mut m = unpack(&data, mw, mh, 1, bpc)?;
    if bpc != 8 {
        scale(&mut m, 1, bpc, nums(d, b"Decode"));
    }
    if (mw, mh) == (w, h) {
        return Some(m);
    }
    let mut out = Vec::with_capacity(w * h);
    for y in 0..h {
        for x in 0..w {
            out.push(m[(y * mh / h) * mw + x * mw / w]);
        }
    }
    Some(out)
}

/// Decode an image XObject. JPEGs pass straight through, everything else
/// becomes a PNG. `fill` is the current fill colour, used by stencil masks.
pub fn decode(
    doc: &Document,
    resources: Option<&Dictionary>,
    s: &Stream,
    fill: [f64; 3],
    limits: &Limits,
) -> Option<Embedded> {
    let d = &s.dict;
    let w = int(d, b"Width")?.max(0) as usize;
    let h = int(d, b"Height")?.max(0) as usize;
    if w == 0 || h == 0 || w.saturating_mul(h) > limits.max_image_pixels {
        return None;
    }
    let (data, codec) = decode::decode(s, limits.max_stream).ok()?;
    match codec.as_deref() {
        None => {}
        // the browser can decode these for us; soft masks get lost though
        Some(b"DCTDecode") | Some(b"DCT") => return Some(Embedded { mime: "image/jpeg", data }),
        Some(_) => return None,
    }

    // stencil mask: 1 bit, painted in the fill colour where the sample is 0
    if flag(d, b"ImageMask") {
        let bits = unpack(&data, w, h, 1, 1)?;
        let invert = nums(d, b"Decode").is_some_and(|v| v.first() == Some(&1.0));
        let c = fill.map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as u8);
        let mut px = Vec::with_capacity(w * h * 4);
        for b in bits {
            let paint = (b == 0) != invert;
            px.extend_from_slice(&[c[0], c[1], c[2], if paint { 255 } else { 0 }]);
        }
        return Some(Embedded { mime: "image/png", data: png::encode(w as u32, h as u32, ColorType::Rgba, &px) });
    }

    let bpc = int(d, b"BitsPerComponent").unwrap_or(8) as usize;
    let cs = ColorSpace::resolve(doc, resources, d.get(b"ColorSpace").ok()?)?;
    let n = cs.components();
    if n == 0 {
        return None;
    }
    let mut samples = unpack(&data, w, h, n, bpc)?;
    let indexed = matches!(cs, ColorSpace::Indexed { .. });
    if !indexed && bpc != 8 {
        scale(&mut samples, n, bpc, nums(d, b"Decode"));
    }

    let mut px = Vec::with_capacity(w * h * 3);
    match cs {
        ColorSpace::Gray => px = samples.clone(),
        ColorSpace::Rgb => px = samples.clone(),
        _ => {
            let mut comps = vec![0.0; n];
            for p in samples.chunks_exact(n) {
                for (c, &v) in comps.iter_mut().zip(p) {
                    // indexed values are palette indices, not intensities
                    *c = if indexed { v as f64 } else { v as f64 / 255.0 };
                }
                let rgb = cs.to_rgb(&comps);
                px.extend(rgb.iter().map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as u8));
            }
        }
    }
    let ch = if cs == ColorSpace::Gray { 1 } else { 3 };

    let alpha = d
        .get_deref(b"SMask", doc)
        .ok()
        .and_then(|o| o.as_stream().ok())
        .and_then(|m| soft_mask(doc, m, w, h, limits))
        .or_else(|| color_key(d, &samples, n));
    let (ct, px) = match alpha {
        Some(a) => {
            let mut out = Vec::with_capacity(w * h * (ch + 1));
            for (p, a) in px.chunks_exact(ch).zip(a) {
                out.extend_from_slice(p);
                out.push(a);
            }
            (if ch == 1 { ColorType::GrayAlpha } else { ColorType::Rgba }, out)
        }
        None => (if ch == 1 { ColorType::Gray } else { ColorType::Rgb }, px),
    };
    Some(Embedded { mime: "image/png", data: png::encode(w as u32, h as u32, ct, &px) })
}

/// `/Mask [min0 max0 min1 max1 ..]`: samples inside all ranges are transparent.
/// Compared against the raw samples (before colour conversion).
fn color_key(d: &Dictionary, samples: &[u8], n: usize) -> Option<Vec<u8>> {
    let ranges: Vec<i64> = d.get(b"Mask").ok()?.as_array().ok()?.iter().filter_map(|o| o.as_i64().ok()).collect();
    if ranges.len() < 2 * n {
        return None;
    }
    Some(
        samples
            .chunks_exact(n)
            .map(|p| {
                let inside = p.iter().enumerate().all(|(i, &v)| (ranges[2 * i]..=ranges[2 * i + 1]).contains(&(v as i64)));
                if inside { 0 } else { 255 }
            })
            .collect(),
    )
}

pub fn is_stencil(s: &Stream) -> bool {
    flag(&s.dict, b"ImageMask")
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
    use super::*;

    #[test]
    fn b64() {
        assert_eq!(base64(b""), "");
        assert_eq!(base64(b"f"), "Zg==");
        assert_eq!(base64(b"fo"), "Zm8=");
        assert_eq!(base64(b"foo"), "Zm9v");
        assert_eq!(base64(b"foobar"), "Zm9vYmFy");
    }

    #[test]
    fn unpack_bits() {
        // 3 pixels of 1 bit per row, rows padded
        assert_eq!(unpack(&[0b1010_0000, 0b0110_0000], 3, 2, 1, 1).unwrap(), [1, 0, 1, 0, 1, 1]);
        assert_eq!(unpack(&[0b1101_0010], 2, 1, 1, 4).unwrap(), [13, 2]);
        let mut s = vec![0, 1];
        scale(&mut s, 1, 1, Some(vec![1.0, 0.0]));
        assert_eq!(s, [255, 0]);
    }
}

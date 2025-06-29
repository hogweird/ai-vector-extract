//! Stream filters. lopdf can decompress too, but it inflates whatever it is given;
//! a few KB of deflate can expand to gigabytes, so we do it with a cap.

use std::io::Read;

use lopdf::{Dictionary, Object, Stream};

#[derive(Debug)]
pub enum DecodeError {
    TooLarge,
    Unsupported(String),
    Corrupt(&'static str),
}

impl std::fmt::Display for DecodeError {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            DecodeError::TooLarge => write!(f, "stream too large after decoding"),
            DecodeError::Unsupported(n) => write!(f, "unsupported filter {}", n),
            DecodeError::Corrupt(what) => write!(f, "corrupt {} data", what),
        }
    }
}

impl std::error::Error for DecodeError {}

pub const DEFAULT_LIMIT: usize = 256 << 20;

fn filters(s: &Stream) -> Vec<(Vec<u8>, Option<&Dictionary>)> {
    let names: Vec<Vec<u8>> = match s.dict.get(b"Filter").or_else(|_| s.dict.get(b"F")) {
        Ok(Object::Name(n)) => vec![n.clone()],
        Ok(Object::Array(a)) => a.iter().filter_map(|o| o.as_name().ok().map(|n| n.to_vec())).collect(),
        _ => vec![],
    };
    let params: Vec<Option<&Dictionary>> = match s.dict.get(b"DecodeParms").or_else(|_| s.dict.get(b"DP")) {
        Ok(Object::Dictionary(d)) => vec![Some(d)],
        Ok(Object::Array(a)) => a.iter().map(|o| o.as_dict().ok()).collect(),
        _ => vec![],
    };
    names.into_iter().enumerate().map(|(i, n)| (n, params.get(i).copied().flatten())).collect()
}

/// Run all filters. Stops (successfully) at an image codec we don't decode here,
/// returning its name so the caller can pass the data through.
pub fn decode(s: &Stream, limit: usize) -> Result<(Vec<u8>, Option<Vec<u8>>), DecodeError> {
    let mut data = s.content.clone();
    for (name, parms) in filters(s) {
        data = match name.as_slice() {
            b"FlateDecode" | b"Fl" => predict(inflate(&data, limit)?, parms)?,
            b"ASCIIHexDecode" | b"AHx" => ascii_hex(&data),
            b"ASCII85Decode" | b"A85" => ascii85(&data)?,
            b"RunLengthDecode" | b"RL" => run_length(&data, limit)?,
            b"LZWDecode" | b"LZW" => {
                // no capped lzw of our own, borrow lopdf's
                let st = Stream::new(lopdf::dictionary! { "Filter" => "LZWDecode" }, data);
                let out = st.decompressed_content().map_err(|_| DecodeError::Corrupt("lzw"))?;
                predict(out, parms)?
            }
            b"DCTDecode" | b"DCT" | b"JPXDecode" | b"CCITTFaxDecode" | b"CCF" | b"JBIG2Decode" => {
                return Ok((data, Some(name)));
            }
            other => return Err(DecodeError::Unsupported(String::from_utf8_lossy(other).into())),
        };
        if data.len() > limit {
            return Err(DecodeError::TooLarge);
        }
    }
    Ok((data, None))
}

/// decode fully or give up
pub fn decode_all(s: &Stream, limit: usize) -> Option<Vec<u8>> {
    match decode(s, limit) {
        Ok((d, None)) => Some(d),
        _ => None,
    }
}

fn inflate(data: &[u8], limit: usize) -> Result<Vec<u8>, DecodeError> {
    let mut out = Vec::new();
    let mut z = flate2::read::ZlibDecoder::new(data).take(limit as u64 + 1);
    // truncated streams are common, keep what we got
    if z.read_to_end(&mut out).is_err() && out.is_empty() {
        return Err(DecodeError::Corrupt("flate"));
    }
    if out.len() > limit {
        return Err(DecodeError::TooLarge);
    }
    Ok(out)
}

fn predict(data: Vec<u8>, parms: Option<&Dictionary>) -> Result<Vec<u8>, DecodeError> {
    let Some(p) = parms else { return Ok(data) };
    let get = |k: &[u8], d: i64| p.get(k).and_then(Object::as_i64).unwrap_or(d);
    let predictor = get(b"Predictor", 1);
    if predictor < 2 {
        return Ok(data);
    }
    let colors = get(b"Colors", 1).clamp(1, 32) as usize;
    let bpc = get(b"BitsPerComponent", 8).clamp(1, 16) as usize;
    let columns = get(b"Columns", 1).max(1) as usize;
    let bpp = (colors * bpc).div_ceil(8);
    let row = (colors * bpc * columns).div_ceil(8);
    if predictor == 2 {
        // TIFF predictor, only the 8-bit case
        if bpc != 8 {
            return Err(DecodeError::Unsupported("tiff predictor bpc".into()));
        }
        let mut out = data;
        for r in out.chunks_mut(row) {
            for i in bpp..r.len() {
                r[i] = r[i].wrapping_add(r[i - bpp]);
            }
        }
        return Ok(out);
    }
    // PNG predictors: every row starts with its own filter type byte
    let mut out = Vec::with_capacity(data.len());
    let mut prev = vec![0u8; row];
    for chunk in data.chunks(row + 1) {
        if chunk.len() < 2 {
            break;
        }
        let (ft, src) = (chunk[0], &chunk[1..]);
        let mut cur = vec![0u8; row];
        for i in 0..src.len() {
            let a = if i >= bpp { cur[i - bpp] } else { 0 };
            let b = prev[i];
            let c = if i >= bpp { prev[i - bpp] } else { 0 };
            cur[i] = match ft {
                0 => src[i],
                1 => src[i].wrapping_add(a),
                2 => src[i].wrapping_add(b),
                3 => src[i].wrapping_add(((a as u16 + b as u16) / 2) as u8),
                4 => src[i].wrapping_add(paeth(a, b, c)),
                _ => return Err(DecodeError::Corrupt("png predictor")),
            };
        }
        out.extend_from_slice(&cur[..src.len()]);
        prev = cur;
    }
    Ok(out)
}

fn paeth(a: u8, b: u8, c: u8) -> u8 {
    let p = a as i16 + b as i16 - c as i16;
    let (pa, pb, pc) = ((p - a as i16).abs(), (p - b as i16).abs(), (p - c as i16).abs());
    if pa <= pb && pa <= pc {
        a
    } else if pb <= pc {
        b
    } else {
        c
    }
}

fn ascii_hex(data: &[u8]) -> Vec<u8> {
    let mut out = vec![];
    let mut hi: Option<u8> = None;
    for &c in data {
        let v = match c {
            b'0'..=b'9' => c - b'0',
            b'a'..=b'f' => c - b'a' + 10,
            b'A'..=b'F' => c - b'A' + 10,
            b'>' => break,
            _ => continue,
        };
        match hi.take() {
            Some(h) => out.push(h << 4 | v),
            None => hi = Some(v),
        }
    }
    if let Some(h) = hi {
        out.push(h << 4);
    }
    out
}

fn ascii85(data: &[u8]) -> Result<Vec<u8>, DecodeError> {
    let mut out = vec![];
    let mut group = [0u8; 5];
    let mut n = 0;
    let data = data.strip_prefix(b"<~").unwrap_or(data);
    for &c in data {
        match c {
            b'~' => break,
            b'z' if n == 0 => out.extend_from_slice(&[0; 4]),
            b'!'..=b'u' => {
                group[n] = c - b'!';
                n += 1;
                if n == 5 {
                    let v = group.iter().fold(0u64, |acc, &d| acc * 85 + d as u64);
                    if v > u32::MAX as u64 {
                        return Err(DecodeError::Corrupt("ascii85"));
                    }
                    out.extend_from_slice(&(v as u32).to_be_bytes());
                    n = 0;
                }
            }
            c if c.is_ascii_whitespace() => {}
            _ => return Err(DecodeError::Corrupt("ascii85")),
        }
    }
    if n > 1 {
        for g in group.iter_mut().skip(n) {
            *g = 84;
        }
        let v = group.iter().fold(0u64, |acc, &d| acc * 85 + d as u64) as u32;
        out.extend_from_slice(&v.to_be_bytes()[..n - 1]);
    }
    Ok(out)
}

fn run_length(data: &[u8], limit: usize) -> Result<Vec<u8>, DecodeError> {
    let mut out = vec![];
    let mut i = 0;
    while i < data.len() {
        let len = data[i] as usize;
        i += 1;
        match len {
            128 => break,
            0..=127 => {
                let end = (i + len + 1).min(data.len());
                out.extend_from_slice(&data[i..end]);
                i = end;
            }
            _ => {
                if let Some(&b) = data.get(i) {
                    out.extend(std::iter::repeat_n(b, 257 - len));
                }
                i += 1;
            }
        }
        if out.len() > limit {
            return Err(DecodeError::TooLarge);
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use flate2::Compression;
    use flate2::write::ZlibEncoder;
    use lopdf::dictionary;
    use std::io::Write;

    fn deflate(d: &[u8]) -> Vec<u8> {
        let mut z = ZlibEncoder::new(vec![], Compression::default());
        z.write_all(d).unwrap();
        z.finish().unwrap()
    }

    #[test]
    fn flate_with_png_up() {
        // two rows of 3 bytes, second row uses "up"
        let raw = [0, 1, 2, 3, 2, 1, 1, 1];
        let s = Stream::new(
            dictionary! { "Filter" => "FlateDecode", "DecodeParms" => dictionary! { "Predictor" => 12, "Columns" => 3 } },
            deflate(&raw),
        );
        assert_eq!(decode_all(&s, 1 << 20).unwrap(), [1, 2, 3, 2, 3, 4]);
    }

    #[test]
    fn bomb_is_refused() {
        let s = Stream::new(dictionary! { "Filter" => "FlateDecode" }, deflate(&vec![0u8; 1 << 20]));
        assert!(matches!(decode(&s, 1000), Err(DecodeError::TooLarge)));
        assert_eq!(decode_all(&s, 2 << 20).unwrap().len(), 1 << 20);
    }

    #[test]
    fn ascii_filters() {
        assert_eq!(ascii_hex(b"48 65 6c6C6f>"), b"Hello");
        assert_eq!(ascii_hex(b"7>"), [0x70]);
        assert_eq!(ascii85(b"87cURD]i,\"Ebo80~>").unwrap(), b"Hello World!");
        assert_eq!(run_length(&[2, b'a', b'b', b'c', 254, b'x', 128], 100).unwrap(), b"abcxxx");
    }

    #[test]
    fn chained_and_passthrough() {
        let hex: Vec<u8> = deflate(b"q Q").iter().map(|b| format!("{b:02x}")).collect::<String>().into_bytes();
        let s = Stream::new(dictionary! { "Filter" => vec!["ASCIIHexDecode".into(), "FlateDecode".into()] }, hex);
        assert_eq!(decode_all(&s, 100).unwrap(), b"q Q");
        let s = Stream::new(dictionary! { "Filter" => "DCTDecode" }, vec![0xff, 0xd8]);
        let (d, codec) = decode(&s, 100).unwrap();
        assert_eq!((d, codec.as_deref()), (vec![0xff, 0xd8], Some(&b"DCTDecode"[..])));
    }
}

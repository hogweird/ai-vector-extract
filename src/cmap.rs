//! ToUnicode CMaps: just bfchar and bfrange, which is all ToUnicode needs.

use std::collections::HashMap;

#[derive(Debug, PartialEq)]
enum Tok<'a> {
    Hex(Vec<u8>),
    Word(&'a str),
    Open,
    Close,
}

fn tokens(data: &str) -> Vec<Tok<'_>> {
    let mut out = vec![];
    let b = data.as_bytes();
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'<' => {
                let end = data[i..].find('>').map(|e| i + e).unwrap_or(b.len());
                let hex: Vec<u8> = data[i + 1..end].bytes().filter(u8::is_ascii_hexdigit).collect();
                let bytes = hex
                    .chunks(2)
                    .map(|c| {
                        let s = std::str::from_utf8(c).unwrap_or("0");
                        // odd digit count: missing digit is 0
                        u8::from_str_radix(&format!("{:0<2}", s), 16).unwrap_or(0)
                    })
                    .collect();
                out.push(Tok::Hex(bytes));
                i = end + 1;
            }
            b'[' => {
                out.push(Tok::Open);
                i += 1;
            }
            b']' => {
                out.push(Tok::Close);
                i += 1;
            }
            b'%' => {
                while i < b.len() && b[i] != b'\n' && b[i] != b'\r' {
                    i += 1;
                }
            }
            c if c.is_ascii_whitespace() => i += 1,
            _ => {
                let start = i;
                while i < b.len() && !b[i].is_ascii_whitespace() && !b"<[]%".contains(&b[i]) {
                    i += 1;
                }
                out.push(Tok::Word(&data[start..i]));
            }
        }
    }
    out
}

fn code(b: &[u8]) -> u32 {
    b.iter().take(4).fold(0, |acc, &x| acc << 8 | x as u32)
}

fn utf16(b: &[u8]) -> String {
    let units: Vec<u16> = b.chunks(2).map(|c| u16::from_be_bytes([c[0], *c.get(1).unwrap_or(&0)])).collect();
    String::from_utf16_lossy(&units)
}

/// code -> unicode text
pub fn parse_to_unicode(data: &[u8]) -> HashMap<u32, String> {
    let text = String::from_utf8_lossy(data);
    let toks = tokens(&text);
    let mut map = HashMap::new();
    let mut i = 0;
    while i < toks.len() {
        match toks[i] {
            Tok::Word("beginbfchar") => {
                i += 1;
                while let (Some(Tok::Hex(src)), Some(Tok::Hex(dst))) = (toks.get(i), toks.get(i + 1)) {
                    map.insert(code(src), utf16(dst));
                    i += 2;
                }
            }
            Tok::Word("beginbfrange") => {
                i += 1;
                while let (Some(Tok::Hex(lo)), Some(Tok::Hex(hi))) = (toks.get(i), toks.get(i + 1)) {
                    let (lo, hi) = (code(lo), code(hi));
                    // a range can't sensibly be bigger than this, don't let a file make us loop for ages
                    let hi = hi.min(lo.saturating_add(0xffff));
                    match toks.get(i + 2) {
                        Some(Tok::Hex(dst)) => {
                            // increment the last utf-16 unit across the range
                            let mut units: Vec<u16> =
                                dst.chunks(2).map(|c| u16::from_be_bytes([c[0], *c.get(1).unwrap_or(&0)])).collect();
                            for c in lo..=hi {
                                map.insert(c, String::from_utf16_lossy(&units));
                                if let Some(last) = units.last_mut() {
                                    *last = last.wrapping_add(1);
                                }
                            }
                            i += 3;
                        }
                        Some(Tok::Open) => {
                            let mut j = i + 3;
                            let mut c = lo;
                            while let Some(Tok::Hex(dst)) = toks.get(j) {
                                if c <= hi {
                                    map.insert(c, utf16(dst));
                                }
                                c += 1;
                                j += 1;
                            }
                            i = j + 1;
                        }
                        _ => break,
                    }
                }
            }
            _ => i += 1,
        }
    }
    map
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bfchar_and_bfrange() {
        let cmap = b"/CIDInit /ProcSet findresource begin 12 dict begin begincmap
            1 begincodespacerange <0000> <FFFF> endcodespacerange
            2 beginbfchar <0003> <0020> <0011> <D83DDE00> endbfchar
            2 beginbfrange <0024> <0026> <0041> <0030> <0031> [<00660069> <2192>] endbfrange
            endcmap CMapName currentdict /CMap defineresource pop end end";
        let m = parse_to_unicode(cmap);
        assert_eq!(m[&3], " ");
        assert_eq!(m[&0x11], "😀");
        assert_eq!(m[&0x24], "A");
        assert_eq!(m[&0x26], "C");
        assert_eq!(m[&0x30], "fi");
        assert_eq!(m[&0x31], "→");
        assert_eq!(m.len(), 7);
    }
}

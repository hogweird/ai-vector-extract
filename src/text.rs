//! Text, approximately: we emit <text> elements in a similar system font at the
//! right position. No glyph outlines, so it won't match the original exactly.

use std::collections::HashMap;

use lopdf::{Dictionary, Document, Object};

use crate::cmap;
use crate::decode;
use crate::obj::num;

/// one element of a TJ array (a Tj is just a single Str)
pub enum TextPiece<'s> {
    Str(&'s [u8]),
    /// TJ number, thousandths of text space units
    Adjust(f64),
}

pub struct Font {
    /// css font-family list
    pub family: String,
    pub bold: bool,
    pub italic: bool,
    encoding: Vec<char>,
    first_char: usize,
    widths: Vec<f64>,
    missing_width: f64,
    /// Type0: 2-byte codes, widths per CID
    two_byte: bool,
    cid_widths: HashMap<u32, f64>,
    to_unicode: HashMap<u32, String>,
}

impl Font {
    pub fn load(doc: &Document, dict: &Dictionary) -> Font {
        let two_byte = dict.get(b"Subtype").and_then(Object::as_name).ok() == Some(b"Type0");
        // a Type0's useful bits are on its descendant
        let descendant = dict
            .get_deref(b"DescendantFonts", doc)
            .ok()
            .and_then(|o| o.as_array().ok())
            .and_then(|a| a.first())
            .and_then(|o| doc.dereference(o).ok())
            .and_then(|(_, o)| o.as_dict().ok());
        let base = dict.get_deref(b"BaseFont", doc).ok().and_then(|o| o.as_name().ok()).unwrap_or(b"Helvetica");
        let base = String::from_utf8_lossy(base);
        // subset fonts look like ABCDEF+Name
        let base = match base.split_once('+') {
            Some((tag, rest)) if tag.len() == 6 => rest.to_string(),
            _ => base.to_string(),
        };
        let lower = base.to_ascii_lowercase();
        let bold = lower.contains("bold") || lower.contains("black") || lower.contains("heavy");
        let italic = lower.contains("italic") || lower.contains("oblique");
        let name = base.split(['-', ',']).next().unwrap_or(&base).to_string();
        let generic = if lower.starts_with("times") || lower.contains("serif") && !lower.contains("sans") {
            "serif"
        } else if lower.starts_with("courier") || lower.contains("mono") {
            "monospace"
        } else {
            "sans-serif"
        };
        let family = match name.as_str() {
            "Helvetica" | "Arial" | "ArialMT" => "Helvetica, Arial, sans-serif".to_string(),
            "Times" | "TimesNewRoman" | "TimesNewRomanPSMT" => "'Times New Roman', Times, serif".to_string(),
            "Courier" | "CourierNew" | "CourierNewPSMT" => "'Courier New', Courier, monospace".to_string(),
            n => format!("'{}', {}", n.replace('\'', ""), generic),
        };

        let first_char = dict.get(b"FirstChar").and_then(Object::as_i64).unwrap_or(0).clamp(0, 255) as usize;
        let widths: Vec<f64> = dict
            .get_deref(b"Widths", doc)
            .ok()
            .and_then(|o| o.as_array().ok())
            .map(|a| a.iter().map(|w| doc.dereference(w).map(|(_, o)| num(o)).unwrap_or(0.0)).collect())
            .unwrap_or_default();
        let descriptor = dict
            .get_deref(b"FontDescriptor", doc)
            .ok()
            .or_else(|| descendant?.get_deref(b"FontDescriptor", doc).ok())
            .and_then(|o| o.as_dict().ok());
        let mut missing_width = match descriptor.and_then(|d| d.get(b"MissingWidth").ok()).map(num) {
            Some(w) if w > 0.0 => w,
            // no metrics at all (base 14 fonts often come without): guess
            _ if generic == "monospace" => 600.0,
            _ => 500.0,
        };
        let mut cid_widths = HashMap::new();
        if let Some(d) = descendant {
            missing_width = d.get(b"DW").map(num).unwrap_or(1000.0);
            if let Some(w) = d.get_deref(b"W", doc).ok().and_then(|o| o.as_array().ok()) {
                cid_widths = parse_w(doc, w);
            }
        }
        let to_unicode = dict
            .get_deref(b"ToUnicode", doc)
            .ok()
            .and_then(|o| o.as_stream().ok())
            .and_then(|s| decode::decode_all(s, 1 << 20))
            .map(|d| cmap::parse_to_unicode(&d))
            .unwrap_or_default();
        Font {
            family,
            bold,
            italic,
            encoding: encoding(doc, dict),
            first_char,
            widths,
            missing_width,
            two_byte,
            cid_widths,
            to_unicode,
        }
    }

    /// bytes of a string operand -> (text, advance in glyph units/1000, is a single-byte space)
    pub fn glyphs<'a>(&'a self, bytes: &'a [u8]) -> Box<dyn Iterator<Item = (String, f64, bool)> + 'a> {
        if self.two_byte {
            // Identity-H and friends. Other CMaps can mix 1- and 2-byte codes, not handled.
            return Box::new(bytes.chunks(2).map(move |c| {
                let code = (c[0] as u32) << 8 | *c.get(1).unwrap_or(&0) as u32;
                let text = self.to_unicode.get(&code).cloned().unwrap_or_else(|| '\u{fffd}'.to_string());
                let w = self.cid_widths.get(&code).copied().unwrap_or(self.missing_width);
                (text, w, false)
            }));
        }
        Box::new(bytes.iter().map(move |&b| {
            let w = (b as usize).checked_sub(self.first_char).and_then(|i| self.widths.get(i)).copied();
            let text = match self.to_unicode.get(&(b as u32)) {
                Some(t) => t.clone(),
                None => self.encoding[b as usize].to_string(),
            };
            (text, w.unwrap_or(self.missing_width), b == 32)
        }))
    }
}

/// CID widths: `[c [w1 w2 ...]]` or `[c_first c_last w]`, repeated
fn parse_w(doc: &Document, w: &[Object]) -> HashMap<u32, f64> {
    let mut out = HashMap::new();
    let mut i = 0;
    let val = |o: &Object| doc.dereference(o).map(|(_, o)| o.clone()).unwrap_or(Object::Null);
    while i + 1 < w.len() {
        let first = num(&val(&w[i])).max(0.0) as u32;
        match val(&w[i + 1]) {
            Object::Array(ws) => {
                for (k, x) in ws.iter().enumerate() {
                    out.insert(first + k as u32, num(x));
                }
                i += 2;
            }
            last if i + 2 < w.len() => {
                let last = (num(&last).max(0.0) as u32).min(first.saturating_add(0xffff));
                let width = num(&val(&w[i + 2]));
                for c in first..=last {
                    out.insert(c, width);
                }
                i += 3;
            }
            _ => break,
        }
    }
    out
}

fn encoding(doc: &Document, font: &Dictionary) -> Vec<char> {
    let enc = font.get_deref(b"Encoding", doc).ok();
    let (base, diffs) = match enc {
        Some(Object::Name(n)) => (n.as_slice(), None),
        Some(Object::Dictionary(d)) => (
            d.get(b"BaseEncoding").and_then(Object::as_name).unwrap_or(b"StandardEncoding"),
            d.get_deref(b"Differences", doc).ok().and_then(|o| o.as_array().ok()),
        ),
        _ => (&b"StandardEncoding"[..], None),
    };
    let mut table: Vec<char> = (0..=255u8)
        .map(|b| match base {
            b"MacRomanEncoding" => mac_roman(b),
            b"WinAnsiEncoding" => win_ansi(b),
            _ => standard(b),
        })
        .collect();
    if let Some(diffs) = diffs {
        let mut code = 0usize;
        for d in diffs {
            match d {
                Object::Integer(i) => code = (*i).clamp(0, 255) as usize,
                Object::Name(n) => {
                    if let Some(t) = table.get_mut(code) {
                        *t = glyph_char(&String::from_utf8_lossy(n)).unwrap_or('\u{fffd}');
                    }
                    code += 1;
                }
                _ => {}
            }
        }
    }
    table
}

/// glyph names for WinAnsiEncoding 0x20..=0xff, "" where nothing is mapped.
/// Used both ways: decoding WinAnsi and resolving /Differences names.
const WIN_ANSI_NAMES: [&str; 224] = [
    "space",
    "exclam",
    "quotedbl",
    "numbersign",
    "dollar",
    "percent",
    "ampersand",
    "quotesingle",
    "parenleft",
    "parenright",
    "asterisk",
    "plus",
    "comma",
    "hyphen",
    "period",
    "slash",
    "zero",
    "one",
    "two",
    "three",
    "four",
    "five",
    "six",
    "seven",
    "eight",
    "nine",
    "colon",
    "semicolon",
    "less",
    "equal",
    "greater",
    "question",
    "at",
    "A",
    "B",
    "C",
    "D",
    "E",
    "F",
    "G",
    "H",
    "I",
    "J",
    "K",
    "L",
    "M",
    "N",
    "O",
    "P",
    "Q",
    "R",
    "S",
    "T",
    "U",
    "V",
    "W",
    "X",
    "Y",
    "Z",
    "bracketleft",
    "backslash",
    "bracketright",
    "asciicircum",
    "underscore",
    "grave",
    "a",
    "b",
    "c",
    "d",
    "e",
    "f",
    "g",
    "h",
    "i",
    "j",
    "k",
    "l",
    "m",
    "n",
    "o",
    "p",
    "q",
    "r",
    "s",
    "t",
    "u",
    "v",
    "w",
    "x",
    "y",
    "z",
    "braceleft",
    "bar",
    "braceright",
    "asciitilde",
    "",
    "Euro",
    "",
    "quotesinglbase",
    "florin",
    "quotedblbase",
    "ellipsis",
    "dagger",
    "daggerdbl",
    "circumflex",
    "perthousand",
    "Scaron",
    "guilsinglleft",
    "OE",
    "",
    "Zcaron",
    "",
    "",
    "quoteleft",
    "quoteright",
    "quotedblleft",
    "quotedblright",
    "bullet",
    "endash",
    "emdash",
    "tilde",
    "trademark",
    "scaron",
    "guilsinglright",
    "oe",
    "",
    "zcaron",
    "Ydieresis",
    "space",
    "exclamdown",
    "cent",
    "sterling",
    "currency",
    "yen",
    "brokenbar",
    "section",
    "dieresis",
    "copyright",
    "ordfeminine",
    "guillemotleft",
    "logicalnot",
    "hyphen",
    "registered",
    "macron",
    "degree",
    "plusminus",
    "twosuperior",
    "threesuperior",
    "acute",
    "mu",
    "paragraph",
    "periodcentered",
    "cedilla",
    "onesuperior",
    "ordmasculine",
    "guillemotright",
    "onequarter",
    "onehalf",
    "threequarters",
    "questiondown",
    "Agrave",
    "Aacute",
    "Acircumflex",
    "Atilde",
    "Adieresis",
    "Aring",
    "AE",
    "Ccedilla",
    "Egrave",
    "Eacute",
    "Ecircumflex",
    "Edieresis",
    "Igrave",
    "Iacute",
    "Icircumflex",
    "Idieresis",
    "Eth",
    "Ntilde",
    "Ograve",
    "Oacute",
    "Ocircumflex",
    "Otilde",
    "Odieresis",
    "multiply",
    "Oslash",
    "Ugrave",
    "Uacute",
    "Ucircumflex",
    "Udieresis",
    "Yacute",
    "Thorn",
    "germandbls",
    "agrave",
    "aacute",
    "acircumflex",
    "atilde",
    "adieresis",
    "aring",
    "ae",
    "ccedilla",
    "egrave",
    "eacute",
    "ecircumflex",
    "edieresis",
    "igrave",
    "iacute",
    "icircumflex",
    "idieresis",
    "eth",
    "ntilde",
    "ograve",
    "oacute",
    "ocircumflex",
    "otilde",
    "odieresis",
    "divide",
    "oslash",
    "ugrave",
    "uacute",
    "ucircumflex",
    "udieresis",
    "yacute",
    "thorn",
    "ydieresis",
];

/// WinAnsiEncoding is latin-1 except for 0x80..0x9f
fn win_ansi(b: u8) -> char {
    const HIGH: [char; 32] = [
        '€', '\u{fffd}', '‚', 'ƒ', '„', '…', '†', '‡', 'ˆ', '‰', 'Š', '‹', 'Œ', '\u{fffd}', 'Ž', '\u{fffd}',
        '\u{fffd}', '‘', '’', '“', '”', '•', '–', '—', '˜', '™', 'š', '›', 'œ', '\u{fffd}', 'ž', 'Ÿ',
    ];
    match b {
        0x80..=0x9f => HIGH[(b - 0x80) as usize],
        _ => b as char,
    }
}

/// Adobe StandardEncoding: ascii-ish low half with curly quotes; the high half is
/// only filled in for the characters that actually turn up in practice.
fn standard(b: u8) -> char {
    match b {
        0x27 => '’',
        0x60 => '‘',
        0x20..=0x7e => b as char,
        0xa1 => '¡',
        0xa2 => '¢',
        0xa3 => '£',
        0xa5 => '¥',
        0xa7 => '§',
        0xa9 => '\'',
        0xaa => '“',
        0xab => '«',
        0xae => 'ﬁ',
        0xaf => 'ﬂ',
        0xb1 => '–',
        0xb2 => '†',
        0xb3 => '‡',
        0xb7 => '•',
        0xb9 => '„',
        0xba => '”',
        0xbb => '»',
        0xbc => '…',
        0xbf => '¿',
        0xd0 => '—',
        0xe1 => 'Æ',
        0xe8 => 'Ł',
        0xe9 => 'Ø',
        0xea => 'Œ',
        0xf1 => 'æ',
        0xf5 => 'ı',
        0xf8 => 'ł',
        0xf9 => 'ø',
        0xfa => 'œ',
        0xfb => 'ß',
        _ => '\u{fffd}',
    }
}

fn mac_roman(b: u8) -> char {
    const HIGH: &str = "ÄÅÇÉÑÖÜáàâäãåçéèêëíìîïñóòôöõúùûü†°¢£§•¶ß®©™´¨≠ÆØ∞±≤≥¥µ∂∑∏π∫ªºΩæø¿¡¬√ƒ≈∆«»… ÀÃÕŒœ–—“”‘’÷◊ÿŸ⁄€‹›ﬁﬂ‡·‚„‰ÂÊÁËÈÍÎÏÌÓÔ\u{f8ff}ÒÚÛÙıˆ˜¯˘˙˚¸˝˛ˇ";
    if b < 0x80 { b as char } else { HIGH.chars().nth((b - 0x80) as usize).unwrap_or('\u{fffd}') }
}

/// glyph name -> unicode, for /Differences
pub fn glyph_char(name: &str) -> Option<char> {
    if let Some(i) = WIN_ANSI_NAMES.iter().position(|&n| n == name) {
        return Some(win_ansi(i as u8 + 0x20));
    }
    let extra = match name {
        "fi" => 'ﬁ',
        "fl" => 'ﬂ',
        "minus" => '−',
        "dotlessi" => 'ı',
        "Lslash" => 'Ł',
        "lslash" => 'ł',
        "nbspace" | "nonbreakingspace" => '\u{a0}',
        "sfthyphen" | "softhyphen" => '\u{ad}',
        _ => {
            // uniXXXX and uXXXX[XX]
            let hex = name.strip_prefix("uni").or_else(|| name.strip_prefix('u'))?;
            return u32::from_str_radix(hex.get(..4.max(hex.len().min(6)))?, 16).ok().and_then(char::from_u32);
        }
    };
    Some(extra)
}

pub fn font_dict<'a>(doc: &'a Document, resources: Option<&'a Dictionary>, name: &[u8]) -> Option<&'a Dictionary> {
    let fonts = resources?.get_deref(b"Font", doc).ok()?.as_dict().ok()?;
    match fonts.get_deref(name, doc).ok()? {
        Object::Dictionary(d) => Some(d),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tables() {
        assert_eq!(mac_roman(0x80), 'Ä');
        assert_eq!(mac_roman(0xff), 'ˇ');
        assert_eq!(win_ansi(0x93), '“');
        assert_eq!(standard(b'\''), '’');
        assert_eq!(glyph_char("eacute"), Some('é'));
        assert_eq!(glyph_char("Euro"), Some('€'));
        assert_eq!(glyph_char("uni2192"), Some('→'));
        assert_eq!(glyph_char("u1F600"), Some('😀'));
        assert_eq!(glyph_char("nonsense"), None);
    }
}

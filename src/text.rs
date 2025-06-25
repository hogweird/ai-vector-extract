//! Text, approximately: we emit <text> elements in a similar system font at the
//! right position. No glyph outlines, so it won't match the original exactly.

use lopdf::{Dictionary, Document, Object};

pub struct Font {
    /// css font-family list
    pub family: String,
    pub bold: bool,
    pub italic: bool,
}

impl Font {
    pub fn load(doc: &Document, dict: &Dictionary) -> Font {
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
        Font { family, bold, italic }
    }

    /// bytes of a string operand -> text
    pub fn decode(&self, bytes: &[u8]) -> String {
        bytes.iter().map(|&b| win_ansi(b)).collect()
    }
}

/// WinAnsiEncoding is latin-1 except for 0x80..0x9f
fn win_ansi(b: u8) -> char {
    const HIGH: [char; 32] = [
        '€', '\u{fffd}', '‚', 'ƒ', '„', '…', '†', '‡', 'ˆ', '‰', 'Š', '‹', 'Œ', '\u{fffd}', 'Ž', '\u{fffd}', '\u{fffd}',
        '‘', '’', '“', '”', '•', '–', '—', '˜', '™', 'š', '›', 'œ', '\u{fffd}', 'ž', 'Ÿ',
    ];
    match b {
        0x80..=0x9f => HIGH[(b - 0x80) as usize],
        _ => b as char,
    }
}

pub fn font_dict<'a>(doc: &'a Document, resources: Option<&'a Dictionary>, name: &[u8]) -> Option<&'a Dictionary> {
    let fonts = resources?.get_deref(b"Font", doc).ok()?.as_dict().ok()?;
    match fonts.get_deref(name, doc).ok()? {
        Object::Dictionary(d) => Some(d),
        _ => None,
    }
}

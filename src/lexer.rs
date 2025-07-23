//! Content stream tokenizer.
//!
//! lopdf has one, but it rejects the whole stream as soon as an inline image uses
//! a filter or a colour space it doesn't know, and Illustrator happily writes both.
//! This one is forgiving: junk tokens are skipped, inline images become a "BI"
//! operation with the image as a single Stream operand (same shape lopdf uses).

use lopdf::content::Operation;
use lopdf::{Dictionary, Object, Stream, StringFormat};

const MAX_DEPTH: usize = 64;

fn is_white(c: u8) -> bool {
    matches!(c, b'\0' | b'\t' | b'\n' | b'\x0c' | b'\r' | b' ')
}

fn is_delim(c: u8) -> bool {
    matches!(c, b'(' | b')' | b'<' | b'>' | b'[' | b']' | b'{' | b'}' | b'/' | b'%')
}

enum Tok {
    Obj(Object),
    Op(String),
    ArrayEnd,
    DictEnd,
}

struct Lexer<'a> {
    b: &'a [u8],
    i: usize,
}

impl<'a> Lexer<'a> {
    fn skip_white(&mut self) {
        while self.i < self.b.len() {
            match self.b[self.i] {
                c if is_white(c) => self.i += 1,
                b'%' => {
                    while self.i < self.b.len() && !matches!(self.b[self.i], b'\r' | b'\n') {
                        self.i += 1;
                    }
                }
                _ => break,
            }
        }
    }

    fn regular(&mut self) -> &'a [u8] {
        let start = self.i;
        while self.i < self.b.len() && !is_white(self.b[self.i]) && !is_delim(self.b[self.i]) {
            self.i += 1;
        }
        &self.b[start..self.i]
    }

    fn next(&mut self, depth: usize) -> Option<Tok> {
        self.skip_white();
        let c = *self.b.get(self.i)?;
        match c {
            b'/' => {
                self.i += 1;
                let raw = self.regular();
                Some(Tok::Obj(Object::Name(unescape_name(raw))))
            }
            b'(' => {
                self.i += 1;
                Some(Tok::Obj(Object::String(self.literal(), StringFormat::Literal)))
            }
            b'<' if self.b.get(self.i + 1) == Some(&b'<') => {
                self.i += 2;
                Some(Tok::Obj(Object::Dictionary(self.dict(depth + 1)?)))
            }
            b'<' => {
                self.i += 1;
                Some(Tok::Obj(Object::String(self.hex(), StringFormat::Hexadecimal)))
            }
            b'>' if self.b.get(self.i + 1) == Some(&b'>') => {
                self.i += 2;
                Some(Tok::DictEnd)
            }
            b'[' => {
                self.i += 1;
                Some(Tok::Obj(Object::Array(self.array(depth + 1)?)))
            }
            b']' => {
                self.i += 1;
                Some(Tok::ArrayEnd)
            }
            // stray delimiters: skip
            b')' | b'>' | b'{' | b'}' => {
                self.i += 1;
                self.next(depth)
            }
            _ => {
                let raw = self.regular();
                if raw.is_empty() {
                    self.i += 1;
                    return self.next(depth);
                }
                Some(match raw {
                    b"true" => Tok::Obj(Object::Boolean(true)),
                    b"false" => Tok::Obj(Object::Boolean(false)),
                    b"null" => Tok::Obj(Object::Null),
                    _ => match number(raw) {
                        Some(o) => Tok::Obj(o),
                        None => Tok::Op(String::from_utf8_lossy(raw).into_owned()),
                    },
                })
            }
        }
    }

    fn array(&mut self, depth: usize) -> Option<Vec<Object>> {
        if depth > MAX_DEPTH {
            return None;
        }
        let mut out = vec![];
        loop {
            match self.next(depth)? {
                Tok::Obj(o) => out.push(o),
                Tok::ArrayEnd => return Some(out),
                // operators inside arrays are junk
                Tok::Op(_) | Tok::DictEnd => {}
            }
        }
    }

    fn dict(&mut self, depth: usize) -> Option<Dictionary> {
        if depth > MAX_DEPTH {
            return None;
        }
        let mut d = Dictionary::new();
        loop {
            match self.next(depth)? {
                Tok::DictEnd => return Some(d),
                Tok::Obj(Object::Name(k)) => match self.next(depth)? {
                    Tok::Obj(v) => d.set(k, v),
                    Tok::DictEnd => return Some(d),
                    _ => {}
                },
                _ => {}
            }
        }
    }

    fn literal(&mut self) -> Vec<u8> {
        let mut out = vec![];
        let mut nest = 0;
        while self.i < self.b.len() {
            let c = self.b[self.i];
            self.i += 1;
            match c {
                b'(' => {
                    nest += 1;
                    out.push(c);
                }
                b')' if nest == 0 => break,
                b')' => {
                    nest -= 1;
                    out.push(c);
                }
                b'\\' => {
                    let Some(&e) = self.b.get(self.i) else { break };
                    self.i += 1;
                    match e {
                        b'n' => out.push(b'\n'),
                        b'r' => out.push(b'\r'),
                        b't' => out.push(b'\t'),
                        b'b' => out.push(8),
                        b'f' => out.push(12),
                        b'0'..=b'7' => {
                            let mut v = (e - b'0') as u32;
                            for _ in 0..2 {
                                match self.b.get(self.i) {
                                    Some(&d @ b'0'..=b'7') => {
                                        v = v * 8 + (d - b'0') as u32;
                                        self.i += 1;
                                    }
                                    _ => break,
                                }
                            }
                            out.push(v as u8);
                        }
                        // line continuation
                        b'\r' => {
                            if self.b.get(self.i) == Some(&b'\n') {
                                self.i += 1;
                            }
                        }
                        b'\n' => {}
                        other => out.push(other),
                    }
                }
                _ => out.push(c),
            }
        }
        out
    }

    fn hex(&mut self) -> Vec<u8> {
        let mut digits = vec![];
        while self.i < self.b.len() {
            let c = self.b[self.i];
            self.i += 1;
            match c {
                b'>' => break,
                c if c.is_ascii_hexdigit() => digits.push((c as char).to_digit(16).unwrap() as u8),
                _ => {}
            }
        }
        if digits.len() % 2 == 1 {
            digits.push(0);
        }
        digits.chunks(2).map(|p| p[0] << 4 | p[1]).collect()
    }

    /// after BI: key/value pairs up to ID, then the raw data up to EI
    fn inline_image(&mut self) -> Option<Stream> {
        let mut dict = Dictionary::new();
        loop {
            match self.next(0)? {
                Tok::Op(op) if op == "ID" => break,
                Tok::Obj(Object::Name(k)) => {
                    if let Some(Tok::Obj(v)) = self.next(0) {
                        dict.set(k, v);
                    }
                }
                _ => {}
            }
        }
        // exactly one whitespace byte after ID
        if self.b.get(self.i).is_some_and(|&c| is_white(c)) {
            self.i += 1;
        }
        let start = self.i;
        let end = match unfiltered_len(&dict) {
            Some(n) if start + n <= self.b.len() => start + n,
            _ => find_ei(self.b, start)?,
        };
        let data = self.b[start..end].to_vec();
        self.i = end;
        // swallow the EI
        self.skip_white();
        if self.b[self.i..].starts_with(b"EI") {
            self.i += 2;
        }
        Some(Stream::new(dict, data))
    }
}

/// The data of an unfiltered inline image has a known size; filtered ones don't,
/// so for those we scan for EI.
fn unfiltered_len(d: &Dictionary) -> Option<usize> {
    let get = |a: &[u8], b: &[u8]| d.get(a).or_else(|_| d.get(b)).ok();
    if get(b"F", b"Filter").is_some() {
        return None;
    }
    let w = get(b"W", b"Width")?.as_i64().ok()? as usize;
    let h = get(b"H", b"Height")?.as_i64().ok()? as usize;
    let mask = get(b"IM", b"ImageMask").and_then(|o| o.as_bool().ok()).unwrap_or(false);
    let bpc = if mask { 1 } else { get(b"BPC", b"BitsPerComponent")?.as_i64().ok()? as usize };
    let n = if mask {
        1
    } else {
        match get(b"CS", b"ColorSpace")? {
            Object::Name(n) => match n.as_slice() {
                b"G" | b"DeviceGray" | b"CalGray" => 1,
                b"RGB" | b"DeviceRGB" | b"CalRGB" => 3,
                b"CMYK" | b"DeviceCMYK" => 4,
                // named resource or something else: can't know
                _ => return None,
            },
            // [/I base hival lookup] or [/Indexed ...]
            Object::Array(a) if matches!(a.first(), Some(Object::Name(n)) if n == b"I" || n == b"Indexed") => 1,
            _ => return None,
        }
    };
    (w * n * bpc).div_ceil(8).checked_mul(h)
}

/// whitespace, EI, then whitespace or the end. Compressed data can contain " EI "
/// by accident, so also check that what follows looks like content stream text.
fn find_ei(b: &[u8], from: usize) -> Option<usize> {
    let mut i = from;
    while i + 2 <= b.len() {
        if &b[i..i + 2] == b"EI"
            && (i == from || is_white(b[i - 1]))
            && b.get(i + 2).is_none_or(|&c| is_white(c) || is_delim(c))
            && looks_like_content(&b[i + 2..])
        {
            // data ends before the whitespace that precedes EI
            return Some(if i > from { i - 1 } else { i });
        }
        i += 1;
    }
    None
}

fn looks_like_content(rest: &[u8]) -> bool {
    rest.iter().take(32).all(|&c| c.is_ascii_graphic() || is_white(c))
}

fn number(raw: &[u8]) -> Option<Object> {
    let s = std::str::from_utf8(raw).ok()?;
    let body = s.strip_prefix(['+', '-']).unwrap_or(s);
    if body.is_empty() || !body.bytes().all(|c| c.is_ascii_digit() || c == b'.') || body.matches('.').count() > 1 {
        return None;
    }
    if body.contains('.') {
        // "5." and ".5" are both fine in PDF
        let f: f64 = if body == "." { 0.0 } else { format!("0{}0", s.trim_start_matches(['+', '-'])).parse().ok()? };
        Some(Object::Real((if s.starts_with('-') { -f } else { f }) as f32))
    } else {
        Some(Object::Integer(s.parse().unwrap_or(if s.starts_with('-') { i64::MIN } else { i64::MAX })))
    }
}

fn unescape_name(raw: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(raw.len());
    let mut i = 0;
    while i < raw.len() {
        if raw[i] == b'#'
            && i + 3 <= raw.len()
            && let Ok(v) = u8::from_str_radix(std::str::from_utf8(&raw[i + 1..i + 3]).unwrap_or(""), 16)
        {
            out.push(v);
            i += 3;
            continue;
        }
        out.push(raw[i]);
        i += 1;
    }
    out
}

pub fn parse(data: &[u8]) -> Vec<Operation> {
    let mut lx = Lexer { b: data, i: 0 };
    let mut ops = vec![];
    let mut operands = vec![];
    while let Some(tok) = lx.next(0) {
        match tok {
            Tok::Obj(o) => operands.push(o),
            Tok::Op(op) if op == "BI" => {
                operands.clear();
                match lx.inline_image() {
                    Some(s) => ops.push(Operation { operator: op, operands: vec![Object::Stream(s)] }),
                    // unterminated image: nothing sensible after it
                    None => break,
                }
            }
            Tok::Op(op) => ops.push(Operation { operator: op, operands: std::mem::take(&mut operands) }),
            Tok::ArrayEnd | Tok::DictEnd => {}
        }
    }
    ops
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ops(src: &[u8]) -> Vec<(String, Vec<Object>)> {
        parse(src).into_iter().map(|o| (o.operator, o.operands)).collect()
    }

    #[test]
    fn basics() {
        let o = ops(b"q 1 0 0 1 .5 -3. cm % comment\n/F1 12 Tf (a\\(b\\)\\101\\n) Tj <48 65 6c6> Tj [1 (x) -2.5] TJ Q");
        assert_eq!(o[0], ("q".into(), vec![]));
        assert_eq!(o[1].1[4], Object::Real(0.5));
        assert_eq!(o[1].1[5], Object::Real(-3.0));
        assert_eq!(o[2].1[0], Object::Name(b"F1".to_vec()));
        assert_eq!(o[3].1[0], Object::String(b"a(b)A\n".to_vec(), StringFormat::Literal));
        assert_eq!(o[4].1[0], Object::String(b"Hel`".to_vec(), StringFormat::Hexadecimal));
        assert_eq!(o[5].1[0].as_array().unwrap().len(), 3);
        assert_eq!(o.len(), 7);
    }

    #[test]
    fn names_and_dicts() {
        let o = ops(b"/OC /A#20B BDC /Span << /ActualText (x) /N [1 2] >> BDC EMC EMC");
        assert_eq!(o[0].1[1], Object::Name(b"A B".to_vec()));
        let d = o[1].1[1].as_dict().unwrap();
        assert!(d.has(b"ActualText") && d.has(b"N"));
    }

    #[test]
    fn inline_images() {
        // unfiltered: length known, data may contain "EI"
        let src = b"q BI /W 2 /H 1 /BPC 8 /CS /G ID EI Q EI Q";
        let o = ops(src);
        assert_eq!(o[1].0, "BI");
        let s = o[1].1[0].as_stream().unwrap();
        assert_eq!(s.content, b"EI");
        assert_eq!(o[2].0, "Q");
        // filtered: scan for EI
        let o = ops(b"BI /W 1 /H 1 /CS /RGB /BPC 8 /F /AHx ID ff0000> EI f");
        assert_eq!(o[0].1[0].as_stream().unwrap().content, b"ff0000>");
        assert_eq!(o[1].0, "f");
    }

    #[test]
    fn ei_inside_binary_data() {
        // filtered data with a fake " EI " followed by binary, then the real one
        let mut src = b"BI /W 1 /H 1 /CS /G /BPC 8 /F /Fl ID x EI \x01\x02\xfe\xff".to_vec();
        src.extend_from_slice(b" EI 0 0 m S");
        let o = ops(&src);
        assert_eq!(o[0].1[0].as_stream().unwrap().content, b"x EI \x01\x02\xfe\xff");
        assert_eq!(o[1].0, "m");
    }

    #[test]
    fn junk_does_not_stop_us() {
        let o = ops(b") } 10 10 m ] >> 20 20 l S");
        let names: Vec<&str> = o.iter().map(|(n, _)| n.as_str()).collect();
        assert_eq!(names, ["m", "l", "S"]);
    }
}

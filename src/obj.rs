//! Little helpers for poking at lopdf objects.

use lopdf::{Dictionary, Object};

use crate::geom::Matrix;

/// number operand, anything else is 0
pub fn num(o: &Object) -> f64 {
    match o {
        Object::Integer(i) => *i as f64,
        Object::Real(r) => *r as f64,
        _ => 0.0,
    }
}

/// numeric value or None, unlike `num`
pub fn opt_num(o: &Object) -> Option<f64> {
    match o {
        Object::Integer(i) => Some(*i as f64),
        Object::Real(r) => Some(*r as f64),
        _ => None,
    }
}

pub fn nums(d: &Dictionary, k: &[u8]) -> Option<Vec<f64>> {
    Some(d.get(k).ok()?.as_array().ok()?.iter().map(num).collect())
}

/// [a b c d e f] -> Matrix
pub fn matrix(o: &Object) -> Option<Matrix> {
    let a = o.as_array().ok()?;
    if a.len() != 6 {
        return None;
    }
    let v: Vec<f64> = a.iter().map(num).collect();
    Some(Matrix::new(v[0], v[1], v[2], v[3], v[4], v[5]))
}

/// PDF "text string": UTF-16BE with a BOM, otherwise PDFDocEncoding (treated as latin-1)
pub fn text_string(b: &[u8]) -> String {
    if b.len() >= 2 && b[0] == 0xfe && b[1] == 0xff {
        let units: Vec<u16> = b[2..].chunks_exact(2).map(|c| u16::from_be_bytes([c[0], c[1]])).collect();
        String::from_utf16_lossy(&units)
    } else {
        b.iter().map(|&c| c as char).collect()
    }
}

use std::fmt::Write;

/// format a coordinate: 3 decimals max, no trailing zeros, no "-0"
pub fn num(v: f64) -> String {
    let s = format!("{:.3}", v);
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s == "-0" { "0".to_string() } else { s.to_string() }
}

pub fn hex(c: [f64; 3]) -> String {
    let b = |v: f64| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    format!("#{:02x}{:02x}{:02x}", b(c[0]), b(c[1]), b(c[2]))
}

pub struct SvgOut {
    body: String,
}

impl SvgOut {
    pub fn new() -> Self {
        SvgOut { body: String::new() }
    }

    pub fn path(&mut self, d: &str, attrs: &[(&str, String)]) {
        write!(self.body, r#"<path d="{}""#, d).unwrap();
        for (k, v) in attrs {
            write!(self.body, r#" {}="{}""#, k, v).unwrap();
        }
        self.body.push_str("/>\n");
    }

    pub fn finish(self, w: f64, h: f64) -> String {
        format!(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{w}\" height=\"{h}\" viewBox=\"0 0 {w} {h}\">\n{}</svg>\n",
            self.body,
            w = num(w),
            h = num(h)
        )
    }
}

#[cfg(test)]
mod tests {
    use super::num;

    #[test]
    fn numbers() {
        assert_eq!(num(1.0), "1");
        assert_eq!(num(0.5), "0.5");
        assert_eq!(num(220.7099974155426), "220.71");
        assert_eq!(num(-0.0001), "0");
    }
}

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
    defs: String,
    next_id: usize,
}

impl SvgOut {
    pub fn new() -> Self {
        SvgOut { body: String::new(), defs: String::new(), next_id: 0 }
    }

    /// add a clipPath to defs, returns its id. A clip inside another clip
    /// references the outer one, svg intersects them for us.
    pub fn clip_path(&mut self, d: &str, evenodd: bool, outer: Option<&str>) -> String {
        self.next_id += 1;
        let id = format!("c{}", self.next_id);
        write!(self.defs, r#"<clipPath id="{}""#, id).unwrap();
        if let Some(o) = outer {
            write!(self.defs, r#" clip-path="url(#{})""#, o).unwrap();
        }
        write!(self.defs, r#"><path d="{}""#, d).unwrap();
        if evenodd {
            self.defs.push_str(r#" clip-rule="evenodd""#);
        }
        self.defs.push_str("/></clipPath>\n");
        id
    }

    pub fn path(&mut self, d: &str, attrs: &[(&str, String)]) {
        write!(self.body, r#"<path d="{}""#, d).unwrap();
        for (k, v) in attrs {
            write!(self.body, r#" {}="{}""#, k, v).unwrap();
        }
        self.body.push_str("/>\n");
    }

    pub fn finish(self, w: f64, h: f64) -> String {
        let defs = if self.defs.is_empty() { String::new() } else { format!("<defs>\n{}</defs>\n", self.defs) };
        format!(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{w}\" height=\"{h}\" viewBox=\"0 0 {w} {h}\">\n{}{}</svg>\n",
            defs,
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

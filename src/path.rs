use std::fmt::Write;

use crate::geom::Matrix;
use crate::svg::num;

#[derive(Debug, Clone, Copy)]
pub enum Seg {
    M(f64, f64),
    L(f64, f64),
    C(f64, f64, f64, f64, f64, f64),
    Z,
}

/// Path under construction, already in output (svg) coordinates.
#[derive(Debug, Default, Clone)]
pub struct Path {
    pub segs: Vec<Seg>,
    /// current point and start of the current subpath, output space
    cur: (f64, f64),
    start: (f64, f64),
}

impl Path {
    pub fn is_empty(&self) -> bool {
        self.segs.is_empty()
    }

    pub fn move_to(&mut self, m: &Matrix, x: f64, y: f64) {
        let (x, y) = m.apply(x, y);
        self.segs.push(Seg::M(x, y));
        self.cur = (x, y);
        self.start = (x, y);
    }

    pub fn line_to(&mut self, m: &Matrix, x: f64, y: f64) {
        let (x, y) = m.apply(x, y);
        self.segs.push(Seg::L(x, y));
        self.cur = (x, y);
    }

    pub fn curve_to(&mut self, m: &Matrix, p: [f64; 6]) {
        let (x1, y1) = m.apply(p[0], p[1]);
        let (x2, y2) = m.apply(p[2], p[3]);
        let (x3, y3) = m.apply(p[4], p[5]);
        self.segs.push(Seg::C(x1, y1, x2, y2, x3, y3));
        self.cur = (x3, y3);
    }

    /// `v`: first control point is the current point
    pub fn curve_v(&mut self, m: &Matrix, p: [f64; 4]) {
        let (x2, y2) = m.apply(p[0], p[1]);
        let (x3, y3) = m.apply(p[2], p[3]);
        let (x1, y1) = self.cur;
        self.segs.push(Seg::C(x1, y1, x2, y2, x3, y3));
        self.cur = (x3, y3);
    }

    /// `y`: second control point is the end point
    pub fn curve_y(&mut self, m: &Matrix, p: [f64; 4]) {
        let (x1, y1) = m.apply(p[0], p[1]);
        let (x3, y3) = m.apply(p[2], p[3]);
        self.segs.push(Seg::C(x1, y1, x3, y3, x3, y3));
        self.cur = (x3, y3);
    }

    pub fn close(&mut self) {
        self.segs.push(Seg::Z);
        self.cur = self.start;
    }

    pub fn rect(&mut self, m: &Matrix, x: f64, y: f64, w: f64, h: f64) {
        self.move_to(m, x, y);
        self.line_to(m, x + w, y);
        self.line_to(m, x + w, y + h);
        self.line_to(m, x, y + h);
        self.close();
    }

    /// copy with every point mapped through `m`
    pub fn transformed(&self, m: &Matrix) -> Path {
        let segs = self
            .segs
            .iter()
            .map(|s| match *s {
                Seg::M(x, y) => {
                    let (x, y) = m.apply(x, y);
                    Seg::M(x, y)
                }
                Seg::L(x, y) => {
                    let (x, y) = m.apply(x, y);
                    Seg::L(x, y)
                }
                Seg::C(a, b, c, d, e, f) => {
                    let (a, b) = m.apply(a, b);
                    let (c, d) = m.apply(c, d);
                    let (e, f) = m.apply(e, f);
                    Seg::C(a, b, c, d, e, f)
                }
                Seg::Z => Seg::Z,
            })
            .collect();
        Path { segs, ..*self }
    }

    pub fn to_d(&self) -> String {
        let mut d = String::new();
        for s in &self.segs {
            if !d.is_empty() {
                d.push(' ');
            }
            match *s {
                Seg::M(x, y) => write!(d, "M{} {}", num(x), num(y)),
                Seg::L(x, y) => write!(d, "L{} {}", num(x), num(y)),
                Seg::C(a, b, c, e, f, g) => {
                    write!(d, "C{} {} {} {} {} {}", num(a), num(b), num(c), num(e), num(f), num(g))
                }
                Seg::Z => write!(d, "Z"),
            }
            .unwrap();
        }
        d
    }
}

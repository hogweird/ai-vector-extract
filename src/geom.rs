/// Affine matrix in PDF order: [a b c d e f]
/// x' = a*x + c*y + e, y' = b*x + d*y + f
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Matrix {
    pub a: f64,
    pub b: f64,
    pub c: f64,
    pub d: f64,
    pub e: f64,
    pub f: f64,
}

impl Matrix {
    pub const IDENTITY: Matrix = Matrix { a: 1.0, b: 0.0, c: 0.0, d: 1.0, e: 0.0, f: 0.0 };

    pub fn new(a: f64, b: f64, c: f64, d: f64, e: f64, f: f64) -> Self {
        Matrix { a, b, c, d, e, f }
    }

    pub fn translate(x: f64, y: f64) -> Self {
        Matrix::new(1.0, 0.0, 0.0, 1.0, x, y)
    }

    pub fn scale(sx: f64, sy: f64) -> Self {
        Matrix::new(sx, 0.0, 0.0, sy, 0.0, 0.0)
    }

    /// `self` applied first, then `other`. This is what `cm` does: CTM' = M x CTM.
    pub fn then(&self, o: &Matrix) -> Matrix {
        Matrix {
            a: self.a * o.a + self.b * o.c,
            b: self.a * o.b + self.b * o.d,
            c: self.c * o.a + self.d * o.c,
            d: self.c * o.b + self.d * o.d,
            e: self.e * o.a + self.f * o.c + o.e,
            f: self.e * o.b + self.f * o.d + o.f,
        }
    }

    pub fn apply(&self, x: f64, y: f64) -> (f64, f64) {
        (self.a * x + self.c * y + self.e, self.b * x + self.d * y + self.f)
    }

    pub fn det(&self) -> f64 {
        self.a * self.d - self.b * self.c
    }

    /// rough "how much does this scale lengths", used for line widths
    pub fn mean_scale(&self) -> f64 {
        self.det().abs().sqrt()
    }

    pub fn invert(&self) -> Option<Matrix> {
        let det = self.det();
        if det.abs() < 1e-12 {
            return None;
        }
        let (a, b, c, d) = (self.d / det, -self.b / det, -self.c / det, self.a / det);
        Some(Matrix { a, b, c, d, e: -(self.e * a + self.f * c), f: -(self.e * b + self.f * d) })
    }

    /// rotation + uniform scale (+ flips): circles stay circles, so a stroke
    /// width can be scaled by a single number
    pub fn is_conformal(&self) -> bool {
        let (l1, l2) = (self.a * self.a + self.b * self.b, self.c * self.c + self.d * self.d);
        let dot = self.a * self.c + self.b * self.d;
        let tol = 1e-6 * l1.max(l2).max(1e-12);
        (l1 - l2).abs() <= tol && dot.abs() <= tol
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn then_order() {
        let m = Matrix::scale(2.0, 2.0).then(&Matrix::translate(10.0, 0.0));
        assert_eq!(m.apply(1.0, 1.0), (12.0, 2.0));
        let m = Matrix::translate(10.0, 0.0).then(&Matrix::scale(2.0, 2.0));
        assert_eq!(m.apply(1.0, 1.0), (22.0, 2.0));
    }

    #[test]
    fn invert_and_conformal() {
        let m = Matrix::new(2.0, 0.0, 0.0, 0.5, 10.0, 20.0);
        let (x, y) = m.invert().unwrap().apply(14.0, 21.0);
        assert!((x - 2.0).abs() < 1e-9 && (y - 2.0).abs() < 1e-9);
        assert!(!m.is_conformal());
        assert!(Matrix::new(0.0, 3.0, -3.0, 0.0, 5.0, 5.0).is_conformal());
        assert!(Matrix::new(1.0, 0.0, 0.0, -1.0, 0.0, 100.0).is_conformal());
        assert!(Matrix::new(1.0, 0.0, 0.0, 0.0, 0.0, 0.0).invert().is_none());
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rect {
    pub x0: f64,
    pub y0: f64,
    pub x1: f64,
    pub y1: f64,
}

impl Rect {
    /// normalised, PDF allows any two opposite corners
    pub fn new(a: f64, b: f64, c: f64, d: f64) -> Rect {
        Rect { x0: a.min(c), y0: b.min(d), x1: a.max(c), y1: b.max(d) }
    }

    pub fn width(&self) -> f64 {
        self.x1 - self.x0
    }

    pub fn height(&self) -> f64 {
        self.y1 - self.y0
    }

    pub fn intersect(&self, o: &Rect) -> Option<Rect> {
        let r = Rect { x0: self.x0.max(o.x0), y0: self.y0.max(o.y0), x1: self.x1.min(o.x1), y1: self.y1.min(o.y1) };
        if r.x0 < r.x1 && r.y0 < r.y1 { Some(r) } else { None }
    }
}

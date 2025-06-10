/// Naive CMYK -> RGB. No ICC profiles, so print-heavy .ai files will look a bit off.
pub fn cmyk_to_rgb(c: f64, m: f64, y: f64, k: f64) -> [f64; 3] {
    [(1.0 - c) * (1.0 - k), (1.0 - m) * (1.0 - k), (1.0 - y) * (1.0 - k)]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cmyk() {
        assert_eq!(cmyk_to_rgb(0.0, 0.0, 0.0, 0.0), [1.0, 1.0, 1.0]);
        assert_eq!(cmyk_to_rgb(0.0, 0.0, 0.0, 1.0), [0.0, 0.0, 0.0]);
        assert_eq!(cmyk_to_rgb(1.0, 0.0, 0.0, 0.0), [0.0, 1.0, 1.0]);
    }
}

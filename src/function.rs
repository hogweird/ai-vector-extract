//! PDF functions (ISO 32000 7.10), used by shadings and tint transforms.

use lopdf::{Dictionary, Document, Object};

use crate::interp::num;

#[derive(Debug, Clone)]
pub enum Function {
    /// type 2: C0 + x^N * (C1 - C0)
    Exponential { domain: [f64; 2], c0: Vec<f64>, c1: Vec<f64>, n: f64 },
}

fn nums(d: &Dictionary, k: &[u8]) -> Option<Vec<f64>> {
    Some(d.get(k).ok()?.as_array().ok()?.iter().map(num).collect())
}

impl Function {
    pub fn parse(doc: &Document, obj: &Object) -> Option<Function> {
        let obj = doc.dereference(obj).ok()?.1;
        let dict = match obj {
            Object::Dictionary(d) => d,
            Object::Stream(s) => &s.dict,
            _ => return None,
        };
        let domain = nums(dict, b"Domain").filter(|d| d.len() >= 2).map(|d| [d[0], d[1]]).unwrap_or([0.0, 1.0]);
        match dict.get(b"FunctionType").and_then(Object::as_i64).ok()? {
            2 => {
                let c0 = nums(dict, b"C0").unwrap_or(vec![0.0]);
                let c1 = nums(dict, b"C1").unwrap_or(vec![1.0]);
                let n = dict.get(b"N").map(num).unwrap_or(1.0);
                Some(Function::Exponential { domain, c0, c1, n })
            }
            _ => None,
        }
    }

    pub fn eval(&self, x: f64) -> Vec<f64> {
        match self {
            Function::Exponential { domain, c0, c1, n } => {
                let x = x.clamp(domain[0], domain[1]);
                let t = x.powf(*n);
                c0.iter().zip(c1).map(|(a, b)| a + t * (b - a)).collect()
            }
        }
    }

    pub fn domain(&self) -> [f64; 2] {
        match self {
            Function::Exponential { domain, .. } => *domain,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exponential() {
        let f = Function::Exponential { domain: [0.0, 1.0], c0: vec![1.0, 0.0], c1: vec![0.0, 1.0], n: 1.0 };
        assert_eq!(f.eval(0.25), [0.75, 0.25]);
        assert_eq!(f.eval(7.0), [0.0, 1.0]);
    }
}

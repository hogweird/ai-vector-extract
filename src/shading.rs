//! Axial and radial shadings -> SVG gradients. Other shading types (mesh, free-form)
//! have no SVG equivalent and are skipped.

use lopdf::{Document, Object};

use crate::color::ColorSpace;
use crate::function::Function;
use crate::obj::num;

#[derive(Debug, Clone)]
pub enum Geometry {
    Axial {
        x0: f64,
        y0: f64,
        x1: f64,
        y1: f64,
    },
    /// start circle (x0, y0, r0) to end circle (x1, y1, r1)
    Radial {
        x0: f64,
        y0: f64,
        r0: f64,
        x1: f64,
        y1: f64,
        r1: f64,
    },
}

#[derive(Debug, Clone)]
pub struct Gradient {
    pub geometry: Geometry,
    /// offset 0..1 and rgb
    pub stops: Vec<(f64, [f64; 3])>,
    pub extend: [bool; 2],
}

pub fn parse(doc: &Document, resources: Option<&lopdf::Dictionary>, obj: &Object) -> Option<Gradient> {
    let obj = doc.dereference(obj).ok()?.1;
    let d = match obj {
        Object::Dictionary(d) => d,
        Object::Stream(s) => &s.dict,
        _ => return None,
    };
    let cs = ColorSpace::resolve(doc, resources, d.get(b"ColorSpace").ok()?)?;
    let coords: Vec<f64> = d.get(b"Coords").ok()?.as_array().ok()?.iter().map(num).collect();
    let geometry = match d.get(b"ShadingType").and_then(Object::as_i64).ok()? {
        2 if coords.len() >= 4 => Geometry::Axial { x0: coords[0], y0: coords[1], x1: coords[2], y1: coords[3] },
        3 if coords.len() >= 6 => Geometry::Radial {
            x0: coords[0],
            y0: coords[1],
            r0: coords[2].max(0.0),
            x1: coords[3],
            y1: coords[4],
            r1: coords[5].max(0.0),
        },
        _ => return None,
    };
    let func = Function::parse(doc, d.get(b"Function").ok()?)?;
    let [t0, t1] = d
        .get(b"Domain")
        .and_then(Object::as_array)
        .ok()
        .filter(|a| a.len() >= 2)
        .map(|a| [num(&a[0]), num(&a[1])])
        .unwrap_or([0.0, 1.0]);
    let extend = d
        .get(b"Extend")
        .and_then(Object::as_array)
        .ok()
        .filter(|a| a.len() >= 2)
        .map(|a| [a[0].as_bool().unwrap_or(false), a[1].as_bool().unwrap_or(false)])
        .unwrap_or([false, false]);
    let stops = stops(&func, &cs, t0, t1);
    Some(Gradient { geometry, stops, extend })
}

/// Sample the function into gradient stops: the ends, the stitching bounds and,
/// for anything non-linear, a grid in between. Then drop stops that the
/// neighbours already interpolate to within a shade.
fn stops(func: &Function, cs: &ColorSpace, t0: f64, t1: f64) -> Vec<(f64, [f64; 3])> {
    let span = t1 - t0;
    let mut ts: Vec<f64> = vec![0.0, 1.0];
    if span != 0.0 {
        ts.extend(func.breaks().iter().map(|b| (b - t0) / span).filter(|o| *o > 0.0 && *o < 1.0));
    }
    if !func.is_linear() {
        ts.extend((1..32).map(|i| i as f64 / 32.0));
    }
    ts.sort_by(|a, b| a.total_cmp(b));
    ts.dedup();
    let all: Vec<(f64, [f64; 3])> = ts.iter().map(|&o| (o, cs.to_rgb(&func.eval(&[t0 + o * span])))).collect();

    let mut out = vec![all[0]];
    for i in 1..all.len() - 1 {
        let (a, b, c) = (out.last().unwrap(), all[i], all[i + 1]);
        let f = (b.0 - a.0) / (c.0 - a.0);
        let lerp_ok = (0..3).all(|k| (a.1[k] + f * (c.1[k] - a.1[k]) - b.1[k]).abs() < 0.5 / 255.0);
        if !lerp_ok {
            out.push(b);
        }
    }
    out.push(*all.last().unwrap());
    out
}

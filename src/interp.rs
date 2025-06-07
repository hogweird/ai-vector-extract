use lopdf::Object;
use lopdf::content::Operation;

use crate::geom::Matrix;
use crate::path::Path;
use crate::svg::{SvgOut, hex, num as fnum};

pub fn num(o: &Object) -> f64 {
    match o {
        Object::Integer(i) => *i as f64,
        Object::Real(r) => *r as f64,
        _ => 0.0,
    }
}

#[derive(Clone)]
struct GState {
    ctm: Matrix,
    line_width: f64,
    fill: [f64; 3],
    stroke: [f64; 3],
}

pub fn run(ops: &[Operation], base: Matrix, out: &mut SvgOut) {
    let mut gs = GState { ctm: base, line_width: 1.0, fill: [0.0; 3], stroke: [0.0; 3] };
    let mut stack: Vec<GState> = vec![];
    let mut path = Path::default();

    for op in ops {
        let a: Vec<f64> = op.operands.iter().map(num).collect();
        let m = gs.ctm;
        // most operators have a fixed arity; skip broken ones instead of panicking
        let need = match op.operator.as_str() {
            "cm" | "c" => 6,
            "re" | "v" | "y" => 4,
            "rg" | "RG" => 3,
            "m" | "l" => 2,
            "w" | "g" | "G" => 1,
            _ => 0,
        };
        if a.len() < need {
            continue;
        }
        match op.operator.as_str() {
            "q" => stack.push(gs.clone()),
            "Q" => {
                if let Some(s) = stack.pop() {
                    gs = s;
                }
            }
            "cm" => gs.ctm = Matrix::new(a[0], a[1], a[2], a[3], a[4], a[5]).then(&gs.ctm),
            "w" => gs.line_width = a[0],
            "g" => gs.fill = [a[0]; 3],
            "G" => gs.stroke = [a[0]; 3],
            "rg" => gs.fill = [a[0], a[1], a[2]],
            "RG" => gs.stroke = [a[0], a[1], a[2]],
            "m" => path.move_to(&m, a[0], a[1]),
            "l" => path.line_to(&m, a[0], a[1]),
            "c" => path.curve_to(&m, [a[0], a[1], a[2], a[3], a[4], a[5]]),
            "v" | "y" => path.curve_to(&m, [a[0], a[1], a[2], a[3], a[2], a[3]]),
            "h" => path.close(),
            "re" => path.rect(&m, a[0], a[1], a[2], a[3]),
            "f" | "F" | "f*" => {
                out.path(&path.to_d(), &[("fill", hex(gs.fill))]);
                path = Path::default();
            }
            "S" | "s" => {
                let lw = gs.line_width * gs.ctm.mean_scale();
                out.path(
                    &path.to_d(),
                    &[("fill", "none".into()), ("stroke", hex(gs.stroke)), ("stroke-width", fnum(lw))],
                );
                path = Path::default();
            }
            "n" => path = Path::default(),
            _ => {}
        }
    }
}

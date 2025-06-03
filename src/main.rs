use std::env;
use std::fmt::Write;

use lopdf::content::Content;
use lopdf::{Document, Object};

mod geom;
use geom::Matrix;

#[derive(Clone)]
struct GState {
    ctm: Matrix,
    line_width: f64,
    fill: [f64; 3],
    stroke: [f64; 3],
}

fn hex(c: [f64; 3]) -> String {
    let b = |v: f64| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    format!("#{:02x}{:02x}{:02x}", b(c[0]), b(c[1]), b(c[2]))
}

fn num(o: &Object) -> f64 {
    match o {
        Object::Integer(i) => *i as f64,
        Object::Real(r) => *r as f64,
        _ => 0.0,
    }
}

fn main() {
    let path = env::args().nth(1).expect("usage: aivx <file.ai|file.pdf> [out.svg]");
    let out_path = env::args().nth(2).unwrap_or_else(|| {
        let p = std::path::Path::new(&path);
        p.with_extension("svg").to_string_lossy().into_owned()
    });
    let data = std::fs::read(&path).expect("read failed");
    if data.starts_with(b"%!PS-Adobe") {
        eprintln!("{}: postscript (old .ai?), not supported", path);
        std::process::exit(1);
    }
    let doc = Document::load_mem(&data).expect("not a pdf?");
    let (_, page) = doc.get_pages().into_iter().next().expect("no pages");
    let raw = doc.get_page_content(page).unwrap();
    let content = Content::decode(&raw).unwrap();

    let page_dict = doc.get_dictionary(page).unwrap();
    let mb: Vec<f64> = page_dict.get(b"MediaBox").and_then(Object::as_array).map(|a| a.iter().map(num).collect()).unwrap_or(vec![0.0, 0.0, 612.0, 792.0]);
    let (w, h) = (mb[2] - mb[0], mb[3] - mb[1]);
    let mut out = String::new();
    writeln!(out, r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {} {}">"#, w, h).unwrap();
    let mut d = String::new();
    // flip y, origin at top left of the media box
    let mut gs = GState { ctm: Matrix::new(1.0, 0.0, 0.0, -1.0, -mb[0], mb[3]), line_width: 1.0, fill: [0.0; 3], stroke: [0.0; 3] };
    let mut stack: Vec<GState> = vec![];
    let (mut cx, mut cy) = (0.0, 0.0);
    for op in &content.operations {
        let a: Vec<f64> = op.operands.iter().map(num).collect();
        let m = gs.ctm;
        match op.operator.as_str() {
            "q" => stack.push(gs.clone()),
            "Q" => { if let Some(s) = stack.pop() { gs = s; } }
            "cm" => gs.ctm = Matrix::new(a[0], a[1], a[2], a[3], a[4], a[5]).then(&gs.ctm),
            "w" => gs.line_width = a[0],
            "g" => gs.fill = [a[0]; 3],
            "G" => gs.stroke = [a[0]; 3],
            "rg" => gs.fill = [a[0], a[1], a[2]],
            "RG" => gs.stroke = [a[0], a[1], a[2]],
            "m" => {
                let (x, y) = m.apply(a[0], a[1]);
                write!(d, "M{} {} ", x, y).unwrap();
                (cx, cy) = (a[0], a[1]);
            }
            "l" => {
                let (x, y) = m.apply(a[0], a[1]);
                write!(d, "L{} {} ", x, y).unwrap();
                (cx, cy) = (a[0], a[1]);
            }
            "c" => {
                let (x1, y1) = m.apply(a[0], a[1]);
                let (x2, y2) = m.apply(a[2], a[3]);
                let (x3, y3) = m.apply(a[4], a[5]);
                write!(d, "C{} {} {} {} {} {} ", x1, y1, x2, y2, x3, y3).unwrap();
                (cx, cy) = (a[4], a[5]);
            }
            "v" | "y" => {
                let (x1, y1) = m.apply(a[0], a[1]);
                let (x2, y2) = m.apply(a[2], a[3]);
                write!(d, "C{} {} {} {} {} {} ", x1, y1, x2, y2, x2, y2).unwrap();
                (cx, cy) = (a[2], a[3]);
            }
            "h" => d.push_str("Z "),
            "re" => {
                let pts = [(a[0], a[1]), (a[0] + a[2], a[1]), (a[0] + a[2], a[1] + a[3]), (a[0], a[1] + a[3])];
                for (i, (px, py)) in pts.iter().enumerate() {
                    let (x, y) = m.apply(*px, *py);
                    write!(d, "{}{} {} ", if i == 0 { "M" } else { "L" }, x, y).unwrap();
                }
                d.push_str("Z ");
            }
            "f" | "F" | "f*" => {
                writeln!(out, r#"<path d="{}" fill="{}"/>"#, d.trim(), hex(gs.fill)).unwrap();
                d.clear();
            }
            "S" | "s" => {
                let lw = gs.line_width * gs.ctm.mean_scale();
                writeln!(out, r#"<path d="{}" fill="none" stroke="{}" stroke-width="{}"/>"#, d.trim(), hex(gs.stroke), lw).unwrap();
                d.clear();
            }
            "n" => d.clear(),
            _ => {}
        }
    }
    let _ = (cx, cy);
    out.push_str("</svg>\n");
    std::fs::write(&out_path, out).expect("write failed");
    println!("wrote {}", out_path);
}

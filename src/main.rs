use std::env;
use std::fmt::Write;

use lopdf::content::Content;
use lopdf::{Document, Object};

fn num(o: &Object) -> f64 {
    match o {
        Object::Integer(i) => *i as f64,
        Object::Real(r) => *r as f64,
        _ => 0.0,
    }
}

fn main() {
    let path = env::args().nth(1).expect("usage: aivx <file.ai|file.pdf>");
    let data = std::fs::read(&path).expect("read failed");
    if data.starts_with(b"%!PS-Adobe") {
        eprintln!("{}: postscript (old .ai?), not supported", path);
        std::process::exit(1);
    }
    let doc = Document::load_mem(&data).expect("not a pdf?");
    let (_, page) = doc.get_pages().into_iter().next().expect("no pages");
    let raw = doc.get_page_content(page).unwrap();
    let content = Content::decode(&raw).unwrap();

    // TODO mediabox, ctm, everything
    let h = 800.0;
    let mut out = String::new();
    writeln!(out, r#"<svg xmlns="http://www.w3.org/2000/svg">"#).unwrap();
    let mut d = String::new();
    let (mut cx, mut cy) = (0.0, 0.0);
    for op in &content.operations {
        let a: Vec<f64> = op.operands.iter().map(num).collect();
        match op.operator.as_str() {
            "m" => {
                write!(d, "M{} {} ", a[0], h - a[1]).unwrap();
                (cx, cy) = (a[0], a[1]);
            }
            "l" => {
                write!(d, "L{} {} ", a[0], h - a[1]).unwrap();
                (cx, cy) = (a[0], a[1]);
            }
            "c" => {
                write!(d, "C{} {} {} {} {} {} ", a[0], h - a[1], a[2], h - a[3], a[4], h - a[5]).unwrap();
                (cx, cy) = (a[4], a[5]);
            }
            "v" | "y" => {
                write!(d, "C{} {} {} {} {} {} ", a[0], h - a[1], a[2], h - a[3], a[2], h - a[3]).unwrap();
                (cx, cy) = (a[2], a[3]);
            }
            "h" => d.push_str("Z "),
            "re" => {
                write!(d, "M{} {} h{} v{} h{} Z ", a[0], h - a[1], a[2], -a[3], -a[2]).unwrap();
            }
            "f" | "F" | "f*" => {
                writeln!(out, r#"<path d="{}"/>"#, d.trim()).unwrap();
                d.clear();
            }
            "S" | "s" => {
                writeln!(out, r#"<path d="{}" fill="none" stroke="black"/>"#, d.trim()).unwrap();
                d.clear();
            }
            "n" => d.clear(),
            _ => {}
        }
    }
    let _ = (cx, cy);
    out.push_str("</svg>\n");
    print!("{}", out);
}

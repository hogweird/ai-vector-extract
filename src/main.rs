use std::collections::BTreeMap;
use std::env;

use lopdf::Document;
use lopdf::content::Content;

fn main() {
    let path = env::args().nth(1).expect("usage: aivx <file.ai|file.pdf>");
    let data = std::fs::read(&path).expect("read failed");
    if data.starts_with(b"%!PS-Adobe") {
        eprintln!("{}: postscript (old .ai?), not supported", path);
        std::process::exit(1);
    }
    let doc = Document::load_mem(&data).expect("not a pdf?");
    let pages = doc.get_pages();
    println!("{}: {} page(s)", path, pages.len());
    for (num, id) in pages {
        let raw = doc.get_page_content(id).unwrap();
        let content = Content::decode(&raw).unwrap();
        let mut ops: BTreeMap<String, usize> = BTreeMap::new();
        for op in &content.operations {
            *ops.entry(op.operator.clone()).or_default() += 1;
        }
        println!("page {} ({:?}): {} ops", num, id, content.operations.len());
        for (op, n) in ops {
            println!("  {:>4} {}", op, n);
        }
    }
}

//! Writes small synthetic PDFs to poke the converter with.
//! Everything is built from scratch here, no files from the wild.
//!
//!     cargo run --example mkfixtures [out_dir]

use std::path::PathBuf;

use lopdf::{Document, Object, Stream, dictionary};

struct PageSpec {
    media: [i64; 4],
    content: String,
}

fn build(pages: Vec<PageSpec>) -> Vec<u8> {
    let mut doc = Document::with_version("1.5");
    let pages_id = doc.new_object_id();
    let mut kids = vec![];
    for p in pages {
        let content_id = doc.add_object(Stream::new(dictionary! {}, p.content.into_bytes()));
        let page_id = doc.add_object(dictionary! {
            "Type" => "Page",
            "Parent" => pages_id,
            "MediaBox" => p.media.iter().map(|&v| Object::Integer(v)).collect::<Vec<_>>(),
            "Contents" => content_id,
            "Resources" => dictionary! {},
        });
        kids.push(Object::Reference(page_id));
    }
    let count = kids.len() as i64;
    doc.objects.insert(
        pages_id,
        Object::Dictionary(dictionary! { "Type" => "Pages", "Kids" => kids, "Count" => count }),
    );
    let catalog = doc.add_object(dictionary! { "Type" => "Catalog", "Pages" => pages_id });
    doc.trailer.set("Root", catalog);
    let mut buf = vec![];
    doc.save_to(&mut buf).unwrap();
    buf
}

fn shapes() -> Vec<u8> {
    build(vec![PageSpec {
        media: [0, 0, 200, 100],
        content: "
            1 0 0 rg 10 10 m 60 10 l 60 60 l h f
            0 0 1 RG 2 w 70 20 m 80 90 120 90 130 20 c S
            0 g 140 10 m 150 60 190 60 v f
            0.5 g 140 70 m 190 90 190 70 y f
        "
        .into(),
    }])
}

fn transforms() -> Vec<u8> {
    build(vec![PageSpec {
        media: [0, 0, 300, 300],
        content: "
            q 1 0 0 1 150 150 cm
              q 0.7071 0.7071 -0.7071 0.7071 0 0 cm 0 0.5 0 rg -50 -50 100 100 re f Q
              q 2 0 0 0.5 0 0 cm 1 0 0 RG 1 w -40 0 m 40 0 l S Q
            Q
        "
        .into(),
    }])
}

fn main() {
    let out = PathBuf::from(std::env::args().nth(1).unwrap_or_else(|| "target/fixtures".into()));
    std::fs::create_dir_all(&out).unwrap();
    for (name, data) in [("shapes.pdf", shapes()), ("transforms.pdf", transforms())] {
        std::fs::write(out.join(name), data).unwrap();
        println!("{}", out.join(name).display());
    }
}

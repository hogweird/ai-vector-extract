//! Synthetic PDF builder shared by the tests and `examples/mkfixtures.rs`.
//! Everything is built from scratch, no files from the wild.
#![allow(dead_code)]

use lopdf::{Document, Object, Stream, dictionary};

pub struct PageSpec {
    pub media: [i64; 4],
    pub crop: Option<[i64; 4]>,
    pub content: String,
}

impl PageSpec {
    pub fn new(media: [i64; 4], content: &str) -> PageSpec {
        PageSpec { media, crop: None, content: content.to_string() }
    }
}

fn arr(v: &[i64]) -> Object {
    Object::Array(v.iter().map(|&x| Object::Integer(x)).collect())
}

pub fn build(pages: Vec<PageSpec>) -> Vec<u8> {
    let mut doc = Document::with_version("1.5");
    let pages_id = doc.new_object_id();
    let mut kids = vec![];
    for p in pages {
        let content_id = doc.add_object(Stream::new(dictionary! {}, p.content.into_bytes()));
        let mut page = dictionary! {
            "Type" => "Page",
            "Parent" => pages_id,
            "MediaBox" => arr(&p.media),
            "Contents" => content_id,
            "Resources" => dictionary! {},
        };
        if let Some(c) = p.crop {
            page.set("CropBox", arr(&c));
        }
        let page_id = doc.add_object(page);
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

pub fn shapes() -> Vec<u8> {
    build(vec![PageSpec::new(
        [0, 0, 200, 100],
        "
            1 0 0 rg 10 10 m 60 10 l 60 60 l h f
            0 0 1 RG 2 w 70 20 m 80 90 120 90 130 20 c S
            0 g 140 10 m 150 60 190 60 v f
            0.5 g 140 70 m 190 90 190 70 y f
        ",
    )])
}

pub fn transforms() -> Vec<u8> {
    build(vec![PageSpec::new(
        [0, 0, 300, 300],
        "
            q 1 0 0 1 150 150 cm
              q 0.7071 0.7071 -0.7071 0.7071 0 0 cm 0 0.5 0 rg -50 -50 100 100 re f Q
              q 2 0 0 0.5 0 0 cm 1 0 0 RG 1 w -40 0 m 40 0 l S Q
            Q
        ",
    )])
}

/// media box with a negative origin and a crop box inside it
pub fn cropped() -> Vec<u8> {
    let mut p = PageSpec::new([-50, -50, 250, 250], "0 0 1 rg 0 0 100 100 re f");
    p.crop = Some([0, 0, 200, 150]);
    build(vec![p])
}

pub fn strokes() -> Vec<u8> {
    build(vec![PageSpec::new(
        [0, 0, 200, 200],
        "
            8 w 1 J 1 j 20 20 m 100 20 l 100 60 l S
            2 J 2 j 20 80 m 100 80 l S
            0 J 0 j 1 w [6 3] 0 d 20 120 m 180 120 l S
            [] 0 d q 2 0 0 2 0 0 cm 0.5 w 10 80 m 90 80 l S Q
        ",
    )])
}

pub fn painting() -> Vec<u8> {
    // two concentric squares per op so the fill rule matters
    let sq = |x: i64| format!("{x} 10 m {} 10 l {} 50 l {x} 50 l h {} 20 m {} 20 l {} 40 l {} 40 l h", x + 40, x + 40, x + 10, x + 30, x + 30, x + 10);
    let content = format!(
        "1 0 0 rg 0 0 1 RG 2 w {} f* {} B {} B* {} b {} b* 10 60 m 50 60 l 50 90 l s",
        sq(10),
        sq(60),
        sq(110),
        sq(160),
        sq(210)
    );
    build(vec![PageSpec::new([0, 0, 260, 100], &content)])
}

/// curves that depend on the current point after h / re
pub fn current_point() -> Vec<u8> {
    build(vec![PageSpec::new(
        [0, 0, 100, 100],
        "10 10 m 50 10 l 50 50 l h 90 90 90 10 v S 20 20 10 10 re 60 60 80 20 v S",
    )])
}

pub fn clipping() -> Vec<u8> {
    build(vec![PageSpec::new(
        [0, 0, 200, 200],
        "
            q 20 20 100 100 re W n
              1 0 0 rg 0 0 200 200 re f
              q 60 60 100 100 re W* n 0 0 1 rg 0 0 200 200 re f Q
            Q
            0 g 150 150 40 40 re f
        ",
    )])
}

mod support;

use aivx::Doc;
use support::pdfgen;

#[test]
fn detects_illustrator() {
    let doc = Doc::from_bytes(&pdfgen::layers_ai()).unwrap();
    assert_eq!(doc.illustrator().unwrap().creator_version, Some(24));
    let doc = Doc::from_bytes(&pdfgen::layers()).unwrap();
    assert!(doc.illustrator().is_none());
}

#[test]
fn ai_renders_like_the_pdf() {
    let a = Doc::from_bytes(&pdfgen::layers_ai()).unwrap().page_svg(0).unwrap();
    let b = Doc::from_bytes(&pdfgen::layers()).unwrap().page_svg(0).unwrap();
    assert_eq!(a, b);
}

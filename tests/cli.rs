mod support;

#[test]
fn shapes_end_up_as_paths() {
    let svg = support::convert("shapes", support::pdfgen::shapes());
    assert!(svg.starts_with("<svg"));
    assert!(svg.contains(r#"viewBox="0 0 200 100""#));
    assert!(svg.contains(r##"<path d="M10 90 L60 90 L60 40 Z" fill="#ff0000"/>"##));
    assert_eq!(svg.matches("<path").count(), 4);
}

#[test]
fn transforms_are_applied() {
    let svg = support::convert("transforms", support::pdfgen::transforms());
    // horizontal line scaled 2x around the page centre
    assert!(svg.contains("M70 150 L230 150"));
}

#[test]
fn crop_box_sets_the_viewbox() {
    let svg = support::convert("cropped", support::pdfgen::cropped());
    assert!(svg.contains(r#"viewBox="0 0 200 150""#));
    // y flipped against the crop box top (150)
    assert!(svg.contains("M0 150 L100 150 L100 50 L0 50 Z"));
}

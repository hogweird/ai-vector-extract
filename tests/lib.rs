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

#[test]
fn placeholder_ai_is_an_error() {
    let err = Doc::from_bytes(&pdfgen::placeholder_ai()).err().unwrap();
    assert!(matches!(err, aivx::Error::NoPdfContent), "{err}");
}

#[test]
fn postscript_ai_is_an_error() {
    let err = Doc::from_bytes(&pdfgen::postscript_ai()).err().unwrap();
    assert!(matches!(err, aivx::Error::PostScript));
    assert!(err.to_string().contains("PDF-compatible"));
}

#[test]
fn page_box_choice() {
    use aivx::{Options, PageBox};
    let doc = Doc::from_bytes(&pdfgen::boxes_ai()).unwrap();
    let vb = |b| {
        let svg = doc.render(0, &Options { page_box: b, ..Default::default() }).unwrap();
        svg.split("viewBox=\"").nth(1).unwrap().split('"').next().unwrap().to_string()
    };
    assert_eq!(vb(PageBox::Media), "0 0 500 500");
    assert_eq!(vb(PageBox::Crop), "0 0 500 500");
    assert_eq!(vb(PageBox::Bleed), "0 0 420 420");
    assert_eq!(vb(PageBox::Trim), "0 0 400 400");
    assert_eq!(vb(PageBox::Art), "0 0 300 300");
    // artwork filling the art box lands at the origin
    let svg = doc.render(0, &Options { page_box: PageBox::Art, ..Default::default() }).unwrap();
    assert!(svg.contains("M0 300 L300 300 L300 0 L0 0 Z"));
}

#[test]
fn rotated_page() {
    let svg = Doc::from_bytes(&pdfgen::rotated()).unwrap().page_svg(0).unwrap();
    assert!(svg.contains(r#"viewBox="0 0 100 200""#));
    // left strip of the page becomes the top strip
    assert!(svg.contains("M0 0 L0 50 L100 50 L100 0 Z"));
}

#[test]
fn form_xobjects() {
    let svg = Doc::from_bytes(&pdfgen::forms()).unwrap().page_svg(0).unwrap();
    assert!(svg.contains(r##"<path d="M0 100 L20 100 L10 80 Z" fill="#ff0000""##));
    assert!(svg.contains(r##"<path d="M50 50 L90 50 L70 10 Z" fill="#ff0000""##));
    // the self-referencing form is drawn once, then the loop is cut
    assert_eq!(svg.matches("#0000ff").count(), 1);
    // bbox becomes a clip
    assert!(svg.contains(r#"<clipPath id="c1"><path d="M0 100 L20 100 L20 80 L0 80 Z"/></clipPath>"#));
}

#[test]
fn ext_gstate() {
    let svg = Doc::from_bytes(&pdfgen::extgstate()).unwrap().page_svg(0).unwrap();
    assert!(svg.contains(r#"fill-opacity="0.5""#));
    assert!(svg.contains(r#"stroke-width="4" stroke-opacity="0.25""#));
    assert!(svg.contains(r#"stroke-linecap="round""#));
    assert!(svg.contains(r#"stroke-dasharray="2 2""#));
    assert!(svg.contains(r#"style="mix-blend-mode:multiply""#));
    assert!(svg.contains(r#"style="mix-blend-mode:screen""#));
    assert_eq!(svg.matches("mix-blend-mode").count(), 2);
}

#[test]
fn images_are_embedded_once() {
    let svg = Doc::from_bytes(&pdfgen::images()).unwrap().page_svg(0).unwrap();
    assert_eq!(svg.matches("<image ").count(), 3);
    assert_eq!(svg.matches("data:image/png;base64,iVBORw0KGgo").count(), 3);
    assert_eq!(svg.matches("<use href=").count(), 4);
    // the flate+predictor copy decodes to exactly the same png as the raw one
    let pngs: Vec<&str> = svg.split("base64,").skip(1).map(|s| s.split('"').next().unwrap()).collect();
    assert_eq!(pngs[0], pngs[2]);
}

#[test]
fn image_variants() {
    let svg = Doc::from_bytes(&pdfgen::image_masks()).unwrap().page_svg(0).unwrap();
    assert!(svg.contains("data:image/jpeg;base64,/9j/2Q=="));
    assert_eq!(svg.matches("data:image/png").count(), 3);
    // png colour types: rgba for the soft-masked one and the stencil, gray for the 2-bit one
    let types: Vec<u8> =
        svg.split("data:image/png;base64,").skip(1).map(|s| decode_b64(s.split('"').next().unwrap())[25]).collect();
    assert_eq!(types, [6, 6, 0]);
}

fn decode_b64(s: &str) -> Vec<u8> {
    let val = |c: u8| match c {
        b'A'..=b'Z' => c - b'A',
        b'a'..=b'z' => c - b'a' + 26,
        b'0'..=b'9' => c - b'0' + 52,
        b'+' => 62,
        _ => 63,
    };
    let mut out = vec![];
    for chunk in s.as_bytes().chunks(4) {
        let n = chunk.iter().filter(|&&c| c != b'=').count();
        let v = chunk.iter().take(n).fold(0u32, |acc, &c| acc << 6 | val(c) as u32) << (6 * (4 - n));
        out.extend_from_slice(&v.to_be_bytes()[1..n]);
    }
    out
}

#[test]
fn images_the_right_way_up() {
    let svg = Doc::from_bytes(&pdfgen::images()).unwrap().page_svg(0).unwrap();
    // 80 0 0 80 10 10 cm on a 100pt high page: top left at (10, 10), y down
    assert!(svg.contains(r#"transform="matrix(80 0 0 80 10 10)""#), "{svg}");
}

#[test]
fn basic_text() {
    let svg = Doc::from_bytes(&pdfgen::text()).unwrap().page_svg(0).unwrap();
    assert!(svg.contains(r##"<text transform="matrix(1 0 0 1 20 50)" font-family="Helvetica, Arial, sans-serif" font-size="24" font-weight="bold" fill="#000000" xml:space="preserve">Hello &lt;world&gt;</text>"##), "{svg}");
    assert!(svg.contains(r#"matrix(1 0 0 1 20 80)"#));
    assert!(svg.contains(r#"font-family="'Garamond', sans-serif" font-size="12" font-style="italic""#));
    // T* moves down by the leading
    assert!(svg.contains(r#"<text transform="matrix(1 0 0 1 20 134)""#));
    assert!(svg.contains(">café “quoted”</text>"));
}

#[test]
fn text_operators() {
    let svg = Doc::from_bytes(&pdfgen::text()).unwrap().page_svg(0).unwrap();
    assert!(svg.contains(">Word gap</text>"));
    // ' moves to the next line
    assert!(svg.contains(r#"<text transform="matrix(1 0 0 1 200 62)""#), "{svg}");
    // render mode 1 = stroke only, Tz squeezes x, Ts lifts the baseline; it starts after "next"
    // (no /Widths so 4 glyphs x the 500 unit guess at 10pt)
    assert!(svg.contains(r##"<text transform="matrix(0.5 0 0 1 220 59)" font-family="Helvetica, Arial, sans-serif" font-size="10" font-weight="bold" fill="none" stroke="#000000""##), "{svg}");
    assert!(!svg.contains("hidden"));
}

#[test]
fn text_advances() {
    let svg = Doc::from_bytes(&pdfgen::text()).unwrap().page_svg(0).unwrap();
    let x_of = |t: &str| {
        let el = svg.split("<text ").find(|e| e.contains(&format!(">{t}</text>"))).unwrap();
        el.split("matrix(1 0 0 1 ").nth(1).unwrap().split(' ').next().unwrap().parse::<f64>().unwrap()
    };
    // 500 units at 10pt = 5 per glyph
    assert_eq!(x_of("abcd"), 20.0);
    assert_eq!(x_of("efg"), 40.0);
    assert_eq!(x_of("h i"), 55.0);
    // 3 glyphs * (5 + 2 Tc) + 4 Tw for the space
    assert_eq!(x_of("j k"), 80.0);
    // j (7) + 1000 units of kerning (10) + k (7)
    assert_eq!(x_of("end"), 104.0);
    assert!(svg.contains(">€→</text>"));
}

#[test]
fn axial_shading() {
    let svg = Doc::from_bytes(&pdfgen::shadings()).unwrap().page_svg(0).unwrap();
    assert!(svg.contains(r##"<linearGradient id="g2" gradientUnits="userSpaceOnUse" x1="0" y1="0" x2="100" y2="0" gradientTransform="matrix(1 0 0 -1 0 100)"><stop offset="0" stop-color="#ff0000"/><stop offset="1" stop-color="#0000ff"/></linearGradient>"##), "{svg}");
    assert!(svg.contains(r#"<path d="M0 0 H200 V100 H0 Z" fill="url(#g2)" clip-path="url(#c1)"/>"#));
}

#[test]
fn radial_shading() {
    let svg = Doc::from_bytes(&pdfgen::shadings()).unwrap().page_svg(0).unwrap();
    // no Extend -> transparent stops outside
    assert!(svg.contains(r##"<radialGradient id="g4" gradientUnits="userSpaceOnUse" cx="150" cy="50" r="40" fx="150" fy="50" fr="5" gradientTransform="matrix(1 0 0 -1 0 100)"><stop offset="0" stop-color="#ffffff" stop-opacity="0"/><stop offset="0" stop-color="#ffffff"/><stop offset="1" stop-color="#000000"/><stop offset="1" stop-color="#000000" stop-opacity="0"/></radialGradient>"##), "{svg}");
}

#[test]
fn shading_patterns() {
    let svg = Doc::from_bytes(&pdfgen::shadings()).unwrap().page_svg(0).unwrap();
    // pattern matrix shifts by 50, then the page flip
    assert!(svg.contains(r#"x1="0" y1="0" x2="100" y2="0" gradientTransform="matrix(1 0 0 -1 50 100)""#), "{svg}");
    assert!(svg.contains(r#"<path d="M10 90 L40 90 L40 60 L10 60 Z" fill="url(#g5)"/>"#));
    // a plain colour afterwards replaces the pattern
    assert!(svg.contains(r##"<path d="M50 90 L80 90 L80 60 L50 60 Z" fill="#000000"/>"##));
    assert!(svg.contains(r#"stroke="url(#g6)" stroke-width="5""#));
}

#[test]
fn stitched_and_curved_gradients() {
    let svg = Doc::from_bytes(&pdfgen::stitched_shading()).unwrap().page_svg(0).unwrap();
    let grads: Vec<&str> = svg.split("<linearGradient").skip(1).collect();
    assert!(grads[0].contains(r##"<stop offset="0" stop-color="#ff0000"/><stop offset="0.25" stop-color="#00ff00"/><stop offset="1" stop-color="#0000ff"/></linearGradient>"##), "{}", grads[0]);
    // x^2 needs more than two stops, but not all 33
    let n = grads[1].matches("<stop").count();
    assert!(n > 4 && n < 33, "{n}");
}

#[test]
fn limits() {
    use aivx::{Limits, Options};
    let doc = Doc::from_bytes(&pdfgen::painting()).unwrap();
    let tight = Options { limits: Limits { max_ops: 10, ..Default::default() }, ..Default::default() };
    assert!(matches!(doc.render(0, &tight), Err(aivx::Error::Limit(_))));
    // shapes() has exactly 19 operators: 19 is fine, 18 isn't
    let doc19 = Doc::from_bytes(&pdfgen::shapes()).unwrap();
    let exact = |n| Options { limits: Limits { max_ops: n, ..Default::default() }, ..Default::default() };
    assert!(doc19.render(0, &exact(19)).is_ok());
    assert!(doc19.render(0, &exact(18)).is_err());

    // a big image is dropped, the rest of the page still renders
    let doc = Doc::from_bytes(&pdfgen::images()).unwrap();
    let small = Options { limits: Limits { max_image_pixels: 3, ..Default::default() }, ..Default::default() };
    let svg = doc.render(0, &small).unwrap();
    assert_eq!(svg.matches("<image ").count(), 1);
}

#[test]
fn type0_text_with_to_unicode() {
    let svg = Doc::from_bytes(&pdfgen::cid_text()).unwrap().page_svg(0).unwrap();
    assert!(svg.contains(r#"<text transform="matrix(1 0 0 1 10 50)" font-family="'SourceSans', sans-serif""#), "{svg}");
    assert!(svg.contains(">Hi</text>"));
    // H is 600, i is 300 wide -> 9pt at 10pt size
    assert!(svg.contains(r#"<text transform="matrix(1 0 0 1 19 50)""#));
    assert!(svg.contains(">αβγ</text>"));
    // 3 x 500 -> 15 more; unmapped CID shows as a replacement char at DW
    assert!(svg.contains(r#"<text transform="matrix(1 0 0 1 34 50)""#));
    assert!(svg.contains(">\u{fffd}</text>"));
}

#[test]
fn to_unicode_beats_encoding() {
    let svg = Doc::from_bytes(&pdfgen::to_unicode_simple()).unwrap().page_svg(0).unwrap();
    assert!(svg.contains(">ffB</text>"), "{svg}");
}

#[test]
fn text_and_images_can_be_left_out() {
    use aivx::Options;
    let doc = Doc::from_bytes(&pdfgen::text()).unwrap();
    let svg = doc.render(0, &Options { text: false, ..Default::default() }).unwrap();
    assert!(!svg.contains("<text"));
    let doc = Doc::from_bytes(&pdfgen::images()).unwrap();
    let svg = doc.render(0, &Options { images: false, ..Default::default() }).unwrap();
    assert!(!svg.contains("<image") && !svg.contains("<use"));
}

#[test]
fn spot_colours() {
    let svg = Doc::from_bytes(&pdfgen::spot_colours()).unwrap().page_svg(0).unwrap();
    let fills: Vec<&str> = svg.split(r#"fill=""#).skip(1).map(|s| &s[..7]).collect();
    // last one: type 4 tint transform at half tint
    assert_eq!(fills, ["#ff8000", "#00ffff", "#808080", "#ffbf80"], "{svg}");
}

#[test]
fn inline_images() {
    let svg = Doc::from_bytes(&pdfgen::inline_images()).unwrap().page_svg(0).unwrap();
    assert_eq!(svg.matches("<image ").count(), 3, "{svg}");
    // paths on both sides of the images survive
    assert!(svg.contains(r##"fill="#ff0000""##));
    assert!(svg.contains(r##"<path d="M90 50 L100 50 L100 40 L90 40 Z" fill="#000000"/>"##));
}

#[test]
fn demo_matches_the_readme_picture() {
    // docs/example.svg is generated from this fixture; if output changes, regenerate it
    let doc = Doc::from_bytes(&pdfgen::demo_ai()).unwrap();
    let svg = doc.page_svg(0).unwrap();
    let committed = include_str!("../docs/example.svg");
    assert_eq!(svg, committed);
}

#[test]
fn missing_page_error_is_one_based() {
    let doc = Doc::from_bytes(&pdfgen::shapes()).unwrap();
    assert_eq!(doc.page_svg(3).unwrap_err().to_string(), "page 4 does not exist");
}

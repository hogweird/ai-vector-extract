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
    // stroke under a non-uniform scale keeps its user space coords and gets the ctm
    assert!(svg.contains(r#"<path d="M-40 0 L40 0" transform="matrix(2 0 0 -0.5 150 150)" fill="none""#), "{svg}");
    assert!(svg.contains(r#"stroke-width="1""#));
}

#[test]
fn crop_box_sets_the_viewbox() {
    let svg = support::convert("cropped", support::pdfgen::cropped());
    assert!(svg.contains(r#"viewBox="0 0 200 150""#));
    // y flipped against the crop box top (150)
    assert!(svg.contains("M0 150 L100 150 L100 50 L0 50 Z"));
}

#[test]
fn stroke_parameters() {
    let svg = support::convert("strokes", support::pdfgen::strokes());
    assert!(svg.contains(r#"stroke-width="8" stroke-linecap="round" stroke-linejoin="round""#));
    assert!(svg.contains(r#"stroke-linecap="square" stroke-linejoin="bevel""#));
    assert!(svg.contains(r#"stroke-dasharray="6 3""#));
    assert!(svg.contains(r#"stroke-dasharray="4 2" stroke-dashoffset="3""#));
    // broken dash arrays draw solid
    assert!(svg.contains(
        r##"<path d="M20 20 L180 20" fill="none" stroke="#000000" stroke-width="1" stroke-miterlimit="10"/>"##
    ));
    assert!(svg.contains(
        r##"<path d="M20 10 L180 10" fill="none" stroke="#000000" stroke-width="1" stroke-miterlimit="10"/>"##
    ));
    // zero width is a hairline
    assert!(svg.contains(r##"<path d="M20 30 L180 30" fill="none" stroke="#000000" stroke-width="1" vector-effect="non-scaling-stroke""##), "{svg}");
    // default miter limit is 10 in pdf, svg needs to be told
    assert!(svg.contains(r#"stroke-miterlimit="10""#));
    // line width follows the ctm
    assert!(svg.contains(r##"d="M20 40 L180 40" fill="none" stroke="#000000" stroke-width="1""##));
}

#[test]
fn painting_operators() {
    let svg = support::convert("painting", support::pdfgen::painting());
    assert_eq!(svg.matches("<path").count(), 6);
    assert_eq!(svg.matches(r#"fill-rule="evenodd""#).count(), 3);
    assert_eq!(svg.matches(r##"stroke="#0000ff""##).count(), 5);
    // s closes the path before stroking
    assert!(svg.contains(r#"<path d="M10 40 L50 40 L50 10 Z" fill="none""#));
}

#[test]
fn v_and_y_curves() {
    let svg = support::convert("shapes", support::pdfgen::shapes());
    // 140 10 m 150 60 190 60 v -> first control point is the current point
    assert!(svg.contains("M140 90 C140 90 150 40 190 40"));
    // 140 70 m 190 90 190 70 y -> second control point is the end point
    assert!(svg.contains("M140 30 C190 10 190 30 190 30"));
}

#[test]
fn current_point_after_close_and_re() {
    let svg = support::convert("curpt", support::pdfgen::current_point());
    assert!(svg.contains("Z C10 90 90 10 90 90"));
    assert!(svg.contains("Z C20 80 60 40 80 80"));
}

#[test]
fn clip_paths() {
    let svg = support::convert("clipping", support::pdfgen::clipping());
    assert!(svg.contains(r#"<clipPath id="c1"><path d="M20 180 L120 180 L120 80 L20 80 Z"/></clipPath>"#));
    assert!(svg.contains(r#"clip-rule="evenodd""#));
    // nested clip intersects with the outer one
    assert!(svg.contains(r#"<clipPath id="c2" clip-path="url(#c1)">"#));
    assert!(svg.contains(r##"fill="#ff0000" clip-path="url(#c1)""##));
    assert!(svg.contains(r##"fill="#0000ff" clip-path="url(#c2)""##));
    // Q drops the clip again
    assert!(svg.contains(r##"<path d="M150 50 L190 50 L190 10 L150 10 Z" fill="#000000"/>"##));
}

#[test]
fn colour_spaces() {
    let svg = support::convert("colours", support::pdfgen::colours());
    let fills: Vec<&str> = svg.split(r#"fill=""#).skip(1).map(|s| &s[..7]).collect();
    // k black, k cyan, rgb green, iccbased gray, lab white, unknown -> black, stroke only
    assert_eq!(fills, ["#000000", "#00ffff", "#00ff00", "#404040", "#ffffff", "#000000", "none\" s"]);
    // indexed with a hex string palette, entry 1
    assert!(svg.contains(r##"stroke="#ff8000""##));
}

#[test]
fn layers_become_groups() {
    let svg = support::convert("layers", support::pdfgen::layers());
    assert!(svg.contains(r#"xmlns:inkscape="http://www.inkscape.org/namespaces/inkscape""#));
    assert!(svg.contains(r#"<g id="Background" inkscape:groupmode="layer" inkscape:label="Background">"#));
    assert!(svg.contains(r#"<g id="Art___Stuff" inkscape:groupmode="layer" inkscape:label="Art &amp; Stuff">"#));
    assert_eq!(svg.matches("</g>").count(), 3);
    // utf-16 layer name, switched off in /D /OFF
    assert!(svg.contains(r#"<g id="Gui_" inkscape:groupmode="layer" inkscape:label="Guiд" style="display:none">"#));
    // BMC/EMC inside the layer don't close it early
    let art = svg.split(r#"inkscape:label="Art &amp; Stuff">"#).nth(1).unwrap().split("</g>").next().unwrap();
    assert_eq!(art.matches("<path").count(), 3);
    // the last square is outside any layer
    assert!(svg.trim_end().ends_with("</g>\n<path d=\"M10 190 L30 190 L30 170 L10 170 Z\" fill=\"#0000ff\"/>\n</svg>"));
}

#[test]
fn one_svg_per_artboard() {
    let dir = support::tmp("artboards-out");
    let files = support::run("artboards.ai", support::pdfgen::artboards_ai(), &["-o", dir.to_str().unwrap()]);
    assert_eq!(files.len(), 3);
    assert!(files[0].ends_with("artboards-1.svg"));
    assert!(files[2].ends_with("artboards-3.svg"));
    let third = std::fs::read_to_string(&files[2]).unwrap();
    assert!(third.contains(r#"viewBox="0 0 1920 1080""#));

    let files =
        support::run("artboards.ai", support::pdfgen::artboards_ai(), &["-o", dir.to_str().unwrap(), "-p", "2"]);
    assert_eq!(files.len(), 1);
    assert!(files[0].ends_with("artboards-2.svg"));
}

#[test]
fn info_output() {
    let out = support::run("info.ai", support::pdfgen::layers_ai(), &["--info"]);
    assert_eq!(out[0], "kind:      Illustrator (creator version 24)");
    assert!(out.contains(&"layers:    3".to_string()));
    assert!(out.iter().any(|l| l.contains("Art & Stuff")));
    assert!(out.iter().any(|l| l.ends_with("(hidden)")));
}

#[test]
fn precision_flag() {
    let dir = support::tmp("precision-out");
    let files = support::run(
        "transforms.pdf",
        support::pdfgen::transforms(),
        &["-o", dir.to_str().unwrap(), "--precision", "1"],
    );
    let svg = std::fs::read_to_string(&files[0]).unwrap();
    assert!(svg.contains("M150 220.7 L220.7 150"), "{svg}");
}

#[test]
fn split_layers() {
    let dir = support::tmp("split-out");
    let files =
        support::run("split.ai", support::pdfgen::layers_ai(), &["-o", dir.to_str().unwrap(), "--split-layers"]);
    assert_eq!(files.len(), 3);
    assert!(files[1].ends_with("split-Art___Stuff.svg"), "{files:?}");
    let hidden = std::fs::read_to_string(&files[2]).unwrap();
    // asked for explicitly, so not hidden any more; nothing from other layers
    assert!(hidden.contains(r#"inkscape:label="Guiд">"#));
    assert!(!hidden.contains("Background"));
    assert!(!hidden.contains("#0000ff"));
}

#[test]
fn info_json() {
    let out = support::run("info-json.ai", support::pdfgen::artboards_ai(), &["--info", "--json"]).join("\n");
    assert!(out.contains(r#""creatorVersion": 28"#), "{out}");
    assert!(out.contains(r#""layers": []"#));
    assert_eq!(out.matches(r#""rotate": 0"#).count(), 3);
}

#[test]
fn split_layers_with_clashing_names() {
    let dir = support::tmp("split-clash");
    let files = support::run(
        "clash.pdf",
        support::pdfgen::similar_layer_names(),
        &["-o", dir.to_str().unwrap(), "--split-layers"],
    );
    assert_eq!(files.len(), 2);
    assert!(files[0].ends_with("clash-Art___Stuff.svg"), "{files:?}");
    assert!(files[1].ends_with("clash-Art___Stuff_2.svg"), "{files:?}");
    assert!(std::fs::read_to_string(&files[1]).unwrap().contains("#ff0000"));
}

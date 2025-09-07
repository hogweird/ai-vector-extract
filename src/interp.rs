//! The content stream interpreter. Walks the operators, keeps the graphics state
//! and hands finished paths, text and images to the svg writer.

use std::rc::Rc;

use lopdf::content::Operation;
use lopdf::{Dictionary, Document, Object, ObjectId};

use crate::color::ColorSpace;
use crate::decode;
use crate::geom::Matrix;
use crate::gstate::GState;
use crate::image;
use crate::lexer;
use crate::obj::{self, num, text_string};
use crate::path::Path;
use crate::shading;
use crate::svg::{SvgWriter, num as fnum};
use crate::text::{self, Font, TextPiece};
use crate::{Error, Limits, Options};

pub fn render(
    doc: &Document,
    resources: Option<&Dictionary>,
    ops: &[Operation],
    base: Matrix,
    size: (f64, f64),
    opts: &Options,
    out: &mut SvgWriter,
) -> Result<(), Error> {
    let limits = opts.limits;
    let mut it = Interp {
        doc,
        out,
        forms: vec![],
        size,
        limits,
        ops_left: limits.max_ops,
        over_budget: false,
        text: opts.text,
        images: opts.images,
    };
    it.run(resources, ops, GState::new(base));
    if it.over_budget {
        return Err(Error::Limit("too many content stream operators"));
    }
    Ok(())
}

struct Interp<'a> {
    doc: &'a Document,
    out: &'a mut SvgWriter,
    /// form xobjects currently being drawn, to catch loops
    forms: Vec<ObjectId>,
    /// output size, `sh` paints all of it (minus the clip)
    size: (f64, f64),
    limits: Limits,
    /// counts down per operator, across forms too
    ops_left: usize,
    /// an operator was actually skipped (ops_left == 0 alone is fine: exactly at the limit)
    over_budget: bool,
    text: bool,
    images: bool,
}

impl<'a> Interp<'a> {
    fn run(&mut self, resources: Option<&'a Dictionary>, ops: &[Operation], mut gs: GState) {
        let doc = self.doc;
        // patterns live in the coordinate system the content stream started in
        let pattern_base = gs.ctm;
        let mut stack: Vec<GState> = vec![];
        let mut path = Path::default();
        // W / W* only take effect after the next painting operator
        let mut pending_clip: Option<bool> = None;
        // marked content nests; only some of the sequences are layers
        let mut marks: Vec<bool> = vec![];
        // text matrix and text line matrix, only meaningful between BT and ET
        let mut tm = Matrix::IDENTITY;
        let mut tlm = Matrix::IDENTITY;

        for op in ops {
            if self.ops_left == 0 {
                self.over_budget = true;
                return;
            }
            self.ops_left -= 1;
            let a: Vec<f64> = op.operands.iter().map(num).collect();
            let m = gs.ctm;
            // most operators have a fixed arity; skip broken ones instead of panicking
            let need = match op.operator.as_str() {
                "cm" | "c" | "Tm" => 6,
                "k" | "K" => 4,
                "re" | "v" | "y" => 4,
                "rg" | "RG" => 3,
                "m" | "l" | "Td" | "TD" => 2,
                "w" | "J" | "j" | "M" | "g" | "G" | "TL" | "Tc" | "Tw" | "Tz" | "Ts" | "Tr" => 1,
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
                "J" => gs.line_cap = a[0] as i64,
                "j" => gs.line_join = a[0] as i64,
                "M" => gs.miter_limit = a[0],
                "d" => {
                    if let Some(Ok(arr)) = op.operands.first().map(Object::as_array) {
                        gs.dash = arr.iter().map(num).collect();
                        gs.dash_phase = a.get(1).copied().unwrap_or(0.0);
                    }
                }
                "g" | "rg" | "k" => {
                    gs.fill_cs = device_cs(&op.operator);
                    gs.fill = gs.fill_cs.to_rgb(&a);
                    gs.fill_paint = None;
                }
                "G" | "RG" | "K" => {
                    gs.stroke_cs = device_cs(&op.operator);
                    gs.stroke = gs.stroke_cs.to_rgb(&a);
                    gs.stroke_paint = None;
                }
                "cs" | "CS" => {
                    let cs = op.operands.first().and_then(|o| ColorSpace::resolve(doc, resources, o));
                    // unknown colour space: keep going in gray rather than bail out
                    let cs = cs.unwrap_or(ColorSpace::Gray);
                    let c = cs.to_rgb(&cs.initial());
                    if op.operator == "cs" {
                        (gs.fill_cs, gs.fill, gs.fill_paint) = (cs, c, None);
                    } else {
                        (gs.stroke_cs, gs.stroke, gs.stroke_paint) = (cs, c, None);
                    }
                }
                "sc" | "scn" | "SC" | "SCN" => {
                    let fill = op.operator.starts_with('s');
                    let cs = if fill { &gs.fill_cs } else { &gs.stroke_cs };
                    let (rgb, paint) = if *cs == ColorSpace::Pattern {
                        let name = op.operands.last().and_then(|o| o.as_name().ok());
                        // tiling patterns aren't supported, they end up flat gray
                        // TODO: render the tile into an svg <pattern>, Illustrator uses them for swatches
                        let paint = name.and_then(|n| self.pattern(resources, n, &pattern_base));
                        ([0.5; 3], paint)
                    } else {
                        (cs.to_rgb(&a), None)
                    };
                    if fill {
                        (gs.fill, gs.fill_paint) = (rgb, paint);
                    } else {
                        (gs.stroke, gs.stroke_paint) = (rgb, paint);
                    }
                }
                "m" => path.move_to(&m, a[0], a[1]),
                "l" => path.line_to(&m, a[0], a[1]),
                "c" => path.curve_to(&m, [a[0], a[1], a[2], a[3], a[4], a[5]]),
                "v" => path.curve_v(&m, [a[0], a[1], a[2], a[3]]),
                "y" => path.curve_y(&m, [a[0], a[1], a[2], a[3]]),
                "h" => path.close(),
                "re" => path.rect(&m, a[0], a[1], a[2], a[3]),
                "f" | "F" | "f*" | "S" | "s" | "B" | "B*" | "b" | "b*" => {
                    let o = op.operator.as_str();
                    if matches!(o, "s" | "b" | "b*") {
                        path.close();
                    }
                    let fill = matches!(o, "f" | "F" | "f*" | "B" | "B*" | "b" | "b*");
                    let stroke = matches!(o, "S" | "s" | "B" | "B*" | "b" | "b*");
                    let evenodd = o.ends_with('*');
                    paint(self.out, &gs, &path, fill, stroke, evenodd);
                    if let Some(eo) = pending_clip.take() {
                        gs.clip = Some(self.out.clip_path(&path.to_d(), eo, gs.clip.as_deref()));
                    }
                    path = Path::default();
                }
                "n" => {
                    if let Some(eo) = pending_clip.take() {
                        gs.clip = Some(self.out.clip_path(&path.to_d(), eo, gs.clip.as_deref()));
                    }
                    path = Path::default();
                }
                "BMC" => marks.push(false),
                "BDC" => match ocg_ref(doc, resources, &op.operands) {
                    Some((key, name)) => {
                        self.out.begin_layer(key, &name);
                        marks.push(true);
                    }
                    None => marks.push(false),
                },
                "EMC" => {
                    if marks.pop() == Some(true) {
                        self.out.end_layer();
                    }
                }
                "BT" => {
                    tm = Matrix::IDENTITY;
                    tlm = Matrix::IDENTITY;
                }
                "ET" => {}
                "Tf" => {
                    let name = op.operands.first().and_then(|o| o.as_name().ok());
                    if let Some(d) = name.and_then(|n| text::font_dict(doc, resources, n)) {
                        gs.font = Some(Rc::new(Font::load(doc, d)));
                    }
                    gs.font_size = a.get(1).copied().unwrap_or(gs.font_size);
                }
                "TL" => gs.leading = a[0],
                "Td" | "TD" => {
                    if op.operator == "TD" {
                        gs.leading = -a[1];
                    }
                    tlm = Matrix::translate(a[0], a[1]).then(&tlm);
                    tm = tlm;
                }
                "Tm" => {
                    tlm = Matrix::new(a[0], a[1], a[2], a[3], a[4], a[5]);
                    tm = tlm;
                }
                "T*" => {
                    tlm = Matrix::translate(0.0, -gs.leading).then(&tlm);
                    tm = tlm;
                }
                "Tc" => gs.char_spacing = a[0],
                "Tw" => gs.word_spacing = a[0],
                "Tz" => gs.h_scale = a[0] / 100.0,
                "Ts" => gs.rise = a[0],
                "Tr" => gs.render_mode = a[0] as i64,
                "Tj" | "'" | "\"" => {
                    if op.operator != "Tj" {
                        // ' and " move to the next line first; " also sets the spacings
                        if op.operator == "\"" && a.len() >= 2 {
                            (gs.word_spacing, gs.char_spacing) = (a[0], a[1]);
                        }
                        tlm = Matrix::translate(0.0, -gs.leading).then(&tlm);
                        tm = tlm;
                    }
                    if let Some(Ok(s)) = op.operands.last().map(Object::as_str) {
                        let tx = self.show_text(&gs, &tm, &[TextPiece::Str(s)]);
                        tm = Matrix::translate(tx, 0.0).then(&tm);
                    }
                }
                "TJ" => {
                    if let Some(Ok(arr)) = op.operands.first().map(Object::as_array) {
                        let pieces: Vec<TextPiece> = arr
                            .iter()
                            .map(|o| match o {
                                Object::String(s, _) => TextPiece::Str(s),
                                o => TextPiece::Adjust(num(o)),
                            })
                            .collect();
                        let tx = self.show_text(&gs, &tm, &pieces);
                        tm = Matrix::translate(tx, 0.0).then(&tm);
                    }
                }
                "W" => pending_clip = Some(false),
                "W*" => pending_clip = Some(true),
                "gs" => {
                    let ext = op.operands.first().and_then(|o| o.as_name().ok()).and_then(|name| {
                        let d = resources?.get_deref(b"ExtGState", doc).ok()?.as_dict().ok()?;
                        d.get_deref(name, doc).ok()?.as_dict().ok()
                    });
                    if let Some(ext) = ext {
                        gs.apply_ext(doc, ext);
                    }
                }
                "sh" => {
                    let sh = op.operands.first().and_then(|o| o.as_name().ok()).and_then(|name| {
                        let d = resources?.get_deref(b"Shading", doc).ok()?.as_dict().ok()?;
                        shading::parse(doc, resources, d.get(name).ok()?)
                    });
                    if let Some(g) = sh {
                        // shading space is the current user space
                        let id = self.out.gradient(&g, &gs.ctm);
                        let (w, h) = self.size;
                        let mut attrs = vec![("fill", format!("url(#{})", id))];
                        if let Some(c) = &gs.clip {
                            attrs.push(("clip-path", format!("url(#{})", c)));
                        }
                        self.out.path(&format!("M0 0 H{} V{} H0 Z", fnum(w), fnum(h)), &attrs);
                    }
                }
                "BI" if self.images => {
                    if let Some(Object::Stream(s)) = op.operands.first() {
                        self.inline_image(resources, s, &gs);
                    }
                }
                "Do" => {
                    if let Some(name) = op.operands.first().and_then(|o| o.as_name().ok()) {
                        self.xobject(resources, name, &gs);
                    }
                }
                _ => {}
            }
        }
    }

    /// Emit one <text> for a show operator, returns the horizontal advance in text space.
    fn show_text(&mut self, gs: &GState, tm: &Matrix, pieces: &[TextPiece]) -> f64 {
        let Some(font) = gs.font.clone() else { return 0.0 };
        // even with text off the advance matters for anything that follows
        let emit = self.text;
        let mut text = String::new();
        let mut tx = 0.0;
        for p in pieces {
            match p {
                TextPiece::Str(s) => {
                    for (ch, w, space) in font.glyphs(s) {
                        text.push_str(&ch);
                        tx += (w / 1000.0 * gs.font_size + gs.char_spacing + if space { gs.word_spacing } else { 0.0 })
                            * gs.h_scale;
                    }
                }
                TextPiece::Adjust(n) => {
                    // a big negative kern in a TJ is usually a word gap
                    if *n < -250.0 && !text.ends_with(' ') {
                        text.push(' ');
                    }
                    tx -= n / 1000.0 * gs.font_size * gs.h_scale;
                }
            }
        }
        // 3 = invisible (OCR layers etc), 7 = clip only
        if !emit || text.trim().is_empty() || gs.render_mode == 3 || gs.render_mode == 7 {
            return tx;
        }
        // glyph space is y-up, svg text is y-down
        let m = Matrix::new(gs.h_scale, 0.0, 0.0, -1.0, 0.0, gs.rise).then(tm).then(&gs.ctm);
        let mut attrs = vec![("font-family", font.family.clone()), ("font-size", fnum(gs.font_size))];
        if font.bold {
            attrs.push(("font-weight", "bold".into()));
        }
        if font.italic {
            attrs.push(("font-style", "italic".into()));
        }
        let (fill, stroke) = match gs.render_mode % 4 {
            1 => (false, true),
            2 => (true, true),
            _ => (true, false),
        };
        if fill {
            attrs.push(("fill", gs.fill_paint()));
            if gs.fill_alpha < 1.0 {
                attrs.push(("fill-opacity", fnum(gs.fill_alpha)));
            }
        } else {
            attrs.push(("fill", "none".into()));
        }
        if stroke {
            // line width is in text space here, the transform scales it
            attrs.push(("stroke", gs.stroke_paint()));
            attrs.push(("stroke-width", fnum(gs.line_width)));
        }
        if let Some(b) = gs.blend {
            attrs.push(("style", format!("mix-blend-mode:{b}")));
        }
        if let Some(c) = &gs.clip {
            attrs.push(("clip-path", format!("url(#{})", c)));
        }
        self.out.text(&text, &m, &attrs);
        tx
    }

    /// shading pattern -> gradient id
    fn pattern(&mut self, resources: Option<&'a Dictionary>, name: &[u8], base: &Matrix) -> Option<String> {
        let doc = self.doc;
        let pats = resources?.get_deref(b"Pattern", doc).ok()?.as_dict().ok()?;
        let pat = match pats.get_deref(name, doc).ok()? {
            Object::Dictionary(d) => d,
            Object::Stream(s) => &s.dict,
            _ => return None,
        };
        if pat.get(b"PatternType").and_then(Object::as_i64).ok()? != 2 {
            return None;
        }
        let g = shading::parse(doc, resources, pat.get(b"Shading").ok()?)?;
        let m = pat.get(b"Matrix").ok().and_then(obj::matrix).unwrap_or(Matrix::IDENTITY);
        Some(self.out.gradient(&g, &m.then(base)))
    }

    fn inline_image(&mut self, resources: Option<&'a Dictionary>, s: &lopdf::Stream, gs: &GState) {
        // inline images use abbreviated keys; values like /G or /Fl are understood further down
        let mut dict = Dictionary::new();
        for (k, v) in s.dict.iter() {
            let key: &[u8] = match k.as_slice() {
                b"W" => b"Width",
                b"H" => b"Height",
                b"BPC" => b"BitsPerComponent",
                b"CS" => b"ColorSpace",
                b"IM" => b"ImageMask",
                b"D" => b"Decode",
                b"F" => b"Filter",
                b"DP" => b"DecodeParms",
                b"I" => b"Interpolate",
                other => other,
            };
            dict.set(key, v.clone());
        }
        let full = lopdf::Stream::new(dict, s.content.clone());
        let Some(e) = image::decode(self.doc, resources, &full, gs.fill, &self.limits) else { return };
        let img = self.out.add_inline_image(e.mime, &e.data);
        let m = Matrix::new(1.0, 0.0, 0.0, -1.0, 0.0, 1.0).then(&gs.ctm);
        self.out.use_image(&img, &m, gs.clip.as_deref());
    }

    fn xobject(&mut self, resources: Option<&'a Dictionary>, name: &[u8], gs: &GState) {
        let doc = self.doc;
        let Some(xobjs) = resources.and_then(|r| r.get_deref(b"XObject", doc).ok()).and_then(|o| o.as_dict().ok())
        else {
            return;
        };
        let Ok(id) = xobjs.get(name).and_then(Object::as_reference) else { return };
        let Ok(stream) = doc.get_object(id).and_then(Object::as_stream) else { return };
        match stream.dict.get(b"Subtype").and_then(Object::as_name) {
            Ok(b"Form") => {
                if self.forms.contains(&id) || self.forms.len() >= self.limits.max_form_depth {
                    return;
                }
                let mut fgs = gs.clone();
                if let Some(m) = stream.dict.get(b"Matrix").ok().and_then(obj::matrix) {
                    fgs.ctm = m.then(&fgs.ctm);
                }
                if let Ok(b) = stream.dict.get(b"BBox").and_then(Object::as_array)
                    && b.len() == 4
                {
                    let v: Vec<f64> = b.iter().map(num).collect();
                    let mut p = Path::default();
                    p.rect(&fgs.ctm, v[0], v[1], v[2] - v[0], v[3] - v[1]);
                    fgs.clip = Some(self.out.clip_path(&p.to_d(), false, fgs.clip.as_deref()));
                }
                // forms without their own resources use the page's (old pdfs do this)
                let res = stream.dict.get_deref(b"Resources", doc).ok().and_then(|o| o.as_dict().ok()).or(resources);
                let Some(data) = decode::decode_all(stream, self.limits.max_stream) else { return };
                let ops = lexer::parse(&data);
                self.forms.push(id);
                self.run(res, &ops, fgs);
                self.forms.pop();
            }
            Ok(b"Image") if self.images => {
                // stencil masks take the current fill colour, so no sharing for those
                let cached = if image::is_stencil(stream) { None } else { self.out.image_id(id) };
                let img = match cached {
                    Some(i) => i,
                    None => match image::decode(doc, resources, stream, gs.fill, &self.limits) {
                        Some(e) => self.out.add_image(id, e.mime, &e.data),
                        None => return,
                    },
                };
                // image space has row 0 at the top of the unit square, svg's <image> too,
                // but our ctm flips y, so flip the unit square back first
                let m = Matrix::new(1.0, 0.0, 0.0, -1.0, 0.0, 1.0).then(&gs.ctm);
                self.out.use_image(&img, &m, gs.clip.as_deref());
            }
            _ => {}
        }
    }
}

/// `/OC /MC0 BDC` -> the OCG behind /MC0 in the resources' /Properties
fn ocg_ref(doc: &Document, resources: Option<&Dictionary>, operands: &[Object]) -> Option<((u32, u16), String)> {
    if operands.first()?.as_name().ok()? != b"OC" {
        return None;
    }
    let props = resources?.get_deref(b"Properties", doc).ok()?.as_dict().ok()?;
    let id = props.get(operands.get(1)?.as_name().ok()?).ok()?.as_reference().ok()?;
    let ocg = doc.get_dictionary(id).ok()?;
    let name = ocg.get(b"Name").and_then(Object::as_str).map(text_string).unwrap_or_default();
    Some((id, name))
}

fn device_cs(op: &str) -> ColorSpace {
    match op {
        "g" | "G" => ColorSpace::Gray,
        "rg" | "RG" => ColorSpace::Rgb,
        _ => ColorSpace::Cmyk,
    }
}

fn paint(out: &mut SvgWriter, gs: &GState, path: &Path, fill: bool, stroke: bool, evenodd: bool) {
    if path.is_empty() {
        return;
    }
    // Under a skewing / non-uniform ctm a stroke can't be expressed with one width.
    // Draw it in user space with the ctm as a transform instead; the fill (if any)
    // goes out separately as usual. Gradient strokes get the wrong mapping here, rare enough.
    if stroke
        && !gs.ctm.is_conformal()
        && let Some(inv) = gs.ctm.invert()
    {
        if fill {
            paint(out, gs, path, true, false, evenodd);
        }
        let mut attrs = vec![("fill", "none".to_string())];
        gs.stroke_attrs(&mut attrs, 1.0);
        out.path_transformed(&path.transformed(&inv).to_d(), &attrs, &gs.ctm, gs.clip.as_deref());
        return;
    }
    let mut attrs = vec![];
    if fill {
        attrs.push(("fill", gs.fill_paint()));
        if evenodd {
            attrs.push(("fill-rule", "evenodd".to_string()));
        }
        if gs.fill_alpha < 1.0 {
            attrs.push(("fill-opacity", fnum(gs.fill_alpha)));
        }
    } else {
        attrs.push(("fill", "none".to_string()));
    }
    if stroke {
        gs.stroke_attrs(&mut attrs, gs.ctm.mean_scale());
    }
    if let Some(b) = gs.blend {
        attrs.push(("style", format!("mix-blend-mode:{b}")));
    }
    if let Some(c) = &gs.clip {
        attrs.push(("clip-path", format!("url(#{})", c)));
    }
    out.path(&path.to_d(), &attrs);
}

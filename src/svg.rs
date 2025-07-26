use std::cell::Cell;
use std::collections::HashSet;
use std::fmt::Write;

use crate::geom::Matrix;
use crate::shading::{Geometry, Gradient};

thread_local! {
    // Number formatting happens all over the place (paths, matrices, gradients);
    // threading a precision argument through every call wasn't worth it.
    static PRECISION: Cell<usize> = const { Cell::new(3) };
}

/// run `f` with numbers formatted to `p` decimals
pub fn with_precision<T>(p: usize, f: impl FnOnce() -> T) -> T {
    let old = PRECISION.with(|c| c.replace(p.min(10)));
    let r = f();
    PRECISION.with(|c| c.set(old));
    r
}

/// format a coordinate: N decimals max (3 by default), no trailing zeros, no "-0"
pub fn num(v: f64) -> String {
    let p = PRECISION.with(|c| c.get());
    let s = format!("{:.*}", p, v);
    // only trim zeros after a decimal point, "10" must stay "10"
    let s = if s.contains('.') { s.trim_end_matches('0').trim_end_matches('.') } else { &s };
    if s == "-0" { "0".to_string() } else { s.to_string() }
}

pub fn matrix(m: &Matrix) -> String {
    format!("matrix({} {} {} {} {} {})", num(m.a), num(m.b), num(m.c), num(m.d), num(m.e), num(m.f))
}

pub fn hex(c: [f64; 3]) -> String {
    let b = |v: f64| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    format!("#{:02x}{:02x}{:02x}", b(c[0]), b(c[1]), b(c[2]))
}

pub fn esc(s: &str) -> String {
    let mut o = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '&' => o.push_str("&amp;"),
            '<' => o.push_str("&lt;"),
            '>' => o.push_str("&gt;"),
            '"' => o.push_str("&quot;"),
            // not allowed in xml 1.0 at all
            c if (c as u32) < 0x20 && !matches!(c, '\t' | '\n' | '\r') => {}
            c => o.push(c),
        }
    }
    o
}

/// something usable as an xml id: "Layer 1" -> "Layer_1"
fn make_id(name: &str) -> String {
    let mut id: String = name.chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' { c } else { '_' }).collect();
    if !id.starts_with(|c: char| c.is_ascii_alphabetic()) {
        id.insert(0, '_');
    }
    id
}

enum Item {
    Raw(String),
    Layer(usize),
}

struct Layer {
    key: (u32, u16),
    name: String,
    hidden: bool,
    parent: Option<usize>,
    items: Vec<Item>,
}

pub struct SvgWriter {
    root: Vec<Item>,
    layers: Vec<Layer>,
    open: Vec<usize>,
    hidden: HashSet<(u32, u16)>,
    defs: String,
    next_id: usize,
    /// image xobject -> id of its <image> in defs, so repeats are a <use>
    images: Vec<((u32, u16), String)>,
}

impl SvgWriter {
    pub fn new(hidden: HashSet<(u32, u16)>) -> Self {
        SvgWriter {
            root: vec![],
            layers: vec![],
            open: vec![],
            hidden,
            defs: String::new(),
            next_id: 0,
            images: vec![],
        }
    }

    fn push(&mut self, it: Item) {
        match self.open.last() {
            Some(&l) => self.layers[l].items.push(it),
            None => self.root.push(it),
        }
    }

    /// Enter a layer. Content of the same layer is collected into one group even
    /// when the content stream visits it several times.
    pub fn begin_layer(&mut self, key: (u32, u16), name: &str) {
        let parent = self.open.last().copied();
        let idx = match self.layers.iter().position(|l| l.key == key && l.parent == parent) {
            Some(i) => i,
            None => {
                let hidden = self.hidden.contains(&key);
                self.layers.push(Layer { key, name: name.to_string(), hidden, parent, items: vec![] });
                let i = self.layers.len() - 1;
                self.push(Item::Layer(i));
                i
            }
        };
        self.open.push(idx);
    }

    pub fn end_layer(&mut self) {
        self.open.pop();
    }

    /// add a clipPath to defs, returns its id. A clip inside another clip
    /// references the outer one, svg intersects them for us.
    pub fn clip_path(&mut self, d: &str, evenodd: bool, outer: Option<&str>) -> String {
        self.next_id += 1;
        let id = format!("c{}", self.next_id);
        write!(self.defs, r#"<clipPath id="{}""#, id).unwrap();
        if let Some(o) = outer {
            write!(self.defs, r#" clip-path="url(#{})""#, o).unwrap();
        }
        write!(self.defs, r#"><path d="{}""#, d).unwrap();
        if evenodd {
            self.defs.push_str(r#" clip-rule="evenodd""#);
        }
        self.defs.push_str("/></clipPath>\n");
        id
    }

    /// gradient in defs, coordinates in shading space mapped through `m`
    pub fn gradient(&mut self, g: &Gradient, m: &Matrix) -> String {
        self.next_id += 1;
        let id = format!("g{}", self.next_id);
        match g.geometry {
            Geometry::Axial { x0, y0, x1, y1 } => write!(
                self.defs,
                r#"<linearGradient id="{}" gradientUnits="userSpaceOnUse" x1="{}" y1="{}" x2="{}" y2="{}" gradientTransform="{}">"#,
                id,
                num(x0),
                num(y0),
                num(x1),
                num(y1),
                matrix(m)
            ),
            // svg: (cx, cy, r) is the end circle, (fx, fy, fr) the focal/start circle
            Geometry::Radial { x0, y0, r0, x1, y1, r1 } => {
                write!(
                    self.defs,
                    r#"<radialGradient id="{}" gradientUnits="userSpaceOnUse" cx="{}" cy="{}" r="{}" fx="{}" fy="{}""#,
                    id,
                    num(x1),
                    num(y1),
                    num(r1),
                    num(x0),
                    num(y0)
                )
                .unwrap();
                if r0 > 0.0 {
                    write!(self.defs, r#" fr="{}""#, num(r0)).unwrap();
                }
                write!(self.defs, r#" gradientTransform="{}">"#, matrix(m))
            }
        }
        .unwrap();
        // no Extend: svg always pads, so pad with transparent past the ends
        let stop = |defs: &mut String, off: f64, c: [f64; 3], op: f64| {
            write!(defs, r#"<stop offset="{}" stop-color="{}""#, num(off), hex(c)).unwrap();
            if op < 1.0 {
                defs.push_str(r#" stop-opacity="0""#);
            }
            defs.push_str("/>");
        };
        if let (false, Some(&(off, c))) = (g.extend[0], g.stops.first()) {
            stop(&mut self.defs, off, c, 0.0);
        }
        for &(off, c) in &g.stops {
            stop(&mut self.defs, off, c, 1.0);
        }
        if let (false, Some(&(off, c))) = (g.extend[1], g.stops.last()) {
            stop(&mut self.defs, off, c, 0.0);
        }
        self.defs.push_str(match g.geometry {
            Geometry::Axial { .. } => "</linearGradient>\n",
            Geometry::Radial { .. } => "</radialGradient>\n",
        });
        id
    }

    pub fn image_id(&self, key: (u32, u16)) -> Option<String> {
        self.images.iter().find(|(k, _)| *k == key).map(|(_, id)| id.clone())
    }

    /// inline images have no object id to share by
    pub fn add_inline_image(&mut self, mime: &str, data: &[u8]) -> String {
        let id = self.add_image((0, 0), mime, data);
        self.images.pop();
        id
    }

    /// unit-square image in defs, placed later with `use_image`
    pub fn add_image(&mut self, key: (u32, u16), mime: &str, data: &[u8]) -> String {
        self.next_id += 1;
        let id = format!("img{}", self.next_id);
        writeln!(
            self.defs,
            r#"<image id="{}" width="1" height="1" preserveAspectRatio="none" href="data:{};base64,{}"/>"#,
            id,
            mime,
            crate::image::base64(data)
        )
        .unwrap();
        self.images.push((key, id.clone()));
        id
    }

    pub fn use_image(&mut self, id: &str, m: &Matrix, clip: Option<&str>) {
        let mut el = format!(r##"<use href="#{}" transform="{}""##, id, matrix(m));
        if let Some(c) = clip {
            write!(el, r#" clip-path="url(#{})""#, c).unwrap();
        }
        el.push_str("/>\n");
        self.push(Item::Raw(el));
    }

    pub fn text(&mut self, text: &str, m: &Matrix, attrs: &[(&str, String)]) {
        let mut el = format!(r#"<text transform="{}""#, matrix(m));
        for (k, v) in attrs {
            write!(el, r#" {}="{}""#, k, esc(v)).unwrap();
        }
        // keep runs of spaces, pdf text relies on them
        write!(el, r#" xml:space="preserve">{}</text>"#, esc(text)).unwrap();
        el.push('\n');
        self.push(Item::Raw(el));
    }

    pub fn path(&mut self, d: &str, attrs: &[(&str, String)]) {
        let mut style = String::new();
        for (k, v) in attrs {
            write!(style, r#" {}="{}""#, k, v).unwrap();
        }
        // Consecutive paths with exactly the same style become one element. Illustrator
        // output is full of these (guides, hatching, text outlines), cuts output size a lot.
        let items = match self.open.last() {
            Some(&l) => &mut self.layers[l].items,
            None => &mut self.root,
        };
        if let Some(Item::Raw(prev)) = items.last_mut()
            && let Some(rest) = prev.strip_prefix(r#"<path d=""#)
            && let Some((prev_d, prev_style)) = rest.split_once('"')
            && prev_style == format!("{}/>\n", style)
        {
            *prev = format!(r#"<path d="{} {}"{}/>"#, prev_d, d, style) + "\n";
            return;
        }
        self.push(Item::Raw(format!(r#"<path d="{}"{}/>"#, d, style) + "\n"));
    }

    /// A path drawn in user space with the ctm as its transform. The clip is put on
    /// a wrapping group because clip-path coordinates would get the transform too.
    pub fn path_transformed(&mut self, d: &str, attrs: &[(&str, String)], m: &Matrix, clip: Option<&str>) {
        let mut el = String::new();
        if let Some(c) = clip {
            write!(el, r#"<g clip-path="url(#{})">"#, c).unwrap();
        }
        write!(el, r#"<path d="{}" transform="{}""#, d, matrix(m)).unwrap();
        for (k, v) in attrs {
            write!(el, r#" {}="{}""#, k, v).unwrap();
        }
        el.push_str("/>");
        if clip.is_some() {
            el.push_str("</g>");
        }
        el.push('\n');
        self.push(Item::Raw(el));
    }

    fn write_items(&self, items: &[Item], out: &mut String, used_ids: &mut Vec<String>) {
        for it in items {
            match it {
                Item::Raw(s) => out.push_str(s),
                Item::Layer(i) => {
                    let l = &self.layers[*i];
                    let mut id = make_id(&l.name);
                    let mut n = 1;
                    while used_ids.contains(&id) {
                        n += 1;
                        id = format!("{}_{}", make_id(&l.name), n);
                    }
                    used_ids.push(id.clone());
                    // inkscape picks these up as real layers, everything else ignores them
                    write!(out, r#"<g id="{}" inkscape:groupmode="layer" inkscape:label="{}""#, id, esc(&l.name))
                        .unwrap();
                    if l.hidden {
                        out.push_str(r#" style="display:none""#);
                    }
                    out.push_str(">\n");
                    self.write_items(&l.items, out, used_ids);
                    out.push_str("</g>\n");
                }
            }
        }
    }

    /// `only`: keep just the top-level layer with this name (and drop anything outside
    /// layers). It's shown even if it was hidden, presumably that's why it was asked for.
    pub fn finish(mut self, w: f64, h: f64, only: Option<&str>) -> String {
        if let Some(name) = only {
            self.root.retain(|it| matches!(it, Item::Layer(i) if self.layers[*i].name == name));
            for it in &self.root {
                if let Item::Layer(i) = it {
                    self.layers[*i].hidden = false;
                }
            }
        }
        let mut body = String::new();
        self.write_items(&self.root, &mut body, &mut vec![]);
        let defs = if self.defs.is_empty() { String::new() } else { format!("<defs>\n{}</defs>\n", self.defs) };
        let ns =
            if self.layers.is_empty() { "" } else { " xmlns:inkscape=\"http://www.inkscape.org/namespaces/inkscape\"" };
        format!(
            "<svg xmlns=\"http://www.w3.org/2000/svg\"{ns} width=\"{w}\" height=\"{h}\" viewBox=\"0 0 {w} {h}\">\n{}{}</svg>\n",
            defs,
            body,
            w = num(w),
            h = num(h)
        )
    }
}

#[cfg(test)]
mod tests {
    use super::num;

    #[test]
    fn numbers() {
        assert_eq!(num(1.0), "1");
        assert_eq!(num(0.5), "0.5");
        assert_eq!(num(220.7099974155426), "220.71");
        assert_eq!(num(-0.0001), "0");
        assert_eq!(super::with_precision(1, || num(220.71)), "220.7");
        assert_eq!(super::with_precision(0, || num(-0.4)), "0");
        assert_eq!(num(0.12345), "0.123");
        assert_eq!(super::with_precision(0, || num(10.2)), "10");
    }
}

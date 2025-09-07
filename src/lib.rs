//! Pull vector artwork out of PDF-compatible Illustrator files (and plain PDFs) as SVG.

mod cmap;
mod color;
mod decode;
mod function;
pub mod geom;
mod gstate;
mod illustrator;
mod image;
mod interp;
pub mod layers;
mod lexer;
mod obj;
mod page;
mod path;
mod png;
mod psfunc;
mod shading;
mod svg;
mod text;

use std::collections::HashSet;

use lopdf::{Document, ObjectId};

pub use crate::geom::Rect;
pub use crate::illustrator::IllustratorInfo;
pub use crate::layers::LayerInfo;
pub use crate::page::PageBox;

/// Summary of one page / artboard. Boxes are in PDF points, untransformed.
#[derive(Debug, Clone)]
pub struct PageInfo {
    pub media: Rect,
    pub crop: Rect,
    pub bleed: Rect,
    pub trim: Rect,
    pub art: Rect,
    pub rotate: i64,
}

#[derive(Debug, Clone)]
pub struct Options {
    /// which page box defines the svg viewport
    pub page_box: PageBox,
    pub limits: Limits,
    /// decimals in coordinates, 3 is plenty for artwork in points
    pub precision: usize,
    /// emit <text> elements
    pub text: bool,
    /// embed images
    pub images: bool,
    /// only this top-level layer (by name)
    pub layer: Option<String>,
}

impl Default for Options {
    fn default() -> Self {
        Options {
            page_box: PageBox::default(),
            limits: Limits::default(),
            precision: 3,
            text: true,
            images: true,
            layer: None,
        }
    }
}

/// Guards for hostile or just absurd input. PDFs are a classic carrier for
/// decompression bombs and reference loops; these keep a bad file from eating
/// all the memory or running forever.
#[derive(Debug, Clone, Copy)]
pub struct Limits {
    /// max bytes after decoding one stream
    pub max_stream: usize,
    /// max content stream operators per page, forms included
    pub max_ops: usize,
    /// images above this many pixels are dropped
    pub max_image_pixels: usize,
    /// form xobjects inside form xobjects inside ...
    pub max_form_depth: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Limits { max_stream: 256 << 20, max_ops: 5_000_000, max_image_pixels: 64 << 20, max_form_depth: 32 }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("pdf: {0}")]
    Pdf(#[from] lopdf::Error),
    #[error(
        "PostScript-based .ai/.eps (Illustrator 8 and older, or saved as legacy EPS), only PDF-compatible files are supported"
    )]
    PostScript,
    #[error("this .ai was saved without PDF content, re-save it with \"Create PDF Compatible File\" turned on")]
    NoPdfContent,
    #[error("page {0} does not exist")]
    NoPage(usize),
    #[error("limit hit: {0}")]
    Limit(&'static str),
}

pub type Result<T> = std::result::Result<T, Error>;

pub struct Doc {
    pdf: Document,
    pages: Vec<ObjectId>,
    hidden: HashSet<ObjectId>,
    ai: Option<IllustratorInfo>,
}

impl Doc {
    pub fn from_bytes(data: &[u8]) -> Result<Doc> {
        // plain PostScript, or a DOS EPS binary header
        if data.starts_with(b"%!PS-Adobe") || data.starts_with(&[0xc5, 0xd0, 0xd3, 0xc6]) {
            return Err(Error::PostScript);
        }
        let pdf = Document::load_mem(data)?;
        let pages: Vec<ObjectId> = pdf.get_pages().into_values().collect();
        let hidden = layers::hidden_ocgs(&pdf);
        let ai = illustrator::detect(&pdf, &pages);
        if ai.is_some() && illustrator::is_placeholder(&pdf, &pages) {
            return Err(Error::NoPdfContent);
        }
        Ok(Doc { pdf, pages, hidden, ai })
    }

    /// Some(..) if this is a PDF-compatible Illustrator file
    pub fn illustrator(&self) -> Option<&IllustratorInfo> {
        self.ai.as_ref()
    }

    pub fn page_count(&self) -> usize {
        self.pages.len()
    }

    pub fn pages(&self) -> Vec<PageInfo> {
        self.pages
            .iter()
            .filter_map(|id| self.pdf.get_dictionary(*id).ok())
            .map(|page| {
                let b = page::PageBoxes::read(&self.pdf, page);
                let rotate = page::inherited(&self.pdf, page, b"Rotate").and_then(|r| r.as_i64().ok()).unwrap_or(0);
                PageInfo { media: b.media, crop: b.crop, bleed: b.bleed, trim: b.trim, art: b.art, rotate }
            })
            .collect()
    }

    pub fn layers(&self) -> Vec<LayerInfo> {
        layers::list(&self.pdf, &self.hidden)
    }

    /// pages, boxes and layers as JSON (what `aivx --info --json` prints)
    #[cfg(feature = "json")]
    pub fn info_json(&self) -> serde_json::Value {
        use serde_json::json;
        let r = |r: &Rect| json!([r.x0, r.y0, r.x1, r.y1]);
        let pages: Vec<_> = self
            .pages()
            .iter()
            .map(|p| {
                json!({
                    "media": r(&p.media), "crop": r(&p.crop), "bleed": r(&p.bleed),
                    "trim": r(&p.trim), "art": r(&p.art), "rotate": p.rotate,
                })
            })
            .collect();
        let layers: Vec<_> = self.layers().iter().map(|l| json!({ "name": l.name, "visible": l.visible })).collect();
        json!({
            "illustrator": self.illustrator().map(|ai| json!({ "creatorVersion": ai.creator_version })),
            "pages": pages,
            "layers": layers,
        })
    }

    /// Render page `index` (0-based) to an SVG string with default options.
    pub fn page_svg(&self, index: usize) -> Result<String> {
        self.render(index, &Options::default())
    }

    pub fn render(&self, index: usize, opts: &Options) -> Result<String> {
        svg::with_precision(opts.precision, || self.render_inner(index, opts))
    }

    fn render_inner(&self, index: usize, opts: &Options) -> Result<String> {
        // the error is for humans, who count from 1
        let id = *self.pages.get(index).ok_or(Error::NoPage(index + 1))?;
        let page = self.pdf.get_dictionary(id)?;
        let boxes = page::PageBoxes::read(&self.pdf, page);
        let vb = boxes.get(opts.page_box);
        let rotate = page::inherited(&self.pdf, page, b"Rotate").and_then(|r| r.as_i64().ok()).unwrap_or(0);
        let (base, w, h) = page::base_matrix(&vb, rotate);

        let mut raw = vec![];
        for cid in self.pdf.get_page_contents(id) {
            if let Ok(s) = self.pdf.get_object(cid).and_then(lopdf::Object::as_stream) {
                // a broken content stream shouldn't take the others down with it
                if let Some(d) = decode::decode_all(s, opts.limits.max_stream) {
                    raw.extend_from_slice(&d);
                    raw.push(b'\n');
                }
            }
        }
        let ops = lexer::parse(&raw);
        let resources = page::inherited(&self.pdf, page, b"Resources").and_then(|r| r.as_dict().ok());
        let mut out = svg::SvgWriter::new(self.hidden.clone());
        interp::render(&self.pdf, resources, &ops, base, (w, h), opts, &mut out)?;
        Ok(out.finish(w, h, opts.layer.as_deref()))
    }
}

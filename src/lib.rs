//! Pull vector artwork out of PDF-compatible Illustrator files (and plain PDFs) as SVG.

mod color;
pub mod geom;
mod illustrator;
mod interp;
mod layers;
mod page;
mod path;
mod svg;

use std::collections::HashSet;

use lopdf::content::Content;
use lopdf::{Document, ObjectId};

use crate::geom::Matrix;
pub use crate::illustrator::IllustratorInfo;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("pdf: {0}")]
    Pdf(#[from] lopdf::Error),
    #[error("PostScript-based .ai file (saved without PDF compatibility), can't read those")]
    PostScript,
    #[error("page {0} does not exist")]
    NoPage(usize),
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
        if data.starts_with(b"%!PS-Adobe") {
            return Err(Error::PostScript);
        }
        let pdf = Document::load_mem(data)?;
        let pages: Vec<ObjectId> = pdf.get_pages().into_values().collect();
        let hidden = layers::hidden_ocgs(&pdf);
        let ai = illustrator::detect(&pdf, &pages);
        Ok(Doc { pdf, pages, hidden, ai })
    }

    /// Some(..) if this is a PDF-compatible Illustrator file
    pub fn illustrator(&self) -> Option<&IllustratorInfo> {
        self.ai.as_ref()
    }

    pub fn page_count(&self) -> usize {
        self.pages.len()
    }

    /// Render page `index` (0-based) to an SVG string.
    pub fn page_svg(&self, index: usize) -> Result<String> {
        let id = *self.pages.get(index).ok_or(Error::NoPage(index))?;
        let page = self.pdf.get_dictionary(id)?;
        let boxes = page::PageBoxes::read(&self.pdf, page);
        let vb = boxes.crop;
        // flip y, origin at top left of the visible box
        let base = Matrix::new(1.0, 0.0, 0.0, -1.0, -vb.x0, vb.y1);

        let raw = self.pdf.get_page_content(id)?;
        let content = Content::decode(&raw)?;
        let resources = page::inherited(&self.pdf, page, b"Resources").and_then(|r| r.as_dict().ok());
        let mut out = svg::SvgOut::new(self.hidden.clone());
        interp::run(&self.pdf, resources, &content.operations, base, &mut out);
        Ok(out.finish(vb.width(), vb.height()))
    }
}

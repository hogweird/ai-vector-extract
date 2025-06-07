//! Pull vector artwork out of PDF-compatible Illustrator files (and plain PDFs) as SVG.

pub mod geom;
mod interp;
mod path;
mod svg;

use lopdf::content::Content;
use lopdf::{Document, Object, ObjectId};

use crate::geom::Matrix;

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
}

impl Doc {
    pub fn from_bytes(data: &[u8]) -> Result<Doc> {
        if data.starts_with(b"%!PS-Adobe") {
            return Err(Error::PostScript);
        }
        let pdf = Document::load_mem(data)?;
        let pages = pdf.get_pages().into_values().collect();
        Ok(Doc { pdf, pages })
    }

    pub fn page_count(&self) -> usize {
        self.pages.len()
    }

    /// Render page `index` (0-based) to an SVG string.
    pub fn page_svg(&self, index: usize) -> Result<String> {
        let id = *self.pages.get(index).ok_or(Error::NoPage(index))?;
        let page = self.pdf.get_dictionary(id)?;
        let mb = page
            .get(b"MediaBox")
            .and_then(Object::as_array)
            .map(|a| a.iter().map(interp::num).collect::<Vec<_>>())
            .unwrap_or_else(|_| vec![0.0, 0.0, 612.0, 792.0]);
        let (w, h) = (mb[2] - mb[0], mb[3] - mb[1]);
        // flip y, origin at top left of the media box
        let base = Matrix::new(1.0, 0.0, 0.0, -1.0, -mb[0], mb[3]);

        let raw = self.pdf.get_page_content(id)?;
        let content = Content::decode(&raw)?;
        let mut out = svg::SvgOut::new();
        interp::run(&content.operations, base, &mut out);
        Ok(out.finish(w, h))
    }
}

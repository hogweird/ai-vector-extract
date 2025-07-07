//! Bits specific to .ai files saved with "Create PDF Compatible File".
//!
//! Illustrator writes a normal PDF and hangs its native data off each page:
//!   /PieceInfo << /Illustrator << /LastModified (..) /Private N 0 R >> >>
//! The private dict has /CreatorVersion and the AIPrivateDataN streams.

use lopdf::{Dictionary, Document};

#[derive(Debug, Clone, PartialEq)]
pub struct IllustratorInfo {
    /// major version, 24 = 2020 etc.
    pub creator_version: Option<u32>,
}

fn piece_info<'a>(doc: &'a Document, page: &'a Dictionary) -> Option<&'a Dictionary> {
    let pi = page.get_deref(b"PieceInfo", doc).ok()?.as_dict().ok()?;
    pi.get_deref(b"Illustrator", doc).ok()?.as_dict().ok()
}

pub fn detect(doc: &Document, pages: &[lopdf::ObjectId]) -> Option<IllustratorInfo> {
    for id in pages {
        let Ok(page) = doc.get_dictionary(*id) else { continue };
        let Some(ai) = piece_info(doc, page) else { continue };
        let private = ai.get_deref(b"Private", doc).ok().and_then(|o| o.as_dict().ok());
        let mut version =
            private.and_then(|p| p.get(b"CreatorVersion").ok()).and_then(|v| v.as_i64().ok()).map(|v| v as u32);
        if version.is_none() {
            version = private.and_then(|p| meta_version(doc, p));
        }
        return Some(IllustratorInfo { creator_version: version });
    }
    None
}

/// `%%AI8_CreatorVersion: 24.0.1` in the AIMetaData stream
fn meta_version(doc: &Document, private: &Dictionary) -> Option<u32> {
    let s = private.get_deref(b"AIMetaData", doc).ok()?.as_stream().ok()?;
    let data = s.decompressed_content().unwrap_or_else(|_| s.content.clone());
    let text = String::from_utf8_lossy(&data);
    let line = text.split(['\r', '\n']).find(|l| l.starts_with("%%AI8_CreatorVersion:"))?;
    line.split(':').nth(1)?.trim().split('.').next()?.parse().ok()
}

/// Without "Create PDF Compatible File" Illustrator still writes a PDF wrapper, but the
/// only page just says so in text. Everything real is in the private data, which we
/// can't read.
pub fn is_placeholder(doc: &Document, pages: &[lopdf::ObjectId]) -> bool {
    if pages.len() != 1 {
        return false;
    }
    let content = doc.get_page_content(pages[0]).unwrap_or_default();
    content.len() < 4096 && content.windows(25).any(|w| w.eq_ignore_ascii_case(b"saved without PDF Content"))
}

//! Browser build: same converter, bytes in, svg strings out.

use wasm_bindgen::prelude::*;

#[wasm_bindgen]
pub fn page_count(data: &[u8]) -> Result<usize, JsError> {
    let doc = aivx::Doc::from_bytes(data)?;
    Ok(doc.page_count())
}

/// Convert one page (0-based) to SVG.
#[wasm_bindgen]
pub fn convert(data: &[u8], page: usize) -> Result<String, JsError> {
    let doc = aivx::Doc::from_bytes(data)?;
    Ok(doc.page_svg(page)?)
}

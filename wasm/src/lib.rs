//! Browser build: same converter, bytes in, svg strings out.
//! Options and info go across as JSON strings to keep the bindings dumb.

use serde_json::Value;
use wasm_bindgen::prelude::*;

fn options(json: &str) -> Result<aivx::Options, JsError> {
    let mut opts = aivx::Options::default();
    if json.trim().is_empty() {
        return Ok(opts);
    }
    let v: Value = serde_json::from_str(json)?;
    if let Some(b) = v.get("box").and_then(Value::as_str) {
        opts.page_box = b.parse().map_err(|e: String| JsError::new(&e))?;
    }
    if let Some(p) = v.get("precision").and_then(Value::as_u64) {
        opts.precision = p as usize;
    }
    Ok(opts)
}

/// A parsed file. Parsing is the slow part, so keep it around between artboards.
#[wasm_bindgen]
pub struct Document {
    doc: aivx::Doc,
}

#[wasm_bindgen]
impl Document {
    #[wasm_bindgen(constructor)]
    pub fn new(data: &[u8]) -> Result<Document, JsError> {
        Ok(Document { doc: aivx::Doc::from_bytes(data)? })
    }

    #[wasm_bindgen(js_name = pageCount)]
    pub fn page_count(&self) -> usize {
        self.doc.page_count()
    }

    /// Convert one page (0-based) to SVG. `opts` is JSON like {"box": "art", "precision": 2}.
    pub fn convert(&self, page: usize, opts: &str) -> Result<String, JsError> {
        Ok(self.doc.render(page, &options(opts)?)?)
    }

    /// Same as `aivx --info --json`.
    pub fn info(&self) -> String {
        self.doc.info_json().to_string()
    }
}

/// one-shot version for when you only want a single page
#[wasm_bindgen]
pub fn convert(data: &[u8], page: usize, opts: &str) -> Result<String, JsError> {
    Document::new(data)?.convert(page, opts)
}

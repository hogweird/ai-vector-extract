//! Browser build: same converter, bytes in, svg strings out.
//! Options and info go across as JSON strings to keep the bindings dumb.

use serde_json::{Value, json};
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

fn rect(r: &aivx::Rect) -> Value {
    json!([r.x0, r.y0, r.x1, r.y1])
}

#[wasm_bindgen]
pub fn page_count(data: &[u8]) -> Result<usize, JsError> {
    let doc = aivx::Doc::from_bytes(data)?;
    Ok(doc.page_count())
}

/// Convert one page (0-based) to SVG. `opts` is JSON like {"box": "art", "precision": 2}.
#[wasm_bindgen]
pub fn convert(data: &[u8], page: usize, opts: &str) -> Result<String, JsError> {
    let doc = aivx::Doc::from_bytes(data)?;
    Ok(doc.render(page, &options(opts)?)?)
}

/// Same as `aivx --info`, as JSON.
#[wasm_bindgen]
pub fn info(data: &[u8]) -> Result<String, JsError> {
    let doc = aivx::Doc::from_bytes(data)?;
    let pages: Vec<Value> = doc
        .pages()
        .iter()
        .map(|p| json!({ "media": rect(&p.media), "crop": rect(&p.crop), "art": rect(&p.art), "rotate": p.rotate }))
        .collect();
    let layers: Vec<Value> = doc.layers().iter().map(|l| json!({ "name": l.name, "visible": l.visible })).collect();
    let v = json!({
        "illustrator": doc.illustrator().map(|ai| json!({ "creatorVersion": ai.creator_version })),
        "pages": pages,
        "layers": layers,
    });
    Ok(v.to_string())
}

#[wasm_bindgen]
extern "C" {
    #[wasm_bindgen(js_namespace = crypto, js_name = getRandomValues)]
    fn get_random_values(buf: &mut [u8]);
}

// lopdf depends on rand (it can write encrypted files, we never do) and getrandom 0.3
// won't compile for wasm32-unknown-unknown unless a backend is picked. With
// getrandom_backend="custom" (see .cargo/config.toml) it links against this symbol.
// Their Error is a plain newtype over NonZeroI32, so the layout matches; and we
// don't expect this to be called at all when only reading.
#[cfg(all(target_arch = "wasm32", target_os = "unknown"))]
#[unsafe(no_mangle)]
unsafe extern "Rust" fn __getrandom_v03_custom(dest: *mut u8, len: usize) -> Result<(), core::num::NonZeroI32> {
    let buf = unsafe { core::slice::from_raw_parts_mut(dest, len) };
    // getRandomValues takes at most 64k per call
    for chunk in buf.chunks_mut(65536) {
        get_random_values(chunk);
    }
    Ok(())
}

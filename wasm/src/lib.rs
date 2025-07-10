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

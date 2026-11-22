//! WebAssembly entry. The host calls the same JSON layout as [`crate::layout_json`].
//!
//! Build with `--features wasm` and the `wasm32-unknown-unknown` target. The
//! exported name is `layoutJson`.

use wasm_bindgen::prelude::*;

#[wasm_bindgen(js_name = layoutJson)]
pub fn layout_json(spec: &str) -> Result<String, JsValue> {
    crate::layout_json(spec).map_err(|err| JsValue::from_str(&err.to_string()))
}

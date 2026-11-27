//! wasm-bindgen bindings over `ifu-core`. Keep this layer thin: data
//! conversion at the boundary only; all logic lives in `ifu-core`.

use wasm_bindgen::prelude::*;

/// Library version, used to key cached analysis results.
#[wasm_bindgen]
pub fn version() -> String {
    ifu_core::version().to_string()
}

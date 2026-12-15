//! WebAssembly bindings: the flow and its views as JSON, typed on the TypeScript side
//! (`npm/src`).

use wasm_bindgen::prelude::*;

/// Parses `source` and returns the flow with all views as one JSON string:
/// `{"flow", "steps", "graph", "files", "summary", "render", "mermaid"}`. Span positions
/// count UTF-16 code units, as a JavaScript string does.
#[wasm_bindgen]
pub fn analyze(source: &str, cwd: Option<String>) -> String {
    shlens::analyze_json(source, cwd.as_deref(), shlens::Offsets::Utf16)
}

/// The JSON Schema of the flow and its views, as a JSON string.
#[wasm_bindgen]
pub fn schema() -> String {
    shlens::schema().to_string()
}

/// The version of the Rust crate.
#[wasm_bindgen]
pub fn version() -> String {
    env!("CARGO_PKG_VERSION").to_string()
}

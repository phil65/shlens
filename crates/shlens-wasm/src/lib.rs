//! WebAssembly bindings: the flow and its views as JSON, typed on the TypeScript side
//! (`npm/src`).

use wasm_bindgen::prelude::*;

/// Parses `source` and returns the flow with all views as one JSON string:
/// `{"flow", "steps", "graph", "files", "summary", "render", "mermaid"}`.
#[wasm_bindgen]
pub fn analyze(source: &str, cwd: Option<String>) -> String {
    let flow = shlens::parse_with(source, cwd.as_deref());
    serde_json::json!({
        "graph": flow.graph(),
        "files": flow.files(),
        "summary": flow.summary(),
        "render": flow.render(),
        "mermaid": flow.mermaid(),
        "steps": flow.steps(),
        "flow": flow,
    })
    .to_string()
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

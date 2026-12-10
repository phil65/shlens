//! Python bindings: the flow and its views as JSON, validated into pydantic models on the
//! Python side (`python/shlens`).

use pyo3::prelude::*;

/// Parses `source` and returns the flow with all views as one JSON string:
/// `{"flow", "steps", "graph", "files", "summary", "render", "mermaid"}`.
#[pyfunction]
#[pyo3(signature = (source, cwd = None))]
fn analyze(py: Python<'_>, source: &str, cwd: Option<&str>) -> String {
    py.detach(|| {
        let flow = shlens::parse_with(source, cwd);
        let steps = flow.steps();
        let value = serde_json::json!({
            "graph": flow.graph(),
            "files": flow.files(),
            "summary": flow.summary(),
            "render": flow.render(),
            "mermaid": flow.mermaid(),
            "steps": steps,
            "flow": flow,
        });
        value.to_string()
    })
}

/// The JSON Schema of the flow and its views, as a JSON string.
#[pyfunction]
fn schema() -> String {
    shlens::schema().to_string()
}

/// Runs the `shlens` command line with `argv` (including the program name).
#[pyfunction]
fn cli_main(py: Python<'_>, argv: Vec<String>) -> i32 {
    py.detach(|| shlens_cli::main_from_args(argv))
}

#[pymodule]
fn _shlens(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_function(wrap_pyfunction!(analyze, m)?)?;
    m.add_function(wrap_pyfunction!(schema, m)?)?;
    m.add_function(wrap_pyfunction!(cli_main, m)?)?;
    m.add("__version__", env!("CARGO_PKG_VERSION"))?;
    Ok(())
}

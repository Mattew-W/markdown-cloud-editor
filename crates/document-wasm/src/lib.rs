//! Browser bindings for the shared document analysis core.

use wasm_bindgen::prelude::*;

/// Check an array of JSON code blocks, encoded as a JSON string.
#[wasm_bindgen]
pub fn check_json_blocks(blocks: &str) -> Result<String, JsValue> {
    let blocks: Vec<String> =
        serde_json::from_str(blocks).map_err(|error| JsValue::from_str(&error.to_string()))?;
    serde_json::to_string(&document_core::check_json_blocks(&blocks))
        .map_err(|error| JsValue::from_str(&error.to_string()))
}

/// Render a Markdown document and report its math fragments as JSON.
#[wasm_bindgen]
pub fn render_markdown(source: &str) -> Result<String, JsValue> {
    serde_json::to_string(&document_core::markdown::render_markdown(source))
        .map_err(|error| JsValue::from_str(&error.to_string()))
}

/// Analyze a Markdown document using the same rules as the server.
#[wasm_bindgen]
pub fn analyze_document(source: &str) -> Result<String, JsValue> {
    serde_json::to_string(&document_core::analyze_document(source))
        .map_err(|error| JsValue::from_str(&error.to_string()))
}

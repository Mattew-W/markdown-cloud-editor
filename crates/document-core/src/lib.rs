//! Shared document analysis for the server and browser.

#![forbid(unsafe_code)]

mod analysis;
mod diagnostics;
mod json;
pub mod markdown;
mod math;
mod source_map;

pub use analysis::{DocumentAnalysis, analyze_document};
pub use diagnostics::{Diagnostic, Fix};
pub use json::{JsonCheckResult, check_json_block, check_json_blocks, diagnose_json};
pub use math::diagnose_math;
pub use source_map::SourceMap;

use serde::{Deserialize, Serialize};

/// A suggested replacement in UTF-16 code units, relative to the original document.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Fix {
    pub start: usize,
    pub end: usize,
    pub expected: String,
    pub replacement: String,
}

/// A diagnostic range in UTF-16 code units, with an exclusive end.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Diagnostic {
    pub rule: String,
    pub severity: String,
    pub message: String,
    pub start: usize,
    pub end: usize,
    pub line: usize,
    pub fix: Option<Fix>,
}

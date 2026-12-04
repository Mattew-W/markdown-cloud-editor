use serde::{Deserialize, Serialize};

use crate::{Diagnostic, diagnose_json, diagnose_math, markdown::render_markdown};

const MAX_DIAGNOSTICS: usize = 100;

/// A document's recognized JSON and formula checks.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DocumentAnalysis {
    pub diagnostics: Vec<Diagnostic>,
    pub checked_json: usize,
    pub checked_math: usize,
    pub unlocated: usize,
    pub truncated: bool,
}

/// Analyze identified JSON code blocks and formula fragments without executing code.
#[must_use]
pub fn analyze_document(source: &str) -> DocumentAnalysis {
    let render = render_markdown(source);
    let mut fragments = Vec::with_capacity(render.json_blocks.len() + render.math.len());
    fragments.extend(
        render
            .json_blocks
            .iter()
            .map(|block| (block.start, block.end, true)),
    );
    fragments.extend(
        render
            .math
            .iter()
            .map(|math| (math.content_start, math.content_end, false)),
    );
    fragments.sort_by_key(|fragment| fragment.0);

    let mut report = DocumentAnalysis {
        diagnostics: Vec::new(),
        checked_json: 0,
        checked_math: 0,
        unlocated: render.unlocated_json,
        truncated: false,
    };
    for (start, end, json) in fragments {
        let findings = if json {
            match diagnose_json(source, start..end) {
                Ok(diagnostic) => {
                    report.checked_json += 1;
                    diagnostic.into_iter().collect()
                }
                Err(_) => {
                    report.unlocated += 1;
                    continue;
                }
            }
        } else {
            match diagnose_math(source, start..end) {
                Ok(diagnostics) => {
                    report.checked_math += 1;
                    diagnostics
                }
                Err(_) => {
                    report.unlocated += 1;
                    continue;
                }
            }
        };
        let remaining = MAX_DIAGNOSTICS - report.diagnostics.len();
        if findings.len() >= remaining {
            report
                .diagnostics
                .extend(findings.into_iter().take(remaining));
            report.truncated = true;
            break;
        }
        report.diagnostics.extend(findings);
    }
    report
        .diagnostics
        .sort_by_key(|diagnostic| diagnostic.start);
    report
}

#[cfg(test)]
mod tests {
    use super::analyze_document;

    #[test]
    fn checks_only_json_blocks_and_identified_formula_fragments() {
        let source =
            "`$x$`\n\n```rust\nlet x = \"$x$\";\n```\n\n```json\n{\"x\":1,}\n```\n\n$y^{2}$";
        let report = analyze_document(source);
        assert_eq!(report.checked_json, 1);
        assert_eq!(report.checked_math, 1);
        assert_eq!(report.unlocated, 0);
        assert_eq!(report.diagnostics.len(), 1);
        assert_eq!(report.diagnostics[0].rule, "json.syntax");
        assert!(!report.truncated);
    }

    #[test]
    fn limits_diagnostics_without_reporting_unchecked_items_as_complete() {
        let source = "```json\n{\"x\":1,}\n```\n\n".repeat(101);
        let report = analyze_document(&source);
        assert_eq!(report.diagnostics.len(), 100);
        assert_eq!(report.checked_json, 100);
        assert!(report.truncated);
    }
}

use std::ops::Range;

use serde::{Deserialize, Serialize};

use crate::{Diagnostic, Fix, SourceMap};

/// Compatibility response used by the existing JSON checking endpoint.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct JsonCheckResult {
    pub valid: bool,
    pub message: Option<String>,
    /// A UTF-16 offset within the JSON block.
    pub fix_offset: Option<usize>,
}

fn trailing_comma_fix(source: &str) -> Option<usize> {
    let mut in_string = false;
    let mut escaped = false;
    let mut candidate = None;
    for (index, character) in source.char_indices() {
        if in_string {
            if escaped {
                escaped = false;
            } else if character == '\\' {
                escaped = true;
            } else if character == '"' {
                in_string = false;
            }
        } else if character == '"' {
            in_string = true;
        } else if character == ','
            && source[index + 1..]
                .trim_start_matches([' ', '\t', '\r', '\n'])
                .starts_with([']', '}'])
        {
            if candidate.is_some() {
                return None;
            }
            candidate = Some(index);
        }
    }
    let index = candidate?;
    let mut fixed = source.to_owned();
    fixed.remove(index);
    serde_json::from_str::<serde_json::Value>(&fixed).ok()?;
    Some(index)
}

/// Checks one JSON block without storing it or executing its contents.
#[must_use]
pub fn check_json_block(source: &str) -> JsonCheckResult {
    match serde_json::from_str::<serde_json::Value>(source) {
        Ok(_) => JsonCheckResult {
            valid: true,
            message: None,
            fix_offset: None,
        },
        Err(error) => JsonCheckResult {
            valid: false,
            message: Some(error.to_string()),
            fix_offset: trailing_comma_fix(source)
                .and_then(|offset| SourceMap::new(source).utf16_offset(offset)),
        },
    }
}

/// Checks blocks in input order.
#[must_use]
pub fn check_json_blocks(blocks: &[String]) -> Vec<JsonCheckResult> {
    blocks.iter().map(|block| check_json_block(block)).collect()
}

fn error_position(source: &str, error: &serde_json::Error) -> usize {
    let mut line_start = 0;
    for _ in 1..error.line() {
        match source[line_start..].find('\n') {
            Some(offset) => line_start += offset + 1,
            None => return source.len(),
        }
    }
    let mut position = line_start
        .saturating_add(error.column().saturating_sub(1))
        .min(source.len());
    while !source.is_char_boundary(position) {
        position -= 1;
    }
    position
}

/// Checks an original-source byte range and returns a UTF-16 diagnostic.
///
/// # Errors
///
/// The range must lie on UTF-8 character boundaries within the source.
pub fn diagnose_json(
    source: &str,
    range: Range<usize>,
) -> Result<Option<Diagnostic>, &'static str> {
    let fragment = source.get(range.clone()).ok_or("invalid source range")?;
    let error = match serde_json::from_str::<serde_json::Value>(fragment) {
        Ok(_) => return Ok(None),
        Err(error) => error,
    };
    let map = SourceMap::new(source);
    let error_byte = range.start + error_position(fragment, &error);
    let end_byte = source[error_byte..range.end]
        .chars()
        .next()
        .map_or(error_byte, |character| error_byte + character.len_utf8());
    let fix = if let Some(relative) = trailing_comma_fix(fragment) {
        let absolute = range.start + relative;
        let start = map.utf16_offset(absolute).ok_or("invalid source range")?;
        Some(Fix {
            start,
            end: start + 1,
            expected: ",".into(),
            replacement: String::new(),
        })
    } else {
        None
    };
    Ok(Some(Diagnostic {
        rule: "json.syntax".into(),
        severity: "error".into(),
        message: format!("JSON 语法错误：{error}"),
        start: map.utf16_offset(error_byte).ok_or("invalid source range")?,
        end: map.utf16_offset(end_byte).ok_or("invalid source range")?,
        line: map.line_number(error_byte).ok_or("invalid source range")?,
        fix,
    }))
}

#[cfg(test)]
mod tests {
    use super::{check_json_block, diagnose_json};

    #[test]
    fn diagnoses_json_and_returns_utf16_fix_in_original_text() {
        let prefix = "前😀\r\n";
        let block = "{\"😀\":1,}";
        let source = format!("{prefix}{block}\r\n");
        let result = check_json_block(block);
        assert_eq!(result.fix_offset, Some(7));
        let diagnostic = diagnose_json(&source, prefix.len()..prefix.len() + block.len())
            .unwrap()
            .unwrap();
        assert_eq!(diagnostic.start, prefix.encode_utf16().count() + 8);
        let fix = diagnostic.fix.unwrap();
        assert_eq!(fix.start, prefix.encode_utf16().count() + 7);
        assert_eq!(fix.end, fix.start + 1);
        assert_eq!(fix.expected, ",");
        assert_eq!(diagnostic.line, 2);
    }

    #[test]
    fn only_proposes_one_validated_fix_and_preserves_existing_json_semantics() {
        assert!(check_json_block("{\"a\":1}").valid);
        assert!(!check_json_block("1e400").valid);
        assert!(!check_json_block("[1,,]").valid);
        assert_eq!(check_json_block("[1,,]").fix_offset, None);
        assert_eq!(check_json_block("{\"a\":\",}\",}").fix_offset, Some(9));
        assert_eq!(check_json_block("{\"a\":[1,],}").fix_offset, None);
        assert!(diagnose_json("中", 1..2).is_err());
    }
}

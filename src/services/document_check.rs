//! 检查用户提交的 JSON 代码片段。

use serde::Serialize;

use crate::{config::MAX_CONTENT_BYTES, error::AppError};

/// 一次检查最多处理的代码块数量。
pub const MAX_JSON_BLOCKS: usize = 1000;

/// 单个 JSON 代码块的检查结果。
#[derive(Debug, Serialize)]
pub struct JsonCheckResult {
    /// JSON 语法是否通过解析。
    pub valid: bool,
    /// 解析器给出的原因，通过时为空。
    pub message: Option<String>,
    /// 可安全删除的末尾逗号在代码块中的 UTF-16 偏移。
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
    Some(source[..index].encode_utf16().count())
}

/// 按输入顺序检查 JSON 代码块，不持久化内容。
///
/// # Errors
/// 代码块总大小或数量超过限制时返回错误。
pub fn check_json_blocks(blocks: &[String]) -> Result<Vec<JsonCheckResult>, AppError> {
    if blocks.len() > MAX_JSON_BLOCKS {
        return Err(AppError::bad_request("JSON 代码块数量超过上限"));
    }
    if blocks.iter().map(String::len).sum::<usize>() > MAX_CONTENT_BYTES {
        return Err(AppError::PayloadTooLarge);
    }
    Ok(blocks
        .iter()
        .map(
            |block| match serde_json::from_str::<serde_json::Value>(block) {
                Ok(_) => JsonCheckResult {
                    valid: true,
                    message: None,
                    fix_offset: None,
                },
                Err(error) => JsonCheckResult {
                    valid: false,
                    message: Some(error.to_string()),
                    fix_offset: trailing_comma_fix(block),
                },
            },
        )
        .collect())
}

//! 检查用户提交的 JSON 代码片段。

use crate::{config::MAX_CONTENT_BYTES, error::AppError};

/// 一次检查最多处理的代码块数量。
pub const MAX_JSON_BLOCKS: usize = 1000;

/// 单个 JSON 代码块的检查结果。
pub use document_core::JsonCheckResult;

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
    Ok(document_core::check_json_blocks(blocks))
}

//! 文档历史版本的业务规则与行级差异计算。

use std::time::Duration;

use serde::Serialize;
use similar::{ChangeTag, TextDiff};
use sqlx::PgPool;
use uuid::Uuid;

use crate::error::AppError;
use crate::models::document_history::{HistorySnapshot, HistorySummary};
use crate::repositories::document_history_repo;
use crate::services::document_service::{validate_expected_version, validate_pagination};

/// 历史版本分页结果。
#[derive(Debug, Serialize)]
pub struct HistoryList {
    /// 当前页的版本摘要。
    pub versions: Vec<HistorySummary>,
    /// 页面大小。
    pub limit: i64,
    /// 页面偏移量。
    pub offset: i64,
    /// 历史版本总数。
    pub total: i64,
}

/// 连续的一组文本差异。
#[derive(Debug, Serialize)]
pub struct DiffChunk {
    /// `equal`、`delete` 或 `insert`。
    pub kind: &'static str,
    /// 原样保留的文本。
    pub text: String,
}

/// 指定历史版本与当前版本的差异。
#[derive(Debug, Serialize)]
pub struct HistoryDiff {
    /// 历史版本。
    pub from_version: i32,
    /// 比较时的当前版本。
    pub to_version: i32,
    /// 历史标题。
    pub from_title: String,
    /// 当前标题。
    pub to_title: String,
    /// 按正文顺序排列的文本差异。
    pub changes: Vec<DiffChunk>,
}

fn validate_version(version: i32) -> Result<(), AppError> {
    if version < 1 {
        return Err(AppError::field_error("version", "版本号必须大于等于 1"));
    }
    Ok(())
}

/// 获取历史版本列表。
///
/// # Errors
/// 分页参数不合法、文档不可见或数据库不可用时返回错误。
pub async fn list(
    pool: &PgPool,
    document_id: Uuid,
    owner_id: Uuid,
    limit: Option<i64>,
    offset: Option<i64>,
) -> Result<HistoryList, AppError> {
    let (limit, offset) = validate_pagination(limit, offset)?;
    let (versions, total) =
        document_history_repo::list(pool, document_id, owner_id, limit, offset).await?;
    Ok(HistoryList {
        versions,
        limit,
        offset,
        total,
    })
}

/// 获取单个历史版本。
///
/// # Errors
/// 版本参数不合法、快照不可见或数据库不可用时返回错误。
pub async fn get(
    pool: &PgPool,
    document_id: Uuid,
    owner_id: Uuid,
    version: i32,
) -> Result<HistorySnapshot, AppError> {
    validate_version(version)?;
    document_history_repo::get(pool, document_id, owner_id, version).await
}

fn compute_diff(old: &str, new: &str) -> Vec<DiffChunk> {
    let diff = TextDiff::configure()
        .timeout(Duration::from_millis(250))
        .diff_lines(old, new);
    let mut chunks: Vec<DiffChunk> = Vec::new();
    for change in diff.iter_all_changes() {
        let kind = match change.tag() {
            ChangeTag::Equal => "equal",
            ChangeTag::Delete => "delete",
            ChangeTag::Insert => "insert",
        };
        if let Some(last) = chunks.last_mut()
            && last.kind == kind
        {
            last.text.push_str(change.value());
        } else {
            chunks.push(DiffChunk {
                kind,
                text: change.value().to_owned(),
            });
        }
    }
    chunks
}

/// 比较历史快照与当前版本。
///
/// # Errors
/// 版本参数不合法、快照不可见、计算或数据库不可用时返回错误。
pub async fn diff(
    pool: &PgPool,
    document_id: Uuid,
    owner_id: Uuid,
    version: i32,
) -> Result<HistoryDiff, AppError> {
    validate_version(version)?;
    let inputs = document_history_repo::diff_inputs(pool, document_id, owner_id, version).await?;
    let changes =
        actix_web::web::block(move || compute_diff(&inputs.from_content, &inputs.to_content))
            .await
            .map_err(AppError::internal)?;
    Ok(HistoryDiff {
        from_version: inputs.from_version,
        to_version: inputs.to_version,
        from_title: inputs.from_title,
        to_title: inputs.to_title,
        changes,
    })
}

/// 将指定历史快照恢复为一个新版本。
///
/// # Errors
/// 版本参数不合法、快照不可见、版本冲突或数据库不可用时返回错误。
pub async fn restore(
    pool: &PgPool,
    document_id: Uuid,
    owner_id: Uuid,
    source_version: i32,
    expected_version: i32,
    operation_id: Uuid,
) -> Result<(i32, chrono::DateTime<chrono::Utc>), AppError> {
    validate_version(source_version)?;
    validate_expected_version(expected_version)?;
    document_history_repo::restore(
        pool,
        document_id,
        owner_id,
        source_version,
        expected_version,
        operation_id,
    )
    .await
}

#[cfg(test)]
mod tests {
    use super::compute_diff;

    #[test]
    fn diff_preserves_newlines_and_unicode() {
        let changes = compute_diff("甲\n旧\n尾", "甲\n新\n尾");
        let old = changes
            .iter()
            .filter(|c| c.kind != "insert")
            .map(|c| c.text.as_str())
            .collect::<String>();
        let new = changes
            .iter()
            .filter(|c| c.kind != "delete")
            .map(|c| c.text.as_str())
            .collect::<String>();
        assert_eq!(old, "甲\n旧\n尾");
        assert_eq!(new, "甲\n新\n尾");
    }
}

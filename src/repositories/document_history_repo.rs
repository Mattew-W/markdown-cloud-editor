//! 文档历史查询与幂等恢复的数据访问。

use chrono::{DateTime, Utc};
use sqlx::PgPool;
use uuid::Uuid;

use crate::error::AppError;
use crate::models::document_history::{HistorySnapshot, HistorySummary};

/// 与当前版本比较所需的两份正文。
#[derive(Debug, sqlx::FromRow)]
pub struct DiffInputs {
    /// 历史版本号。
    pub from_version: i32,
    /// 读取时的当前版本号。
    pub to_version: i32,
    /// 历史标题。
    pub from_title: String,
    /// 当前标题。
    pub to_title: String,
    /// 历史正文。
    pub from_content: String,
    /// 当前正文。
    pub to_content: String,
}

fn database_error(error: sqlx::Error) -> AppError {
    if error
        .as_database_error()
        .and_then(sqlx::error::DatabaseError::code)
        .as_deref()
        == Some("42P01")
    {
        return AppError::ServiceUnavailable;
    }
    AppError::internal(error)
}

/// 分页读取某个用户所拥有文档的历史版本。
///
/// # Errors
/// 文档不可见或数据库查询失败时返回对应错误。
pub async fn list(
    pool: &PgPool,
    document_id: Uuid,
    owner_id: Uuid,
    limit: i64,
    offset: i64,
) -> Result<(Vec<HistorySummary>, i64), AppError> {
    let visible: Option<(Uuid,)> =
        sqlx::query_as("SELECT id FROM documents WHERE id = $1 AND owner_id = $2")
            .bind(document_id)
            .bind(owner_id)
            .fetch_optional(pool)
            .await
            .map_err(database_error)?;
    if visible.is_none() {
        return Err(AppError::NotFound);
    }
    let items = sqlx::query_as::<_, HistorySummary>(
        "SELECT h.version, h.title, h.created_at FROM document_history h \
         JOIN documents d ON d.id = h.document_id \
         WHERE d.id = $1 AND d.owner_id = $2 ORDER BY h.version DESC LIMIT $3 OFFSET $4",
    )
    .bind(document_id)
    .bind(owner_id)
    .bind(limit)
    .bind(offset)
    .fetch_all(pool)
    .await
    .map_err(database_error)?;
    let count: (i64,) = sqlx::query_as(
        "SELECT COUNT(*) FROM document_history h JOIN documents d ON d.id = h.document_id \
         WHERE d.id = $1 AND d.owner_id = $2",
    )
    .bind(document_id)
    .bind(owner_id)
    .fetch_one(pool)
    .await
    .map_err(database_error)?;
    Ok((items, count.0))
}

/// 读取指定历史快照。
///
/// # Errors
/// 快照不可见或数据库查询失败时返回对应错误。
pub async fn get(
    pool: &PgPool,
    document_id: Uuid,
    owner_id: Uuid,
    version: i32,
) -> Result<HistorySnapshot, AppError> {
    sqlx::query_as::<_, HistorySnapshot>(
        "SELECT h.version, h.title, h.content, h.created_at FROM document_history h \
         JOIN documents d ON d.id = h.document_id \
         WHERE d.id = $1 AND d.owner_id = $2 AND h.version = $3",
    )
    .bind(document_id)
    .bind(owner_id)
    .bind(version)
    .fetch_optional(pool)
    .await
    .map_err(database_error)?
    .ok_or(AppError::NotFound)
}

/// 在单条查询中读取历史快照与当前文档，避免跨版本比较。
///
/// # Errors
/// 快照不可见或数据库查询失败时返回对应错误。
pub async fn diff_inputs(
    pool: &PgPool,
    document_id: Uuid,
    owner_id: Uuid,
    version: i32,
) -> Result<DiffInputs, AppError> {
    sqlx::query_as::<_, DiffInputs>(
        "SELECT h.version AS from_version, d.version AS to_version, \
         h.title AS from_title, d.title AS to_title, \
         h.content AS from_content, d.content AS to_content \
         FROM document_history h JOIN documents d ON d.id = h.document_id \
         WHERE d.id = $1 AND d.owner_id = $2 AND h.version = $3",
    )
    .bind(document_id)
    .bind(owner_id)
    .bind(version)
    .fetch_optional(pool)
    .await
    .map_err(database_error)?
    .ok_or(AppError::NotFound)
}

/// 以乐观锁将历史快照恢复为新版本，并记录操作 ID 以支持重试。
///
/// # Errors
/// 文档或快照不可见、版本冲突、操作 ID 的参数不一致或数据库故障时返回错误。
pub async fn restore(
    pool: &PgPool,
    document_id: Uuid,
    owner_id: Uuid,
    source_version: i32,
    expected_version: i32,
    operation_id: Uuid,
) -> Result<(i32, DateTime<Utc>), AppError> {
    let mut transaction = pool.begin().await.map_err(database_error)?;
    let current: Option<(i32,)> =
        sqlx::query_as("SELECT version FROM documents WHERE id = $1 AND owner_id = $2 FOR UPDATE")
            .bind(document_id)
            .bind(owner_id)
            .fetch_optional(&mut *transaction)
            .await
            .map_err(database_error)?;
    let Some((current_version,)) = current else {
        return Err(AppError::NotFound);
    };

    let previous: Option<(i32, i32, i32, DateTime<Utc>)> = sqlx::query_as(
        "SELECT source_version, expected_version, result_version, result_updated_at \
         FROM document_restore_operations WHERE document_id = $1 AND operation_id = $2",
    )
    .bind(document_id)
    .bind(operation_id)
    .fetch_optional(&mut *transaction)
    .await
    .map_err(database_error)?;
    if let Some((source, expected, result, updated_at)) = previous {
        if source != source_version || expected != expected_version {
            return Err(AppError::bad_request("操作 ID 已用于其他恢复请求"));
        }
        transaction.commit().await.map_err(database_error)?;
        return Ok((result, updated_at));
    }
    if current_version != expected_version {
        return Err(AppError::VersionConflict {
            server_version: current_version,
        });
    }
    let snapshot: Option<(String, String)> = sqlx::query_as(
        "SELECT title, content FROM document_history WHERE document_id = $1 AND version = $2",
    )
    .bind(document_id)
    .bind(source_version)
    .fetch_optional(&mut *transaction)
    .await
    .map_err(database_error)?;
    let Some((title, content)) = snapshot else {
        return Err(AppError::NotFound);
    };

    let updated: (i32, DateTime<Utc>) = sqlx::query_as(
        "UPDATE documents SET title = $1, content = $2, version = version + 1, \
         updated_at = CURRENT_TIMESTAMP WHERE id = $3 AND owner_id = $4 AND version = $5 \
         RETURNING version, updated_at",
    )
    .bind(title)
    .bind(content)
    .bind(document_id)
    .bind(owner_id)
    .bind(expected_version)
    .fetch_one(&mut *transaction)
    .await
    .map_err(database_error)?;
    sqlx::query(
        "INSERT INTO document_restore_operations \
         (document_id, operation_id, source_version, expected_version, result_version, result_updated_at) \
         VALUES ($1, $2, $3, $4, $5, $6)",
    )
    .bind(document_id)
    .bind(operation_id)
    .bind(source_version)
    .bind(expected_version)
    .bind(updated.0)
    .bind(updated.1)
    .execute(&mut *transaction)
    .await
    .map_err(database_error)?;
    transaction.commit().await.map_err(database_error)?;
    Ok(updated)
}

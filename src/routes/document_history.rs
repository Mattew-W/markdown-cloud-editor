//! 受保护的文档历史、差异与恢复接口。

use actix_web::{HttpResponse, web};
use serde::Deserialize;
use uuid::Uuid;

use crate::auth::extractor::AuthenticatedUser;
use crate::dto::documents::{ListDocumentsQuery, UpdateDocumentResponse, format_timestamp};
use crate::error::AppError;
use crate::services::document_history;
use crate::state::AppState;

/// 恢复快照的乐观锁版本与幂等操作 ID。
#[derive(Debug, Deserialize)]
pub struct RestoreRequest {
    /// 发起恢复时看到的当前版本。
    pub expected_version: i32,
    /// 同一恢复操作重试时复用的 UUID。
    pub operation_id: Uuid,
}

/// 分页列出当前用户的文档历史。
///
/// # Errors
/// 参数不合法、文档不可见或数据库不可用时返回错误。
pub async fn list(
    state: web::Data<AppState>,
    user: AuthenticatedUser,
    path: web::Path<Uuid>,
    query: web::Query<ListDocumentsQuery>,
) -> Result<HttpResponse, AppError> {
    let result = document_history::list(
        &state.db,
        path.into_inner(),
        user.id,
        query.limit,
        query.offset,
    )
    .await?;
    Ok(HttpResponse::Ok().json(result))
}

/// 读取一个历史快照。
///
/// # Errors
/// 版本不合法、快照不可见或数据库不可用时返回错误。
pub async fn get(
    state: web::Data<AppState>,
    user: AuthenticatedUser,
    path: web::Path<(Uuid, i32)>,
) -> Result<HttpResponse, AppError> {
    let (document_id, version) = path.into_inner();
    let result = document_history::get(&state.db, document_id, user.id, version).await?;
    Ok(HttpResponse::Ok().json(result))
}

/// 比较历史快照与当前版本。
///
/// # Errors
/// 版本不合法、快照不可见或比较失败时返回错误。
pub async fn diff(
    state: web::Data<AppState>,
    user: AuthenticatedUser,
    path: web::Path<(Uuid, i32)>,
) -> Result<HttpResponse, AppError> {
    let (document_id, version) = path.into_inner();
    let result = document_history::diff(&state.db, document_id, user.id, version).await?;
    Ok(HttpResponse::Ok().json(result))
}

/// 将历史快照恢复为新版本，支持安全重试。
///
/// # Errors
/// 版本不合法、快照不可见、版本冲突或数据库不可用时返回错误。
pub async fn restore(
    state: web::Data<AppState>,
    user: AuthenticatedUser,
    path: web::Path<(Uuid, i32)>,
    body: web::Json<RestoreRequest>,
) -> Result<HttpResponse, AppError> {
    let (document_id, version) = path.into_inner();
    let (new_version, updated_at) = document_history::restore(
        &state.db,
        document_id,
        user.id,
        version,
        body.expected_version,
        body.operation_id,
    )
    .await?;
    Ok(HttpResponse::Ok().json(UpdateDocumentResponse {
        id: document_id,
        version: new_version,
        updated_at: format_timestamp(updated_at),
    }))
}

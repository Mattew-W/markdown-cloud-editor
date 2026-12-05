//! 文档代码块检查接口。

use actix_web::{HttpResponse, web};
use serde::Deserialize;

use crate::{auth::extractor::AuthenticatedUser, error::AppError, services::document_check};

/// JSON 检查请求。
#[derive(Deserialize)]
pub struct JsonCheckRequest {
    /// 按文档顺序排列的 JSON 代码块。
    pub blocks: Vec<String>,
}

/// Full document checking request.
#[derive(Deserialize)]
pub struct DocumentCheckRequest {
    /// Markdown document to inspect without storing it.
    pub content: String,
}

/// 检查 JSON 代码块，仅返回检查结果。
///
/// # Errors
/// 凭据无效或输入超过限制时返回对应的 API 错误。
pub async fn check_json(
    _user: AuthenticatedUser,
    body: web::Json<JsonCheckRequest>,
) -> Result<HttpResponse, AppError> {
    let results = document_check::check_json_blocks(&body.blocks)?;
    Ok(HttpResponse::Ok().json(serde_json::json!({ "results": results })))
}

/// Check recognized JSON code blocks and formula structure.
///
/// # Errors
/// Credentials must be valid and the document must respect the content limit.
pub async fn check_document(
    _user: AuthenticatedUser,
    body: web::Json<DocumentCheckRequest>,
) -> Result<HttpResponse, AppError> {
    if body.content.len() > crate::config::MAX_CONTENT_BYTES {
        return Err(AppError::PayloadTooLarge);
    }
    let content = body.into_inner().content;
    let report = web::block(move || document_core::analyze_document(&content))
        .await
        .map_err(AppError::internal)?;
    Ok(HttpResponse::Ok().json(report))
}

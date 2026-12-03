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

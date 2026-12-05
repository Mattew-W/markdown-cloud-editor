//! HTTP 路由注册。
//!
//! 路由分两层：
//!
//! - `/health` —— 不带版本前缀的运维探针
//! - `/api/v1` —— 业务 API，统一挂载请求体大小限制
//!
//! 阶段 1（W1）注册健康检查；阶段 3 加入认证；阶段 4（W3）加入文档路由。

use actix_web::{ResponseError, web};

pub mod auth;
pub mod document_check;
pub mod document_history;
pub mod documents;
pub mod health;
pub mod static_files;

/// API 版本前缀。
pub const API_PREFIX: &str = "/api/v1";

/// 注册全部路由。
///
/// 不 panic。路由重复注册等配置错误由 `actix-web` 在启动时以错误返回。
pub fn configure(cfg: &mut web::ServiceConfig) {
    cfg.route("/health", web::get().to(health::health)).service(
        web::scope(API_PREFIX)
            .app_data(web::QueryConfig::default().error_handler(|err, _req| {
                let e = crate::error::AppError::bad_request(format!("查询参数不合法：{err}"));
                let response = e.error_response();
                actix_web::error::InternalError::from_response(e, response).into()
            }))
            .app_data(
                web::JsonConfig::default()
                    // 规范：JSON 请求体上限 2 MiB
                    .limit(crate::config::MAX_JSON_BODY_BYTES)
                    // 超限时返回 413 而非 actix 默认的 400
                    .error_handler(|err, _req| {
                        let e = match err {
                            // actix-web 的 JsonPayloadError 有**两个**溢出变体：
                            //   Overflow            —— 边读边判超出 limit
                            //   OverflowKnownLength —— Content-Length 已知时直接判超
                            // 只匹配前者会让后者落到 other 分支变成 400，
                            // 与 docs/API.md §6「>2 MiB 一律 413」不符（W6 F-01）。
                            actix_web::error::JsonPayloadError::Overflow { .. }
                            | actix_web::error::JsonPayloadError::OverflowKnownLength { .. } => {
                                crate::error::AppError::PayloadTooLarge
                            }
                            actix_web::error::JsonPayloadError::ContentType => {
                                crate::error::AppError::bad_request(
                                    "Content-Type 必须为 application/json",
                                )
                            }
                            other => crate::error::AppError::bad_request(other.to_string()),
                        };
                        let response = e.error_response();
                        actix_web::error::InternalError::from_response(e, response).into()
                    }),
            )
            .service(
                web::scope("/auth")
                    // 认证接口请求体远小于通用上限（用户名 32 + 密码 128 字节），
                    // 用更严格的 4 KiB 挡住无意义的超大 body。
                    .app_data(auth::json_config())
                    .route("/register", web::post().to(auth::register))
                    .route("/login", web::post().to(auth::login)),
            )
            .route("/checks/json", web::post().to(document_check::check_json))
            .route(
                "/checks/document",
                web::post().to(document_check::check_document),
            )
            // 文档路由。`{id}` 为 UUID，非法 UUID 由 actix 的 Path 提取器
            // 拒绝；本项目的 404 兜底会把它转成结构化错误体。
            .service(
                web::scope("/documents")
                    // 路径参数非法（如非 UUID）时，actix 默认返回 404 + text/plain，
                    // 既违反 docs/API.md §1「非法 UUID 统一 400」，也与「资源不存在 404」
                    // 混淆。此处统一映射为 400 + 结构化 JSON（W6 F-02）。
                    .app_data(web::PathConfig::default().error_handler(|err, _req| {
                        let e =
                            crate::error::AppError::bad_request(format!("路径参数不合法：{err}"));
                        let response = e.error_response();
                        actix_web::error::InternalError::from_response(e, response).into()
                    }))
                    .route("", web::get().to(documents::list_documents))
                    .route("", web::post().to(documents::create_document))
                    .route("/{id}/history", web::get().to(document_history::list))
                    .route(
                        "/{id}/history/{version}",
                        web::get().to(document_history::get),
                    )
                    .route(
                        "/{id}/history/{version}/diff",
                        web::get().to(document_history::diff),
                    )
                    .route(
                        "/{id}/history/{version}/restore",
                        web::post().to(document_history::restore),
                    )
                    .route("/{id}", web::get().to(documents::get_document))
                    .route("/{id}", web::put().to(documents::update_document))
                    .route("/{id}", web::delete().to(documents::delete_document)),
            ),
    );
}

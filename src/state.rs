//! 共享应用状态。
//!
//! 目前只持有数据库连接池。后续若加入速率限制器、模板引擎等全局资源，
//! 一并放入 [`AppState`]，通过 `web::Data<AppState>` 注入各处理器。

use sqlx::PgPool;

/// 全局共享状态。
#[derive(Clone, Debug)]
pub struct AppState {
    /// PostgreSQL 连接池。克隆代价低（内部为 `Arc`）。
    pub db: PgPool,
}

impl AppState {
    /// 以给定连接池构造状态。
    #[must_use]
    pub const fn new(db: PgPool) -> Self {
        Self { db }
    }
}

/// 检查数据库连接及业务表的必需列是否可读取。
///
/// 部署使用手动迁移；空库、缺列或权限不足时必须拒绝就绪。
/// 本探测只验证查询可执行，不修改数据库或代替完整迁移校验。
///
/// # Errors
///
/// 连接失败或必需的表、列不可访问时返回数据库错误。
pub async fn check_database_ready(pool: &PgPool) -> Result<(), sqlx::Error> {
    sqlx::query(
        "SELECT u.id, u.username, u.password_hash, u.created_at, \
         d.id, d.owner_id, d.title, d.content, d.version, d.created_at, d.updated_at \
         FROM users u CROSS JOIN documents d LIMIT 0",
    )
    .execute(pool)
    .await?;
    Ok(())
}

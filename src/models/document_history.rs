//! 文档历史版本的数据模型。

use chrono::{DateTime, Utc};
use serde::Serialize;

/// 历史列表中的版本摘要。
#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct HistorySummary {
    /// 文档版本号。
    pub version: i32,
    /// 此版本的标题。
    pub title: String,
    /// 快照时间。
    pub created_at: DateTime<Utc>,
}

/// 可读取的历史快照。
#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct HistorySnapshot {
    /// 文档版本号。
    pub version: i32,
    /// 此版本的标题。
    pub title: String,
    /// 此版本的正文。
    pub content: String,
    /// 快照时间。
    pub created_at: DateTime<Utc>,
}

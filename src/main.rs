//! 服务启动入口。
//!
//! 启动顺序（任一步失败即退出，不降级运行）：
//!
//! 1. 读取并校验配置 —— 缺少密钥或密钥是占位值时**拒绝启动**
//! 2. 建立数据库连接池并验证业务表就绪（迁移须事先手动执行）
//! 3. 启动 HTTP 服务
//!
//! 对应项目规范 §09「启动时拒绝缺失密钥或明显占位值」。

use std::{io, net::SocketAddr, path::PathBuf};

use actix_web::{App, HttpServer, web};
use markdown_cloud_editor::{
    Config, configure_app,
    middleware::RequestIdLayer,
    routes::auth::AuthConfig,
    routes::auth::blocking::MAX_THREADS as BLOCKING_MAX_THREADS,
    routes::static_files::StaticFiles,
    state::{AppState, check_database_ready},
};
use sqlx::postgres::PgPoolOptions;
use tracing_subscriber::EnvFilter;

/// 进程退出码：配置或依赖不可用。
///
/// 取 sysexits.h 的 `EX_CONFIG`（78），便于脚本区分"配置问题"与"运行崩溃"。
const EXIT_CONFIG_ERROR: i32 = 78;

#[actix_web::main]
async fn main() -> io::Result<()> {
    init_tracing();

    // 1. 配置闸门：不满足安全要求就退出，而不是带着弱密钥继续跑。
    let config = match Config::from_env() {
        Ok(c) => c,
        Err(e) => {
            eprintln!("配置校验失败：{e}");
            eprintln!(
                "请检查 .env（可从 .env.example 复制），确认已设置 DATABASE_URL 与高强度 JWT_SECRET。"
            );
            std::process::exit(EXIT_CONFIG_ERROR);
        }
    };

    tracing::info!(bind_addr = %config.bind_addr, "configuration loaded");

    let web_bind_addr = match std::env::var("MCE_WEB_BIND_ADDR") {
        Ok(address) if address.eq_ignore_ascii_case("off") || address.is_empty() => None,
        Ok(address) => Some(address.parse::<SocketAddr>().map_err(|error| {
            io::Error::new(
                io::ErrorKind::InvalidInput,
                format!("MCE_WEB_BIND_ADDR 无效：{error}"),
            )
        })?),
        Err(std::env::VarError::NotPresent) => None,
        Err(error) => return Err(io::Error::new(io::ErrorKind::InvalidInput, error)),
    };
    let static_files = std::env::var_os("MCE_FRONTEND_DIR")
        .map_or_else(StaticFiles::default, |path| {
            StaticFiles::new(PathBuf::from(path))
        });
    if static_files.root().join("index.html").is_file() {
        tracing::info!(frontend_dir = %static_files.root().display(), "frontend assets configured");
    } else {
        tracing::warn!(frontend_dir = %static_files.root().display(), "frontend assets not found; set MCE_FRONTEND_DIR to the frontend directory");
    }
    let static_files = web::Data::new(static_files);

    // 2. 数据库连接池。失败即退出：连不上库的服务无法履行 API 契约。
    let pool = match connect_pool(&config).await {
        Ok(p) => p,
        Err(e) => {
            eprintln!("数据库未就绪（请检查连接、权限和迁移）：{e}");
            std::process::exit(EXIT_CONFIG_ERROR);
        }
    };

    let state = web::Data::new(AppState::new(pool));
    let auth_config = web::Data::new(AuthConfig::from(&config));
    let rate_limiter = web::Data::new(markdown_cloud_editor::middleware::RateLimiter::new(
        markdown_cloud_editor::config::AUTH_RATE_LIMIT_MAX_ATTEMPTS as usize,
        markdown_cloud_editor::config::AUTH_RATE_LIMIT_WINDOW_SECS,
    ));
    let bind_addr = config.bind_addr.clone();

    tracing::info!(%bind_addr, jwt_ttl_secs = config.jwt_ttl_secs, "starting HTTP server");

    // 3. HTTP 服务。
    //
    // `worker_max_blocking_threads` 设定每个 worker 的阻塞任务线程数。
    // Argon2id 是内存硬度运算，若与 HTTP 事件循环共用线程，
    // 并发认证会卡住该 worker 上分配到的无关请求（规范 §09 安全要求）。
    // `web::block` 默认使用该池，故无需额外注册。
    let server = HttpServer::new(move || {
        App::new()
            .app_data(state.clone())
            .app_data(static_files.clone())
            .app_data(web::Data::new(config.clone()))
            .app_data(auth_config.clone())
            .app_data(rate_limiter.clone())
            .wrap(RequestIdLayer)
            .configure(configure_app)
    })
    .worker_max_blocking_threads(BLOCKING_MAX_THREADS)
    .bind(&bind_addr)?;

    let server = if let Some(address) = web_bind_addr {
        server.bind(address)?
    } else {
        server
    };
    for address in server.addrs() {
        tracing::info!(%address, "HTTP server listening");
    }
    server.run().await
}

/// 初始化日志订阅器。
///
/// `RUST_LOG` 未设置时默认 `info`；设置后按其值过滤。
fn init_tracing() {
    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info"));
    tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_target(true)
        .init();
}

/// 建立连接池并验证业务表是否可用。
///
/// # Errors
///
/// 连接或业务表就绪探测失败时返回底层 [`sqlx::Error`]。
async fn connect_pool(config: &Config) -> Result<sqlx::PgPool, sqlx::Error> {
    let pool = PgPoolOptions::new()
        .max_connections(10)
        .acquire_timeout(std::time::Duration::from_secs(5))
        .connect(&config.database_url)
        .await?;

    // 不自动修改数据库：缺少手动迁移或表权限时拒绝启动。
    check_database_ready(&pool).await?;

    Ok(pool)
}

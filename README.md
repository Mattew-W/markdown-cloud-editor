# Markdown Cloud Editor

这是一个基于 Rust、PostgreSQL 和原生网页前端的云同步 Markdown 编辑器课程项目。

## W6 本机运行

在仓库根目录的 PowerShell 7 运行以下命令。启动脚本构建 Rust 后端并同时提供网页与同源 API，默认读取根目录的 `.env`。

```powershell
.\scripts\start.ps1
```

打开 [本机编辑器](http://127.0.0.1:8081/)，注册或登录即可编辑。健康检查地址为 [同源健康检查](http://127.0.0.1:8081/health)。在运行命令的终端按 Ctrl+C 可关闭服务。如果端口已占用，可执行 `.\scripts\start.ps1 -ApiPort 18080 -WebPort 18081`，然后打开网页端口。

源码基线为 `3373a9e8afbda36daa13cb220655b51cb35f28d9`，包含 W6 核验过的 JSON 大小上限与非法文档 UUID 两项路由修订。实际复跑结果见 [最终版审计](docs/FINAL_AUDIT.md)。

## 本地开发

1. 准备 Rust stable、PostgreSQL 17，以及前端 `package.json` 要求的 Node.js。
2. 将 `.env.example` 复制为 `.env`，配置测试用数据库连接，并将 `JWT_SECRET` 换成至少 32 字节的随机值。
3. 按 [PostgreSQL 开发说明](docs/LOCAL_POSTGRES.md) 创建数据库并应用迁移。
4. 在仓库根目录执行 `cargo run --locked`。默认 API 地址为 `http://127.0.0.1:8080`，健康检查为 `/health`。
5. 在同一浏览器 origin 下提供 `frontend/` 的静态页面并将 `/api/` 转发到 Actix。静态页面和 API 的连接方式见 [部署架构](docs/ARCHITECTURE.md#10-部署架构)。

```text
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked --all-targets
cargo doc --locked --no-deps
```

真实数据库集成测试需要独立测试库。设置 `TEST_DATABASE_URL` 后执行 `cargo test --locked --all-targets -- --ignored`。前端依次执行 `npm ci --prefix frontend` 和 `npm test --prefix frontend`。运行中的 API 可用 `node frontend/m1_06_e2e.mjs http://127.0.0.1:8080` 验证独立 HTTP 与同步链路。

## 目录入口

| 路径 | 内容 |
|---|---|
| `src/`、`tests/` | Rust 服务及 API、真实数据库集成测试 |
| `frontend/` | 浏览器端模块、静态页面与前端测试，内容随阶段版本变化 |
| `migrations/` | PostgreSQL 迁移、约束核验和阶段回归脚本 |
| `docs/` | [项目规范](docs/PROJECT_SPEC.md)、[API](docs/API.md)、[数据库](docs/DATABASE.md)、[接口](docs/INTERFACES.md)和[同步契约](docs/SYNC.md) |
| `docs/W6/` | 六名成员的最终交付材料、验收矩阵及历史审核记录 |
| `docs/TECHNICAL_REPORT.md`、`docs/PRESENTATION_SLIDES.md` | 技术报告与答辩讲稿 |

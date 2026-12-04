# 墨页 · Markdown 云编辑器

一款可以在浏览器里写 Markdown 的个人文档编辑器。左侧写正文，右侧实时看排版。改动会自动保存到 PostgreSQL，换一个浏览器登录同一账号，也能接着写。

[下载完整项目 ZIP](https://github.com/Mattew-W/markdown-cloud-editor/archive/refs/heads/main.zip)

![墨页桌面界面。文档列表在左侧，正文和实时预览并排显示。](docs/moye-editor.png)

## 可以做什么

- **编辑和预览**。实时渲染 Markdown，支持常用的标题、列表、引用、代码块和表格。窄屏下编辑器与预览纵向排列。
- **自动保存与草稿恢复**。编辑时可查看同步状态。网络中断时，浏览器保留本地草稿，恢复连接后继续同步。也可用 `Ctrl+S` 或 `⌘S` 手动保存。
- **处理版本冲突**。同一篇文档在多个会话里被改动时，会提示版本冲突，可选择重新加载云端版本，或提交本地内容。
- **文档版本历史**。查看历史版本与当前云端内容的差异，并将选定版本恢复为新的版本。删除文档时，其版本历史也会删除。
- **管理个人文档**。注册后可新建、修改和删除自己的文档，也可用当前标题将正文下载为 `.md` 文件。
- **公式和文档检查**。预览支持 `$x^2$`、`\(x^2\)`、`\[x^2\]` 和用单独成行的 `$$` 包围的公式，也能识别正文中的常见 LaTeX 命令及部分多行环境。编辑区提供行内公式、独立公式、分式和根式的插入按钮。点击“检查文档”可检查标记为 `json` 的代码块及已识别的公式，查看位置并确认适用的修改。Rust 检查核心通过本地 WebAssembly 在浏览器运行，加载失败时使用原有检查路径。正文中的美元符号可写为 `\$`。

## 仓库目录

| 目录 | 内容 |
| --- | --- |
| [`src/`](src/) | Rust API、身份验证、文档服务与检查接口 |
| [`crates/`](crates/) | Rust 文档分析核心及浏览器 WebAssembly 绑定 |
| [`frontend/`](frontend/) | 编辑器页面、脚本、样式和本地依赖 |
| [`migrations/`](migrations/) | PostgreSQL 迁移及约束回归脚本 |
| [`tests/`](tests/) | Rust 接口与数据库集成测试 |
| [`scripts/`](scripts/) | 本地启动、检查与静态文件服务 |
| [`docs/`](docs/README.md) | 架构、接口、运行说明与验收文档索引 |
| [`archive/`](archive/README.md) | 课程任务、交件和历史审查材料 |

## 本地运行

需要 Rust **1.99+** 和 PostgreSQL **17**。前端开发和测试还需要 Node.js **22+**。以下命令在 Windows PowerShell 7 中运行。

```powershell
git clone https://github.com/Mattew-W/markdown-cloud-editor.git
cd markdown-cloud-editor
Copy-Item .env.example .env
```

按[本地数据库配置](docs/LOCAL_POSTGRES.md)创建数据库、依次应用 `0001` 和 `0002` 迁移，并在 `.env` 中设置 `DATABASE_URL` 和至少 32 字节的随机 `JWT_SECRET`。已有数据库请先备份，再按说明应用尚未执行的迁移。

```powershell
.\scripts\start.ps1
```

打开[本地编辑器](http://127.0.0.1:8081/)，注册账号即可开始。Rust 应用默认在 **8081** 提供页面与同源 API，同时保留 **8080** API 入口。可通过 [/health](http://127.0.0.1:8081/health) 检查服务。按 `Ctrl+C` 停止。

使用 `-ApiPort` 和 `-WebPort` 可以指定两个监听端口。使用 `./scripts/start.ps1 -SinglePort` 只监听 **8081**，可同时指定 `-WebPort` 调整该端口。浏览器的本地草稿和登录会话按地址隔离，调整网页端口后，请使用原地址读取已有草稿。

单独运行或部署 Rust 可执行文件时，可用 `MCE_FRONTEND_DIR` 指定 `frontend` 资源目录的绝对路径。启动脚本会自动设置该目录。

## 技术与测试

后端使用 **Rust、Actix Web 和 SQLx**，以 JWT 验证身份，并用文档版本号检查并发修改。浏览器通过 Rust WebAssembly 和 Worker 解析文档、检查内容并调用 KaTeX 排版，再由 DOMPurify 净化预览。WebAssembly 加载失败时保留 Marked 和原有检查回退。

```text
cargo test --locked --workspace --all-targets
npm ci --prefix frontend
npm test --prefix frontend
```

真实数据库测试使用独立的 `TEST_DATABASE_URL`。最终版用 Edge 和 PostgreSQL 验证过自动保存、双会话冲突处理、断网恢复及账号隔离。

修改 Rust 文档核心后，运行 `rustup target add wasm32-unknown-unknown`，安装 `wasm-bindgen-cli` 0.2.129，再运行 `./scripts/build-document-wasm.ps1` 更新浏览器资源。仓库包含运行所需资源，普通启动无需重新构建 WebAssembly。

[系统架构](docs/ARCHITECTURE.md) · [API 文档](docs/API.md) · [数据库设计](docs/DATABASE.md) · [最终版验收记录](docs/FINAL_AUDIT.md)

本项目为 35-380 课程 Project 10（Web-based Markdown Editor with Cloud Sync）的实现。

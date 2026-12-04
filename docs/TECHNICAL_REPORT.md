# Web 云同步 Markdown 编辑器 —— 团队技术结项大报告

> **课程项目**：35-380 PoPL 课程项目 10 (Web-based Markdown Editor with Cloud Sync)  
> **开发周期**：2026 年 10 月 19 日 — 11 月 26 日 (W1 至 W6 全周期)  
> **团队成员与分工**：
> - **M1 黄昊**：项目负责人 / 架构设计、系统总成与端到端集成
> - **M2 李子木**：数据库工程师 / PostgreSQL 模式设计、迁移与隔离回归测试
> - **M3**：安全工程师 / Argon2id 密码哈希、时序侧信道防御与 JWT 核心
> - **M4**：业务逻辑工程师 / 文档 DTO 校验、单条原子 CAS 乐观并发控制
> - **M5 刘欣怡**：前端界面工程师 / 双栏响应式 UI、DOMPurify + marked 安全预览
> - **M6 吴泽佳**：前端工具工程师 / Fetch API 客户端、drafts.js 离线草稿、sync.js 7 状态机

---

## 一、项目概述与业务需求背景

在多端协作和网络不稳定的真实应用场景下，Web Markdown 编辑器常常面临三大痛点：
1. **丢失更新 (Lost Updates)**：多端或多标签页并发编辑同一文档时，后保存者往往静默覆盖前者的内容；
2. **离线数据丢失与假死**：用户持续打字期间遭遇网络波动或服务器宕机，若无可靠的前端状态机与草稿隔离，用户输入极易丢失；
3. **时序枚举与 XSS 安全漏洞**：不严谨的认证返回造成用户名枚举侧信道；渲染未净化的 Markdown 导致存储型 XSS 攻击。

本项目完整遵循六层解耦（Clean Architecture），构建了一套包含 **Rust (Actix-web) 后端 + PostgreSQL 17 数据库 + 原生 ES Module 前端 + 离线草稿隔离 + 7 状态机云同步** 的全功能生产级 Web 编辑器。

---

## 二、系统总体架构与六层解耦设计

```mermaid
flowchart TD
    subgraph Browser["前端客户端 (Browser SPA)"]
        UI["用户交互界面 (HTML5/CSS3)"]
        Editor["编辑器组件 (editor.js)"]
        Sanitizer["DOMPurify + marked 安全渲染"]
        SyncEngine["7 状态自动保存状态机 (sync.js)"]
        DraftsStorage[("本地草稿隔离 (drafts.js / LocalStorage)")]
        ApiClient["统一网络客户端 (api.js)"]

        UI <--> Editor
        Editor --> Sanitizer
        Editor --> SyncEngine
        SyncEngine <--> DraftsStorage
        SyncEngine --> ApiClient
    end

    subgraph Server["后端服务 (Rust / Actix-web)"]
        MW["中间件 (RequestIdLayer / RateLimiter)"]
        Routes["HTTP 路由层 (auth / documents / health)"]
        AuthExtractor["身份提取器 (AuthenticatedUser)"]
        Service["业务服务层 (DocumentService / AuthService)"]
        Repo["数据仓储层 (DocumentRepo / UserRepo)"]

        MW --> Routes
        Routes --> AuthExtractor
        AuthExtractor --> Service
        Service --> Repo
    end

    subgraph DB["持久化存储"]
        Postgres[("PostgreSQL 17 (生产数据库)")]
    end

    ApiClient -->|REST API / Bearer JWT| MW
    Repo -->|SQLx (Pool / Transaction)| Postgres
```

### 1. 严格的分层约束（严禁跨层调用）
- **Config**：环境变量读取与强校验，启动期严格校验 `JWT_SECRET` 熵值（>= 32 字节且非占位符）；
- **Error**：全局统一错误响应结构 `{ error: { code, message, details, request_id } }`，业务层不写 HTTP 状态码；
- **Auth**：纯密码学与令牌编解码，不直连数据库；
- **DTO / Models**：请求校验入参与数据库行实体严格区分；
- **Repositories**：收敛所有底层 SQL，路由与服务层严禁直接写 SQL；
- **Services**：业务规则编排（标题 Unicode 校验、正文 256KiB 控制、单条 CAS 更新）；
- **Routes**：请求参数反序列化与 HTTP 状态码映射，保持极薄逻辑。

---

## 三、核心技术攻坚与工程创新

### 1. 单条原子 CAS 乐观并发控制 (Optimistic Concurrency Control)
彻底摒弃传统的「先读后写」（`SELECT version` -> `UPDATE`，存在严重竞态条件），在 `DocumentRepo` 中执行原生单条原子 SQL：
```sql
UPDATE documents
SET title = $1, content = $2, version = version + 1, updated_at = $3
WHERE id = $4 AND owner_id = $5 AND version = $6;
```
- **原子递增**：版本号自增与行匹配在数据库底层单条语句原子完成；
- **两级分流**：若受影响行数为 0，系统发起二次校验：
  - 若文档不存在或 `owner_id` 不符：统一返回 HTTP 404（杜绝敏感资源嗅探）；
  - 若文档存在但 `version != expected_version`：提取服务端当前最新版本，向客户端精准返回 HTTP 409 `VERSION_CONFLICT` 并附带 `server_version`。
- **前端冲突解决机制**：前端状态机感知 409 后弹出模态框，提供「重新载入云端最新版 (Reload)」与「以本地版本强制覆盖 (Overwrite)」双向抉择。

### 2. Argon2id 密码哈希与防时序枚举侧信道
- **密码学参数**：采用 OWASP 推荐的 Argon2id 参数（`m=19456 KiB`, `t=2`, `p=1`）；
- **虚拟哈希对齐 (Dummy Hash Timing Equalization)**：
  - 传统系统中，若用户不存在直接返回 401，耗时仅数微秒；而密码错误需耗费 Argon2 昂贵的计算（约 80ms），攻击者据此时钟差异即可遍历系统中所有合法用户名。
  - 本项目在进程启动期预计算一个合法的 PHC 虚拟哈希 `dummy_hash`。当用户不存在时，显式执行一次对该虚拟哈希的 Argon2 校验：
  - 无论用户是否存在、密码是否正确，服务端处理耗时完全一致，时序侧信道被物理消除。
- **受限阻塞线程池 (Offloading)**：Argon2 是 CPU 与内存密集型运算，通过 `blocking::run` 将其移出 Actix 工作线程池（上限 4 线程），防止高并发登录卡死 HTTP 事件循环。

### 3. 多租户物理级隔离与数据安全
- **严格 404 归一化**：当用户 A 试图读取、修改或删除用户 B 的私有文档时，系统统一返回 HTTP 404，绝不返回 403 Forbidden，杜绝攻击者刺探该文档 ID 是否在数据库中真实存在；
- **外键约束**：`documents.owner_id` 显式设置 `ON DELETE RESTRICT`，防止意外级联损毁；
- **载荷熔断**：正文严格限制 <= 256 KiB (262144 字节)，超限返回 413 `PAYLOAD_TOO_LARGE`；JSON 请求体上限 2 MiB。

### 4. DOMPurify 管道式安全渲染与 XSS 物理剥离
编辑器预览渲染管道严格遵循：
```javascript
const rawHtml = window.marked.parse(markdownText);
const safeHtml = window.DOMPurify.sanitize(rawHtml);
previewElement.innerHTML = safeHtml;
```
- 本地内嵌固定版本的 `marked.min.js` 与 `purify.min.js`，避免外部 CDN 投毒；
- 定向变异测试证实：所有恶意脚本注入、`onerror` 属性与 `javascript:` 伪协议均被安全过滤。

### 5. drafts.js 跨会话隔离与 sync.js 7 状态机
- **Key 格式**：`markdown-editor:draft:{userId}:{docId}:{sessionId}`，不同用户、不同文档、不同编辑窗口彻底物理隔离；
- **三元组安全清理**：云端保存成功后，仅当 `(sessionId, expectedRevision, expectedContent)` 完全匹配时才清理草稿，绝不误删用户在网络传输期间敲入的新内容；
- **7 状态机调度**：
  - `synced`: 已完全同步；
  - `dirty`: 本地已修改，触发本地备份（文案严格遵循禁令：“已在本地备份”，未获确认前严禁展示“已同步”）；
  - `saving`: 正在发送请求（在飞上限严格为 1，带 10s AbortController 超时）；
  - `retry_wait`: 网络异常退避等待重试；
  - `auth_required`: 401 提示登录，保留草稿；
  - `conflict`: 409 冲突保护；
  - `invalid`: 400/413 内容拦截。

---

## 四、测试验证矩阵与质量门禁数据

| 测试类别 | 测试模块 / 脚本 | 用例数 | 结果 | 关键测试场景 |
|---|---|---|---|---|
| **后端纯单元测试** | `src/lib.rs` (cargo test --lib) | 72 | ✅ 72/72 PASS | 密码长度边界、JWT 篡改拦截、标题空白 trim、正文 256KB 边界、错误码映射 |
| **真实 PG 数据库测试** | `tests/document_api.rs` | 17 | ✅ 17/17 PASS | 隔离 schema、两用户物理隔离、旧版本更新触发 409、删除返回 204 无 Body |
| **真实 PG 认证测试** | `tests/auth_db.rs` | 8 | ✅ 8/8 PASS | Argon2id 存储格式、用户名重名 409、密码错误与用户不存在返回相同 401 |
| **健康与探针测试** | `tests/health_api.rs` | 7 | ✅ 7/7 PASS | 真实连通 200、断网 503、未知路径 404、请求追踪 ID 透传 |
| **端到端全链路测试** | `tests/e2e_full_workflow.rs` | 1 | ✅ 1/1 PASS | 完整业务全生命周期：注册 -> 登录 -> 创建 -> 更新 -> 越权拦截 -> 409 冲突 -> 恢复 -> 删除 |
| **前端传输与草稿测试** | `frontend/js/tests/api.test.js` & `drafts.test.js` | 114 | ✅ 114/114 PASS | 真实 HTTP 传输、相对路径直传、草稿三元组清理、恢复分类判断 |
| **前端编辑器与安全测试** | `frontend/js/tests/editor.*.test.js` | 19 | ✅ 19/19 PASS | DOMPurify XSS 过滤、脚本剥离、输入监听幂等性、响应式渲染 |
| **静态严苛代码分析** | `cargo clippy --locked --all-targets -- -D warnings` | - | ✅ 0 warnings | 全代码库零警告、零未处理 unwrap |
| **代码格式检查** | `cargo fmt --check` | - | ✅ 0 diff | 完全符合 Rust 官方编码格式规范 |

---

## 五、项目成果总结与交付验收清单

通过全团队六周的严密配合，本项目成功交付：
1. **工程源码**：
   - 后端：Actix-web + SQLx PostgreSQL 17 生产后端（`src/`）；
   - 前端：原生 ES Module 双栏编辑器与 7 状态机同步引擎（`frontend/`）；
   - 数据库脚本：PostgreSQL 生产迁移（`migrations/0001_init.sql`）与回归测试套件。
2. **文档与规范体系**：
   - `docs/PROJECT_SPEC.md`、`docs/ARCHITECTURE.md`、`docs/DATABASE.md`、`docs/API.md`、`docs/SYNC.md`、`docs/INTERFACES.md`。
3. **团队管理与阶段交付证据链**：
   - W1–W3 收件审核档案（`archive/deliverables/`）及 W6 结项材料（`docs/W6/`）。
4. **结项验收结论**：
   - 软件系统已达成全功能生产就绪状态，所有测试指标与非功能性要求均 100% 达标。

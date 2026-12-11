# Agent_Manage RAG 冷/热启动、自动守护进程与端到端延迟联合优化方案

> **评审协作**：Main Gemini（架构与实测剖面） × OpenAI `gpt-6.2-astra (high)`（源码级并发/所有权与性能交叉审计）
> **基线日期**：2026-12-10
> **目标范围**：`crates/core/src/rag/{server,onnx,engine,manager,db}.rs`、`crates/core/src/settings.rs`、`crates/cli/src/main.rs`、`crates/core/src/ffi.rs`、`ui/src/main.cpp`

---

## 1. 背景与现状

当前 `Agent_Manage` 本地 RAG 引擎已实现双库（`tips` 事实线索库 + `notes` 用户画像库）、双 ONNX 模型（`bge-small-zh-v1.5` q8 + `bge-reranker-base` q8）、`BaseSnapshot + DeltaLayer` RCU 双层快照、Ed25519 `AM1` 签名鉴权及 `POST /v1/rag/ingest` 批量异步入库。

目前守护进程仅存在两种生命周期：
1. **GUI 内嵌常驻（`agent-manage-gui.exe`）**：启动 GUI 时在同进程拉起 `127.0.0.1:17654` HTTP 守护进程，GUI 退出时经 `am_shutdown()` 排空队列并删除 `rag_runtime.json`。
2. **手动前台常驻（`agent-manage rag serve`）**：前台阻塞直至 `Ctrl+C`，无空闲自动退出机制。

当用户**未打开 GUI** 时，每次 CLI 调用都会冷启动本地进程内 `RagManager` 与 ONNX Runtime，导致显著的冷启动惩罚；而直接给 CLI 加上“首次冷启动自动拉起 10 分钟空闲超时守护进程”之前，交叉源码审计发现了若干必须先解决的所有权、崩溃恢复与并发竞态缺陷，以及隐藏在冷启动链路中的高价值延迟优化点。

---

## 2. 本机冷/热启动实测基线（Release `dist\agent-manage.exe`）

### 2.1 模型磁盘体积（`~/.agent_manage/rag/models/`）

| 模型 | ONNX 量化权重 | `tokenizer.json` |
| :--- | :---: | :---: |
| `bge-small-zh-v1.5`（Embedding） | `22.90 MB` | `0.44 MB` |
| `bge-reranker-base`（Cross-Encoder Reranker） | `266.36 MB` | **`17.10 MB`** |

### 2.2 CLI 端到端冷/热耗时剖面（`tips` 活跃库 9 条记录）

| 场景 | 端到端耗时 | 内部细分与定位 |
| :--- | :---: | :--- |
| `agent-manage.exe --version`（进程启动基线） | **`50.9 ms`** | Windows 进程创建 + PE 加载硬下限 |
| `rag status`（守护进程离线 / 在线） | **`54.0 ms` / `56.5 ms`** | 只读 SQLite + PID 探活；纯 HTTP `/v1/health` 均值 **`0.62 ms`** |
| `rag serve` 冷启动至 `/v1/health` 返回 `200` | **`473.5 ms`** | 端口绑定被同步 `RagManager::new` + ONNX 加载阻塞 |
| 离线冷 `rag query --rerank off` | **`459.6 ms`** | 引擎内部 `total_ms = 2.69 ms` → **`~406 ms`** 消耗在冷初始化 |
| 离线冷 `rag query --rerank auto` | **`992.8 ms`** | `embedding_ms = 2.2 ms`，`rerank_ms = 534.0 ms` |
| 离线冷 `rag query --rerank on` | **`961.0 ms`** | `embedding_ms = 2.6 ms`，`rerank_ms = 492.4 ms` |
| 热守护进程 `query #1`（`rerank=on`，冷 RR） | **`572.8 ms`** | `rerank_ms = 498.7 ms`（较热 RR 多出 **`~370.1 ms`** 首次建会话开销） |
| 热守护进程 `query #2`（`rerank=on`，热 RR，8 候选） | **`196.2 ms`** | `embed = 1.8 ms`，`retrieval = 0.05 ms`，`rerank = 128.6 ms` |
| 热守护进程 `query #3`（`rerank=auto`，`"群晖 NAS IP"`） | **`195.9 ms`** | `rerank_skipped = false`，`rerank = 129.3 ms` |
| 热守护进程 `query #4`（`rerank=off`） | **`66.9 ms`** | `embed = 1.85 ms`，`retrieval = 0.04 ms`，`total = 1.91 ms` |
| 热守护进程 `rag ingest`（10 条混合异步 `202`） | **`63.6 ms`** | 立刻返回 `accepted`，后台 `IngestWorker` 耗时 `3–45 ms` |
| 离线 `rag ingest`（严格 Windows Job Object） | **`106.6 ms`**（1 条） | `CREATE_BREAKAWAY_FROM_JOB` 被拒后自动降级单批本地落盘，0 丢数 |

### 2.3 组件微基准（本机 Python + `onnxruntime` 同环境测量）

1. **`tokenizer.json` 读取与 JSON 解析**：
   - `bge-small-zh-v1.5`（0.44 MB）：`read = 0.2 ms`，`json_parse = 4.7 ms`
   - `bge-reranker-base`（17.10 MB）：`read = 4.9 ms`，**`json_parse = 149.8 ms`**
2. **`ORT InferenceSession` 创建耗时（3 次中位数，按 `GraphOptimizationLevel`）**：
   - `bge-small-zh-v1.5`：`DISABLE_ALL = 43.6 ms`，`BASIC = 104.5 ms`，`EXTENDED = 57.2 ms`，`ALL = 57.3 ms`
   - `bge-reranker-base`：`DISABLE_ALL = 352.5 ms`，`BASIC = 878.9 ms`，`EXTENDED = 407.2 ms`，`ALL = 423.3 ms`
3. **`bge-reranker-base` 热推理耗时（batch = 8，5 次中位数）**：
   - `threads = 2`：`seq32 = 63.3 ms` / `seq64 = 122.2 ms` / `seq96 = 200.5 ms` / `seq128 = 294.7 ms`
   - `threads = 4`：`seq32 = 42.3 ms` / `seq64 = 75.1 ms` / `seq96 = 141.3 ms` / `seq128 = 202.8 ms`
   - `threads = 8`：`seq32 = 39.1 ms` / `seq64 = 74.1 ms` / `seq96 = 109.3 ms` / `seq128 = 162.9 ms`

---

## 3. 交叉审计核心发现（P0：自动守护进程上线前置条件）

在开放 CLI 自动拉起守护进程之前，以下 **5 项源码级所有权与并发隐患** 必须先行修复：

| # | 发现与源码位置 | 风险后果 | 必须落地的设计约束 |
| :-: | :--- | :--- | :--- |
| **1** | **双监听进程抢占同一根目录**<br>`server.rs`: `start_embedded_daemon` / `run_server_loop` / `probe_running_daemon` / `DaemonHandle::shutdown` | 两个进程可同时通过探活；`run_server_loop` 遇任意端口占用会回退 `127.0.0.1:0` 并覆盖 `rag_runtime.json`；非持有者或超时后的旧进程可误删新进程的发现文件 | 引入按规范化 `data_dir` 的**双 OS 内核持久锁文件**（进程崩溃由 Windows 内核自动释放，不删除锁文件本身）：<br>• **`startup.lock`**：串行化 CLI 自动拉起与 GUI 交接流程；<br>• **`owner.lock`**：由当前权威服务进程从绑定前一直持有到最终退出清理；<br>仅 `owner.lock` 持有者可在核对 `instance_id` 后写/删 `rag_runtime.json`；发现文件发布失败视为启动失败；仅在已获取 `owner.lock` 且遇外部无关进程占端口时才允许动态端口回退 |
| **2** | **普通 `RegistryDb::open` 并发误删新建中的库**<br>`db.rs:309`、`manager.rs:184,549,622` | 每次 `RegistryDb::open` 都执行建表 + `recover_incomplete_libraries()`，会直接删除处于 `creating`/`deleting` 的库及 SQLite/WAL/SHM 文件；`create_library` 在插入注册表到 `mark_library_ready` 之间处于 `creating`，且在 `mark_library_ready` 之后才写 bindings；删库忽略文件删除错误直接抹除元数据 | 1) 拆分**普通只读/读写打开**与**迁移+崩溃恢复**（仅在获得 `owner.lock` 后执行一次，本地同步兜底与 spool 工人也遵守同一所有权协议）；<br>2) 建库初始化完 SQLite 后，在**单注册表事务**内原子提交 bindings + `ready` 状态；<br>3) 删库先排空在用 `LibraryRuntime`，文件删除失败时保留 `deleting` 供下次恢复清理 |
| **3** | **GUI 挂载不转移权威性 & `rag serve` 无法被交接退出**<br>`server.rs:670,816,890`、`engine.rs:869` | `ensure_embedded_daemon_running` 先构造本地 `RagManager` 再探活，发现旧守护进程时缓存非持有句柄，导致 GUI 进程与独立 CLI 守护进程各自持有一套独立内存 `ArcSwap` RCU 快照（双脑缓存分裂）；且 `run_foreground_daemon` 仅等待 `Ctrl+C`，停掉 listener 不会退出进程 | 1) `rag_runtime.json` 新增 `role` 字段（`cli_ephemeral` / `gui_resident` / `cli_manual`）与协议版本号；<br>2) `run_foreground_daemon` 同时监听 `Ctrl+C` 与服务端完成信号（空闲退出或交接退出均可正常结束进程）；<br>3) GUI 启动流程见第 4 节交接状态机；对 `cli_manual` 或未知/旧版角色保持保守策略（不强杀，直接复用或提示） |
| **4** | **空闲退出/关停丢任务 & 队列状态被提前淘汰**<br>`server.rs:300,498,1072`、`engine.rs:940,1677` | `IngestWorker` 队列上限 `512` 但状态表上限 `256`，满载时会把活跃任务的 status 挤掉；HTTP handler 独立 `tokio::spawn`，可能在 `drain` 标记入队后继续写入；`pending_recalls` 刷盘与索引重建游离在 `IngestWorker` 之外 | 1) 引入统一 **`AdmissionGate`**：在同一次原子状态切换中管理准入、在途请求计数、待处理/执行中作业计数与空闲超时判定；<br>2) `/v1/health` **不得刷新**空闲计时器；<br>3) 状态缓存仅允许淘汰终态（`completed` / `failed`）作业；<br>4) 持久化已接受异步任务的 `job_id`、载荷、锁定目标库与终态，关停顺序：关闭双监听准入 → 等在途 handler 结束 → 关闭入库通道并 join worker/写者 → 刷盘 `pending_recalls` 与 `AuditBatcher` → 删发现文件 → 释放 `owner.lock` |
| **5** | **Spool 恢复硬编码 `"antigravity"` 平台**<br>`server.rs:2579,2652` | 异常中断的离线任务被恢复时一律按 `"antigravity"` 解析目标库，Codex / dsh 任务可能写错库；且写终态失败前就删除了 `.req.json` | 接受任务时一并持久化原始 `platform`、`caller`、已解析并锁定的 `library_id` 列表；跨库批量任务在目标库写入事务内记录 `(job_id, item_index)` 幂等标记；仅在终态持久化成功后再删除载荷文件 |

---

## 4. 冷/热延迟与生命周期架构设计

### 4.1 权威所有权与 `cli_ephemeral → gui_resident` 优雅交接流程

```mermaid
sequenceDiagram
    participant CLI as CLI Client
    participant SL as startup.lock (OS)
    participant OL as owner.lock (OS)
    participant Eph as cli_ephemeral Daemon
    participant GUI as agent-manage-gui.exe

    Note over CLI,Eph: 阶段 A：无 GUI 时 CLI 首次冷启动自动拉起
    CLI->>SL: 获取 startup.lock
    CLI->>Eph: 尝试 CREATE_BREAKAWAY_FROM_JOB 启动 rag serve --role cli_ephemeral --idle-timeout-secs 600
    Eph->>OL: 直接获取 owner.lock（避免父子死锁）
    Eph->>Eph: 一次性 migrate + recover + 绑定 127.0.0.1 + 启动 AdmissionGate
    Eph-->>CLI: 原子发布 rag_runtime.json (role=cli_ephemeral) 并发出就绪信号
    CLI->>SL: 释放 startup.lock，发送带签名 X-AM-Instance-Id 业务请求
    Eph->>Eph: 后台异步预热 Embedding 模型

    Note over GUI,Eph: 阶段 B：用户随后打开 GUI，优雅接管权威所有权
    GUI->>SL: 获取 startup.lock
    GUI->>GUI: 读取 rag_runtime.json，确认 role == cli_ephemeral
    GUI->>Eph: Loopback + 独立控制凭证 POST /v1/internal/handoff (携带目标 instance_id)
    Eph->>Eph: 关闭准入 → 排空在途请求与 IngestWorker → 刷盘 recalls/audit → 核对后删除 rag_runtime.json
    Eph->>OL: 释放 owner.lock 并退出进程
    GUI->>OL: 获取 owner.lock
    GUI->>GUI: 从已提交 SQLite 构造全新 RagManager，绑定端口并发布 role=gui_resident
    GUI->>SL: 释放 startup.lock（期间并发 CLI 等待后重读新发现文件）
```

**关键安全约束**：
- 控制交接端点（`POST /v1/internal/handoff`）仅接受 loopback 请求、要求独立本地控制凭证（与普通 Agent 写密钥隔离），且必须精确匹配当前运行中的 `instance_id`。
- 若交接等待超时，保持现有持有者权威性，绝不允许双进程同时写同一套库。

---

### 4.2 解除模型初始化与端口准入耦合（消除 `473.5 ms` 启动阻塞）

1. **拆分轻量核心与异步模型服务**：
   - 将 `RagManager::new` 拆为轻量注册表/配置初始化（毫秒级）与独立 `ModelService`。
   - `/v1/health` 读取**无锁/原子 readiness 快照**（暴露 `embed_state`、`rerank_state`：`unavailable | available | loading | loaded | failed`），不再争夺模型加载/推理期间持有的同一把 `Mutex`。
   - 可选 LAN/TLS 初始化与历史 spool 恢复移出 loopback 监听就绪关键路径；先完成本地监听、鉴权/nonce 批处理与异步入库准入就绪并发布 `rag_runtime.json`（子进程启动到 `/v1/health` `200` 目标 **`< 60–80 ms`**，较 `473.5 ms` 节省 **`> 400 ms`**）。
2. **异步入库 `202 Accepted` 零库打开**：
   - `POST /v1/rag/ingest` 改为仅凭内存/只读注册表校验所有条目的格式、平台绑定与 `PERM_CREATE`，按目标 `library_id` 分组锁定后直接持久化作业并入队返回 `202`，**把 `get_runtime()`（打开 SQLite + 构建 `BaseSnapshot`）与等待 Embedding 全部推迟到 `IngestWorker` 后台执行**。
   - `sync = true` 仍保持原有同步完成语义。
3. **预热期混合查询（Single-Flight + 向量空间强一致）**：
   - 若 `hybrid` 查询在 Embedding 尚在预热时到达，所有并发查询合并加入同一代模型加载的 single-flight 等待；就绪后对目标库执行单飞快照初始化（消除多并发首查重复建快照）并直接完成原查询。
   - 若超过等待上限，返回可重试 `503 MODEL_WARMING` + `Retry-After`；严格区分“正在预热”“配置为纯词法降级”与“真实加载失败”，在快照创建、查询与写入链路锁定 `(model_generation, embed_space)`，杜绝临时降级词法向量混入 ONNX 语义空间。

---

### 4.3 彻底斩断冷/热 ONNX 与 HTTP 冗余开销

1. **Reranker 分词器与会话双重懒加载 + 独立锁（立竿见影的冷启动大头）**：
   - 当前 `OnnxRagModels::reload_models` 会无条件解析 **17.10 MB** `bge-reranker-base/tokenizer.json`，拖慢 `--rerank off` 与每次守护进程启动。
   - 改为：**仅探测磁盘文件可用性**，Reranker 分词器与 ONNX 会话均推迟至首次需要重排时按单飞懒加载；Embedding 与 Reranker 拆分为两把完全独立的锁，互不阻塞。
   - **差异化预热策略**：
     - `gui_resident`：Embedding 就绪后，低优先级后台预热 Reranker，消灭 GUI 常驻下首次重排的 `~370 ms` 卡顿。
     - `cli_ephemeral`：保持按需加载，避免仅执行 `rag ingest` 的短生命周期会话白加载 `266.4 MB` Reranker 权重。
2. **消除 CLI 热路径的双次 HTTP 往返（带防误写安全保护）**：
   - 读取 `rag_runtime.json` 并完成 `< 0.1 ms` Win32 PID 存活校验后，验证确为规范 loopback 地址，禁用代理与重定向，直接发送带签名的业务请求并附带 **`X-AM-Instance-Id`**（纳入 `AM1` 签名体）。
   - 服务端在**路由分发前**校验 `X-AM-Instance-Id` 并在响应头回显实际 `instance_id`（杜绝先执行写操作再在响应端发现打错进程）。
   - 仅在明确的连接拒绝或分发前 `INSTANCE_MISMATCH` 时重读发现文件并换新 nonce 重试一次；发送后超时等不确定态通过 `job_id` / `client_op_id` 对账而不盲目重放。`rag status` 与旧版发现文件继续走 `/v1/health`。
3. **P2 深度 ONNX 与推理微调（先埋点，后数据门控启用）**：
   - 先在 Rust 侧补齐分阶段计时 span（注册表初始化、模型发现、DLL 探测/加载、分词器读/解析/建表、会话创建、库打开/快照、重嵌行数），精确归因 `~348 ms` 残余冷启动开销。
   - **ORT DLL 懒探测不二次加载**：按优先级边搜边探，首个兼容 DLL 即停，并保留 `LoadLibraryW` 模块句柄直至 `ort::init_from` 提交成功，避免先 `FreeLibrary` 再重加载。
   - **二进制分词器缓存（按 span 实测决定）**：将构建好的 `HfTokenizer` 表与规范化配置按 `tokenizer.json` 内容哈希 + schema 版本号原子缓存为二进制文件，校验不匹配或损坏自动回退 JSON 重建，并用中英混排/截断单测确保 token ID 与 mask 100% 一致。
   - **Reranker 热推理优化**：复用共享 query 分词结果（保持 pair 截断规则一致）；记录真实长度/padding 长度后，仅在“拆分后省下的 padding 计算 > 额外一次 ORT 调用开销”时对异构 batch 拆批；在 `rag_eval` 严格门禁（**R@1 ≥ 96.8%、R@3/R@5 = 100%、OOD 拒识 4/4**，含过滤后无命中与 top-hit 回退路径）下影子测试窄范围 `rerank=auto` 扩展。

---

### 4.4 Windows Job Object 分层策略与配置项

严格遵循“绝不绕过 OS 安全/沙箱边界”原则，按运行环境自然分层：
1. **已有合法守护进程（`gui_resident` / `cli_manual` / `cli_ephemeral`）**：直接复用（`~55–66 ms`）。
2. **无守护进程 + 普通终端（PowerShell / Codex / dsh / 允许脱壳的 Job Object）**：对读写/查询类本地数据命令（`rag status` 保持被动不拉起），在 `startup.lock` 下通过 `CREATE_BREAKAWAY_FROM_JOB | DETACHED_PROCESS | CREATE_NO_WINDOW` 自动拉起 `cli_ephemeral`（默认 10 分钟空闲自动排空退出）。
3. **无守护进程 + 严格 Job Object（`KILL_ON_JOB_CLOSE` 且拒绝脱壳，如 Antigravity `run_command`）**：捕获 `ERROR_ACCESS_DENIED` 后跳过本次一切后台子进程尝试，复查是否已有 GUI/手动守护进程，否则获取本地独占所有权后单批同步落盘完成（0 报错、0 丢数）。
4. **全环境热响应推荐配套**：支持桌面独立启动的 `agent-manage-gui.exe` **关闭时最小化到系统托盘**（右键菜单可“显示主窗口 / 彻底退出”），让严格沙箱内的智能体也能稳定复用 `gui_resident` 热内存守护进程。

**`setting.yml` 新增高级配置项**：
```yaml
# CLI 冷启动无守护进程时是否自动拉起临时后台守护进程（需环境允许脱壳）
rag_cli_auto_daemon: true

# CLI 临时守护进程空闲自动退出秒数（默认 600 秒 = 10 分钟；仅作用于 cli_ephemeral）
rag_cli_idle_timeout_secs: 600
```

---

## 5. 分阶段实施路线图（P0 → P1 → P2）

| 阶段 | 改造项与核心文件 | 复杂度 / 风险 | 预期收益（按场景独立计，不重复叠加） |
| :--- | :--- | :---: | :--- |
| **P0** | **所有权、安全恢复、统一准入闸门与持久化异步作业**<br>`server.rs`、`manager.rs`、`db.rs`、`engine.rs` | 高 / 高 | 消除双脑分裂、建库误删、交接/空闲退出丢任务与状态截断，是自动拉起的前置安全底线 |
| **P1-A** | **轻量化准入、Reranker 双重懒加载与单飞快照**<br>`server.rs`、`manager.rs`、`onnx.rs`、`engine.rs` | 中高 / 中 | • `rag serve` 启动到 `/v1/health` 200：**`473.5 ms` → `< 60–80 ms`**（省 `> 400 ms`）<br>• 离线 `--rerank off` 彻底移除 17.1 MB 分词器解析<br>• 并发首查只建 1 次会话与 1 次库快照 |
| **P1-B** | **CLI 自动拉起（10 分钟空闲退出）、GUI 优雅交接、直连签名 `X-AM-Instance-Id` 与 `setting.yml`**<br>`server.rs`、`settings.rs`、`cli/src/main.rs`、`ffi.rs`、`ui/src/main.cpp` | 中 / 中 | • 非受限终端后续 10 分钟查询/写入稳定 **`~55–66 ms`**（较冷启省 **`392–765 ms`**）<br>• 消除 1 次冗余 `/v1/health` 往返<br>• GUI 启动无缝接管 `cli_ephemeral`，0 缓存分裂 |
| **P1-C** | **独立模型锁 + `gui_resident` 后台预热 Reranker（+ 可选 GUI 系统托盘常驻）**<br>`onnx.rs`、`manager.rs`、`server.rs`、`ui/` | 中 / 中 | • GUI 常驻下首次重排省去 **`~370 ms`** 冷加载<br>• 托盘常驻可让严格 Job Object 沙箱全天候享 `~60 ms` 热响应 |
| **P2** | **Rust 阶段埋点、ORT DLL 首命中缓存、二进制分词器缓存、异构拆批与受控 `rerank=auto` 扩展**<br>`onnx.rs`、`engine.rs`、`settings.rs` | 中 / 质量敏感 | • 精准打掉残余冷启毫秒数<br>• 异构 batch 重排与新合格 skip 案例最高再省 **`~129 ms`**（严格质量门控） |

---

## 6. 验收与回归测试矩阵

所有发布均以两个核心北极星指标为准：**（1）启动至已鉴权异步 `202` 接受耗时**、**（2）首次正确混合语义查询完成耗时**（防止快速 `/v1/health` 掩盖延后阻塞）。

1. **P0 并发与崩溃压测**：
   - 并发启动 5 个 CLI + 1 个 GUI：断言全程仅存在 1 个 `owner.lock` 持有者与 1 份一致的 `rag_runtime.json`。
   - 预设端口 `17654` 被外部进程占用：验证仍能安全回退动态端口且不破坏单 Owner 约束。
   - 建库并发普通打开注册表：验证新建中的库绝不被误删，bindings 与 `ready` 原子可见。
   - 投递耗时 `> 5s` 的批量异步作业期间触发空闲退出与 GUI 交接：验证完整排空、终态 `ingest-status` 可查、0 丢数、0 重复写入。
2. **P1 冷热启动与环境矩阵**：
   - 对比记录：冷离线（`off`/`auto`/`on`）、自动拉起首次调用（子进程到 `200` / 签名 `202` / 首次查询完成）、热守护进程后续调用、严格 Job Object 降级、GUI 接管耗时与内存占用。
   - 验证 `X-AM-Instance-Id` 错误实例在写操作分发前被拦截（不产生副作用），且重试一次命中新守护进程。
3. **P2 检索质量零回归门禁（`rag_eval`）**：
   - 分词器二进制缓存与 JSON 路径逐 token 100% 一致性测试（中文、英文、混合脚本、长文截断）。
   - `cargo run --release --example rag_eval` 必须维持：**R@1 ≥ 96.8%、R@3 = 100%、R@5 = 100%、MRR@5 ≥ 0.984、OOD 拒识 4/4（100%）、Supersede 3/3、One-hop 2/2**。

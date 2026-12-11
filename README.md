<div align="center">
  <img src="ui/assets/app_icon.svg" alt="SynapseDock Logo" width="112" height="112" />
  <h1>SynapseDock</h1>
  <p><strong>本地多智能体统一管理与高性能双 ONNX RAG 记忆中枢</strong></p>
  <p>
    <img src="https://img.shields.io/badge/Core-Rust-orange?style=flat-square&logo=rust" alt="Rust" />
    <img src="https://img.shields.io/badge/Desktop%20UI-C%2B%2B20%20%2B%20Qt6%20QML-41CD52?style=flat-square&logo=qt" alt="Qt6 QML" />
    <img src="https://img.shields.io/badge/RAG-SQLite%20WAL%20%2B%20Dual%20ONNX-3B82F6?style=flat-square" alt="Dual ONNX RAG" />
    <img src="https://img.shields.io/badge/SIMD-AVX2%20%2B%20FMA-6366F1?style=flat-square" alt="AVX2 FMA" />
    <img src="https://img.shields.io/badge/Platform-Windows%20x64-0078D6?style=flat-square" alt="Windows x64" />
  </p>
</div>

**SynapseDock（突触坞）** 是一款面向多智能体协同开发的本地桌面中枢软件。内核采用 **Rust** 编写（导出 `cdylib` 供桌面壳通过 C FFI 调用，同时提供独立高性能 CLI），外层采用 **C++20 + Qt 6 QML** 打造支持实时光学折射的**液态玻璃（Liquid Glass）**现代交互界面，将多平台的 **Skill 技能、系统提示词与人设注入、额度与 Token 分析、以及跨会话双库 RAG 记忆系统** 融于一体。

<div align="center">
  <img src="docs/media/hero_liquid_glass.png" alt="SynapseDock 高级视效：绯樱粉 + 棱镜折射 + 无边框液态玻璃" width="100%" />
  <sub><em>高级视效预览：绯樱粉（Rose）主题色 · 棱镜折射（Prism）背景 · 无边框圆角窗口 · 实时光学液态玻璃材质</em></sub>
</div>

> 本文所有预览图与动图均在独立脱敏演示环境中采集，保留三大平台官方图标以便直观辨识，不含任何个人路径、真实凭据或私有数据。

---

## 功能特性与交互展示

### 1. 多平台自动发现与全读写管理
自动扫描并接管本机已安装的智能体平台，基于 `PlatformAdapter` trait 抽象，便于后续持续扩展更多 CLI / IDE 智能体。当前 **Antigravity、Codex、dsh** 三大平台均已开放完整读写能力：

| 平台 | 配置与 Skill 目录 | 系统提示词目标（支持自定义路径） | 只读安全保护 | 读写状态 |
| :--- | :--- | :--- | :--- | :---: |
| **Antigravity（反重力）** | `~/.gemini/config/skills` | `~/.gemini/config/GEMINI.md` | 插件与反重力内置目录只读 | 完整读写 |
| **Codex** | `~/.codex/skills` | `~/.codex/AGENTS.md` | `.system/` 内置技能只读 | 完整读写 |
| **dsh** | `~/.dsh/skills` | `~/.dsh/prompt-inject.md` | 独立收容库与基线备份 | 完整读写 |

---

### 2. Skill 技能全生命周期管理
- **无损收容库启停与顺滑位移动画**：停用 Skill 时自动安全移至平台独立收容目录，再次启用原样迁回；点击开关后呈现滑块过渡、状态灯熄灭/点亮、卡片平滑重排及悬浮液态玻璃提示条。
- **跨平台引入与平台限制正则扫描**：一键勾选浏览其他平台的 Skill；若检测到特定平台硬依赖（如私有路径或专有工具），启用前主动弹窗提示风险。
- **Markdown 富文本 / 源码双视图 + Token 估算**：实时标注每个 Skill 的 Token 估算值，支持文件夹与 `.zip` 一键导入导出。
- **自带全平台配套技能**：内置 `rag-memory-kb`（本地记忆查询/批量异步写入）与 `agent-manage-cli`（CLI 协作管理），任意平台均可一键启停。

<div align="center">
  <img src="docs/media/demo_skill_toggle.gif" alt="Skill 开关平滑过渡、卡片重排与液态玻璃 Toast 动效演示" width="100%" />
  <sub><em>实时动效：停用 Skill 时开关平滑划动、卡片顺滑移至收容区底部并弹出液态玻璃 Toast；重新启用时平滑回弹归位</em></sub>
</div>

<details>
<summary>查看经典曜石蓝主题下的 Skill 技能管理静态视图</summary>
<br />
<img src="docs/media/skills_classic.png" alt="经典曜石蓝主题 Skill 管理" width="100%" />
</details>

---

### 3. 系统提示词基线保护与可视化人设 Diff 注入
- **不可删原版基线 + 批量快照管理**：首次写入自动留存受保护的原版基线，支持随时手动快照、一键回滚以及勾选批量删除历史快照（基线强制锁定不可删）。
- **结构化人设卡**：人设名称与简介仅用于卡片管理（绝不污染提示词），支持独立设置「模型名字/称呼」、基本人设、语气风格、回复规则与约束，支持一键复制与导入/导出。
- **可视化插入锚点 + 左右双栏 Diff 二次确认**：点击定位按钮叠加背景虚化毛玻璃子界面，通过绿色箭头虚线直观选择插入行；保存或调整前展示 **左侧（修改前·绿框） vs 右侧（修改后·黄框）** 双栏 Diff，二次确认后原子落盘；删除生效中人设卡时二次确认并自动恢复原版基线。

<div align="center">
  <img src="docs/media/demo_persona_diff.gif" alt="人设注入可视化锚点定位与左右双栏 Diff 二次确认动画" width="100%" />
  <sub><em>交互流程：点击调整位置 → 毛玻璃层预览现有绿框槽位 → 点击新插入行移动绿色箭头虚线 → 滑入左右双栏 Diff 二次确认</em></sub>
</div>

| 提示词基线与人设卡工作台 | 双栏 Diff 静态细节对照（左侧绿框 vs 右侧黄框） |
| :---: | :---: |
| ![提示词与人设工作台](docs/media/prompt_persona.png) | ![双栏 Diff 静态细节](docs/media/persona_diff.png) |

---

### 4. 实时额度监测与上下文 Token 可视化
- 左侧平台栏实时呈现各平台额度状态与余量进度条。
- 统计页严格按当前选中平台隔离展示：**模型最大上下文 Token 占比饼图**、**系统提示词内部构成条（原版规则 vs 注入人设）** 以及 **已启用 Skill Token 占用（支持饼图 ↔ 柱形图平滑动效切换）**。

<div align="center">
  <img src="docs/media/demo_quota_charts.gif" alt="额度与上下文 Token 统计图入场动画及饼图/柱形图平滑切换" width="100%" />
  <sub><em>动态统计演示：切入统计页自动播放扇区入场动画，一键平滑切换 Skill Token 饼图与柱形图</em></sub>
</div>

---

### 5. 本地双库高性能 RAG 记忆中枢（Tips + Notes）
- **双库分权治理**：**Tips 事实线索库**（项目路径、主机、构建命令、排障事实）与 **Notes 用户画像库**（偏好、习惯、跨会话长期记忆）分库独立权重，同平台同类库单活约束，可按平台细粒度授权（只读 / 仅新增 / 禁止批量等）。
- **混合检索 + 一跳联想 + 双 ONNX 精排**：融合 BM25 + AVX2/FMA 量化 IVF 聚类（MiniBatch K-Means 增量维护与阈值全量重建）+ 簇间一跳联想 + 双 ONNX 模型（`bge-small-zh-v1.5` 23MB + `bge-reranker-base` 266MB，在 GUI 按需一键下载，不打包进发行包；无模型自动词法降级）。
- **批量异步秒返 + 自动守护与托盘常驻**：`rag ingest` 单次批量投递多节点约 `61 ms` 立刻返回 `202 Accepted`（后台异步去重、覆写与建索引，绝不阻塞 Agent 回答）；无 GUI 时 CLI 首次冷启动自动拉起 10 分钟空闲退出的临时守护进程，打开 GUI 时经 OS 内核双锁（`startup.lock` / `owner.lock`）平滑接管为托盘常驻引擎。
- **可视化治理与局域网安全**：支持分页浏览节点、修改修订历史、命中有效性统计（仅人工可见）、实时检索测试台与 **2D PCA 向量聚类可视化**；默认仅监听 `127.0.0.1`，可选开启局域网远端调用并强制 **Ed25519 签名 + CIDR 白名单 + Group-Commit 防重放 Nonce + 令牌桶限流 + 审计日志**。
- 完整架构与调优方案详见 [RAG_README.md](RAG_README.md) 与 [RAG_COLD_WARM_OPTIMIZATION_PLAN.md](RAG_COLD_WARM_OPTIMIZATION_PLAN.md)。

<div align="center">
  <img src="docs/media/rag_hub.png" alt="RAG 双库管理中心与按需双 ONNX 模型下载" width="100%" />
  <sub><em>RAG 知识库总览：常驻引擎状态、双 ONNX 模型按需下载入口、Tips 事实库与 Notes 画像库平台授权一览</em></sub>
</div>

| 分页节点详情、修订历史与命中有效性反馈 | 2D PCA 降维向量聚类与一跳联想分布图 |
| :---: | :---: |
| ![RAG 节点详情](docs/media/rag_nodes_detail.png) | ![RAG 2D PCA 聚类可视化](docs/media/rag_cluster_pca.png) |

---

### 6. 个性化与高级视效（Liquid Glass）
- **7 套主题色平滑过渡**：曜石蓝 / 极光紫 / 冰川青 / 翡翠绿 / **绯樱粉** / 琥珀橙 / 钛金灰，按钮、选中高亮、开关与指示条全界面联动过渡。
- **5 套动态场景背景 + 深浅色模式**：流光几何 / 液态丝绸 / **棱镜折射** / 星穹微光 / 极简雾面，随切换平台与工作区呈现细腻视差与动效变化。
- **无边框圆角与实时光学液态玻璃**：一键去除系统原生标题栏边框、启用内置窗口控制与圆角裁切，并通过自定义片元着色器（`ui/shaders/liquid_lens.frag`）呈现真实的玻璃边缘折射与高光质感。

---

## 架构概览

```mermaid
flowchart LR
    UI["C++20 / Qt6 QML 桌面壳\n(液态玻璃着色器 / 托盘常驻 / Diff & PCA 可视化)"]
    CLI["Rust CLI\n(agent-manage.exe)"]
    CORE["Rust 内核 (agent_manage_core)\n平台发现 · Skill 收容 · Prompt/Persona · Token/Quota"]
    RAG["本地 RAG HTTP 引擎\nSQLite WAL · Base+Delta RCU · MiniBatch IVF · Dual-ONNX · Async Ingest"]
    AGENTS["Antigravity · Codex · dsh\n(及后续扩展智能体平台)"]

    UI -->|C FFI JSON| CORE
    CLI -->|直连 / 自动守护 HTTP| RAG
    CLI --> CORE
    CORE --> RAG
    CORE <-->|Skills / Prompt / Quota| AGENTS
    AGENTS -->|rag-memory-kb / agent-manage-cli| CLI
```

---

## 高性能 RAG 实测数据与对比

> 以下全部为本机 Windows x64 Release 真实压测数据（16 逻辑线程 CPU · **AVX2 + FMA** 启用 · ONNX Runtime `1.31.0` · 真实量化双 ONNX 模型 `bge-small-zh-v1.5` + `bge-reranker-base`），基准源码已开源在 [rag_bench.rs](crates/core/examples/rag_bench.rs) 与 [rag_eval.rs](crates/core/examples/rag_eval.rs)，支持一键复现。

### 1. 系统级算子与引擎优化前后对比（1,000 / 10,000 / 50,000 条规模）

| 压测维度 | 优化前基线 | 优化后实测 | 提升幅度 |
| :--- | ---: | ---: | :---: |
| **原子批量写入 `batch_mutate`（200 ops）** | `13,437.4 ms`（14.9 ops/s） | **`138.4 ms`（1,445.3 ops/s）** | **97.1×** |
| **单条精确去重 `Skip`（1k 底库）** | `70.82 ms` | **`0.09 ms`** | **787×** |
| **单条写入 `add_memory`（1k 底库）** | `79.02 ms` | **`1.16 ms`** | **68.1×** |
| **单条 `fact_key` 时序覆写 `Supersede`** | `80.40 ms` | **`1.55 ms`** | **51.9×** |
| **GUI 分页列表（50 条/页，`N = 50,000`）** | `849.55 ms` | **`1.13 ms`** | **752×** |
| **HTTP + Ed25519 + Nonce + Audit（4T, 10k）** | `147.2 QPS`（P95 `72.35 ms`） | **`977.8 QPS`（P50 `2.83 ms` / P95 `3.55 ms`）** | **6.64× 吞吐 / 20.4× P95** |
| **8 线程 RCU 并发混合检索（1k / 10k / 50k）** | `28,664 / 9,287 / 1,760 QPS` | **`37,744 / 9,927 / 1,790 QPS`** | **+31.7%（1k）** |
| **全量 KMeans + 一跳边重建（50k / 50万边）** | `58.89 s` | **`14.47 s`** | **4.07×** |
| **真实双 ONNX E2E 10k（`Rerank=ON`）** | `667.62 ms` | **`204.64 ms`** | **3.26×** |
| **真实双 ONNX E2E 10k（`Rerank=AUTO` 快路径）** | `675.13 ms` | **`0.80 ms`** | **844×** |

### 2. 检索质量消融评测（275 文档 × 35 标注查询：含高混淆干扰、语义改写、时序覆写与 OOD 负样本）

| 检索模式 | Recall@1 | Recall@3 | Recall@5 | MRR@5 | nDCG@5 | 时序覆写 | 一跳联想 | OOD 拒识 | P50 耗时 |
| :--- | ---: | ---: | ---: | ---: | ---: | :---: | :---: | :---: | ---: |
| **纯词法降级（无 ONNX）** | 90.3% | 90.3% | 90.3% | 0.903 | 0.903 | 3/3 | — | 0/4 | `0.05 ms` |
| **真实 Embed + BM25（`Rerank=OFF`）** | **100.0%** | **100.0%** | **100.0%** | **1.000** | **1.000** | 3/3 | — | 0/4 | `2.31 ms` |
| **真实双 ONNX（`Rerank=AUTO`，默认）** | **96.8%** | **100.0%** | **100.0%** | **0.984** | **0.988** | **3/3** | **2/2** | **4/4** | `222.98 ms`* |
| **真实双 ONNX（`Rerank=ON`）** | 96.8% | 100.0% | 100.0% | 0.984 | 0.988 | 3/3 | 2/2 | **4/4** | `235.84 ms` |

> *注：`Rerank=AUTO` 对含唯一精确标识（如路径/文件名/IP）的查询自动走快路径跳过重排（`~0.8–2 ms` 内直接 Top-1 命中），对开放语义与易混淆查询启用交叉编码器精排，兼顾 **4/4 OOD 域外拒识** 与极速响应。

### 3. CLI 冷启动 vs 常驻守护进程热启动实测（`dist/agent-manage.exe`，双 ONNX 开启）

| 端到端链路（含 Windows 进程创建 `~51 ms`） | 冷启动（守护进程关闭） | 热启动（常驻守护进程已预热） | 冷 → 热加速 |
| :--- | :--- | :--- | :---: |
| **批量 6 条混合 `rag ingest`**（`tips` + `notes`） | 均值 `215.3 ms`（本地同步落盘） | **均值 `61.5 ms`**（`202 Accepted` 秒返；后台落盘 `18.8 ms`） | **3.50×** |
| **混合语义检索 `rag query`（`rerank=auto`）** | CLI `753.4 ms`（引擎 `659.7 ms`） | **CLI `173.5 ms`（引擎 `111.9 ms`）** | **4.34×（引擎 5.89×）** |
| **快速语义检索 `rag query`（`rerank=off`）** | CLI `193.3 ms`（引擎 `107.2 ms`） | **CLI `64.9 ms`（引擎 `2.4 ms`）** | **2.98×（引擎 44.7×）** |

---

## 快速开始

### 方式一：下载 Release 预编译包（推荐）
1. 前往 [Releases](https://github.com/Mrapple051108/SynapseDock/releases) 下载 `SynapseDock-v0.1.0-windows-x64.zip` 并解压到任意目录。
2. 双击运行 `agent-manage-gui.exe` 启动桌面端（关闭窗口默认最小化至系统托盘保持 RAG 引擎热响应，托盘右键可彻底退出）。
3. 点击左下角 **个性化** 可一键切换 **绯樱粉 + 棱镜折射 + 液态玻璃无边框** 等高级视效。
4. 如需启用本地双 ONNX 语义检索与精排，进入 **RAG 知识库** 点击 **下载 Embedding** 与 **下载 Reranker** 按需自动拉取（发行包不内置模型权重以保持轻量）。

### 方式二：CLI 常用命令
```powershell
# 查看已发现平台及读写状态
.\agent-manage.exe platform list --json

# 列出某平台的 Skill（含跨平台视图）
.\agent-manage.exe skill list --platform antigravity --include-other --json

# 检索本地 RAG 事实库 / 偏好库（支持 hybrid / hard_match 及自定义排序）
.\agent-manage.exe rag query "项目构建脚本与端口约定" --lib tips --platform antigravity --json

# 批量异步写入多条记忆节点（202 秒返，后台自动去重、覆写与建索引）
'[{"lib":"tips","content":"构建脚本位于根目录 build.ps1","fact_key":"infra:build:script"}]' | .\agent-manage.exe rag ingest --platform antigravity --json
```

---

## 从源码构建与复现基准测试（Windows x64）

### 环境依赖
- Rust Stable 工具链（Cargo）
- Visual Studio Build Tools（MSVC x64）
- Qt 6.x（需包含 `Quick`、`QuickControls2`、`ShaderTools`、`Widgets`）与 CMake / Ninja

### 编译、测试与基准复现
```powershell
# 运行全套 77 项单元测试
cargo test --workspace

# 复现多规模压力测试（1k / 10k / 50k + HTTP/Ed25519 + 双 ONNX）
cargo run --release -p agent_manage_core --example rag_bench

# 复现 4 模式检索质量消融评测（275 文档 × 35 标注查询）
cargo run --release -p agent_manage_core --example rag_eval

# 一键构建 Release（Rust DLL/CLI + Qt6 QML GUI + windeployqt 打包至 dist/）
.\build.ps1
```

---

## License

详见仓库根目录 [LICENSE](LICENSE)。

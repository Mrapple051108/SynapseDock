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

**SynapseDock（突触坞）** 是一款专为多智能体协同开发打造的本地桌面中枢软件。内核以 **Rust** 实现（导出 `cdylib` 供桌面壳通过 C FFI 调用，并提供独立高性能 CLI），外层以 **C++20 + Qt 6 QML** 打造支持实时着色器光学折射的**液态玻璃（Liquid Glass）**现代桌面界面。它将分散在多平台的 **Skill 技能、系统提示词与人设注入、额度与上下文 Token 分析、以及本地双库跨会话 RAG 记忆系统** 汇聚于单一可控入口。

<div align="center">
  <img src="docs/screenshots/05_liquid_glass_rose.png" alt="SynapseDock 高级视效：绯樱粉 + 棱镜折射 + 无边框液态玻璃" width="100%" />
  <sub><em>高级视效预览：绯樱粉（Rose）主题色 · 棱镜折射（Prism）背景 · 无边框圆角窗口 · 实时光学液态玻璃材质</em></sub>
</div>

---

## 核心功能与亮点

### 1. 多平台自动发现与全读写管理
- 自动发现并完整接管本地已安装的 **Antigravity**（`~/.gemini`）、**Codex**（`~/.codex`）与 **dsh**（`~/.dsh`），三大平台均已开放完整读写能力。
- 基于 `PlatformAdapter` trait 解耦平台路径与只读边界，后续可扩展适配更多 CLI / IDE 智能体。

### 2. Skill 技能全生命周期管理
- **无损收容库启停**：停用技能自动移至对应平台的独立收容目录，再次启用原样恢复；系统内置/插件目录（如 Codex `.system/`、反重力内置技能）保持只读隔离。
- **跨平台流转 + 正则平台限制扫描**：支持一键勾选查看并引入其他平台的 Skill，扫描出特定平台硬依赖（如路径、专有工具）时在启用前主动弹窗风险提示。
- **Markdown 富文本 / 源码双视图 + Token 估算**：实时展示每个 Skill 的估算 Token 数，支持文件夹与 `.zip` 导入导出。
- **内置全平台配套技能**：自带 `rag-memory-kb`（本地记忆查询与批量异步写入）与 `agent-manage-cli`（CLI 管理协作），可在所有平台一键启停。

### 3. 系统提示词安全防护与可视化人设 Diff 注入
- **不可删除的原版基线 + 批量快照管理**：首次写入自动留存受保护的原版基线备份，支持随时创建快照、一键恢复以及多选批量删除快照（基线强制保护）。
- **结构化人设卡**：支持自定义人设名称与简介（仅用于管理展示，不污染提示词）、可选「模型名字/称呼」、基本人设、语气风格、回复规则与边界禁忌；支持一键复制与导入/导出。
- **可视化锚点选择 + 左右双栏 Diff 二次确认**：点击定位按钮叠加背景虚化毛玻璃子界面，通过绿色箭头虚线直观选择插入行；确认前进入**左（修改前·绿框） / 右（修改后·黄框）**双栏 Diff 对比，二次确认后原子落盘；删除生效中人设卡时自动二次确认并回滚基线。

### 4. 实时额度监测与上下文 Token 可视化
- 左侧平台栏实时呈现各平台额度余量与状态徽章。
- 统计页按当前平台隔离展示：**模型最大上下文 Token 占用饼图**、**系统提示词内部构成条（原版规则 vs 注入人设）** 以及 **已启用 Skill Token 分布（支持饼图 / 柱形图平滑动画切换）**。

### 5. 高性能本地双库 RAG 记忆中枢（Tips + Notes）
- **双库分权分治**：**Tips 事实线索库**（路径、主机、构建命令、排障事实）与 **Notes 用户画像库**（偏好、审美、协作习惯与跨会话事件）独立权重与策略，同平台同类库单活约束，支持按平台细粒度配置只读 / 仅新增 / 禁止批量等权限。
- **混合召回 + 精排 + 一跳联想**：融合 BM25 + AVX2/FMA 量化向量 IVF（MiniBatch K-Means 增量更新与阈值全量重建）+ 簇间一跳联想 + 双 ONNX 模型（`bge-small-zh-v1.5` 23MB + `bge-reranker-base` 266MB，按需在界面下载、不打包进发行包；无模型自动词法降级）。
- **批量异步秒返 + 冷热守护进程生命周期**：支持 `rag ingest` 单次提交多条混合节点并在 `~61ms` 返回 `202 Accepted`（绝不阻塞 Agent 对话）；CLI 首次冷启动自动拉起 10 分钟空闲退出的临时守护进程，GUI 打开时通过 `startup.lock` / `owner.lock` OS 内核双锁与内部交接端点平滑接管权威所有权，关闭窗口默认驻留托盘保持热响应。
- **可观测与局域网安全治理**：GUI 内置库详情页、分页节点浏览器、修改修订历史、命中率与有效性反馈统计、实时检索测试台与 **2D PCA 聚类分布可视化**；默认仅监听 `127.0.0.1`，可选开启局域网远程访问并强制 **Ed25519 签名 + CIDR 白名单 + Group-Commit 防重放 Nonce + 令牌桶限流 + 审计日志**。
- 深度设计文档见 [RAG_README.md](RAG_README.md) 与 [RAG_COLD_WARM_OPTIMIZATION_PLAN.md](RAG_COLD_WARM_OPTIMIZATION_PLAN.md)。

### 6. 个性化与高级视效（Liquid Glass）
- 7 套主题色预设（曜石蓝 / 极光紫 / 冰川青 / 翡翠绿 / **绯樱粉** / 琥珀橙 / 钛金灰）全界面平滑过渡。
- 深浅色模式 + 5 套动态场景背景（流光几何 / 液态丝绸 / **棱镜折射** / 星穹微光 / 极简雾面）。
- 一键开启**高级视效**：去除系统原生边框、内置标题栏窗口控制、圆角窗口裁切与基于自定义着色器（`liquid_lens.frag`）的实时光学液态玻璃折射材质。

---

## 界面全景展示

> 以下截图均在独立脱敏演示沙盒中采集，不含任何个人隐私路径、真实凭据或私有数据。

### 人设注入：可视化锚点选择 + 左右双栏 Diff 二次确认
| 1. 可视化选择插入位置（绿框原位置 + 可拖动绿色虚线箭头） | 2. 修改前/后双栏 Diff 对比确认（左侧绿框 vs 右侧黄框） |
| :---: | :---: |
| ![可视化锚点选择](docs/screenshots/06_persona_anchor.png) | ![双栏 Diff 确认](docs/screenshots/07_persona_diff.png) |

### 多平台 Skill 管理与系统提示词工作台（经典曜石蓝主题）
| Skill 技能管理（Token 估算 / 富文本渲染 / 跨平台启停） | 系统提示词基线保护与人设卡列表 |
| :---: | :---: |
| ![Skill 技能管理](docs/screenshots/01_skills.png) | ![提示词与人设管理](docs/screenshots/02_prompt_persona.png) |

### 额度与上下文 Token 统计 · RAG 双库总览
| 平台额度、最大上下文占用与 Skill Token 分布 | RAG 双库管理与双 ONNX 按需下载 |
| :---: | :---: |
| ![额度与上下文统计](docs/screenshots/03_quota_analytics.png) | ![RAG 知识库中心](docs/screenshots/04_rag_hub.png) |

### RAG 知识库深度治理（节点详情与修订历史 · 2D PCA 聚类可视化）
| 分页节点详情、来源追踪、命中有效性反馈与修订历史 | 2D PCA 降维向量聚类与一跳联想分布图 |
| :---: | :---: |
| ![RAG 节点详情](docs/screenshots/08_rag_detail_cluster.png) | ![RAG 2D PCA 聚类可视化](docs/screenshots/09_rag_cluster_pca.png) |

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

> 以下全部为本机 Windows x64 Release 真实压测数据（16 逻辑线程 CPU · **AVX2 + FMA** 启用 · ONNX Runtime `1.31.0` · 真实量化双 ONNX 模型 `bge-small-zh-v1.5` + `bge-reranker-base`），基准源码已开源在 [rag_bench.rs](crates/core/examples/rag_bench.rs) 与 [rag_eval.rs](crates/core/examples/rag_eval.rs)，可一键复现。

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
3. 进入 **个性化**（左下角）即可一键切换 **绯樱粉 + 棱镜折射 + 液态玻璃无边框** 等高级视效。
4. 如需开启本地双 ONNX 语义检索与精排，进入 **RAG 知识库** 点击 **下载 Embedding** 与 **下载 Reranker** 按需自动拉取（发行包不内置模型权重以保持轻量）。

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

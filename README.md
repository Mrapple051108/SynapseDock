<div align="center">
  <img src="ui/assets/app_icon.svg" alt="SynapseDock Logo" width="112" height="112" />
  <h1>SynapseDock</h1>
  <p><strong>本地多智能体统一管理与高性能双 ONNX RAG 记忆中枢</strong></p>
  <p>
    <img src="https://img.shields.io/badge/Core-Rust-orange?style=flat-square&logo=rust" alt="Rust" />
    <img src="https://img.shields.io/badge/Desktop%20UI-C%2B%2B20%20%2B%20Qt6%20QML-41CD52?style=flat-square&logo=qt" alt="Qt6 QML" />
    <img src="https://img.shields.io/badge/RAG-SQLite%20WAL%20%2B%20Dual%20ONNX-3B82F6?style=flat-square" alt="Dual ONNX RAG" />
    <img src="https://img.shields.io/badge/SIMD-AVX2%20%2B%20FMA-6366F1?style=flat-square" alt="AVX2 FMA" />
    <img src="https://img.shields.io/badge/Security-Ed25519%20%2B%20TLS%20%2B%20CIDR-10B981?style=flat-square" alt="Ed25519 TLS CIDR" />
    <img src="https://img.shields.io/badge/Platform-Windows%20x64-0078D6?style=flat-square" alt="Windows x64" />
  </p>
</div>

**SynapseDock（突触坞）** 是一款面向多智能体协同开发的本地桌面管理与记忆中枢软件。内核使用 **Rust** 编写（导出 `cdylib` 供桌面端通过 C FFI 调用，同时提供独立 CLI），桌面端采用 **C++20 + Qt 6 QML** 构建，将多平台的 **Skill 技能管理、系统提示词备份与人设注入、额度与上下文 Token 统计、本地双库 RAG 记忆检索与局域网安全授权** 整合至统一工作台。

<div align="center">
  <img src="docs/media/hero_liquid_glass.png" alt="SynapseDock 主界面：绯樱粉 + 棱镜折射 + 无边框液态玻璃" width="100%" />
  <sub><em>高级视效界面：绯樱粉（Rose）主题色 · 棱镜折射（Prism）背景 · 无边框圆角与液态玻璃材质</em></sub>
</div>

> 本文所有预览图与演示均在独立脱敏演示环境中采集，保留三大平台官方图标以便直观辨识，不含任何个人路径、真实密钥或私有数据。

---

## 核心功能介绍

### 1. 多平台自动发现与全读写管理
自动识别本机已安装的智能体平台并统一纳管，底层基于 `PlatformAdapter` trait 抽象，便于后续持续适配更多 CLI / IDE 智能体。当前 **Antigravity、Codex、dsh** 三大平台均已开放完整读写支持：

| 平台 | 配置与 Skill 目录 | 系统提示词目标（支持自定义路径） | 只读安全隔离 | 读写状态 |
| :--- | :--- | :--- | :--- | :---: |
| **Antigravity（反重力）** | `~/.gemini/config/skills` | `~/.gemini/config/GEMINI.md` | 插件与反重力内置目录只读 | 完整读写 |
| **Codex** | `~/.codex/skills` | `~/.codex/AGENTS.md` | `.system/` 内置技能只读 | 完整读写 |
| **dsh** | `~/.dsh/skills` | `~/.dsh/prompt-inject.md` | 独立收容库与基线备份 | 完整读写 |

---

### 2. Skill 技能全生命周期管理
- **无损收容库启停**：停用 Skill 时自动安全移入当前平台的独立收容目录，再次启用原样迁回；系统内置与插件目录保持只读隔离。
- **跨平台引入与平台限制扫描**：支持一键查看并引入其他平台的 Skill；内置正则规则扫描特定平台硬依赖（如专有路径或工具），跨平台启用受限技能前主动弹窗确认。
- **Markdown 双视图与 Token 估算**：支持富文本渲染 / 源码切换查看、文件夹与 `.zip` 导入导出，并实时显示每个 Skill 的 Token 估算值。
- **自带全平台配套技能**：内置 `rag-memory-kb`（本地 RAG 检索与批量异步写入）与 `agent-manage-cli`（CLI 协作管理），任意平台均可一键启停。

<div align="center">
  <img src="docs/media/demo_skill_toggle.gif" alt="Skill 启停与收容库管理演示" width="100%" />
  <sub><em>Skill 启停演示：一键停用移入平台独立收容库并自动归类到底部，再次开启即时恢复生效</em></sub>
</div>

<details>
<summary>查看经典曜石蓝主题下的 Skill 技能管理界面</summary>
<br />
<img src="docs/media/skills_classic.png" alt="经典曜石蓝主题 Skill 管理" width="100%" />
</details>

---

### 3. 系统提示词基线保护与人设卡 Diff 注入
- **不可删原版基线 + 批量快照管理**：首次写入自动保存受保护的原版基线备份，支持手动创建快照、一键恢复及多选批量删除历史快照（原版基线强制保护不可删除）。
- **结构化人设卡**：人设名称与简介仅用于卡片管理（不写入提示词），支持独立配置「模型名字/称呼」、基本人设、语气风格、回复规则与边界禁忌，支持一键复制与导入/导出。
- **可视化插入位置与双栏 Diff 二次确认**：通过毛玻璃预览层直接指定系统提示词中的插入行（现有生效位置以绿色高亮标出），确认写入前展示 **左侧（修改前·绿框对照） vs 右侧（修改后·黄框预览）** 双栏 Diff，二次确认后原子写入；删除生效中人设卡时触发二次确认并自动恢复原版基线。

<div align="center">
  <img src="docs/media/demo_persona_diff.gif" alt="人设卡插入位置选择与双栏 Diff 二次确认" width="100%" />
  <sub><em>人设注入流程：在提示词预览层选定目标插入行 → 进入修改前/后双栏 Diff 二次确认 → 原子备份并写入</em></sub>
</div>

| 系统提示词基线与人设卡工作台 | 双栏 Diff 对比详情（左侧绿框对照 vs 右侧黄框新位置） |
| :---: | :---: |
| ![提示词与人设工作台](docs/media/prompt_persona.png) | ![双栏 Diff 对比详情](docs/media/persona_diff.png) |

---

### 4. 实时额度监测与上下文 Token 统计
- 左侧平台栏实时展示各平台额度状态与余量进度。
- 统计页按当前选中平台隔离展示：**模型最大上下文 Token 占用饼图**、**系统提示词内部构成条（原版规则 vs 注入人设）** 以及 **已启用 Skill Token 占用（支持饼图与柱形图切换）**。

<div align="center">
  <img src="docs/media/demo_quota_charts.gif" alt="额度监测与上下文 Token 统计图" width="100%" />
  <sub><em>额度与上下文统计：直观查看系统提示词、人设块与各启用 Skill 对最大上下文窗口的占用比例</em></sub>
</div>

---

### 5. 本地双库高性能 RAG 记忆中枢（Tips + Notes）

#### 5.1 双库分治与按需双 ONNX 模型
- **Tips 事实线索库**（项目路径、主机、构建脚本、排障结论）与 **Notes 用户画像库**（偏好、习惯、跨会话长期事件）分库管理，同平台同类库单活约束，帮助智能体减少重复探索并跨会话记住用户偏好。
- 融合 BM25 + AVX2/FMA 量化 IVF 聚类（MiniBatch K-Means 增量维护 + 阈值全量重建）+ 簇间一跳联想 + 双 ONNX 语义嵌入/交叉精排（`bge-small-zh-v1.5` 23 MB + `bge-reranker-base` 266 MB）。发行包不内置模型权重，在界面内按需一键下载；无模型时自动词法降级可用。
- 支持 `rag ingest` 单次批量异步投递多条混合节点（秒级返回 `202 Accepted`，后台自动去重、同 `fact_key` 覆写与建索引，不阻塞对话）；无 GUI 时 CLI 首次冷启动自动拉起 10 分钟空闲退出的临时守护进程，打开 GUI 时通过 OS 内核双锁（`startup.lock` / `owner.lock`）平滑接管为系统托盘常驻引擎。

<div align="center">
  <img src="docs/media/rag_hub.png" alt="RAG 双库管理中心与按需双 ONNX 模型下载" width="100%" />
  <sub><em>RAG 知识库总览：常驻引擎状态、双 ONNX 模型按需下载入口、Tips 事实库与 Notes 画像库状态一览</em></sub>
</div>

#### 5.2 节点在线编辑、修订历史与 2D PCA 聚类可视化
- **节点浏览与在线编辑**：分页展示库内记忆节点（避免大库卡顿），支持查看创建/修改来源平台、命中次数与有效率（有效反馈 / 命中召回，仅人工可见）；支持直接在线编辑节点内容、`subject`、`fact_key`、`scope`、`tags`、`entities` 与权重，并自动记录修改说明与完整修订历史，支持单条清理或删除修订记录。
- **2D PCA 向量聚类与检索测试台**：内置 2D PCA 降维散点图实时观察簇分布与一跳联想关系，并可直接在库内测试混合检索、硬匹配与各维度得分拆解。

| 节点在线编辑、元字段维护与修订历史 | 2D PCA 降维向量聚类与一跳联想分布图 |
| :---: | :---: |
| ![RAG 节点在线编辑](docs/media/rag_node_edit.png) | ![RAG 2D PCA 聚类可视化](docs/media/rag_cluster_pca.png) |

#### 5.3 平台细粒度权限矩阵与 6 维混合打分权重
- **平台授权与比特级权限控制**：针对每个知识库，可独立配置 **Antigravity、Codex、dsh** 是否允许访问、是否激活为当前生效库，以及预设权限（只读 / 仅新增 / 无批量 / 全权）与 7 项细粒度开关（读取 / 硬匹配 / 新增 / 修改 / 删除 / 批量写 / 导出）。
- **可调 6 维混合打分权重**：支持按库独立微调 `w_rerank`（精排）、`w_dense`（语义）、`w_bm25`（词汇）、`w_recency`（时效衰减与半衰期）、`w_feedback`（命中反馈）、`w_manual`（人工权重）以及 `tips` 精确键底线保护阈值。

<div align="center">
  <img src="docs/media/rag_permissions.png" alt="RAG 平台访问权限矩阵与 6 维混合打分权重配置" width="100%" />
  <sub><em>平台细粒度权限与权重面板：按平台隔离访问与写权限，并按库独立定制混合打分参数</em></sub>
</div>

#### 5.4 局域网开放、TLS 加密与 Ed25519 公私钥鉴权
- **默认本地隔离，按需开放局域网**：默认仅监听 `127.0.0.1:17654` 并严格防 DNS Rebinding；开启局域网远程调用后，通过独立局域网端口（默认 `17655`）提供服务，强制开启 **HTTPS 自签名 TLS 加密传输** 与 **源 IP CIDR 白名单**（如 `192.168.0.0/16, 10.0.0.0/8, 172.16.0.0/12`），并支持配置 ONNX 模型下载镜像源。
- **Ed25519 非对称公私钥体系 + 防重放 + 审计**：支持为单个平台签发专用密钥或签发多平台共用密钥，每把密钥独立绑定权限掩码（与库权限取交集生效）与局域网调用许可，并可随时一键吊销；请求链路强制校验 Ed25519 `AM1` 签名、±60s 时间窗、持久化 Group-Commit Nonce 防重放、按 `key_id` 令牌桶限流与完整访问审计日志。

| 局域网远程开放、强制 HTTPS TLS 与 CIDR 白名单 | Ed25519 公私钥签发、平台/权限绑定与一键吊销 |
| :---: | :---: |
| ![RAG 局域网与 TLS 安全配置](docs/media/rag_lan_security.png) | ![Ed25519 公私钥管理](docs/media/rag_ed25519_keys.png) |

> RAG 深度架构与安全协议说明见 [RAG_README.md](RAG_README.md) 与 [RAG_COLD_WARM_OPTIMIZATION_PLAN.md](RAG_COLD_WARM_OPTIMIZATION_PLAN.md)。

---

### 6. 多主题配色、场景背景与高级视效
内置 **深/浅色模式**、**7 套主题色**（曜石蓝 / 极光紫 / 冰川青 / 翡翠绿 / 绯樱粉 / 琥珀橙 / 钛金灰）、**5 套背景场景**（流光几何 / 液态丝绸 / 棱镜折射 / 星穹微光 / 极简雾面），以及一键开启的 **无边框圆角窗口 + 液态玻璃材质**（基于 `ui/shaders/liquid_lens.frag` 实时光学折射）。

| 深色 · 极光紫（Violet）+ 星穹微光（Starfield） | 深色 · 冰川青（Cyan）+ 液态丝绸（Silk） |
| :---: | :---: |
| ![深色极光紫星穹微光](docs/media/theme_dark_violet_starfield.png) | ![深色冰川青液态丝绸](docs/media/theme_dark_cyan_silk.png) |

<div align="center">
  <img src="docs/media/theme_light_emerald_minimal.png" alt="浅色翡翠绿极简雾面主题" width="100%" />
  <sub><em>浅色 · 翡翠绿（Emerald）+ 极简雾面（Minimal）+ 无边框液态玻璃</em></sub>
</div>

---

## 架构概览

```mermaid
flowchart LR
    UI["C++20 / Qt6 QML 桌面壳\n(多主题 / 液态玻璃 / Diff & PCA 可视化 / 托盘常驻)"]
    CLI["Rust CLI\n(agent-manage.exe)"]
    CORE["Rust 内核 (agent_manage_core)\n平台发现 · Skill 收容 · Prompt/Persona · Token/Quota"]
    RAG["本地 RAG HTTP/HTTPS 引擎\nSQLite WAL · Base+Delta RCU · MiniBatch IVF · Dual-ONNX · Ed25519"]
    AGENTS["Antigravity · Codex · dsh\n(本地及局域网智能体)"]

    UI -->|C FFI JSON| CORE
    CLI -->|直连 / 自动守护 HTTP| RAG
    CLI --> CORE
    CORE --> RAG
    CORE <-->|Skills / Prompt / Quota| AGENTS
    AGENTS -->|rag-memory-kb / agent-manage-cli| CLI
```

---

## 高性能 RAG 实测数据与大规模理论推演

> 以下实测数据均采自本机 Windows x64 Release 环境（16 逻辑线程 CPU · **AVX2 + FMA** 启用 · ONNX Runtime `1.31.0` · 量化双 ONNX 模型 `bge-small-zh-v1.5` + `bge-reranker-base`），压测与评测代码见 [rag_bench.rs](crates/core/examples/rag_bench.rs) 与 [rag_eval.rs](crates/core/examples/rag_eval.rs)。

### 1. 系统级算子与引擎优化前后实测对比（`1k / 10k / 50k`）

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

### 2. 各 Rerank 模式吞吐量（QPS）对比与性能可视化

<div align="center">
  <img src="docs/media/rag_qps_benchmark.png" alt="SynapseDock RAG 各 Rerank 模式 QPS 对比与大规模理论延迟走势图" width="100%" />
</div>

| Rerank 模式 | 数据规模 | P50 延迟 | 吞吐量（QPS） |
| :--- | :---: | ---: | ---: |
| `rerank=off`（8T RCU） | `1,000` | `0.22 ms` | **`37,744 QPS`** |
| `rerank=off`（8T RCU） | `10,000` | `0.74 ms` | **`9,927 QPS`** |
| `rerank=off`（8T RCU） | `50,000` | `4.31 ms` | **`1,790 QPS`** |
| `rerank=off`（4T HTTP+签验） | `10,000` | `2.83 ms` | **`977.8 QPS`** |
| `rerank=off`（单流冷嵌入） | `10,000` | `3.88 ms` | **`~257.7 QPS`** |
| `rerank=auto`（精确键快路径） | `10,000` | `0.80 ms` | **`~1,250 QPS`** |
| `rerank=auto`（开放语义精排） | `10,000` | `111.9 ms` | **`~8.9 QPS`** |
| `rerank=on`（全量 Top-14 精排） | `10,000` | `204.64 ms` | **`~4.9 QPS`** |

**测试口径说明**：
- **`rerank=off`**：`8T RCU` 为 8 线程无锁内存快照并发混合检索（含查询向量 LRU 缓存命中）；`4T HTTP+签验` 为 4 线程完整本地 HTTP + Ed25519 验签 + Nonce 落盘 + 审计链路；`单流冷嵌入` 为单请求串行包含真实 `bge-small-zh-v1.5` 首次查询向量化（`embed 2.45 ms + retrieval 1.42 ms`）。
- **`rerank=auto`（默认模式）**：命中路径、IP、文件名等唯一精确标识时自动走快路径跳过交叉编码器（缓存命中 `0.80 ms / ~1,250 QPS`，冷嵌入 `~3.25 ms / ~308 QPS`）；对开放语义或易混淆查询自动触发精排（8 候选热态约 `111.9 ms / ~8.9 QPS`）。
- **`rerank=on`**：每次查询均对 Top-14 候选执行 CPU `bge-reranker-base` 多核并行推理（约 `204.64 ms / ~4.9 QPS`），吞吐受单次 Transformer 推理耗时决定。

### 3. 检索质量消融评测（275 文档 × 35 标注查询：含高混淆干扰、语义改写、时序覆写与 OOD 负样本）

| 检索模式 | Recall@1 | Recall@3 | Recall@5 | MRR@5 | nDCG@5 | 时序覆写 | 一跳联想 | OOD 拒识 | P50 耗时 |
| :--- | ---: | ---: | ---: | ---: | ---: | :---: | :---: | :---: | ---: |
| **纯词法降级（无 ONNX）** | 90.3% | 90.3% | 90.3% | 0.903 | 0.903 | 3/3 | — | 0/4 | `0.05 ms` |
| **真实 Embed + BM25（`Rerank=OFF`）** | **100.0%** | **100.0%** | **100.0%** | **1.000** | **1.000** | 3/3 | — | 0/4 | `2.31 ms` |
| **真实双 ONNX（`Rerank=AUTO`，默认）** | **96.8%** | **100.0%** | **100.0%** | **0.984** | **0.988** | **3/3** | **2/2** | **4/4** | `222.98 ms`* |
| **真实双 ONNX（`Rerank=ON`）** | 96.8% | 100.0% | 100.0% | 0.984 | 0.988 | 3/3 | 2/2 | **4/4** | `235.84 ms` |

> *注：`Rerank=AUTO` 对含唯一精确标识（路径 / 文件名 / IP）的查询走快路径跳过交叉编码器（`~0.8–2 ms` 内直接 Top-1 命中），对开放语义与易混淆查询启用精排，兼顾 **4/4 OOD 域外拒识** 与低延迟。

### 4. CLI 冷启动 vs 常驻守护进程热启动实测（`dist/agent-manage.exe`，双 ONNX 开启）

| 端到端链路（含 Windows 进程创建 `~51 ms`） | 冷启动（守护进程关闭） | 热启动（常驻守护进程已预热） | 冷 → 热加速 |
| :--- | :--- | :--- | :---: |
| **批量 6 条混合 `rag ingest`**（`tips` + `notes`） | 均值 `215.3 ms`（本地同步落盘） | **均值 `61.5 ms`**（`202 Accepted` 秒返；后台落盘 `18.8 ms`） | **3.50×** |
| **混合语义检索 `rag query`（`rerank=auto`）** | CLI `753.4 ms`（引擎 `659.7 ms`） | **CLI `173.5 ms`（引擎 `111.9 ms`）** | **4.34×（引擎 5.89×）** |
| **快速语义检索 `rag query`（`rerank=off`）** | CLI `193.3 ms`（引擎 `107.2 ms`） | **CLI `64.9 ms`（引擎 `2.4 ms`）** | **2.98×（引擎 44.7×）** |

### 5. 大规模数据下的理论检索耗时推演（`100k ～ 1M` 条记忆）

基于源码实际算法复杂度与本机 `N = 50,000` 实测系数建立解析模型：
- **簇数策略**：$K(N) = \operatorname{clamp}(\operatorname{round}(\sqrt{N}/2), 8, 256)$；每次查询先计算 $K$ 个质心内积，再仅对命中的 `nprobe` 簇内文档执行 AVX2/FMA `int8` 量化内积与 BlockMax BM25 融合（`N = 50,000` 实测平均扫表 `7,172` 行、单线程混合检索 P50 = `4.33 ms`，折合单候选行约 `0.60 µs`）。
- **神经网络固定开销（与总库规模 $N$ 无关，$O(1)$）**：查询向量化（`bge-small-zh-v1.5`）冷查询 **`~2.0 ms`**（LRU 命中 `< 0.001 ms`）；交叉编码精排固定截断前 **`RERANK_LIMIT = 14`** 条 180 字摘要，耗时恒定约 **`110–150 ms`**。

$$T_{\text{total}}(N) \approx T_{\text{embed}} + \underbrace{c_{\text{ivf}} \cdot \frac{\text{nprobe}}{K(N)} \cdot N + c_{\text{bm25}} \cdot \log N}_{\text{IVF + BM25 粗召回}} + \underbrace{T_{\text{rerank}}(\text{Top-14})}_{\text{仅 Rerank=ON 触发，} O(1)}$$

| 数据规模 $N$ | 质心数 $K$ | 预计 IVF 扫描行数 | 理论粗召回耗时（单线程） | 理论端到端（`Rerank=OFF`） | 理论端到端（`Rerank=ON`） | 估算常驻内存（512d `int8` + 倒排） | 备注 |
| :--- | :---: | :---: | :---: | :---: | :---: | :---: | :--- |
| **`50,000`（实测锚点）** | `112` | `~7,172`（14.3%） | **`4.33 ms`**（实测） | **`~6.3 ms`** | **`~120–155 ms`** | `~55 MB` | 8 线程并发实测 `1,790 QPS` |
| **`100,000`（理论估算）** | `158` | `~10,200`（10.2%） | **`~6–9 ms`** | **`~8–11 ms`** | **`~120–160 ms`** | `~110 MB` | 个人多项目长期积累上限级别 |
| **`500,000`（理论估算）** | `256`（默认上限） | `~31,300`（6.3%） | **`~19–26 ms`** | **`~21–28 ms`** | **`~135–180 ms`** | `~550 MB` | 达到 `K=256` 上限后粗召回呈线性增长 |
| **`1,000,000`（理论估算）** | `256`（默认上限） | `~62,500`（6.3%） | **`~38–52 ms`** | **`~40–54 ms`** | **`~155–205 ms`** | `~1.1 GB` | 若将 `max_k` 调至 `1024`，粗召回可压回 `~15 ms` 内 |

> 说明：上表中 `100k / 500k / 1M` 行为基于 `N = 1k / 10k / 50k` 实测系数与 `kmeans.rs` / `engine.rs` 复杂度公式外推的**理论估算值**（热常驻守护进程、单线程 CPU、无磁盘换页前提）；对于典型个人与小团队 Agent 记忆库（通常 `1,000 ～ 50,000` 条），热检索纯引擎开销始终保持在 **`1–5 ms`（不含精排）** 或 **`110–155 ms`（含双 ONNX 精排）**。

---

## 快速开始

### 方式一：下载 Release 预编译包（推荐）
1. 前往 [Releases](https://github.com/Mrapple051108/SynapseDock/releases) 下载 `SynapseDock-v0.1.0-windows-x64.zip` 并解压到任意目录。
2. 双击运行 `agent-manage-gui.exe` 启动桌面端（关闭窗口默认最小化至系统托盘保持 RAG 引擎热响应，托盘右键可彻底退出）。
3. 点击左下角 **个性化** 可自由组合主题色、深浅色、场景背景与无边框液态玻璃模式。
4. 如需启用本地双 ONNX 语义检索与精排，进入 **RAG 知识库** 点击 **下载 Embedding** 与 **下载 Reranker** 按需自动拉取（发行包不内置模型权重以控制体积）。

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

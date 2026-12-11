# Agent Manage · 双库高性能 RAG 记忆与知识增强引擎设计规范 (`RAG_README`)

> **版本**：v1.0-design（设计冻结前评审版）  
> **适用项目**：`Agent Manage`（Rust `agent_manage_core` + Rust `agent-manage` CLI + C++20 / Qt6 QML 桌面端）  
> **设计目标**：**高性能、易操作、零信任安全、Agent 友好**的本地/局域网知识与记忆中枢——系统性消除 Agent 重复无效探索、持久化用户画像与偏好认知、显著降低人机跨会话沟通成本。

---

## 目录

1. [核心定位与双库语义模型（`tips` vs `notes`）](#1-核心定位与双库语义模型tips-vs-notes)
2. [整体系统架构与接口拓扑（常驻引擎 + 薄 CLI + 局域网 HTTP）](#2-整体系统架构与接口拓扑常驻引擎--薄-cli--局域网-http)
3. [核心检索与写入算法设计（全链路流程与数学公式）](#3-核心检索与写入算法设计全链路流程与数学公式)
4. [Rust 底层算子、SIMD 与双 ONNX 推理优化方案](#4-rust-底层算子simd-与双-onnx-推理优化方案)
5. [SQLite 分库存储架构与完整 DDL Schema](#5-sqlite-分库存储架构与完整-ddl-schema)
6. [安全体系：Ed25519 公私钥鉴权、细粒度 RBAC 与局域网防护](#6-安全体系ed25519-公私钥鉴权细粒度-rbac-与局域网防护)
7. [Agent 友好接口契约（HTTP API / CLI / 硬匹配 / 多维排序 / 批量维护）](#7-agent-友好接口契约http-api--cli--硬匹配--多维排序--批量维护)
8. [全平台内置 RAG Skill 规范（`agent-manage-rag`）](#8-全平台内置-rag-skill-规范agent-manage-rag)
9. [GUI 交互与库管理设计（Qt6 QML `RagView`）](#9-gui-交互与库管理设计qt6-qml-ragview)
10. [分层性能验收目标、回归测试集与分阶段落地路线](#10-分层性能验收目标回归测试集与分阶段落地路线)

---

## 1. 核心定位与双库语义模型（`tips` vs `notes`）

传统聊天型 RAG（如参考原型 `Cherry_remake/association_pipline.py` 与 `DSH-Fast-IVF-RAG`）面向**被动聊天摘要**设计：每轮对话后由 LLM 抽取摘要再入库。而在 **Agent Manage** 中，**写入方与检索方均为具备工具调用能力的智能体（Antigravity / Codex / dsh / 局域网设备）**。

为此，本系统将记忆划分为语义边界清晰、打分权值独立的两类库：

| 维度 | `tips` 库（客观事实与过程知识库） | `notes` 库（用户画像、偏好与情景记忆库） |
| :--- | :--- | :--- |
| **核心使命** | 消除 Agent 重复无效探索，减少用户反复告知环境/路径/设备信息 | 跨会话、跨时间持续沉淀用户画像与个人偏好，降低沟通摩擦 |
| **收录边界** | **严格只记录可验证的客观事实**：目录结构、资产位置、做过的变更、SSH 主机与密钥路径、已验证的构建/排障命令、服务端口与约束 | **开放而克制**：用户长期偏好、协作习惯、个人目标、近期重要项目需求、用户主动分享的经历与背景事件 |
| **禁止收录** | 主观猜测、未验证结论、临时噪音日志、明文密码/Token（仅记密钥文件路径或环境变量名） | 一次性琐碎寒暄、无长期价值的中间推理过程 |
| **典型示例** | “内网 Ubuntu 主机 `10.0.10.21` 装有 V100 与 MiniMax-H3-Image，SSH 配置通过 `ubuntu-remote-ssh` 技能与用户环境变量接入，禁止明文密码。” | “用户偏好 Rust 做内核 + C++/Qt6 QML 做现代液态玻璃桌面壳；前端视觉交由 Gemini 负责，后端核心/算子优先派给 Codex GPT。” |
| **写入规范** | 借鉴知识图谱抽取思路（附轻量 `subject` / `entities` / `tags` / `scope` / `fact_key`），**正文保持简练自然语言**（建议 30–180 字），不强制死板三元组 | 同上，正文保留**主体、偏好维度、条件限定、否定词与时间演变方向**（如“白天偏好 A，夜间偏好 B”），简练自然语言即可 |
| **冲突与更新** | 同 `fact_key` 路径/事实迁徙时走 **`supersede` 事务**：写入新版本、记录 `supersedes_id`、软归档旧版本，默认只召回现行事实 | 偏好演化支持结束旧版本有效期或按条件共存；单次偶发事件不自动覆盖长期偏好 |
| **检索侧重点** | **词法与结构化精确键优先**（路径/IP/命令/标识符绝不漏召）+ 弱时间衰减（180 天半衰期）+ 高 MMR 相关性（允许同任务多步骤并存） | **语义与精排优先** + 适度近因偏好（90 天 / 长期偏好 365 天）+ 更强多样性（覆盖多维度画像）+ 强制捕获否定与冲突 |

### 记录结构规范（KG 启发式轻量自然语言模型）

每条记忆由**必填的简练自然语言正文** + **可选的轻量结构化槽位**组成，兼顾“语义向量泛化能力”与“精确过滤/去重/联想能力”：

```json
{
  "content": "内网主机 10.0.10.21（alias: gpu-node-a）部署有 MiniMax-H3-Image，通过 ubuntu-remote-ssh 技能以环境变量免密 SSH 访问。",
  "subject": "10.0.10.21 / gpu-node-a",
  "fact_key": "infra:ssh:10.0.10.21:access",
  "scope": "env:lan/windows-host",
  "entities": ["10.0.10.21", "gpu-node-a", "MiniMax-H3-Image", "ubuntu-remote-ssh"],
  "tags": ["ssh", "lan", "gpu", "minimax"],
  "effective_at": "2026-12-09T08:00:00Z",
  "verified_at": "2026-12-09T08:00:00Z",
  "weight": 1.0
}
```

- **仅 `content` 必填**，其余字段均为可选（Agent 可顺手填，也可省略，由引擎自动抽取基础实体如路径/IP/标识符作为补充）。
- 推荐单条 `content` 控制在 **1–3 句原子事实/认知**，避免把整份日志或文档塞进单条记录。

---

## 2. 整体系统架构与接口拓扑（常驻引擎 + 薄 CLI + 局域网 HTTP）

### 2.1 接口选型结论：为什么采用「常驻 HTTP 引擎 + 薄 CLI 代理」双模？

如果每次 Agent 通过 CLI 执行查询都在进程内冷加载两个 ONNX 模型（`bge-small-zh` ~24 MB + `bge-reranker` ~266 MB）并重建向量内存索引，单次调用冷启动耗时将高达 **350–800 ms**，且多 Agent 并发调用会重复占用数百 MB 内存。反之，如果仅提供 HTTP API，本地 CLI Agent 则需自行拼装签名与发现端口，接入门槛偏高。

因此，经与 GPT-6.2 联合评审，确定采用 **「常驻 Rust RAG 引擎 + 薄 CLI 代理 + 可选局域网 HTTPS/HTTP API」** 的统一拓扑：

```mermaid
flowchart LR
    subgraph LocalAgents["本地智能体 (Antigravity / Codex / dsh)"]
        A1["Agent 调用 agent-manage-rag Skill"]
        CLI["薄 CLI: agent-manage rag ..."]
        A1 --> CLI
    end

    subgraph LanAgents["局域网设备 / 远程智能体"]
        L1["LAN Agent / 脚本 / 节点"]
    end

    subgraph DesktopApp["Agent Manage 常驻进程 (GUI 内嵌 / headless rag serve)"]
        HTTP["Axum HTTP(S) 服务\n默认 127.0.0.1 / 可选 0.0.0.0"]
        AUTH["Ed25519 验签 + 防重放 + RBAC 鉴权"]
        CORE["Rust RAG 引擎 (agent_manage_core)\nRCU ArcSwap 内存快照 + AVX2 SIMD + 倒排"]
        ORT["双 ONNX 推理队列 (ort)\nbge-small-zh-v1.5 + bge-reranker"]
        QML["Qt6 QML 界面 (RagView)\n库管理 / 权限 / 密钥 / 局域网 / 调试"]
    end

    subgraph Storage["本地 SQLite 持久化 (<data_dir>/rag/)"]
        REG[("rag_registry.sqlite\n库登记/互斥绑定/密钥/审计")]
        LIB1[("libraries/<tips_id>.sqlite")]
        LIB2[("libraries/<notes_id>.sqlite")]
        RUN["rag_runtime.json\n(pid / instance_id / port / proto)"]
    end

    CLI -- "1. 读 rag_runtime.json + 探活复用热服务" --> HTTP
    CLI -. "2. 热服务未运行且获取 OS 锁时降级直连" .-> Storage
    L1 -- "Ed25519 签名 + CIDR 白名单 + TLS" --> HTTP
    HTTP --> AUTH --> CORE
    CORE <--> ORT
    QML -- "C-ABI JSON FFI" --> CORE
    CORE <--> Storage
    HTTP -. "原子发布" .-> RUN
```

### 2.2 进程生命周期、防脑裂与接入策略

| 组件 / 场景 | 运行策略与防坑机制 |
| :--- | :--- |
| **常驻引擎宿主** | **GUI 启动时自动内嵌拉起**本地 RAG HTTP 引擎（后台独立 Tokio 线程，绝不阻塞 Qt 渲染线程）；无界面服务器或纯命令行场景可执行 `agent-manage rag serve` 独立常驻运行。 |
| **防多实例争写（OS 锁）** | GUI、headless `rag serve` 与降级直连 CLI 共用一把按规范化 `<data_dir>` 哈希命名的**操作系统命名互斥锁/文件锁**（Windows Named Mutex + lockfile），杜绝 SQLite 脑裂争写。 |
| **安全端口发现** | 引擎监听成功后原子写入 `<data_dir>/rag_runtime.json`（含 `pid`、`instance_id`、`protocol_version`、`loopback_url`、`lan_url`、`started_at`）。由于 OS 会复用 PID，CLI 必须向 `/v1/health` 探活并核对 `instance_id` 与协议版本；仅当探活失败**且**成功拿到 OS 锁时，才清理陈旧文件并走本地直连降级模式。 |
| **本地 Agent 推荐方式** | **首选 `agent-manage rag ...` CLI**：自动完成引擎发现、本地签名（从受 ACL 保护的密钥文件读取）、结果紧凑 JSON 输出与热冷透明降级，Agent 零样板代码。 |
| **局域网 Agent 推荐方式** | **直连固定 HTTPS/HTTP 端点**：使用管理员在 GUI 导出的 Ed25519 私钥与 `key_id` 按 `AM1` 协议签名请求（亦可直接安装 `agent-manage` CLI 并配置 `--endpoint` 与 `--key-file` 统一代理）。 |

---

## 3. 核心检索与写入算法设计（全链路流程与数学公式）

本方案继承 `Cherry_remake/association_pipline.py` 与 `DSH-Fast-IVF-RAG` 已被验证有效的 **IVF + 混合召回 + 精排 + 一跳联想** 框架，并针对**原版四大已知缺陷**与 **Agent 直接写入场景** 做出系统性升级：

- **修正缺陷 1（纯词法命中被误杀）**：原版无精排时 `final` 直接取 `dense` 余弦，导致完整路径/IP 命中在语义分偏低时被阈值丢弃 → 本方案改为**双独立入口（IVF 语义 + 全库内存倒排词法）取并集** + **统一无量纲混合终分** + **`tips` 精确键保底机制**。
- **修正缺陷 2（簇号误当空间邻接）**：原版 `DSH-Fast-IVF-RAG` 全量建边取 `[c-1, c+1]` 簇（KMeans 簇编号并无空间拓扑顺序）→ 回归并升级 `association_pipline.py` 的 **`C @ C^T` Top-m 相关簇（`related` / `related_rev`）** 方案。
- **修正缺陷 3（无双库差异化与时效/反馈因子）**：引入面向 `tips` / `notes` 差异化权值的 **6 维混合终分**（精排、语义、自归一 BM25、防刷时效衰减、平滑采用反馈、人工权重）。
- **修正缺陷 4（缺乏事实版本演进）**：针对 Agent 更新过时路径的场景，建立三级写入去重与 **`supersede` 软归档版本链**。

### 3.1 完整检索流水线

```mermaid
flowchart TD
    Q["Agent Query\n(query, lib_type, mode, filters, sort_by, top_k)"] --> M{"查询模式?"}
    M -- "hard_match\n(精确/子串/正则/标签/实体/时间)" --> HM["SQLite / 内存过滤\n线性 regex + 截止时间守卫"]
    HM --> SORT["自定义排序\n(score / created_at / updated_at / hit_count / hit_rate)"]

    M -- "hybrid (默认预设)" --> SC["1. 作用域与版本过滤\n默认 status=active; 历史查询按有效期过滤"]
    SC --> P1["2A. 语义入口 (IVF + AVX2 SIMD)\n查 Query LRU -> 缺失走 bge-small-zh ONNX\n探 Top-m 簇 (N<1024 平扫) -> Top-L"]
    SC --> P2["2B. 词法入口 (全库内存倒排 BM25)\n路径/IP/标识符 + 中文二字/单字分词\nBlock-Max 上界剪枝小顶堆 -> Top-L"]
    P1 --> U["3. 双路并集 + 补齐双向精确分 + 加权 RRF 融合\n(tips 预留至多 4 个精确结构化目标键槽位)"]
    P2 --> U
    U --> G{"4. 自适应精排门控\n高置信单解可 early-skip?\n(notes 含否定/冲突强制精排)"}
    G -- "执行精排" --> C["场景化 condense\n(<96 tok 跳过; 按长度分桶 64/128/192/256)"]
    C --> RR["bge-reranker ONNX (int8)\n单 logit -> 稳定 Sigmoid"]
    RR --> HS["5. 统一 6 维无量纲混合终分 S_i\n+ tips 精确键保底 P_i + 动态阈值 τ"]
    G -- "安全跳过" --> HS
    HS --> MMR["6. MMR 多样性选择\n(同版本链仅留单版本)"]
    MMR --> HOP["7. 一跳联想图扩展\n(按 S_i 最大余数配额 + 作用域/底线复核)"]
    HOP --> SORT
    SORT --> OUT["返回紧凑 JSON\n(direct_hits + associations + meta)"]
```

### 3.2 候选生成、KMeans 聚类生命周期与加权 RRF

1. **球面 KMeans 聚类与三段式重建生命周期**（继承并升级「增量入簇 + 阶梯阈值全量重建」逻辑）：
   - **簇数阶梯公式**：每个库独立维护 L2 归一化向量与簇中心，簇数按规模台阶增长：
     $$k = \min\Bigl(N,\ \operatorname{clamp}\bigl(\operatorname{round}(\sqrt{N}/2),\ 8,\ 256\bigr)\Bigr)$$
   - **① 极小与中小规模（$N < 1024$）**：$N < 64$ 时单簇免强行切分；$64 \le N < 1024$ 时建基础簇供可视化与一跳图使用，在线检索直接连续内存平扫（$< 0.3\text{ ms}$）。$10\text{k}$ 条约 $50$ 簇（默认探针 $m_{\text{probe}} = 4$，扫约 $800$ 行），$100\text{k}$ 条约 $158$ 簇（默认 $m_{\text{probe}} = 8$，扫约 $5,100$ 行）。
   - **② 日常写入增量入簇（等价 `MiniBatchKMeans.partial_fit`）**：新节点经与簇中心点积路由至主簇 $c^* = \arg\max_c(v^\top C_c)$，按球面滑动均值更新簇心 $C'_{c^*} = \operatorname{normalize}(C_{c^*} \cdot n_{c^*} + v)$ 并写入内存增量段与局部一跳边，单次写入免重聚。
   - **③ 达到阈值后台全量重建（RCU 无锁切换）**：满足以下任一条件时，由后台单写线程异步重建新 `LibrarySnapshot` 并通过 `ArcSwap` 原子切换（重放重建期间新增 `seq` 增量，**全程零停顿**）：
     - 自上次全量聚类起新增/变更条数 $\Delta N \ge \max(50,\ \lfloor 0.05 \cdot N \rfloor)$（小库每 50 条重聚，大库按 5% 比例防抖，避免 10 万条时频繁抖动）；
     - 跨越阶梯 $k$ 台阶（$k_{\text{target}} \ne k_{\text{current}}$）；
     - 删除/归档 Tombstone 占比 $> 10\%$ 或失效边占比 $> 15\%$；
     - 用户在 GUI 手动触发“重建聚类与索引”。
   - **全量重建内核自适应**：**$N \le 20,000$** 时直接采用纯 Rust AVX2 加速**精确球面 KMeans++**（10~15 轮全批迭代、固定 seed=42、空簇自动重生，~30–80 ms，簇心更稳定）；**$N > 20,000$** 时自动切换为**纯 Rust 球面 MiniBatch-KMeans**（`kmeans++` 初始化、`batch_size = 2048`、最大 100 轮早停、空簇重生），兼顾大库百毫秒级重建速度与收敛质量。
2. **双路独立 Top-$L$ 取并集**：语义入口与全库内存倒排 BM25 入口各自取 $L = \max(64, 4K)$ 条，取并集后对缺失路补算精确余弦与精确 BM25，同分按稳定 `doc_id` 破平。
3. **加权 RRF 融合**（排名 $\operatorname{rank}_j(i)$ 从 $1$ 开始，未入榜项为 $0$）：
   $$R_i = \sum_{j \in \{D, B\}} \frac{a_j \cdot \mathbf{1}[i \in L_j]}{40 + \operatorname{rank}_j(i)}$$
   - **`tips` 默认**：$(a_D, a_B) = (0.45,\ 0.55)$（词法略高，保护路径/IP/命令）；
   - **`notes` 默认**：$(a_D, a_B) = (0.70,\ 0.30)$（语义主导，适配偏好与自然语言泛化）。
   - 取 RRF 前 32 条作为终排候选池，同时为查询中明确指向的结构化目标键（如带主机限定的路径）预留至多 4 个保底槽位。

### 3.3 六维无量纲特征与统一混合终分公式

将所有异构特征统一映射到 $[0, 1]$ 区间，消除量纲漂移与单条异常值对整批分数的扭曲：

1. **精排分 $E_i$**：Cross-Encoder 单 logit 经数值稳定 Sigmoid 映射 $E_i = \sigma(\text{logit}_i) = \frac{1}{1 + e^{-\text{logit}_i}}$。（不同精排模型 `bge-reranker-base` / `bge-reranker-v2-m3` 独立保存标定阈值。）
2. **语义分 $D_i$**：对精确余弦 $c_i \in [-1, 1]$ 做线性截断映射 $D_i = \operatorname{clip}\bigl((c_i - 0.20) / 0.65,\ 0,\ 1\bigr)$。当嵌入模型缺失退化为 512 维 FNV-1a 词法哈希向量时，哈希向量仅参与候选召回，**终分中将 $D_i$ 权重平滑转移至 $B_i$**，防止同一词法证据被重复计分。
3. **查询覆盖率归一 BM25 分 $B_i$**（$k_1 = 1.2,\ b = 0.65$）：
   $$I_t = \ln\!\left(1 + \frac{N - df_t + 0.5}{df_t + 0.5}\right),\qquad I'_t = \min(I_t, 8)$$
   $$A_{it} = \frac{tf_{it}(k_1 + 1)}{tf_{it} + k_1\bigl(1 - b + b \cdot dl_i / \overline{dl}\bigr)},\qquad B_i = \frac{\sum_{t \in Q} u_t I'_t \min(A_{it}, 1.5)}{1.5 \sum_{t \in Q} u_t I'_t}$$
   > **设计亮点**：原始 BM25 用于通道排序，$B_i$ 用于终分。由于分母仅取决于当前查询本身（非 `max_i BM25_i`），单条极端长/怪文档绝不会拉低其他候选的终分。查询词权重 $u_t$ 默认：完整结构化键（路径/IP）$= 4.0$，普通拉丁词/中文二字词 $= 1.0$，中文单字 $= 0.25$。
4. **防刷时效衰减 $T_i$**：
   $$T_i = 2^{-\max(0,\ t_{\text{now}} - t_i) / H}$$
   - `tips` 取 **`verified_at`**（最近一次事实变更或验证成功时间，无则回退 `created_at`）；
   - `notes` 取 **`effective_at`**（偏好生效或事件发生时间，无则回退 `created_at`）；
   - **铁律**：单纯曝光、查询展示或格式整理**绝不刷新** `verified_at` / `effective_at`。
5. **平滑采用反馈 $F_i$**（防冷启动歧视与马太效应垄断）：
   对最近曝光次数 $e$ 与有效采用次数 $h$（$0 \le h \le e$，仅 Agent 明确引用/反馈采用计为 $h$，展示计为 $e$）按 30 天半衰期做指数衰减后计算：
   $$F_i = \frac{h + 1}{e + 4}\Bigl(1 - e^{-h/4}\Bigr)$$
   - 新条目 $h=0 \Rightarrow F_i = 0$；高频曝光却从不被采用的僵尸条目 $F_i$ 自动回落；整项权重上限锁定 `0.03`，仅作温和微调。
6. **人工权重 $M_i$**：$M_i = \operatorname{clip}(w_{\text{manual}}, 0, 2) / 2$，默认 $w_{\text{manual}} = 1.0 \Rightarrow M_i = 0.5$。

#### 统一终分与动态阈值

令 $J$ 为本次终排池统一启用的特征子集（跳过精排或精排失败时，整池统一移除 $E$ 并重归一分母，保证同批分数严格可比）：

$$S_i^0 = \frac{\sum_{j \in J} w_j x_{ij}}{\sum_{j \in J} w_j},\qquad S_i = \max(S_i^0,\ P_i),\qquad \tau = \max\Bigl(f_{\min},\ \rho \max_i S_i\Bigr)$$

仅保留 $S_i \ge \tau$ 的候选进入 MMR 与输出。

#### `tips` vs `notes` 差异化默认参数表

| 参数项 | `tips` 库（客观事实） | `notes` 库（用户画像/偏好） | 差异化工程依据 |
| :--- | :---: | :---: | :--- |
| **权值向量 $w = (E, D, B, T, F, M)$** | `(0.32, 0.19, 0.38, 0.05, 0.03, 0.03)` | `(0.38, 0.31, 0.15, 0.10, 0.03, 0.03)` | `tips` 重精确词法与标识符匹配；`notes` 重语义泛化、精排与近因演化 |
| **加权 RRF $(a_D, a_B)$** | `(0.45, 0.55)` | `(0.70, 0.30)` | 同上，召回阶段即差异化倾斜 |
| **时效半衰期 $H$** | `180 天` | `90 天`（显式长期偏好 `365 天`） | 已验证的环境/SSH 事实长期有效；短期关注点与偏好随时间迁移 |
| **动态阈值 $(f_{\min}, \rho)$** | `(0.42, 0.78)` | `(0.46, 0.82)` | `tips` 稍宽容以兼顾纯词法命中；`notes` 稍严防错误画像污染上下文 |
| **精确键保底 $P_i$** | 完整目标键 + 作用域全匹配时 `0.80`（其余 `0`） | `0`（不触发） | 因 $S_i \le 1$ 且 $\rho = 0.78$，精确键 $0.80 > 0.78$ 可**确定过阈**；即便无精排，普通词法强命中（如 $B=0.8, D=0, T=0.4$）基础分约 $0.50 > 0.42$ 亦稳定过阈 |
| **MMR 多样性 $\lambda$** | `0.78` | `0.65` | `tips` 允许同一操作链路多条近似步骤共存；`notes` 优先覆盖不同画像维度 |
| **写入近重复候选阈值** | `0.94` | `0.92` | `tips` 中一字之差的路径/端口可能是不同事实，需更谨慎合并 |
| **一跳联想上限** | $\min(3, \lfloor K/3 \rfloor)$（隔离配额亦可独立配 3 条） | $\min(2, \lfloor K/4 \rfloor)$（隔离配额亦可独立配 2 条） | 避免联想反客为主挤占直命中窗口 |

### 3.4 面向 Agent 场景的精排前 `condense` 与 MMR

- **短文本免缩句**：正文少于 **96 个模型 token** 时直接送精排，不做任何裁剪（Agent 主动写入的条目多数已足够简练，避免破坏语法）。
- **长文本场景化 `condense`**（仅生成送 Cross-Encoder 的视图，输出仍返回原文）：
  - **`tips` 视图**：优先保留 `subject` + `scope` + 结论句 + 命中窗口，且**路径、IP、命令行、标识符、引号参数按完整 span 锁定保留**，绝不在路径中间截断；变更类记录保留“旧值 → 新值”方向。
  - **`notes` 视图**：优先保留主体 + 偏好维度 + **否定词、程度词、条件从句、时间线索与转变方向**（如“平时偏好 A，但出差/夜间偏好 B”），按原文顺序拼接，文档侧预算 128–192 token。
- **MMR 去冗余**：
  $$\arg\max_{i \notin A}\left[\lambda S_i - (1 - \lambda)\max_{a \in A}\max(0,\ v_i^\top v_a)\right]$$
  同时在同一 `supersedes_id` 事实版本链内仅保留符合查询时点的唯一版本。

### 3.5 三级写入去重、事实演进（`supersede`）与一跳联想图

#### 三级写入判定（Write Pipeline）

| 层级 | 判定方法 | 执行动作 |
| :--- | :--- | :--- |
| **L1 · Exact Hash** | 对 `(library_id, scope, subject, canonical_content, effective_interval)` 计算 SHA-256 规范哈希（保留 Linux 路径与命令参数大小写、保留否定词与日期） | 完全相同有效记录 → `skip`（若带新复验证据，可仅刷新 `verified_at` 并追加来源） |
| **L2 · IVF + `fact_key` 候选召回** | 取 IVF 最近 3 簇做 FP32 余弦筛出 $\ge$ 阈值候选，**并无条件并入同一 `fact_key` 的所有 `active` 记录**（即使路径完全变了、余弦不高也能命中！） | 交由决策器或返回冲突提示供 Agent 确认 |
| **L3 · 语义/策略动作决策** | 按 Agent 传入的 `on_conflict`（`auto` / `skip` / `merge` / `supersede` / `insert_new`）与内容兼容度执行 | ① 无新信息 → `skip`；② 补充细节/实体/标签 → `merge`；③ `tips` 同 `fact_key` 事实变更（如 `/srv/a` 迁至 `/opt/b`）→ **单事务 `supersede`**（插新行、写 `supersedes_id = old.id`、将旧行置 `status='superseded'` 并关闭有效期）；④ 无法自动判定 → 独立插入并标记关联冲突 |

#### 一跳联想图（修正 `DSH-Fast-IVF-RAG` `[c-1, c+1]` 错位）

- **相关簇矩阵**：对归一化簇中心矩阵 $C \in \mathbb{R}^{k \times 512}$ 计算 $C C^\top$，取每簇 Top-$m$（默认 $m = \min(6, k-1)$）建立有向邻接表 `related[a]` 及其转置 `related_rev[b]`。
- **全量与增量双路径**：
  - 全量建图：对每个节点 $i$，从本簇及 `related[c] ∪ related_rev[c]` 同作用域成员中选取 Top-6 语义出边，并支持写入显式类型边（`same_entity` / `next_step` / `same_context`）。
  - 增量插入：新节点路由入主簇 $c$，计算自身出边后，仅刷新 `related_rev[c]` 受影响邻居的 Top-6 并同步维护反向入边表 `in[j]`；若触发簇心滑动更新，同步按差集维护受影响的 `related` / `related_rev`。
  - 删除与压实：删除/归档立即写内存 `TombstoneSet` 双向过滤；当失效行 $> 10\%$、增量段 $> 5\%$ 基座或失效边 $> 15\%$ 时，后台异步触发无阻塞快照压实/重建。
- **一跳扩展配额**：按已选直接命中的 $S_i / \sum S$ 用最大余数法分配联想名额；联想候选须经过作用域、有效期、无精排混合分底线与去重校验，且联想节点不再作为二次种子。

---

## 4. Rust 底层算子、SIMD 与双 ONNX 推理优化方案

### 4.1 64-Byte 缓存行对齐的 Cluster-Contiguous CSR 内存快照与 RCU 无锁读

区别于 `DSH-Fast-IVF-RAG` 每次查询从 SQLite 读取 BLOB 并反序列化，本引擎在内存中为每个活跃库维护一份不可变 **RCU 快照**（通过 `arc_swap::ArcSwap<LibrarySnapshot>` 原子发布）：

```rust
#[repr(C, align(64))]
pub struct Row512(pub [f32; 512]); // 精确 2,048 Bytes = 32 条 64B 缓存行，保证硬件预取最优

pub struct LibrarySnapshot {
    pub epoch: u64,
    pub published_seq: u64,
    pub embedding_space: EmbeddingSpaceId, // 模型指纹 + 维度，防跨空间混算
    pub centers: Box<[Row512]>,            // k 个 L2 归一化簇中心
    pub offsets: Box<[u32]>,               // CSR 偏移 [k + 1]：第 c 簇向量位于 offsets[c]..offsets[c+1]
    pub vectors: Box<[Row512]>,            // 同簇连续排布，顺扫零随机访存
    pub row_to_doc: Box<[DocId]>,          // 行号 -> 稳定 DocId（跨压实不变）
    pub metadata: MetadataColumns,         // SoA 列式存 scope/status/verified_at/effective_at/hit/weight
    pub postings: InvertedIndex,           // 连续 posting 段 + 块最大贡献上界 (Block-Max)
    pub graph: AssociationGraph,           // 有界出边 out + 反向入边 in + 显式类型边
    pub delta: Arc<DeltaSegments>,         // 新写入尚未压实进主基座的不可变增量段
    pub tombstones: TombstoneSet,          // 删除/归档位图
}
```

- **单写多读零锁模型**：所有写请求经单库串行写队列先提交 SQLite WAL 事务（带单调 `seq`），再构建不可变增量段原子替换 `ArcSwap`。读路径仅做一次无锁 `load()` 拿到同一代快照贯穿整次检索，**绝不拿业务写锁、绝不读 SQLite BLOB**。需要“写后立即可查”时等待 `published_seq >= write_seq`。
- **内存占用估算**（单库 512 维净向量载荷）：

| 库规模（条数） | FP32 连续 Arena | FP16 净载荷 | SQ8 (`i8[512] + f32`) | 默认策略 |
| :---: | :---: | :---: | :---: | :--- |
| **10,000 条** | 19.53 MiB | 9.77 MiB | 4.88 MiB | **纯 FP32**（默认 4 探针仅扫 ~1.56 MiB，全放 L2/L3 缓存） |
| **50,000 条** | 97.66 MiB | 48.83 MiB | 24.41 MiB | **纯 FP32**（单库极快，无量化转换开销） |
| **100,000 条** | 195.31 MiB | 97.66 MiB | 48.83 MiB | 默认 FP32；高并发带宽受限时可选开启 **SQ8 粗排 + FP32 精算** |

### 4.2 SIMD 微内核与量化工程边界

- **运行时 ISA 分发**：初始化时通过 `is_x86_feature_detected!("avx2")` + `"fma"` 绑定函数指针（带可选 AVX-512 分支及跨平台标量回退），避免编译期硬绑特定 CPU。
- **单行 4-Way 展开点积**：每次迭代处理 32 个 `f32`（4 个独立 `__m256` 累加器消除 FMA 流水线数据相关），512 维恰好 16 轮无尾部残余；查询向量复制到对齐的 `Row512` 栈缓冲。
- **连续行 1×4 寄存器分块 GEMV**：在顺扫 `vectors[offsets[c]..offsets[c+1]]` 时，一次加载 8 维查询向量复用到 4 个连续候选行（减少查询向量寄存器重载与访存压力），尾部不足 4 行走单行内核。线程并行优先按簇切分，而非拆分单个 512 维点积。
- **SQ8 量化开启门槛（实事求是原则）**：对每行按对称尺度 $a_i = \max_j |v_{ij}| / 127$ 存 `i8[512] + f32 scale`，点积累加使用 `i32`（规避 AVX2 中间 `i16` 饱和溢出），粗排取 $\max(64, 4L)$ 条再做 FP32 精算。**仅当目标机实测同时满足 `dense Recall@L >= 0.99` 且纯内存检索 p95 提速 `>= 15%` 时才默认启用**；10k~50k 桌面常规规模直接 FP32 更快更简洁。

### 4.3 面向 `tips`/`notes` 的混合分词与 Block-Max 倒排算子

- **混合分词器（纯 Rust，零 Python/`jieba` 依赖）**：
  - **结构化保护层**（`tips` 核心）：完整提取并索引 Windows 路径（盘符/UNC/目录段/文件名/扩展名，按文件系统语义折叠）、Linux 路径（严格保留大小写）、IPv4/IPv6/CIDR、环境变量、命令行长选项（`--flag`），以及 `snake_case` / `camelCase` 原串 + 子词双索引。
  - **中文与拉丁混合层**：连续 CJK 片段生成重叠二字词（bigram，权重 `1.0`）+ 低权单字（unigram，权重 `0.25`，不跨标点与拉丁边界），彻底规避 SQLite FTS5 trigram 无法命中中文二字词的问题；`notes` 额外保留否定词、程度词与时间标记。
- **Block-Max 剪枝 + 固定容量小顶堆 Top-$L$**：
  - 倒排存储为 `term_id -> 连续 sorted (doc_id, tf)` 分块数组，每块记录最大 BM25 贡献上界；
  - 独立词法检索维护固定容量 $L$ 的 `BinaryHeap<Reverse<(OrderedFloat, DocId)>>`，堆满后仅当块上界**严格小于**堆底时安全跳过（保留同分破平机会）；彻底取代全量 `sort`。

### 4.4 双 ONNX 模型（`ort`）分发策略、推理与批处理优化

#### 零打包轻量化策略（不随应用打包 ONNX 模型）

- **安装包 / `dist/` 严格不内置任何 ONNX 模型权重**，避免发行包体积膨胀数百 MB。
- **两枚独立一键下载按钮（按需自动拉取）**：
  1. **下载 Embedding 模型**（`Xenova/bge-small-zh-v1.5`，`onnx/model_quantized.onnx` q8 ~24 MB + `tokenizer.json` + `tokenizer_config.json` + `config.json`），默认拉取自国内高速镜像 `https://hf-mirror.com`（支持配置自定义镜像前缀）。
  2. **下载 Reranker 模型**（默认 `Xenova/bge-reranker-base` q8 ~266 MB，可选 `fp16` / `q4f16` 变体，亦支持手动指向本机已有的 `bge-reranker-v2-m3-ONNX` 等兼容模型目录）。
  - 下载过程统一写入 `.part` 临时文件并在校验完整后原子 `rename` 落盘，支持实时进度展示、防重复并发下载与取消；绝不破坏已存在的不完整文件。
- **启动与运行期本地目录自动探测**：
  - 每次启动及运行期（5 秒缓存刷新）自动检测 `<data_dir>/rag/models/`（及用户手动绑定的本地目录）是否存在这两个模型的完整资产（`config.json` + `tokenizer.json` + `onnx/*.onnx` 或根目录 `*.onnx`）；检测到即自动就绪，无需重复下载。
- **未下载时的优雅降级**：
  - 缺少 Embedding 模型时：自动退回 512 维 FNV-1a 词法向量 + 全库内存 BM25（硬匹配与关键词检索 100% 正常，并在 UI 引导一键下载解锁语义召回）。
  - 缺少 Reranker 模型时：自动跳过精排走 5 维混合终分（零报错，下载后即时热加载生效，无需重启应用）。

| 模型角色 | 推荐默认模型与目录约定 | 核心技术规格 |
| :--- | :--- | :--- |
| **Embedding 模型** | `<data_dir>/rag/models/bge-small-zh-v1.5/`<br>(`onnx/model_quantized.onnx`, q8 ~24 MB) | 512 维，CLS 池化 + L2 归一化；查询加前缀 `"为这个句子生成表示以用于检索相关文章："`，文档不加；缺失时自动降级 512 维 FNV-1a 词法向量 |
| **Reranker 模型** | `<data_dir>/rag/models/bge-reranker-base/` (q8 ~266 MB)<br>或指向本地已有 **`bge-reranker-v2-m3-ONNX`** (`onnx/model_int8.onnx`) | 自动扫描本地目录（含 `config.json` + `tokenizer.json` + `*.onnx`），不随程序打包，由 UI 按钮一键拉取或本地指认；单 logit 过 `sigmoid` |

**推理引擎 4 项关键优化**：
1. **防线程过订阅的 Session 拓扑**：以 8 物理核桌面机为基线，Embedding 与 Reranker 各自拥有独立阻塞推理工作队列（绝不在 Tokio 异步工作线程直接跑 `Session::run`），ORT 设 `inter_op = 1`、`embedding intra_op = 2`、`reranker intra_op = 4`、Rayon 检索专用池 `2` 线程，并与 Qt QML 渲染线程错峰预算。
2. **模型生命周期管理**：Embedding（~24 MB）懒加载后常驻；Reranker（~266–560 MB）懒加载，**空闲 10 分钟且无在途请求时自动释放 Session**（可在 GUI 配置常驻或缩短超时）。
3. **Query Embedding LRU 缓存**：容量 `1,024` 项（仅约 2 MiB），缓存键绑定 `(model_fingerprint, tokenizer_hash, prefix_ver, max_len, raw_query)`（不做会破坏 Linux 路径大小写的归一化）。
4. **Reranker 长度分桶动态批处理 + 自适应早停门控**：
   - 先对 `(query, condensed_doc)` 成对分词，按总 token 数排序分入 `64 / 128 / 192 / 256` 长度桶，每批 4–8 条并限制 `batch_size × padded_len`，消除单条长文拖慢整批 padding 的浪费；
   - **Adaptive Early-Skip**：无精排初排满足以下条件时可安全跳过 Reranker：① `tips` 命中唯一完整目标结构化键且所有限定条件满足；② 或一般查询 `top1 >= 0.82`、领先第二名 `>= 0.15` 且 dense 与 BM25 首位一致；**`notes` 遇到否定词、时间转折或冲突偏好时强制走精排**。

---

## 5. SQLite 分库存储架构与完整 DDL Schema

采用 **「1 个全局注册库 + N 个独立单库 SQLite 文件」** 架构（均启用 `PRAGMA journal_mode = WAL; PRAGMA synchronous = NORMAL; PRAGMA foreign_keys = ON; PRAGMA busy_timeout = 4000;`）：

```text
<data_dir>/rag/
├── rag_registry.sqlite            # 全局库注册、互斥绑定、Ed25519 公钥、权限、LAN 配置、审计日志
├── rag_runtime.json               # 当前常驻引擎原子发现文件 (pid / instance_id / port / proto)
├── rag.lock                       # OS 命名锁占位文件
├── keys/                          # 可选：本机 CLI 受 NTFS ACL 保护的私钥文件（仅当前用户可读）
├── models/                        # ONNX 模型目录 (bge-small-zh-v1.5 / bge-reranker-*)
└── libraries/
    ├── <lib_id_1>.sqlite          # 独立 tips 库文件（易备份、导出、迁移、物理隔离）
    └── <lib_id_2>.sqlite          # 独立 notes 库文件
```

### 5.1 跨库生命周期状态机（解决 WAL 跨库无原子提交问题）

由于 SQLite WAL 无法跨两个独立 `.sqlite` 文件做崩溃原子事务，`rag_registry.sqlite` 中的 `libraries.lifecycle_state` 严格遵循状态机：
- **建库**：Registry 先写 `creating` → 初始化 `<lib_id>.sqlite` 全部表结构与 `meta` → Registry 更新为 `ready`（仅 `ready` 库可被绑定激活）。
- **删库**：Registry 单事务内先禁用该库所有绑定并置 `deleting` → 引擎排空在途读快照与关闭句柄 → 移走/删除 `.sqlite` 文件 → Registry 物理清理或留存删除记录。
- **启动自愈**：每次引擎启动自动扫描未完成的 `creating` / `deleting` 记录，幂等续做清理。

### 5.2 `rag_registry.sqlite` 核心 DDL

```sql
-- 1. 记忆库注册表
CREATE TABLE IF NOT EXISTS libraries (
    id              TEXT PRIMARY KEY,              -- UUIDv7 / slug
    name            TEXT NOT NULL,
    lib_type        TEXT NOT NULL CHECK (lib_type IN ('tips', 'notes')),
    description     TEXT NOT NULL DEFAULT '',
    lifecycle_state TEXT NOT NULL DEFAULT 'creating'
                    CHECK (lifecycle_state IN ('creating', 'ready', 'deleting')),
    db_rel_path     TEXT NOT NULL,                 -- libraries/<id>.sqlite
    scoring_json    TEXT NOT NULL DEFAULT '{}',    -- 可覆盖默认双库混合权值与阈值
    created_at      INTEGER NOT NULL,
    updated_at      INTEGER NOT NULL
);

-- 2. 平台访问授权与“同平台同类库唯一生效”硬约束表
CREATE TABLE IF NOT EXISTS library_bindings (
    id              INTEGER PRIMARY KEY AUTOINCREMENT,
    library_id      TEXT NOT NULL REFERENCES libraries(id) ON DELETE CASCADE,
    lib_type        TEXT NOT NULL CHECK (lib_type IN ('tips', 'notes')), -- 冗余自 libraries，支撑部分唯一索引
    platform_id     TEXT NOT NULL,                 -- antigravity | codex | dsh | 自定义 LAN 平台标识
    is_allowed      INTEGER NOT NULL DEFAULT 1 CHECK (is_allowed IN (0, 1)),
    is_active       INTEGER NOT NULL DEFAULT 0 CHECK (is_active IN (0, 1)),
    perm_mask       INTEGER NOT NULL DEFAULT 1,    -- 细粒度权限位掩码 (见第 6 节)
    updated_at      INTEGER NOT NULL,
    UNIQUE(library_id, platform_id)
);

-- 数据库层硬保证：同一平台、同一库类型（tips 或 notes）至多只能有 1 个库处于生效状态！
CREATE UNIQUE INDEX IF NOT EXISTS uq_active_lib_per_platform_type
    ON library_bindings(platform_id, lib_type)
    WHERE is_active = 1;

-- 3. Ed25519 公钥管理表（支持平台独立密钥与多平台共用密钥，服务端只存公钥！）
CREATE TABLE IF NOT EXISTS auth_keys (
    key_id              TEXT PRIMARY KEY,          -- 如 amk_ag_01 / amk_lan_shared_01
    label               TEXT NOT NULL,
    key_mode            TEXT NOT NULL CHECK (key_mode IN ('per_platform', 'shared')),
    public_key_b64      TEXT NOT NULL,             -- 32-byte Ed25519 公钥 (Base64url)
    allowed_platforms   TEXT NOT NULL,             -- JSON 数组: ["antigravity"] 或 ["codex","dsh","ubuntu-126"]
    max_perm_mask       INTEGER NOT NULL,          -- 密钥级权限上限（最终权限取与库绑定权限的交集）
    allow_lan           INTEGER NOT NULL DEFAULT 0 CHECK (allow_lan IN (0, 1)),
    created_at          INTEGER NOT NULL,
    expires_at          INTEGER,                   -- 可选过期时间
    revoked_at          INTEGER                    -- 非空即吊销
);

-- 4. 防重放 Nonce 持久表（仅保留时间窗内记录，重启不失防重放）
CREATE TABLE IF NOT EXISTS auth_nonces (
    key_id      TEXT NOT NULL,
    nonce       TEXT NOT NULL,
    expires_at  INTEGER NOT NULL,
    PRIMARY KEY (key_id, nonce)
);
CREATE INDEX IF NOT EXISTS idx_auth_nonces_exp ON auth_nonces(expires_at);

-- 5. 全局服务与局域网配置
CREATE TABLE IF NOT EXISTS rag_settings (
    k   TEXT PRIMARY KEY,                          -- lan_enabled / lan_bind_addr / lan_port / cidr_allowlist / tls_mode / ...
    v   TEXT NOT NULL
);

-- 6. 安全与操作审计日志
CREATE TABLE IF NOT EXISTS audit_logs (
    id               INTEGER PRIMARY KEY AUTOINCREMENT,
    ts               INTEGER NOT NULL,
    key_id           TEXT,                         -- 实际验签密钥 ID（共享密钥归因至持钥群体）
    claimed_platform TEXT NOT NULL,
    remote_ip        TEXT NOT NULL,
    library_id       TEXT,
    action           TEXT NOT NULL,                -- query / add / update / delete / batch_pull / batch_mutate / ...
    status_code      INTEGER NOT NULL,
    error_code       TEXT,
    latency_ms       INTEGER NOT NULL,
    detail_json      TEXT
);
CREATE INDEX IF NOT EXISTS idx_audit_ts ON audit_logs(ts DESC);
```

### 5.3 单库 `libraries/<lib_id>.sqlite` 核心 DDL

```sql
-- 1. 记忆主表（支持版本演进、创建/修改溯源、时效分离、命中与有效性统计、向量 BLOB 持久化）
-- 注：以下命中/召回/有效性及修改历史统计仅向 GUI 人类用户开放，Agent API/CLI 默认响应不吐出冗余统计噪声
CREATE TABLE IF NOT EXISTS memories (
    id                  INTEGER PRIMARY KEY AUTOINCREMENT,
    external_key        TEXT,                          -- 可选外部稳定键（便于 JSON 幂等导入）
    content             TEXT NOT NULL,                 -- 简练自然语言正文
    subject             TEXT NOT NULL DEFAULT '',      -- 轻量实体主体
    fact_key            TEXT NOT NULL DEFAULT '',      -- 规范事实键 (用于去重与 supersede)
    scope               TEXT NOT NULL DEFAULT 'global',-- 作用域 (如 project:Agent_Manage / env:lan / user:default)
    entities_json       TEXT NOT NULL DEFAULT '[]',    -- JSON 字符串数组
    tags_json           TEXT NOT NULL DEFAULT '[]',    -- JSON 字符串数组
    created_by_platform TEXT NOT NULL DEFAULT 'unknown', -- 创建方平台标识 (antigravity/codex/dsh/gui_user/lan:...)
    created_by_key_id   TEXT NOT NULL DEFAULT '',      -- 创建方验签密钥 ID
    updated_by_platform TEXT NOT NULL DEFAULT 'unknown', -- 最后一次修改方平台标识或 gui_user
    updated_by_key_id   TEXT NOT NULL DEFAULT '',      -- 最后一次修改方密钥 ID
    status              TEXT NOT NULL DEFAULT 'active'
                        CHECK (status IN ('active', 'superseded', 'archived', 'deleted')),
    supersedes_id       INTEGER REFERENCES memories(id),
    weight              REAL NOT NULL DEFAULT 1.0,     -- 人工权重 [0.0, 2.0]
    recall_count        INTEGER NOT NULL DEFAULT 0,    -- 累计命中/召回返回给 Agent 的次数（分母）
    hit_count           INTEGER NOT NULL DEFAULT 0,    -- 累计 Agent 反馈有效的次数（分子；UI 有效性 = hit_count / recall_count × 100%）
    decayed_recall      REAL NOT NULL DEFAULT 0.0,     -- 30天衰减召回值 (用于 F_i)
    decayed_hit         REAL NOT NULL DEFAULT 0.0,     -- 30天衰减有效反馈值 (用于 F_i)
    last_hit_at         INTEGER,
    effective_at        INTEGER NOT NULL,              -- notes 偏好/事件生效时间
    verified_at         INTEGER NOT NULL,              -- tips 事实变更/复验时间
    created_at          INTEGER NOT NULL,
    updated_at          INTEGER NOT NULL,              -- 仅实质内容变更更新
    archived_at         INTEGER,                       -- NULL 表示活跃版本
    content_hash        TEXT NOT NULL,                 -- SHA-256 规范哈希
    cluster_id          INTEGER,
    embed_space         TEXT NOT NULL DEFAULT '',      -- 模型指纹 + 维度
    vec                 BLOB                           -- 512 × f32 原始小端字节 (2048 B)
);

-- 1B. 节点修改历史表（记录每次 Agent 或 GUI 人工编辑，支持单条删除修改记录或随节点级联删除）
CREATE TABLE IF NOT EXISTS memory_revisions (
    rev_id              INTEGER PRIMARY KEY AUTOINCREMENT,
    mem_id              INTEGER NOT NULL REFERENCES memories(id) ON DELETE CASCADE,
    rev_no              INTEGER NOT NULL,
    prev_content        TEXT NOT NULL,
    new_content         TEXT NOT NULL,
    prev_meta_json      TEXT NOT NULL DEFAULT '{}',    -- 修改前 subject/fact_key/tags/entities/weight 快照
    new_meta_json       TEXT NOT NULL DEFAULT '{}',    -- 修改后元数据快照
    editor_platform     TEXT NOT NULL,                 -- antigravity | codex | dsh | gui_user | lan:...
    editor_key_id       TEXT NOT NULL DEFAULT '',
    change_type         TEXT NOT NULL CHECK (change_type IN ('edit', 'merge', 'supersede', 'gui_edit', 'batch_update')),
    change_note         TEXT NOT NULL DEFAULT '',
    edited_at           INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_revisions_mem ON memory_revisions(mem_id, rev_no DESC);

CREATE UNIQUE INDEX IF NOT EXISTS uq_mem_active_hash
    ON memories(content_hash) WHERE archived_at IS NULL AND status = 'active';
CREATE UNIQUE INDEX IF NOT EXISTS uq_mem_external_key
    ON memories(external_key) WHERE external_key IS NOT NULL;
CREATE INDEX IF NOT EXISTS idx_mem_active_fact_key
    ON memories(fact_key, id) WHERE archived_at IS NULL AND fact_key <> '';
CREATE INDEX IF NOT EXISTS idx_mem_active_verified
    ON memories(verified_at DESC, id DESC) WHERE archived_at IS NULL;
CREATE INDEX IF NOT EXISTS idx_mem_active_effective
    ON memories(effective_at DESC, id DESC) WHERE archived_at IS NULL;
CREATE INDEX IF NOT EXISTS idx_mem_cluster
    ON memories(cluster_id) WHERE archived_at IS NULL;
CREATE INDEX IF NOT EXISTS idx_mem_supersedes ON memories(supersedes_id);

-- 2. IVF 簇中心表
CREATE TABLE IF NOT EXISTS clusters (
    id          INTEGER PRIMARY KEY,
    centroid    BLOB NOT NULL,
    size        INTEGER NOT NULL DEFAULT 0,
    label       TEXT NOT NULL DEFAULT '',
    updated_at  INTEGER NOT NULL
);

-- 3. 一跳联想边表（支持语义边与显式类型边）
CREATE TABLE IF NOT EXISTS edges (
    src         INTEGER NOT NULL REFERENCES memories(id) ON DELETE CASCADE,
    dst         INTEGER NOT NULL REFERENCES memories(id) ON DELETE CASCADE,
    edge_type   TEXT NOT NULL DEFAULT 'semantic'
                CHECK (edge_type IN ('semantic', 'same_entity', 'next_step', 'same_context')),
    sim         REAL NOT NULL,
    PRIMARY KEY (src, dst, edge_type)
);
CREATE INDEX IF NOT EXISTS idx_edges_dst ON edges(dst);

-- 4. 倒排词表、倒排项与文档长度（用于 BM25 持久化与冷启动快速装载）
CREATE TABLE IF NOT EXISTS terms (
    term_id     INTEGER PRIMARY KEY AUTOINCREMENT,
    term        TEXT NOT NULL UNIQUE,
    df          INTEGER NOT NULL DEFAULT 0
);
CREATE TABLE IF NOT EXISTS postings (
    term_id     INTEGER NOT NULL REFERENCES terms(term_id) ON DELETE CASCADE,
    mem_id      INTEGER NOT NULL REFERENCES memories(id) ON DELETE CASCADE,
    tf          INTEGER NOT NULL,
    PRIMARY KEY (term_id, mem_id)
) WITHOUT ROWID;
CREATE INDEX IF NOT EXISTS idx_postings_mem ON postings(mem_id);

CREATE TABLE IF NOT EXISTS docstats (
    mem_id      INTEGER PRIMARY KEY REFERENCES memories(id) ON DELETE CASCADE,
    doc_len     INTEGER NOT NULL
) WITHOUT ROWID;

-- 5. 批量维护幂等日志（单库单事务防重复重放）
CREATE TABLE IF NOT EXISTS batch_ops (
    client_op_id TEXT NOT NULL,
    caller_id    TEXT NOT NULL,
    payload_hash TEXT NOT NULL,
    result_json  TEXT NOT NULL,
    created_at   INTEGER NOT NULL,
    PRIMARY KEY (client_op_id, caller_id)
);

-- 6. 单库元数据（tokenizer_ver / embed_space / seq / cluster_at / k）
CREATE TABLE IF NOT EXISTS meta (
    k   TEXT PRIMARY KEY,
    v   TEXT NOT NULL
);
```

---

## 6. 安全体系：Ed25519 公私钥鉴权、细粒度 RBAC 与局域网防护

### 6.1 细粒度权限位模型（Bitmask + 快捷角色预设）

每个库针对每个允许访问的平台单独配置 `perm_mask`（64 位掩码），GUI 提供直观勾选与一键预设：

| 权限位 | 二进制值 | 含义说明 |
| :--- | :---: | :--- |
| `READ` | `1 << 0` (`1`) | 允许默认混合检索、单条读取、列表查看与统计 |
| `HARD_QUERY` | `1 << 1` (`2`) | 允许硬匹配（精确/子串/正则/标签/实体）与自定义排序 |
| `CREATE` | `1 << 2` (`4`) | 允许单条新增（`add`）与采用反馈（`feedback`） |
| `UPDATE` | `1 << 3` (`8`) | 允许单条修改（`update`）与事实替换（`supersede`） |
| `DELETE` | `1 << 4` (`16`) | 允许单条软删除/归档（`delete`） |
| `BATCH_WRITE` | `1 << 5` (`32`) | 允许通过 JSON 批量增/改/删（`batch_mutate`） |
| `EXPORT` | `1 << 6` (`64`) | 允许批量拉取与导出 JSON（`batch_pull`） |
| `ADMIN` | `1 << 7` (`128`) | 允许触发重建索引、查看审计与修改库级配置（常规 Agent 默认不授） |

- **快捷预设**：
  - **只读（`readonly`）**：`READ | HARD_QUERY`（适合只查不改的辅助 Agent 或共享终端）
  - **仅追加（`append_only`）**：`READ | HARD_QUERY | CREATE`（允许记录新经验，但**禁止修改/删除/批量覆盖**，极佳防误删护栏）
  - **受限维护（`maintainer_no_batch`）**：`READ | HARD_QUERY | CREATE | UPDATE | DELETE`（允许单条维护，**禁止批量写与全量导出**）
  - **完全维护（`full_agent`）**：`READ | HARD_QUERY | CREATE | UPDATE | DELETE | BATCH_WRITE | EXPORT`

### 6.2 Ed25519 无状态请求签名协议（`AM1`）

- **零明文密钥传输**：服务端仅保存 32 字节 Ed25519 公钥；私钥在 GUI 生成时仅一次性导出给用户/目标平台（或写入受当前用户 Windows ACL 保护的本地私钥文件）。
- **独立密钥 vs 共用密钥的严格安全语义**：
  - **独立密钥（`per_platform`，推荐默认）**：每台设备/平台独占一对公私钥，`allowed_platforms` 仅含单个标识，审计精确归因到具体平台。
  - **共用密钥（`shared`，便捷场景）**：多平台或多台局域网设备共用一对密钥，`allowed_platforms` 为允许列表；请求通过 `X-AM-Platform` 声明当前目标平台。
  - **最终生效权限 = `key.max_perm_mask ∩ library_binding(claimed_platform).perm_mask`**（同时强制要求 `claimed_platform ∈ key.allowed_platforms` 且 `library_binding.is_allowed == 1`）。
  - **审计边界明示**：共用私钥意味着持钥群体内彼此等价，审计日志将同时记录 `key_id` 与 `claimed_platform`，归因语义明确为“持钥群体”。
- **签名头与规范签名串**：
  - 必传请求头：`X-AM-Key-Id`、`X-AM-Platform`、`X-AM-Timestamp`（Unix 秒）、`X-AM-Nonce`（≥16 字节随机 Base64url）、`X-AM-Signature`（Ed25519 签名 Base64url）。
  - 规范签名串（按 LF `\n` 拼接，**无尾换行**）：
    ```text
    AM1
    <X-AM-Key-Id>
    <X-AM-Platform>
    <X-AM-Timestamp>
    <X-AM-Nonce>
    <UPPER_HTTP_METHOD>
    <HTTP_AUTHORITY>
    <RAW_PATH_AND_QUERY>
    <LOWER_HEX_SHA256_OF_RAW_BODY>
    ```
  - **验签与防重放流程**：① 校验 `|now - timestamp| <= 60s` → ② 查 `auth_keys` 确认未吊销未过期、若来自非 loopback 则必须 `allow_lan == 1` → ③ 验证 Ed25519 签名 → ④ 原子写入 `auth_nonces(key_id, nonce, expires_at)`，重复直接 `401 REPLAY_DETECTED`。

### 6.3 本地与局域网安全边界

| 安全维度 | 本机回环 (`127.0.0.1`) | 局域网开放 (`0.0.0.0` / 指定网卡，**默认关闭**) |
| :--- | :--- | :--- |
| **身份鉴权** | 默认由 CLI 自动用受 NTFS ACL 保护的本机私钥签名（可选在 GUI 开关本地免签仅作调试，默认开启签名） | **强制 Ed25519 签名**，无例外免签 |
| **传输加密** | Loopback HTTP | **推荐强制自签名 HTTPS/TLS**（GUI 一键生成并展示证书 SHA-256 指纹供 LAN 客户端钉扎，防止局域网窃听与篡改；若用户显式选择局域网纯 HTTP，须弹出醒目安全确认） |
| **来源与主机防线** | 严格校验 `Host` 头（仅允许 `127.0.0.1` / `localhost`）+ 拒绝浏览器跨域 `Origin`，防 DNS Rebinding | 额外强制 **源 IP CIDR 白名单**（默认仅允许 RFC1918 内网段如 `192.168.0.0/16`，可收紧到单 IP）+ 按 `key_id` 令牌桶限流 |

---

## 7. Agent 友好接口契约（HTTP API / CLI / 硬匹配 / 多维排序 / 批量维护）

所有端点前缀为 `/v1/rag`，CLI 命令统一为 `agent-manage rag <subcommand> --json`，两者共享完全一致的 JSON Schema，最大化节省 Agent 上下文 Token。

### 7.1 端点与 CLI 映射总览

| 能力 | HTTP 端点 | CLI 子命令 | 所需权限位 |
| :--- | :--- | :--- | :--- |
| 健康检查与引擎探活 | `GET /v1/health` | `agent-manage rag status --json` | 公开（仅返回版本与实例 ID） |
| 查看可访问/活跃库 | `GET /v1/rag/libraries` | `agent-manage rag libraries --platform <p> --json` | `READ` |
| 混合/硬匹配查询 | `POST /v1/rag/query` | `agent-manage rag query --lib tips\|notes --q "..." --json` | `READ`（硬匹配另需 `HARD_QUERY`） |
| 单条读取 / 列表浏览 | `GET /v1/rag/memories/:id`<br>`POST /v1/rag/memories/list` | `agent-manage rag get <id>`<br>`agent-manage rag list --lib tips --json` | `READ` |
| 单条写入（含去重/替换） | `POST /v1/rag/memories` | `agent-manage rag add --lib tips --content "..." --json` | `CREATE`（`supersede` 另需 `UPDATE`） |
| 单条修改 | `PATCH /v1/rag/memories/:id` | `agent-manage rag update <id> --content "..." --json` | `UPDATE` |
| 单条删除/归档 | `DELETE /v1/rag/memories/:id` | `agent-manage rag delete <id> --json` | `DELETE` |
| 有效采用反馈（更新 $h$） | `POST /v1/rag/feedback` | `agent-manage rag feedback --ids 12,18 --json` | `CREATE` |
| 批量拉取/导出 JSON | `POST /v1/rag/batch/pull` | `agent-manage rag pull --lib tips --out dump.json` | `EXPORT` |
| 批量 JSON 增/改/删 | `POST /v1/rag/batch/mutate` | `agent-manage rag mutate --lib tips --file ops.json` | `BATCH_WRITE` (+ 对应增/改/删位) |
| 库统计与索引状态 | `GET /v1/rag/stats` | `agent-manage rag stats --lib tips --json` | `READ` |

> **目标库定位规则**：请求可只传 `lib_type: "tips" | "notes"`，引擎自动路由至当前平台已激活的唯一对应库（无激活库则返回 `NO_ACTIVE_LIBRARY`）；若同时具备权限，也支持显式传 `library_id` 指定目标库。

### 7.2 核心查询契约（默认混合预设 + 硬匹配 + 多维排序 + 可选参数）

```json
// POST /v1/rag/query
{
  "lib_type": "tips",                 // "tips" | "notes"（或显式指定 "library_id"）
  "query": "10.0.10.21 ssh 密钥路径",
  "mode": "hybrid",                   // "hybrid" (默认预设) | "hard_match"
  "top_k": 5,                         // 可选，默认 5，上限 50
  "include_associations": true,       // 可选，默认 true（仅 hybrid 生效）
  "rerank": "auto",                   // 可选："auto"(自适应门控) | "on" | "off"
  "sort_by": "score",                 // 可选："score"(默认) | "created_at" | "updated_at" | "verified_at" | "effective_at" | "hit_count" | "hit_rate"
  "sort_order": "desc",               // 可选："desc"(默认) | "asc"
  "hard_match": {                     // 仅 mode="hard_match" 或作为 hybrid 前置硬过滤时可选填写
    "match_type": "contains",         // "exact" | "contains" | "prefix" | "regex"
    "case_sensitive": false,
    "fields": ["content", "subject", "fact_key", "entities", "tags"]
  },
  "filters": {                        // 全模式通用可选过滤
    "scope": "env:lan/windows-host",
    "tags_any": ["ssh", "lan"],
    "tags_all": [],
    "entities_any": ["10.0.10.21"],
    "subject": null,
    "fact_key_prefix": "infra:ssh:",
    "include_archived": false,        // true 时允许查询历史被 supersede 的版本
    "at_time": null,                  // 可选 ISO8601 历史时点回溯查询
    "time_range": { "field": "created_at", "from": null, "to": null },
    "min_weight": null
  },
  "compact": true                     // 默认 true：省略冗余调试字段以节省 Agent token
}
```

- **硬匹配与排序安全边界**：
  - `regex` 使用 Rust 线性时间 `regex` 引擎（免疫回溯型 ReDoS），同时限制正则长度（≤256 字符）、编译字节上限、单条文本扫描长度与总查询截止时间（默认 300 ms）。
  - 按 `hit_rate` 排序时：响应展示原始 `hit_rate = hit_count / max(recall_count, 1)`，排序键采用先验平滑值 `(hit_count + 1) / (recall_count + 4)`（或 Wilson 下界）并以 `id` 稳定破同分，防止 `1/1 = 100%` 低样本霸榜。

### 7.3 批量拉取导出（`batch_pull`）与批量维护（`batch_mutate`）

- **`batch_pull`（快照游标分页导出 JSON）**：
  - 支持 `cursor`（复合键 `(id, updated_at)`）、`limit`（默认 500，最大 2000）、`include_archived`、`include_vectors`（默认 `false`，避免巨大浮点数组撑爆上下文），长导出支持固定快照版本号防分页漂移。
- **`batch_mutate`（单库单事务 JSON 批量增/改/删）**：
  ```json
  // POST /v1/rag/batch/mutate
  {
    "lib_type": "tips",
    "client_op_id": "op_20261209_ssh_sync_01",  // 幂等键：同载荷重试返回原回执，异载荷报错 IDEMPOTENCY_CONFLICT
    "atomic": true,                              // 默认 true：单事务全成功或全回滚
    "dry_run": false,                            // true 时完整执行校验/去重预判并回滚，不占幂等键
    "ops": [
      { "op": "upsert", "external_key": "ssh:126", "fact_key": "infra:ssh:126", "content": "...", "tags": ["ssh"], "on_conflict": "supersede" },
      { "op": "update", "id": 42, "content": "...", "verified_at": "2026-12-09T09:00:00Z" },
      { "op": "delete", "id": 19, "hard": false }
    ]
  }
  ```
  - 保护护栏：单次上限 `500` 条操作、请求体上限 `4 MiB`；按所需细分权限校验（如 `ops` 中含 `delete` 则除 `BATCH_WRITE` 外还必须拥有 `DELETE` 权限）。

### 7.4 统一错误码规范

| 错误码 | HTTP | 语义与 Agent 应对指引 |
| :--- | :---: | :--- |
| `UNAUTHORIZED` | 401 | 签名缺失/非法、密钥已吊销或过期 |
| `REPLAY_DETECTED` | 401 | 时间戳超窗（±60s）或 Nonce 重复 |
| `FORBIDDEN_PLATFORM` | 403 | 当前密钥不允许声明该 `platform_id`，或该平台不在库白名单内 |
| `FORBIDDEN_PERM` | 403 | 缺少对应细粒度权限位（如 `BATCH_WRITE` / `DELETE` / `EXPORT`） |
| `NO_ACTIVE_LIBRARY` | 404 | 当前平台尚未激活对应类型（`tips` 或 `notes`）的库 |
| `DUPLICATE_CONFLICT` | 409 | 命中 Exact Hash 或 `fact_key` 冲突且策略要求人工确认 |
| `IDEMPOTENCY_CONFLICT` | 409 | 复用 `client_op_id` 但请求体摘要不一致 |
| `INVALID_REGEX` / `QUERY_TIMEOUT` | 400 / 408 | 硬匹配正则非法、超限或超时 |
| `PAYLOAD_TOO_LARGE` | 413 | 批量维护超出条数或字节上限 |

---

## 8. 全平台内置 RAG Skill 规范（`agent-manage-rag`）

与现有 `agent-manage-cli` 一样，`agent-manage-rag` 作为 **内置全平台通用 Skill** 出现在 Antigravity / Codex / dsh 的 Skill 列表顶部（默认关闭，用户一键启用即可跨平台生效）。其核心指令设计聚焦**精准触发、克制写入、低 Token 消耗**：

1. **何时主动检索（Read Discipline）**：
   - **任务起手先查 `tips`**：遇到涉及本地项目结构、SSH/服务器/设备、构建脚本、环境变量、历史工具位置或“去看看之前那个 X”时，**先执行一次 `agent-manage rag query --lib tips` 再动手全盘探索**，直接命中已有事实。
   - **涉及偏好/风格/长期协作查 `notes`**：开始新项目设计、文风/技术栈决策或用户提及历史约定前，查询 `notes` 补齐用户画像。
2. **何时主动写入（Write Discipline）**：
   - **写入 `tips`**：完成一次耗时探索后（摸清目录结构、验证可用的编译/SSH 命令、定位到关键路径/设备/排坑结论），将**纯客观事实**浓缩为 1–2 句写入 `tips`（带 `fact_key` 与 `tags`）；若发现旧路径已变更，显式使用 `supersede` 更新。
   - **写入 `notes`**：用户明确表达偏好、约束、工作习惯、长期目标或分享重要背景事件时，简练写入 `notes`（带主体、维度与生效条件）。
3. **有效反馈闭环**：当检索返回的某条记忆真正帮助完成了任务，Agent 顺手上报一次 `feedback` 刷新 `hit_count`（不增加正文噪音）。
4. **维护与清理纪律**：当用户要求整理记忆库时，先 `pull` 拉取 JSON 或 `list` 检查，用 `dry_run: true` 预演 `batch_mutate` 后再正式提交；严格遵守当前平台权限边界，遇 `FORBIDDEN_PERM` 直接如实告知用户。

---

## 9. GUI 交互与库管理设计（Qt6 QML `RagView`）

延续 Agent Manage 现代液态玻璃风格，为避免把所有信息堆叠在一页导致拥挤卡顿，将 `RagView.qml` 设计为**两级平滑导航架构（总览卡片墙 ↔ 单库详情工作台）**，所有重交互面板与二次确认均采用毛玻璃浮层与平滑过渡动效。

> **人机信息可见性边界**：节点的完整统计数据（召回命中次数、反馈有效率百分比、创建/修改平台溯源与全部修改历史流水）**仅在 GUI 中向人类用户展示与管理**，Agent API/CLI 默认不返回这些内部统计与流水，既节省上下文 Token 又避免 Agent 被统计数字诱导。

### 9.1 第一级：RAG 总览页（引擎状态 + 双模型下载 + 卡片墙）

1. **顶部引擎与模型状态条（紧凑液态玻璃卡片）**：
   - **引擎状态**：实时显示常驻 RAG HTTP 引擎运行状态、端口、内存快照占用与**局域网服务总开关**（开启时展示监听地址、CIDR 白名单与 TLS 指纹，右侧附“密钥与局域网安全”弹窗入口）。
   - **双模型独立状态与一键下载区**（不随应用打包 ONNX 模型）：分别展示 **Embedding（`bge-small-zh-v1.5`）** 与 **Reranker（`bge-reranker`）** 的本地探测结果——本地目录存在时显示绿色 `已就绪`（附“打开目录 / 更换目录”）；缺失时直接展示**独立一键下载按钮**，点击后流式拉取并实时更新进度条，完成后热加载就绪。
2. **双分组库卡片墙（`tips` 事实库区 + `notes` 画像库区）**：
   - 右上角提供 `+ 新建库`（选择类型 `tips` / `notes`、名称、简介）、导入 JSON 建库按钮。
   - 每张库卡片展示：库名称、类型徽标、记录数/簇数、已授权平台图标小徽章，以及针对当前左侧所选平台的**一键启停开关**（打开时按 `uq_active_lib_per_platform_type` 自动平稳关闭同平台同类型的上一个生效库并弹 Toast 提示）。
   - **点击库卡片主体** → 平滑推入过渡动画进入该库的**「单库详情与管理工作台」**。

### 9.2 第二级：单库详情与管理工作台

顶部上下文栏包含：`← 返回总览` 面包屑、可就地编辑的库名称/简介、类型徽标、当前平台生效开关、快捷操作图标（导出 JSON / 批量导入 JSON / 手动重建聚类 / 删除库），下方通过液态玻璃 `SegmentedControl` 在 **4 个专属工作区** 间平滑切换：

#### Tab 1 · 节点列表与详情（分页防卡顿）
- **服务端分页浏览**：默认每页 **20 / 30 条**（支持切换 `20 / 50 / 100` 与跳页），仅按当前页从 SQLite 读取轻量列表字段，**绝不全量加载进 QML `ListView`**，十万级库亦丝滑无卡顿；顶部支持关键词快筛、按状态（活跃 / 历史替换 / 已归档）、按标签、按来源平台与按排序方式（时间 / 命中次数 / 有效性 / 权重）过滤。
- **节点列表项（紧凑辨认信息）**：每行展示 2 行正文摘要、`fact_key` / `tags` 小胶囊、创建时间、创建来源平台小图标、命中次数，以及**彩色有效性百分比徽章**（$\text{有效性} = \frac{\text{反馈有效次数}}{\text{命中次数}} \times 100\%$；`命中次数 = 0` 时显示 `—` 避免误导）。
- **点击节点项 → 平滑展开「节点完整信息页」（右侧滑出详情面板 / 毛玻璃子页）**：
  - **基础与结构化信息**：完整正文、`subject`、`fact_key`、`scope`、`entities`、`tags`、所属簇号、人工权重滑块、`supersedes_id` 版本链快捷跳转、以及**一跳联想邻居列表**（点击邻居可直接跳转至该邻居节点）。
  - **溯源与效果统计卡片（仅人类可见）**：
    - 创建时间（`created_at`）、最后一次修改时间（`updated_at`）、事实复验/生效时间（`verified_at` / `effective_at`）；
    - **创建来源**（如 Antigravity / Codex / dsh 图标 + 密钥标识）、**最后修改来源**（某平台 Agent 或“本地人工编辑”）；
    - **命中次数**（`recall_count`）、**反馈有效次数**（`hit_count`）、**有效性百分比**（如 `84.6% (11/13)`）与最近命中时间。
  - **节点编辑与历史修改记录管理**：
    - 点击“编辑节点”可修改正文、标签、实体、作用域与权重，保存后后台自动重新计算向量、刷新倒排与一跳边，并自动在 `memory_revisions` 中记入一条 `editor_platform = gui_user` 的修改记录（含前后文本 Diff 预览）；
    - 下方时间轴展示该节点的全部**修改记录**（显示修改时间、修改方平台/人工、变更类型、修改前后对比）；
    - 支持**删除单条修改记录**、**清空该节点修改记录**，以及**删除/归档节点**（均带毛玻璃二次确认弹窗，删除节点自动级联清理关联边与修改记录）。

#### Tab 2 · 检索调试实验室（Retrieval Playground）
- 输入测试查询，支持自由切换模式（`hybrid` / `hard_match`）、开/关 Reranker、开/关一跳联想、设置 `top_k` 与过滤条件并一键试跑。
- **实测性能与诊断仪表条**：直观展示本次检索的**总耗时、纯内存检索耗时（IVF + SIMD + BM25）、Embedding 耗时（标注是否命中 LRU）、Reranker 耗时（标注是否触发 early-skip）、探测簇列表、扫描行数、动态阈值 $\tau$ 与过滤丢弃条数**。
- **结果卡片与 6 维分数拆解**：每条直接命中用可视化堆叠进度条展示 `rerank / dense / bm25 / recency / feedback / weight` 六项得分贡献（若触发 `tips` 精确键保底则高亮标注），下方独立区域展示**一跳联想命中**及来源连线；点击任意结果可直接打开该节点详情页。

#### Tab 3 · 聚类可视化（2D 降维分布图）
- Rust 内核按当前库向量执行**高速抽样 2D 降维**（默认抽样上限 `600` 点，优先采用纯 Rust 确定性 **24 轮正交幂迭代 2D PCA**，毫秒级即时出图；可选触发后台异步 t-SNE 精细布局），前端通过高性能 `Canvas` / GPU 图层渲染。
- **交互能力**：
  - 按所属 IVF 簇自动分配主题谐调色并绘制柔和簇包络与簇心标签；
  - 支持**滚轮缩放、拖拽平移、一键复位视角**；
  - 点击图例可高亮/单独过滤某个簇，悬停散点实时浮现气泡预览（正文摘要、簇号、命中次数与有效性）；
  - **点击散点直接打开该节点完整信息页**；
  - **联动检索调试**：在 Tab 2 执行一次测试检索后，切到聚类视图可一键叠加显示**本次 Query 投影星标、命中的 Top-$m$ 探测簇高亮圈、直接命中点与一跳联想连线**，让 IVF + 一跳联想一目了然。

#### Tab 4 · 平台授权、权限矩阵与权值配置
- 针对当前库，逐平台配置“允许访问”、“是否对本平台激活生效”及细粒度权限预设/复选框（只读 / 仅追加 / 允许改删 / 禁止批量操作 / 禁止导出等）。
- 提供该库专属的 6 维混合权值、半衰期、动态阈值与 MMR $\lambda$ 可视化微调（附“恢复 `tips` / `notes` 推荐默认”按钮）。
- 全局弹窗入口：**Ed25519 密钥与局域网管理弹窗**（一键生成独立/共用公私钥、一次性导出私钥与客户端配置、吊销密钥、配置局域网 CIDR 白名单与查看近期请求审计日志）。

---

## 10. 分层性能验收目标、回归测试集与分阶段落地路线

### 10.1 诚实的分层延迟预算（避免把模型耗时与内存检索混为一谈）

> **测试基线**：热快照、热 ONNX Session、单交互请求、8 物理核现代桌面 CPU（支持 AVX2+FMA）、查询 16–48 token、默认探针数、$K = 5\text{–}10$。精排基准按 `bge-reranker-base int8`（每对总长 64–128 token）估算；`bge-reranker-v2-m3` 同测试集单列实测。各阶段 p95 不可直接线性相加，端到端按三条路径分别实测验收。

| 阶段 / 路径 | 10k 条目标 p95 | 100k 条目标 p95 | 主要影响因素与优化杠杆 |
| :--- | :---: | :---: | :--- |
| **纯内存检索引擎**（IVF + AVX2 FP32 + BM25 + 混合分 + MMR + 一跳） | **1 – 5 ms** | **3 – 15 ms** | 簇数、探针数、64B 对齐 CSR 顺扫、Block-Max 剪枝 |
| **Query Embedding**（`bge-small-zh` CPU q8，LRU 未命中） | **5 – 30 ms** | **5 – 30 ms** | 命中 1,024 项 LRU 时降至 `< 0.1 ms` |
| **Cross-Encoder Rerank**（`base int8`，Top-8，分桶批推） | **60 – 300 ms** | **60 – 300 ms** | 模型体积、候选数、桶内最大 token 长度、CPU 指令集 |
| **Cross-Encoder Rerank**（`base int8`，Top-16，分桶批推） | **120 – 600 ms** | **120 – 600 ms** | 配合自适应 early-skip 跳过高置信单解，大幅压低均值延迟 |

### 10.2 首版必过核心回归测试集

1. **纯词法路径召回**：一条完整文件路径/IP 仅靠词法命中（语义分低）时，在开/关 Reranker 两种模式下均能稳定返回，不被动态阈值误杀。
2. **事实版本迁徙与历史回溯**：同 `fact_key` 路径从 `/srv/a` 迁至 `/opt/b` 执行 `supersede` 后，默认查询只返回 `/opt/b`；带 `include_archived: true` 或指定历史 `at_time` 可准确找回 `/srv/a`。
3. **带否定/条件的偏好保护**：“平时喜欢 A，但晚上/出差改用 B”不被错误合并覆盖，且触发 `notes` 强制精排。
4. **互斥激活与权限硬约束**：同平台切换激活第二个 `tips` 库时数据库层确保仅 1 个生效；`append_only` 平台尝试 `update`/`delete`/`batch_mutate` 返回 `403 FORBIDDEN_PERM`。
5. **Ed25519 鉴权与防重放**：篡改 body 任意字节、复用 Nonce、超 60s 时间窗或使用未授权平台名均严格返回 `401/403`。
6. **幂等批量维护与回滚**：`batch_mutate` 中第 $N$ 条非法时整个事务完整回滚；同 `client_op_id` 重试返回原回执，改载荷重试返回 `409 IDEMPOTENCY_CONFLICT`。

### 10.3 分阶段实施路线（后续编码计划）

| 阶段 | 交付模块 | 分工建议 |
| :--- | :--- | :--- |
| **Phase 1 · 内核与存储地基** | `rag_registry.sqlite` / 单库 SQLite DDL（含 `memory_revisions` 修改历史与溯源字段）、状态机、混合分词、RCU `ArcSwap` 快照、AVX2/FMA SIMD 算子、自适应球面 KMeans++/MiniBatch-KMeans 增量与全量重建、双库混合打分与一跳图、2D PCA 降维接口、单测与回归集 | `gpt-6.2-sol`（后端主力）+ `gpt-6.2-astra`（SIMD/核心算子复核） |
| **Phase 2 · 双 ONNX 引擎、按需下载与服务鉴权** | `ort` Embedding/Reranker 工作队列与长度分桶、模型本地探测与流式下载器（不打包模型，`.part` 原子落盘 + 进度回调）、Axum HTTP(S) 服务、Ed25519 签名与防重放、OS 锁与 `rag_runtime.json`、薄 CLI 子命令 | `gpt-6.2-sol` |
| **Phase 3 · 全平台 Skill 与桌面 UI** | 内置 `agent-manage-rag` Skill、`CoreBridge` FFI 桥接、Qt6 QML `RagView` 两级液态玻璃工作台（总览卡片墙 + 双模型下载按钮 + 单库分页节点列表/节点详情与修改历史管理 + 检索调试仪表 + 聚类 2D 降维可视化 + 权限/密钥弹窗）与实机截屏验收 | **主代理 Gemini** |

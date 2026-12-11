<div align="center">
  <img src="ui/assets/app_icon.svg" alt="SynapseDock Logo" width="112" height="112" />
  <h1>SynapseDock</h1>
  <p><strong>本地多智能体统一管理与双 ONNX RAG 记忆中枢</strong></p>
  <p>
    <img src="https://img.shields.io/badge/Core-Rust-orange?style=flat-square&logo=rust" alt="Rust" />
    <img src="https://img.shields.io/badge/Desktop%20UI-C%2B%2B20%20%2B%20Qt6%20QML-41CD52?style=flat-square&logo=qt" alt="Qt6 QML" />
    <img src="https://img.shields.io/badge/RAG-SQLite%20%2B%20Dual%20ONNX-3B82F6?style=flat-square" alt="Dual ONNX RAG" />
    <img src="https://img.shields.io/badge/Platform-Windows%20x64-0078D6?style=flat-square" alt="Windows x64" />
  </p>
</div>

**SynapseDock（突触坞）** 是一款面向本地 AI 编程与多智能体协作场景的高性能桌面中枢应用。内核使用 **Rust** 编写（导出 `cdylib` + 独立 CLI），桌面交互壳基于 **C++20 + Qt 6 QML** 构建，将分散在不同平台的 **Skill 技能、系统提示词与人设卡、额度与上下文 Token 统计、以及本地双库 RAG 跨会话记忆** 统一纳入一个安全、流畅、对 Agent 友好的工作台。

---

## 核心特性

### 1. 多平台自动发现与全读写适配
- 自动扫描并接管本地已安装的 **Antigravity**（`~/.gemini`）、**Codex**（`~/.codex`）与 **dsh**（`~/.dsh`），三大平台均已开放完整读写能力。
- 基于 `PlatformAdapter` trait 抽象，便于后续持续扩展接入更多智能体平台。

### 2. Skill 技能全生命周期管理
- **无损启停收容**：停用 Skill 时自动移入平台独立收容库，再次启用原样恢复；内置系统技能（如 Codex `.system/`、反重力内置/插件目录）保持只读保护。
- **跨平台流转与限制扫描**：支持一键勾选浏览并引入其他平台的 Skill，同时内置正则平台限制扫描器，跨平台启用受限技能前弹窗提示。
- **Markdown 渲染与 Token 估算**：支持富文本/源码双视图查看、导入/导出（文件夹 / `.zip`），并实时标注每个 Skill 的 Token 估算占用。
- **内置全平台配套 Skill**：自带 `rag-memory-kb`（本地记忆检索/批量异步写入）与 `agent-manage-cli`（CLI 协作管理），支持在任意平台一键启停。

### 3. 系统提示词备份与人设卡注入
- **不可删原版基线 + 批量快照**：首次修改自动保存受保护的原版基线备份，支持随时创建快照、一键恢复及多选批量删除（基线受保护）。
- **结构化人设卡**：支持自定义人设名称、简介（仅用于管理不注入提示词）、模型称呼/名字、基本人设、语气风格、回复规则与约束，支持一键复制与导入/导出。
- **可视化锚点选择 + 左右 Diff 二次确认**：叠加毛玻璃预览层直接定位插入行，写入或修改生效前展示修改前/后双栏 Diff，确认后原子落盘。

### 4. 额度监测与上下文 Token 可视化
- 左侧平台栏实时呈现各平台额度状态与余量进度条。
- 统计页提供按当前选中平台隔离的 **模型最大上下文 Token 占比饼图**、**系统提示词（非人设 vs 人设）构成条**、以及 **已启用 Skill Token 占用（饼图 / 柱形图切换）**。

### 5. 本地双库高性能 RAG 记忆中枢（Tips + Notes）
- **Tips 事实线索库**（路径、主机、构建命令、排障结论）与 **Notes 用户画像库**（偏好、习惯、跨会话约定）双库分权分治，同平台同类库单活约束。
- **IVF 聚类 + 一跳联想 + 混合打分 + 双 ONNX 精排**：集成 `bge-small-zh-v1.5` 与 `bge-reranker-base`（按需在 GUI 内一键下载，不打包进发行包），无模型时自动词法降级可用。
- **批量异步秒返 + 冷热守护生命周期**：支持 `rag ingest` 单次提交多节点并在 ~10ms 级异步入队返回；CLI 首次冷启动可自动拉起临时守护进程（空闲自动退出），GUI 打开时平滑接管常驻引擎并支持最小化到系统托盘保持热响应。
- **安全治理**：默认仅监听 `127.0.0.1`，可选开启局域网远程访问并强制 **Ed25519 签名鉴权 + CIDR 白名单 + 令牌桶限流**。
- 详细架构与优化方案见 [RAG_README.md](RAG_README.md) 与 [RAG_COLD_WARM_OPTIMIZATION_PLAN.md](RAG_COLD_WARM_OPTIMIZATION_PLAN.md)。

### 6. 现代桌面视效与个性化
- 内置深浅色切换、多套主题色平滑过渡、动态几何/网格背景与无边框 **液态玻璃（Liquid Glass）** 高级视效。

---

## 界面预览

> 以下截图均在脱敏演示沙盒环境中采集，不含任何个人隐私或真实密钥数据。

### Skill 技能管理（富文本渲染 / Token 估算 / 内置配套技能）
![Skill 技能管理](docs/screenshots/01_skills.png)

### 系统提示词备份与人设卡注入
![提示词与人设管理](docs/screenshots/02_prompt_persona.png)

### 额度与上下文 Token 可视化统计
![额度与上下文统计](docs/screenshots/03_quota_analytics.png)

### 本地双库 RAG 知识库与记忆中心
![RAG 知识库中心](docs/screenshots/04_rag_hub.png)

---

## 架构概览

```mermaid
flowchart LR
    UI["C++20 / Qt6 QML 桌面壳\n(液态玻璃 / 托盘常驻 / 视觉交互)"]
    CLI["Rust CLI\n(agent-manage.exe)"]
    CORE["Rust 内核 (agent_manage_core)\n平台发现 · Skill 收容 · Prompt/Persona · Token/Quota"]
    RAG["本地 RAG HTTP 引擎\nSQLite WAL · MiniBatch K-Means IVF · Dual-ONNX · Async Ingest"]
    AGENTS["Antigravity · Codex · dsh\n(及后续扩展平台)"]

    UI -->|C FFI JSON| CORE
    CLI -->|直连 / 自动守护 HTTP| RAG
    CLI --> CORE
    CORE --> RAG
    CORE <-->|Skills / Prompt / Quota| AGENTS
    AGENTS -->|rag-memory-kb / agent-manage-cli| CLI
```

---

## 快速开始

### 方式一：直接下载 Release（推荐）
1. 前往本仓库 [Releases](https://github.com/Mrapple051108/SynapseDock/releases) 下载 `SynapseDock-v0.1.0-windows-x64.zip` 并解压到任意目录。
2. 双击运行 `agent-manage-gui.exe` 启动桌面端（关闭窗口默认最小化至系统托盘保持 RAG 引擎热响应，托盘右键可彻底退出）。
3. 如需启用本地语义向量与交叉精排，进入 **RAG 知识库** 页面点击 **下载 Embedding** 与 **下载 Reranker** 即可按需自动拉取 ONNX 模型（发行包不内置模型权重以保持轻量）。

### 方式二：CLI 常用命令
```powershell
# 查看已发现平台及读写状态
.\agent-manage.exe platform list --json

# 列出某平台的 Skill（含跨平台视图）
.\agent-manage.exe skill list --platform antigravity --include-other --json

# 检索本地 RAG 事实库 / 偏好库
.\agent-manage.exe rag query "项目构建脚本与端口约定" --lib tips --platform antigravity --json

# 批量异步写入记忆节点（秒级返回，后台自动去重与建索引）
'[{"lib":"tips","content":"构建脚本位于根目录 build.ps1","fact_key":"infra:build:script"}]' | .\agent-manage.exe rag ingest --platform antigravity --json
```

---

## 从源码构建（Windows x64）

### 环境依赖
- Rust Stable 工具链（Cargo）
- Visual Studio Build Tools（MSVC x64）
- Qt 6.x（需包含 `Quick`、`QuickControls2`、`ShaderTools`、`Widgets`）与 CMake / Ninja

### 编译与测试
```powershell
# 运行 Rust 内核与 RAG 全套单元测试
cargo test --workspace

# 一键构建 Release（Rust DLL/CLI + Qt6 QML GUI + windeployqt 打包至 dist/）
.\build.ps1
```

> 提示：如需根据本机路径调整 Qt / MSVC 位置，可修改 [build.ps1](build.ps1) 顶部工具链路径变量。

---

## License

详见仓库根目录 [LICENSE](LICENSE)。

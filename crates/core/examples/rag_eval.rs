use std::collections::HashSet;
use std::path::PathBuf;
use std::time::Instant;

use agent_manage_core::rag::engine::LibraryRuntime;
use agent_manage_core::rag::onnx::OnnxRagModels;
use agent_manage_core::rag::types::*;
use chrono::{Duration as ChronoDuration, Utc};
use tempfile::TempDir;

struct SampleDoc {
    key: &'static str,
    content: &'static str,
    subject: &'static str,
    fact_key: &'static str,
    scope: &'static str,
    entities: &'static [&'static str],
    tags: &'static [&'static str],
    weight: f64,
    age_days: i64,
    on_conflict: ConflictAction,
}

struct EvalQuery {
    id: &'static str,
    category: &'static str,
    lib_type: LibraryType,
    query: &'static str,
    expected_keys: &'static [&'static str],
    forbidden_keys: &'static [&'static str],
    expected_assoc_keys: &'static [&'static str],
    expect_empty: bool,
}

fn locate_real_models() -> Option<(Vec<PathBuf>, PathBuf, PathBuf)> {
    let home = std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .map(PathBuf::from)?;
    let models_root = home.join(".agent_manage").join("rag").join("models");
    let embed_dir = models_root.join("bge-small-zh-v1.5");
    let rerank_dir = models_root.join("bge-reranker-base");
    if !embed_dir.is_dir() || !rerank_dir.is_dir() {
        return None;
    }
    let mut ort_dirs = vec![
        home.join(".agent_manage").join("rag").join("runtime"),
        models_root,
        home.join("MediaASR")
            .join("media_asr")
            .join("vendor")
            .join("onnxruntime"),
    ];
    if let Ok(exe) = std::env::current_exe() {
        if let Some(p) = exe.parent() {
            ort_dirs.push(p.to_path_buf());
        }
    }
    Some((ort_dirs, embed_dir, rerank_dir))
}

fn build_tips_corpus() -> Vec<SampleDoc> {
    let mut docs = vec![
        // --- Core Infrastructure & SSH (with confusable siblings) ---
        SampleDoc {
            key: "ssh_gpu_node",
            content: "局域网 Ubuntu GPU 主机 gpu-node-a 位于 10.0.10.21，SSH 端口 22，登录用户为 gpu-node-a，密钥与密码通过 Windows 用户环境变量 UBUNTU_SSH_GPUNODE_* 自动注入，禁止明文写入脚本。",
            subject: "gpu-node-a",
            fact_key: "infra:ssh:gpu-node-a",
            scope: "env:lan",
            entities: &["10.0.10.21", "gpu-node-a", "UBUNTU_SSH_GPUNODE"],
            tags: &["ssh", "ubuntu", "gpu", "lan"],
            weight: 1.5,
            age_days: 5,
            on_conflict: ConflictAction::Auto,
        },
        SampleDoc {
            key: "gpu_node_v100",
            content: "主机 gpu-node-a (10.0.10.21) 配备 Tesla V100 32GB 显卡，MiniMax-H3-Image 33B 蒸馏生图模型与本地 Ollama 服务共享显存；执行生图前若发生 OOM 或显存冲突，需先停止常驻 LLM 释放显存。",
            subject: "gpu-node-a",
            fact_key: "infra:gpu:gpu_node_vram",
            scope: "env:lan",
            entities: &["10.0.10.21", "V100", "MiniMax-H3-Image", "Ollama"],
            tags: &["gpu", "vram", "minimax", "ollama"],
            weight: 1.4,
            age_days: 4,
            on_conflict: ConflictAction::Auto,
        },
        SampleDoc {
            key: "ssh_cpu_node",
            content: "局域网第二台 Ubuntu 服务器 cpu-node-b 位于 10.0.10.22，仅配 CPU 节点，用于轻量容器与定时爬虫任务，登录凭证存储在环境变量 UBUNTU_SSH_CPUNODE_* 中。",
            subject: "cpu-node-b",
            fact_key: "infra:ssh:cpu-node-b",
            scope: "env:lan",
            entities: &["10.0.10.22", "cpu-node-b", "UBUNTU_SSH_CPUNODE"],
            tags: &["ssh", "ubuntu", "cpu", "lan"],
            weight: 1.2,
            age_days: 12,
            on_conflict: ConflictAction::Auto,
        },
        SampleDoc {
            key: "ssh_nas",
            content: "家庭局域网 NAS 存储节点位于 10.0.10.30，开启 SMB 与 rsync 备份端口 873，仅用于冷数据归档与大模型权重镜像，不运行推理服务。",
            subject: "lan_nas",
            fact_key: "infra:nas:storage",
            scope: "env:lan",
            entities: &["10.0.10.30", "SMB", "rsync"],
            tags: &["nas", "storage", "backup", "lan"],
            weight: 1.0,
            age_days: 30,
            on_conflict: ConflictAction::Auto,
        },
        SampleDoc {
            key: "minimax_script",
            content: "调用 10.0.10.21 生图的 Windows 侧 CLI 包装脚本位于 C:\\Users\\demo\\.gemini\\config\\skills\\minimax-image\\scripts\\generate_image.py，底层通过 stable-diffusion.cpp + UD-Q4_K_XL 权重执行。",
            subject: "minimax-image",
            fact_key: "skill:minimax:script_path",
            scope: "local",
            entities: &["generate_image.py", "stable-diffusion.cpp", "UD-Q4_K_XL", "10.0.10.21"],
            tags: &["minimax", "image", "script", "skill"],
            weight: 1.3,
            age_days: 7,
            on_conflict: ConflictAction::Auto,
        },
        // --- Agent_Manage Build & Architecture Facts ---
        SampleDoc {
            key: "am_build_script",
            content: "Agent_Manage 项目一键 Release 构建脚本为 C:\\Users\\demo\\Agent_Manage\\build.ps1，依次执行 cargo build --release、CMake + Ninja 编译 Qt 6.10.2 C++/QML 外壳、并通过 windeployqt 打包运行时 DLL 至 dist/ 目录。",
            subject: "Agent_Manage",
            fact_key: "proj:agent_manage:build",
            scope: "workspace",
            entities: &["build.ps1", "Qt 6.10.2", "windeployqt", "dist/"],
            tags: &["build", "rust", "qt6", "cmake"],
            weight: 1.5,
            age_days: 2,
            on_conflict: ConflictAction::Auto,
        },
        SampleDoc {
            key: "am_ort_dll",
            content: "ort 2.0.0-rc.13 需要 ONNX Runtime API v24+；本机兼容的 onnxruntime.dll (v1.31.0) 位于 C:\\Users\\demo\\vendor\\onnxruntime\\onnxruntime.dll，而 .lingma 目录下的旧版 v1.12.0 会导致 OrtGetApiBase 缺失并触发 panic。",
            subject: "onnxruntime",
            fact_key: "proj:agent_manage:ort_dll",
            scope: "local",
            entities: &["onnxruntime.dll", "v1.31.0", "MediaASR", "ort 2.0.0-rc.13"],
            tags: &["onnx", "ort", "dll", "bugfix"],
            weight: 1.5,
            age_days: 1,
            on_conflict: ConflictAction::Auto,
        },
        SampleDoc {
            key: "am_setting_yml",
            content: "高级配置文件位于数据目录下的 setting.yml，默认 debug 为 false；将 debug 改为 true 后，Rust 全局 panic hook、FFI 异常与 Qt/QML 告警日志都会按日追加写入 logs/error_YYYY-MM-DD.txt。",
            subject: "Agent_Manage",
            fact_key: "proj:agent_manage:setting_yml",
            scope: "workspace",
            entities: &["setting.yml", "logs/error_YYYY-MM-DD.txt"],
            tags: &["debug", "logging", "config", "yaml"],
            weight: 1.3,
            age_days: 1,
            on_conflict: ConflictAction::Auto,
        },
        SampleDoc {
            key: "am_models_dir",
            content: "RAG 本地双 ONNX 模型（bge-small-zh-v1.5 量化版约 24MB 与 bge-reranker-base 量化版约 279MB）默认下载缓存在 C:\\Users\\demo\\.agent_manage\\rag\\models\\，应用 dist/ 发行包严禁内嵌任何 .onnx 权重文件。",
            subject: "rag_models",
            fact_key: "proj:agent_manage:models_dir",
            scope: "local",
            entities: &["bge-small-zh-v1.5", "bge-reranker-base", ".agent_manage/rag/models"],
            tags: &["onnx", "rag", "models", "download"],
            weight: 1.4,
            age_days: 2,
            on_conflict: ConflictAction::Auto,
        },
        SampleDoc {
            key: "am_rag_auth",
            content: "Agent Manage RAG HTTP 守护进程采用 AM1 鉴权协议：请求头需携带 Authorization (Ed25519 签名)、X-AM-Platform、X-AM-Timestamp (±60秒窗口) 与 X-AM-Nonce (180秒 SQLite WAL+FULL 防重放持久化)。",
            subject: "rag_auth",
            fact_key: "proj:agent_manage:am1_auth",
            scope: "workspace",
            entities: &["AM1", "Ed25519", "X-AM-Nonce", "X-AM-Platform"],
            tags: &["auth", "security", "http", "ed25519"],
            weight: 1.3,
            age_days: 3,
            on_conflict: ConflictAction::Auto,
        },
        SampleDoc {
            key: "am_shader_qsb",
            content: "Qt 6 QML 液态玻璃折射着色器源码位于 ui/shaders/liquid_lens.frag，通过 CMake qt_add_shaders 编译为 :/shaders/liquid_lens.frag.qsb，注意每次切换高级视效时须重新触发 ShaderEffectSource 捕获防止透明丢失。",
            subject: "liquid_glass",
            fact_key: "proj:agent_manage:liquid_shader",
            scope: "workspace",
            entities: &["liquid_lens.frag", "liquid_lens.frag.qsb", "ShaderEffectSource"],
            tags: &["qml", "shader", "qt6", "ui"],
            weight: 1.2,
            age_days: 4,
            on_conflict: ConflictAction::Auto,
        },
        // --- Platform Config Paths (Confusable Trio) ---
        SampleDoc {
            key: "plat_antigravity",
            content: "Antigravity 智能体平台的全局用户规则文件为 C:\\Users\\demo\\.gemini\\GEMINI.md，用户级 Skill 安装目录为 C:\\Users\\demo\\.gemini\\config\\skills\\。",
            subject: "antigravity",
            fact_key: "platform:antigravity:paths",
            scope: "local",
            entities: &["GEMINI.md", ".gemini/config/skills", "antigravity"],
            tags: &["platform", "antigravity", "skills", "prompt"],
            weight: 1.4,
            age_days: 6,
            on_conflict: ConflictAction::Auto,
        },
        SampleDoc {
            key: "plat_codex",
            content: "OpenAI Codex CLI 的本地配置与 Skills 目录位于 C:\\Users\\demo\\.codex\\，自动化委托包装脚本 codex_worker.py 支持 gpt-6.2-sol 与 gpt-6.2-astra 模型并在执行前做零 token 额度检查。",
            subject: "codex",
            fact_key: "platform:codex:paths",
            scope: "local",
            entities: &[".codex", "codex_worker.py", "gpt-6.2-sol", "gpt-6.2-astra"],
            tags: &["platform", "codex", "skills", "quota"],
            weight: 1.4,
            age_days: 6,
            on_conflict: ConflictAction::Auto,
        },
        SampleDoc {
            key: "plat_dsh",
            content: "DSH 平台配置根目录位于 C:\\Users\\demo\\.dsh\\，其额度统计通过解析本地 usage 快照 JSON 获取，并由 Agent_Manage 定时去重入库。",
            subject: "dsh",
            fact_key: "platform:dsh:paths",
            scope: "local",
            entities: &[".dsh", "dsh"],
            tags: &["platform", "dsh", "quota"],
            weight: 1.2,
            age_days: 8,
            on_conflict: ConflictAction::Auto,
        },
        // --- Temporal Supersede Pair #1: RAG Daemon Port ---
        SampleDoc {
            key: "port_old",
            content: "Agent Manage RAG 本地 HTTP 守护进程默认监听端口为 127.0.0.1:8080。",
            subject: "rag_daemon",
            fact_key: "proj:agent_manage:daemon_port",
            scope: "workspace",
            entities: &["127.0.0.1:8080"],
            tags: &["daemon", "port", "http"],
            weight: 1.0,
            age_days: 40,
            on_conflict: ConflictAction::Auto,
        },
        SampleDoc {
            key: "port_new",
            content: "Agent Manage RAG 本地 HTTP 守护进程端口已改为 127.0.0.1:17654，不再使用旧的 8080 端口；局域网 HTTPS 端口默认为 17655。",
            subject: "rag_daemon",
            fact_key: "proj:agent_manage:daemon_port",
            scope: "workspace",
            entities: &["127.0.0.1:17654", "17655"],
            tags: &["daemon", "port", "http", "https"],
            weight: 1.4,
            age_days: 1,
            on_conflict: ConflictAction::Auto,
        },
        // --- Temporal Supersede Pair #2: Python Package Manager ---
        SampleDoc {
            key: "py_env_old",
            content: "本机 MediaASR 项目使用 conda activate media_asr 环境管理 Python 依赖。",
            subject: "MediaASR",
            fact_key: "proj:media_asr:venv",
            scope: "local",
            entities: &["MediaASR", "conda"],
            tags: &["python", "venv"],
            weight: 1.0,
            age_days: 60,
            on_conflict: ConflictAction::Auto,
        },
        SampleDoc {
            key: "py_env_new",
            content: "MediaASR 已彻底废弃 conda，不再使用 conda 环境，现在统一改用 uv + .venv 虚拟环境执行依赖同步（uv sync）。",
            subject: "MediaASR",
            fact_key: "proj:media_asr:venv",
            scope: "local",
            entities: &["MediaASR", "uv", ".venv"],
            tags: &["python", "uv", "venv"],
            weight: 1.3,
            age_days: 3,
            on_conflict: ConflictAction::Auto,
        },
        // --- Windows Tooling / Pitfall Facts ---
        SampleDoc {
            key: "win_rename_pitfall",
            content: "Windows 平台上 std::fs::rename 无法直接覆盖已存在的目标文件，下载完成替换旧文件前必须先检测并 remove_file 清除目标文件，同时清理残留的 .part 临时文件。",
            subject: "windows_fs",
            fact_key: "pitfall:windows:fs_rename",
            scope: "global",
            entities: &["std::fs::rename", ".part", "remove_file"],
            tags: &["windows", "rust", "pitfall", "download"],
            weight: 1.2,
            age_days: 2,
            on_conflict: ConflictAction::Auto,
        },
        SampleDoc {
            key: "win_sandbox_pnpm",
            content: "Windows 沙箱环境下执行 pnpm install / pnpm add 容易因符号链接与目录权限受限失败，必须直接在非沙箱模式执行包安装，而 pnpm test / pnpm run 可留在沙箱内运行。",
            subject: "pnpm",
            fact_key: "pitfall:windows:pnpm_sandbox",
            scope: "global",
            entities: &["pnpm install", "pnpm add"],
            tags: &["windows", "pnpm", "sandbox"],
            weight: 1.1,
            age_days: 15,
            on_conflict: ConflictAction::Auto,
        },
        SampleDoc {
            key: "sqlite_fk_bulk",
            content: "SQLite 在含 2KB 向量 BLOB 的大表上进行数十万条 edges 批量重建时，若保持 PRAGMA foreign_keys = ON 会触发对主表的海量随机 B-tree 回查，重建独占事务外临时关闭 FK 并先删后建二级索引可提速数十倍。",
            subject: "sqlite_perf",
            fact_key: "perf:sqlite:bulk_edges",
            scope: "workspace",
            entities: &["PRAGMA foreign_keys", "idx_edges_dst", "SQLite"],
            tags: &["sqlite", "performance", "rag"],
            weight: 1.3,
            age_days: 0,
            on_conflict: ConflictAction::Auto,
        },
        SampleDoc {
            key: "deepseek_web_tool",
            content: "网络搜索与网页抓取默认优先调用 deepseek-subagent 技能下的脚本（基于 DeepSeek-V4.1-Flash 与 /v1/tools/search、/v1/tools/fetch），国内网络连通性优于内置 search_web。",
            subject: "deepseek-subagent",
            fact_key: "tool:web:deepseek_default",
            scope: "global",
            entities: &["deepseek-subagent", "/v1/tools/search", "/v1/tools/fetch"],
            tags: &["search", "web", "deepseek", "skill"],
            weight: 1.3,
            age_days: 10,
            on_conflict: ConflictAction::Auto,
        },
        SampleDoc {
            key: "cherry_ref_code",
            content: "RAG 混合打分与一跳联想算法的原始 Python 参考实现位于 C:\\Users\\demo\\docs\\\\reference\\\\association_pipeline.py。",
            subject: "Cherry_remake",
            fact_key: "ref:rag:association_pipeline",
            scope: "local",
            entities: &["association_pipline.py", "Cherry_remake"],
            tags: &["rag", "reference", "python"],
            weight: 1.2,
            age_days: 5,
            on_conflict: ConflictAction::Auto,
        },
    ];

    // Add 140 realistic confusable technical distractors across similar domains!
    let extra_domains = [
        ("docker", "Docker 容器编排", "docker-compose.yml", "env:lan"),
        ("nginx", "Nginx 反向代理", "/etc/nginx/sites-enabled/", "env:lan"),
        ("redis", "Redis 缓存实例", "redis.conf", "env:lan"),
        ("postgres", "PostgreSQL 连接池", "pgbouncer.ini", "env:lan"),
        ("git", "Git LFS 仓库镜像", ".gitattributes", "workspace"),
        ("cmake", "CMake 预设工具链", "CMakePresets.json", "workspace"),
        ("rust", "Cargo 交叉编译缓存", ".cargo/config.toml", "workspace"),
        ("qt6", "QML 字体与高 DPI 缩放", "qt.conf", "workspace"),
        ("cuda", "CUDA Toolkit 驱动路径", "nvcc.exe", "local"),
        ("ci", "GitHub Actions 缓存键", ".github/workflows/ci.yml", "workspace"),
        ("ssh_misc", "测试跳板机配置", "~/.ssh/config", "env:lan"),
        ("onnx_misc", "ONNX 图优化等级", "ort_session.rs", "workspace"),
        ("sqlite_misc", "SQLite WAL checkpoint", "wal_autocheckpoint", "workspace"),
        ("python_misc", "PyTorch 离线 wheel 目录", "wheels/cu121/", "local"),
    ];
    for idx in 0..140 {
        let (dom, title, artifact, scope) = extra_domains[idx % extra_domains.len()];
        let subnet = (idx / 50) + 10;
        let host = (idx % 50) + 10;
        let port = 18000 + idx;
        let content: &'static str = Box::leak(
            format!(
                "运维备忘 #{idx}：{title} 实例 {dom}_svc_{idx} 运行在 10.20.{subnet}.{host}:{port}，主配置文件路径为 /opt/{dom}/{idx}/{artifact}，日志保留 14 天并开启自动轮转。"
            )
            .into_boxed_str(),
        );
        let subject: &'static str = Box::leak(format!("{dom}_svc_{idx}").into_boxed_str());
        let fact_key: &'static str = Box::leak(format!("misc:{dom}:svc_{idx}").into_boxed_str());
        let key: &'static str = Box::leak(format!("distractor_tips_{idx}").into_boxed_str());
        let ip_entity: &'static str = Box::leak(format!("10.20.{subnet}.{host}").into_boxed_str());
        let entities: &'static [&'static str] = Box::leak(vec![ip_entity, artifact].into_boxed_slice());
        let tags: &'static [&'static str] = Box::leak(vec![dom, "ops"].into_boxed_slice());
        docs.push(SampleDoc {
            key,
            content,
            subject,
            fact_key,
            scope,
            entities,
            tags,
            weight: 1.0,
            age_days: (idx % 90) as i64 + 1,
            on_conflict: ConflictAction::InsertNew,
        });
    }
    docs
}

fn build_notes_corpus() -> Vec<SampleDoc> {
    let mut docs = vec![
        SampleDoc {
            key: "pref_concise_zh",
            content: "用户偏好简洁、直接的中文技术汇报，先动手执行工具与代码再简短总结，不喜欢冗长的免责声明、客套话或反复征求许可。",
            subject: "user",
            fact_key: "pref:comm:style",
            scope: "global",
            entities: &["中文", "简洁"],
            tags: &["preference", "communication", "core"],
            weight: 1.8,
            age_days: 2,
            on_conflict: ConflictAction::Auto,
        },
        SampleDoc {
            key: "pref_ui_old",
            content: "用户在桌面 UI 审美上早期倾向低饱和度柔和纯色与常规磨砂玻璃卡片。",
            subject: "user",
            fact_key: "pref:ui:visual_style",
            scope: "global",
            entities: &["低饱和度", "磨砂玻璃"],
            tags: &["preference", "ui"],
            weight: 1.0,
            age_days: 30,
            on_conflict: ConflictAction::Auto,
        },
        SampleDoc {
            key: "pref_ui_new",
            content: "用户不再强制要求低饱和度配色，目前非常喜欢带真实折射质感的液态玻璃材质（参考 shuding/liquid-glass）、无系统原生边框圆角窗口、白底主题色图案开关以及流畅的非线性切换动效。",
            subject: "user",
            fact_key: "pref:ui:visual_style",
            scope: "global",
            entities: &["液态玻璃", "shuding/liquid-glass", "折射"],
            tags: &["preference", "ui", "aesthetic", "core"],
            weight: 1.8,
            age_days: 1,
            on_conflict: ConflictAction::Auto,
        },
        SampleDoc {
            key: "pref_routing_codex",
            content: "用户明确规定模型分工：Rust/后端/高严谨算法与性能优化任务优先指派给 Codex (gpt-6.2-sol / gpt-6.2-astra)，但严禁将前端 UI、视觉审美或创意写作任务交给 GPT/Codex，这些必须留给 Gemini 处理。",
            subject: "user",
            fact_key: "pref:workflow:model_routing",
            scope: "global",
            entities: &["Codex", "gpt-6.2-sol", "gpt-6.2-astra", "Gemini"],
            tags: &["preference", "workflow", "routing", "core"],
            weight: 1.9,
            age_days: 3,
            on_conflict: ConflictAction::Auto,
        },
        SampleDoc {
            key: "pref_privacy_stats",
            content: "用户要求 RAG 节点的命中次数、召回次数、有效率百分比及历史修改记录仅在 GUI 界面展示给人类用户审阅，禁止通过 API 暴露给 Agent 避免污染上下文或诱导刷分。",
            subject: "user",
            fact_key: "pref:rag:agent_view_boundary",
            scope: "workspace",
            entities: &["有效率", "AgentMemoryView"],
            tags: &["preference", "rag", "design"],
            weight: 1.5,
            age_days: 2,
            on_conflict: ConflictAction::Auto,
        },
        SampleDoc {
            key: "pref_no_kill_gui",
            content: "用户在开发调试桌面软件时习惯自己开着软件窗口对照观察效果，因此自动化测试和重新编译前严禁私自强杀用户打开的 agent-manage-gui 进程。",
            subject: "user",
            fact_key: "pref:dev:gui_process",
            scope: "global",
            entities: &["agent-manage-gui"],
            tags: &["preference", "dev", "safety", "core"],
            weight: 1.7,
            age_days: 2,
            on_conflict: ConflictAction::Auto,
        },
        SampleDoc {
            key: "proj_agent_manage_goal",
            content: "用户正在主导开发跨平台桌面应用 Agent_Manage（Rust 内核 + C++/Qt6 QML 界面），统一管理 Antigravity、Codex、DSH 三大智能体平台的 Skill、系统提示词人设注入、额度统计与本地双库 RAG 记忆系统。",
            subject: "Agent_Manage",
            fact_key: "project:agent_manage:overview",
            scope: "workspace",
            entities: &["Agent_Manage", "Rust", "Qt6", "QML"],
            tags: &["project", "long_term", "core"],
            weight: 1.8,
            age_days: 1,
            on_conflict: ConflictAction::Auto,
        },
        SampleDoc {
            key: "pref_persona_fields",
            content: "用户设计人设卡规范时强调：人设名称和简介仅用于后台列表管理，绝对不能注入系统提示词；同时需要一个选填的“名字”字段注入提示词，让模型明确知道用户在称呼自己。",
            subject: "persona",
            fact_key: "pref:persona:injection_rule",
            scope: "workspace",
            entities: &["人设卡", "名字"],
            tags: &["preference", "persona", "design"],
            weight: 1.5,
            age_days: 4,
            on_conflict: ConflictAction::Auto,
        },
        SampleDoc {
            key: "pref_real_bench",
            content: "用户非常看重真实压测和目视验证：性能优化必须跑真实假数据压测拿前后对比数据，UI 改动希望尽量真实启动界面并截图检查，而不是纸上谈兵。",
            subject: "user",
            fact_key: "pref:qa:verification",
            scope: "global",
            entities: &["压测", "目视检查"],
            tags: &["preference", "testing", "core"],
            weight: 1.6,
            age_days: 0,
            on_conflict: ConflictAction::Auto,
        },
        SampleDoc {
            key: "pref_rag_dual_lib",
            content: "用户将 Agent 记忆明确划分为两个库：tips 库仅存客观事实、路径、IP 与踩坑记录以减少重复探索；notes 库更灵活，用于记录用户偏好、项目背景、近期分享与跨会话画像。",
            subject: "rag",
            fact_key: "pref:rag:dual_library_semantics",
            scope: "global",
            entities: &["tips", "notes"],
            tags: &["rag", "architecture", "core"],
            weight: 1.6,
            age_days: 2,
            on_conflict: ConflictAction::Auto,
        },
        SampleDoc {
            key: "note_visual_toast",
            content: "用户对悬浮提示 Toast 的动效手感非常敏锐，明确要求运动稍慢一点、停留时间略短、非线性缓动曲线更强，且高级视效下不能退化为纯黑底。",
            subject: "ui_motion",
            fact_key: "pref:ui:toast_motion",
            scope: "workspace",
            entities: &["Toast", "非线性"],
            tags: &["ui", "animation", "preference"],
            weight: 1.3,
            age_days: 3,
            on_conflict: ConflictAction::Auto,
        },
        SampleDoc {
            key: "note_slim_pkg",
            content: "用户非常在意安装包体积控制，要求 ONNX 模型绝不随软件打包，而是提供界面一键下载按钮按需拉取到本地缓存目录。",
            subject: "packaging",
            fact_key: "pref:rag:no_bundled_onnx",
            scope: "workspace",
            entities: &["ONNX", "下载按钮"],
            tags: &["packaging", "onnx", "preference"],
            weight: 1.4,
            age_days: 2,
            on_conflict: ConflictAction::Auto,
        },
    ];

    // Add 100 realistic conversational / session memory distractors in notes
    let themes = [
        ("meeting", "与团队讨论了版本排期与里程碑拆解，决定下周先完成基础模块联调。"),
        ("reading", "翻阅了一篇关于向量检索量化与 HNSW/IVF 权衡的工程博客，重点关注内存占用。"),
        ("hardware", "对比了不同散热风扇在满载渲染时的噪音曲线，倾向低频静音方案。"),
        ("workflow", "整理了常用快捷键映射与终端配色方案，便于多显示器切换时保持专注。"),
        ("debugging", "排查了一起异步任务超时导致的日志缓冲未及时落盘问题，补齐了停机刷新逻辑。"),
        ("design", "收藏了若干现代 macOS 风格侧边栏与折叠面板的排版参考，强调留白与层次感。"),
        ("tooling", "评估了本地语音转写流水线的批处理延迟，希望在消费级显卡上保持实时响应。"),
        ("planning", "规划了后续增加更多智能体平台适配时的插件化扩展接口，避免硬编码路径。"),
        ("writing", "希望技术文档中的架构图直接用 Mermaid 流程图呈现，少写空泛概念。"),
        ("habit", "深夜开发时更习惯深色主题以缓解眼部疲劳，白天光线充足时偶尔切回浅色模式。"),
    ];
    for idx in 0..100 {
        let (tag, body) = themes[idx % themes.len()];
        let content: &'static str = Box::leak(
            format!("会话记录 #{idx}（第 {} 周）：{body}", (idx % 24) + 1).into_boxed_str(),
        );
        let key: &'static str = Box::leak(format!("distractor_note_{idx}").into_boxed_str());
        let fact_key: &'static str = Box::leak(format!("journal:{tag}:{idx}").into_boxed_str());
        let tags: &'static [&'static str] = Box::leak(vec![tag, "session"].into_boxed_slice());
        docs.push(SampleDoc {
            key,
            content,
            subject: "user",
            fact_key,
            scope: "global",
            entities: &[],
            tags,
            weight: 0.9,
            age_days: (idx % 120) as i64 + 5,
            on_conflict: ConflictAction::InsertNew,
        });
    }
    docs
}

fn build_eval_queries() -> Vec<EvalQuery> {
    vec![
        // --- Cat A: tips Exact Identifiers & Paths ---
        EvalQuery {
            id: "A1", category: "A_ExactTips", lib_type: LibraryType::Tips,
            query: "10.0.10.21 SSH 怎么登录，环境变量是什么",
            expected_keys: &["ssh_gpu_node"], forbidden_keys: &["ssh_cpu_node"],
            expected_assoc_keys: &["gpu_node_v100"], expect_empty: false,
        },
        EvalQuery {
            id: "A2", category: "A_ExactTips", lib_type: LibraryType::Tips,
            query: "Agent_Manage 的一键 Release 构建脚本 build.ps1 在哪",
            expected_keys: &["am_build_script"], forbidden_keys: &[],
            expected_assoc_keys: &[], expect_empty: false,
        },
        EvalQuery {
            id: "A3", category: "A_ExactTips", lib_type: LibraryType::Tips,
            query: "本机兼容的 onnxruntime.dll v1.31.0 路径在哪里",
            expected_keys: &["am_ort_dll"], forbidden_keys: &[],
            expected_assoc_keys: &[], expect_empty: false,
        },
        EvalQuery {
            id: "A4", category: "A_ExactTips", lib_type: LibraryType::Tips,
            query: "setting.yml 开启 debug 后错误日志写到哪里",
            expected_keys: &["am_setting_yml"], forbidden_keys: &[],
            expected_assoc_keys: &[], expect_empty: false,
        },
        EvalQuery {
            id: "A5", category: "A_ExactTips", lib_type: LibraryType::Tips,
            query: "minimax-image Windows 侧 generate_image.py 脚本路径",
            expected_keys: &["minimax_script"], forbidden_keys: &[],
            expected_assoc_keys: &[], expect_empty: false,
        },
        EvalQuery {
            id: "A6", category: "A_ExactTips", lib_type: LibraryType::Tips,
            query: "Cherry_remake association_pipline.py 原始参考代码路径",
            expected_keys: &["cherry_ref_code"], forbidden_keys: &[],
            expected_assoc_keys: &[], expect_empty: false,
        },

        // --- Cat B: tips Semantic Paraphrase (Low / Zero Lexical Overlap!) ---
        EvalQuery {
            id: "B1", category: "B_SemanticTips", lib_type: LibraryType::Tips,
            query: "远程显卡机器画图爆显存或者和其他模型抢资源怎么办",
            expected_keys: &["gpu_node_v100"], forbidden_keys: &[],
            expected_assoc_keys: &["ssh_gpu_node"], expect_empty: false,
        },
        EvalQuery {
            id: "B2", category: "B_SemanticTips", lib_type: LibraryType::Tips,
            query: "Windows 上下载完模型覆盖老文件时为什么会失败",
            expected_keys: &["win_rename_pitfall"], forbidden_keys: &[],
            expected_assoc_keys: &[], expect_empty: false,
        },
        EvalQuery {
            id: "B3", category: "B_SemanticTips", lib_type: LibraryType::Tips,
            query: "想查网页资料或抓取线上页面优先应该用哪个工具",
            expected_keys: &["deepseek_web_tool"], forbidden_keys: &[],
            expected_assoc_keys: &[], expect_empty: false,
        },
        EvalQuery {
            id: "B4", category: "B_SemanticTips", lib_type: LibraryType::Tips,
            query: "安装包能不能把向量权重文件直接打进去，模型放哪",
            expected_keys: &["am_models_dir"], forbidden_keys: &[],
            expected_assoc_keys: &[], expect_empty: false,
        },
        EvalQuery {
            id: "B5", category: "B_SemanticTips", lib_type: LibraryType::Tips,
            query: "为什么关闭再开启高级特效后玻璃折射效果会变黑或消失",
            expected_keys: &["am_shader_qsb"], forbidden_keys: &[],
            expected_assoc_keys: &[], expect_empty: false,
        },
        EvalQuery {
            id: "B6", category: "B_SemanticTips", lib_type: LibraryType::Tips,
            query: "往数据库批量插入几十万条图边特别慢怎么加速",
            expected_keys: &["sqlite_fk_bulk"], forbidden_keys: &[],
            expected_assoc_keys: &[], expect_empty: false,
        },
        EvalQuery {
            id: "B7", category: "B_SemanticTips", lib_type: LibraryType::Tips,
            query: "RAG 服务端接口如何防止重放攻击和伪造签名",
            expected_keys: &["am_rag_auth"], forbidden_keys: &[],
            expected_assoc_keys: &[], expect_empty: false,
        },
        EvalQuery {
            id: "B8", category: "B_SemanticTips", lib_type: LibraryType::Tips,
            query: "在 Windows 沙盒里装前端依赖包报错权限不足怎么绕开",
            expected_keys: &["win_sandbox_pnpm"], forbidden_keys: &[],
            expected_assoc_keys: &[], expect_empty: false,
        },

        // --- Cat C: tips Confusable Hard-Negative Discrimination ---
        EvalQuery {
            id: "C1", category: "C_HardNegTips", lib_type: LibraryType::Tips,
            query: "局域网那台只有 CPU 没有显卡用来跑爬虫的 Ubuntu 机器 IP 是多少",
            expected_keys: &["ssh_cpu_node"], forbidden_keys: &["ssh_gpu_node", "ssh_nas"],
            expected_assoc_keys: &[], expect_empty: false,
        },
        EvalQuery {
            id: "C2", category: "C_HardNegTips", lib_type: LibraryType::Tips,
            query: "局域网专门用来做冷数据归档和 SMB 备份的机器地址是什么",
            expected_keys: &["ssh_nas"], forbidden_keys: &["ssh_gpu_node", "ssh_cpu_node"],
            expected_assoc_keys: &[], expect_empty: false,
        },
        EvalQuery {
            id: "C3", category: "C_HardNegTips", lib_type: LibraryType::Tips,
            query: "Antigravity 的全局提示词文件和用户 Skill 安装目录路径",
            expected_keys: &["plat_antigravity"], forbidden_keys: &["plat_codex", "plat_dsh"],
            expected_assoc_keys: &[], expect_empty: false,
        },
        EvalQuery {
            id: "C4", category: "C_HardNegTips", lib_type: LibraryType::Tips,
            query: "Codex 的本地配置目录和额度预检脚本在哪里",
            expected_keys: &["plat_codex"], forbidden_keys: &["plat_antigravity", "plat_dsh"],
            expected_assoc_keys: &[], expect_empty: false,
        },
        EvalQuery {
            id: "C5", category: "C_HardNegTips", lib_type: LibraryType::Tips,
            query: "DSH 平台的本地配置目录和额度是怎么获取的",
            expected_keys: &["plat_dsh"], forbidden_keys: &["plat_antigravity", "plat_codex"],
            expected_assoc_keys: &[], expect_empty: false,
        },

        // --- Cat D: notes Persona, Preferences & Project Context ---
        EvalQuery {
            id: "D1", category: "D_PersonaNotes", lib_type: LibraryType::Notes,
            query: "和这位用户沟通应该采用什么说话风格和语言",
            expected_keys: &["pref_concise_zh"], forbidden_keys: &[],
            expected_assoc_keys: &[], expect_empty: false,
        },
        EvalQuery {
            id: "D2", category: "D_PersonaNotes", lib_type: LibraryType::Notes,
            query: "前端页面和界面美化工作能交给 GPT 或 Codex 做吗，模型怎么分工",
            expected_keys: &["pref_routing_codex"], forbidden_keys: &[],
            expected_assoc_keys: &[], expect_empty: false,
        },
        EvalQuery {
            id: "D3", category: "D_PersonaNotes", lib_type: LibraryType::Notes,
            query: "Agent 查记忆的时候能不能把命中率和编辑历史也返回给它",
            expected_keys: &["pref_privacy_stats"], forbidden_keys: &[],
            expected_assoc_keys: &[], expect_empty: false,
        },
        EvalQuery {
            id: "D4", category: "D_PersonaNotes", lib_type: LibraryType::Notes,
            query: "编译打包前能不能直接把正在运行的 GUI 客户端进程杀掉",
            expected_keys: &["pref_no_kill_gui"], forbidden_keys: &[],
            expected_assoc_keys: &[], expect_empty: false,
        },
        EvalQuery {
            id: "D5", category: "D_PersonaNotes", lib_type: LibraryType::Notes,
            query: "用户最近正在开发的跨平台智能体管理工具是什么技术栈",
            expected_keys: &["proj_agent_manage_goal"], forbidden_keys: &[],
            expected_assoc_keys: &[], expect_empty: false,
        },
        EvalQuery {
            id: "D6", category: "D_PersonaNotes", lib_type: LibraryType::Notes,
            query: "人设卡的标题和简介要不要写进系统提示词，怎么让 AI 知道自己的称呼",
            expected_keys: &["pref_persona_fields"], forbidden_keys: &[],
            expected_assoc_keys: &[], expect_empty: false,
        },
        EvalQuery {
            id: "D7", category: "D_PersonaNotes", lib_type: LibraryType::Notes,
            query: "tips 库和 notes 库在写入内容上有什么区别",
            expected_keys: &["pref_rag_dual_lib"], forbidden_keys: &[],
            expected_assoc_keys: &[], expect_empty: false,
        },
        EvalQuery {
            id: "D8", category: "D_PersonaNotes", lib_type: LibraryType::Notes,
            query: "用户对性能优化和界面改动的验收标准是什么",
            expected_keys: &["pref_real_bench"], forbidden_keys: &[],
            expected_assoc_keys: &[], expect_empty: false,
        },
        EvalQuery {
            id: "D9", category: "D_PersonaNotes", lib_type: LibraryType::Notes,
            query: "悬浮提示弹窗 Toast 的动画速度和质感有什么要求",
            expected_keys: &["note_visual_toast"], forbidden_keys: &[],
            expected_assoc_keys: &[], expect_empty: false,
        },

        // --- Cat E: Temporal Supersede & Negation Conflict Resolution ---
        EvalQuery {
            id: "E1", category: "E_Supersede", lib_type: LibraryType::Tips,
            query: "Agent Manage RAG 本地 HTTP 服务现在默认监听哪个端口",
            expected_keys: &["port_new"], forbidden_keys: &["port_old"],
            expected_assoc_keys: &[], expect_empty: false,
        },
        EvalQuery {
            id: "E2", category: "E_Supersede", lib_type: LibraryType::Tips,
            query: "MediaASR 项目的 Python 虚拟环境和依赖管理现在用什么工具",
            expected_keys: &["py_env_new"], forbidden_keys: &["py_env_old"],
            expected_assoc_keys: &[], expect_empty: false,
        },
        EvalQuery {
            id: "E3", category: "E_Supersede", lib_type: LibraryType::Notes,
            query: "用户现在偏好的界面视觉风格和材质是什么，还要低饱和度吗",
            expected_keys: &["pref_ui_new"], forbidden_keys: &["pref_ui_old"],
            expected_assoc_keys: &[], expect_empty: false,
        },

        // --- Cat G: Out-Of-Domain / Negative Queries (Should Return Empty or Very Low Noise) ---
        EvalQuery {
            id: "G1", category: "G_OODNegative", lib_type: LibraryType::Tips,
            query: "法式焦糖布丁的烤箱温度和烘焙时间是多少",
            expected_keys: &[], forbidden_keys: &[],
            expected_assoc_keys: &[], expect_empty: true,
        },
        EvalQuery {
            id: "G2", category: "G_OODNegative", lib_type: LibraryType::Tips,
            query: "火星大气层中二氧化碳与氩气的体积占比分析",
            expected_keys: &[], forbidden_keys: &[],
            expected_assoc_keys: &[], expect_empty: true,
        },
        EvalQuery {
            id: "G3", category: "G_OODNegative", lib_type: LibraryType::Notes,
            query: "明朝万历年间张居正一条鞭法赋税改革的历史影响",
            expected_keys: &[], forbidden_keys: &[],
            expected_assoc_keys: &[], expect_empty: true,
        },
        EvalQuery {
            id: "G4", category: "G_OODNegative", lib_type: LibraryType::Notes,
            query: "马拉松赛前碳水化合物负荷法补给食谱安排",
            expected_keys: &[], forbidden_keys: &[],
            expected_assoc_keys: &[], expect_empty: true,
        },
    ]
}

fn ingest_corpus(
    rt: &LibraryRuntime,
    docs: &[SampleDoc],
) -> std::collections::HashMap<i64, &'static str> {
    let mut id_to_key = std::collections::HashMap::new();
    let now = Utc::now();
    for doc in docs {
        let ts = now - ChronoDuration::days(doc.age_days);
        let req = AddMemoryRequest {
            lib_type: None,
            library_id: None,
            content: doc.content.to_string(),
            external_key: None,
            subject: doc.subject.to_string(),
            fact_key: doc.fact_key.to_string(),
            scope: doc.scope.to_string(),
            entities: doc.entities.iter().map(|s| (*s).to_string()).collect(),
            tags: doc.tags.iter().map(|s| (*s).to_string()).collect(),
            effective_at: Some(ts),
            verified_at: Some(ts),
            weight: doc.weight,
            on_conflict: doc.on_conflict,
        };
        let res = rt.add_memory(&req, "antigravity", "eval_key").unwrap();
        id_to_key.insert(res.memory.id, doc.key);
    }
    rt.rebuild_index_sync().unwrap();
    id_to_key
}

struct ModeReport {
    name: &'static str,
    pos_total: usize,
    r1: usize,
    r3: usize,
    r5: usize,
    mrr_sum: f64,
    ndcg_sum: f64,
    supersede_ok: usize,
    supersede_total: usize,
    hardneg_r1: usize,
    hardneg_total: usize,
    semantic_r1: usize,
    semantic_total: usize,
    assoc_hits: usize,
    assoc_total: usize,
    ood_rejected: usize,
    ood_total: usize,
    rerank_skipped: usize,
    latencies_ms: Vec<f64>,
    failures: Vec<String>,
}

fn evaluate_mode(
    name: &'static str,
    tips_rt: &LibraryRuntime,
    tips_keys: &std::collections::HashMap<i64, &'static str>,
    notes_rt: &LibraryRuntime,
    notes_keys: &std::collections::HashMap<i64, &'static str>,
    queries: &[EvalQuery],
    rerank_mode: RerankMode,
) -> ModeReport {
    let mut rep = ModeReport {
        name,
        pos_total: 0,
        r1: 0,
        r3: 0,
        r5: 0,
        mrr_sum: 0.0,
        ndcg_sum: 0.0,
        supersede_ok: 0,
        supersede_total: 0,
        hardneg_r1: 0,
        hardneg_total: 0,
        semantic_r1: 0,
        semantic_total: 0,
        assoc_hits: 0,
        assoc_total: 0,
        ood_rejected: 0,
        ood_total: 0,
        rerank_skipped: 0,
        latencies_ms: Vec::new(),
        failures: Vec::new(),
    };

    for q in queries {
        let (rt, key_map) = match q.lib_type {
            LibraryType::Tips => (tips_rt, tips_keys),
            LibraryType::Notes => (notes_rt, notes_keys),
        };
        let req = RagQueryRequest {
            lib_type: Some(q.lib_type),
            library_id: None,
            query: q.query.to_string(),
            mode: QueryMode::Hybrid,
            top_k: 5,
            include_associations: true,
            rerank: rerank_mode,
            sort_by: SortBy::Score,
            sort_order: SortOrder::Desc,
            hard_match: None,
            filters: QueryFilters::default(),
            compact: false,
        };
        let t0 = Instant::now();
        let resp = rt.query(&req, false, true).unwrap();
        let elapsed_ms = t0.elapsed().as_secs_f64() * 1000.0;
        rep.latencies_ms.push(elapsed_ms);
        if resp.timing.as_ref().is_some_and(|t| t.rerank_skipped) {
            rep.rerank_skipped += 1;
        }

        let hit_keys: Vec<&str> = resp
            .hits
            .iter()
            .map(|h| key_map.get(&h.memory.id).copied().unwrap_or("unknown"))
            .collect();
        let assoc_keys: Vec<&str> = resp
            .associations
            .iter()
            .map(|a| key_map.get(&a.memory.id).copied().unwrap_or("unknown"))
            .collect();

        if q.expect_empty {
            rep.ood_total += 1;
            let top_score = resp.hits.first().map_or(0.0, |h| h.score);
            // Consider rejected if empty OR all returned scores are below 0.35 noise floor
            if resp.hits.is_empty() || top_score < 0.35 {
                rep.ood_rejected += 1;
            } else {
                rep.failures.push(format!(
                    "[{}] OOD false-positive: top1={} (score={:.3}, dense={:.3}, bm25={:.3}, rerank={:?}) | query='{}'",
                    q.id,
                    hit_keys[0],
                    top_score,
                    resp.hits[0].breakdown.as_ref().map_or(0.0, |b| b.dense),
                    resp.hits[0].breakdown.as_ref().map_or(0.0, |b| b.bm25),
                    resp.hits[0].breakdown.as_ref().and_then(|b| b.rerank),
                    q.query
                ));
            }
            continue;
        }

        rep.pos_total += 1;
        let expected_set: HashSet<&str> = q.expected_keys.iter().copied().collect();
        let forbidden_set: HashSet<&str> = q.forbidden_keys.iter().copied().collect();

        let first_rank = hit_keys
            .iter()
            .position(|k| expected_set.contains(k))
            .map(|idx| idx + 1);

        if first_rank == Some(1) {
            rep.r1 += 1;
        }
        if first_rank.is_some_and(|r| r <= 3) {
            rep.r3 += 1;
        }
        if first_rank.is_some_and(|r| r <= 5) {
            rep.r5 += 1;
        }
        if let Some(r) = first_rank {
            rep.mrr_sum += 1.0 / (r as f64);
            // Binary relevance nDCG@5 (single target doc -> IDCG = 1.0)
            rep.ndcg_sum += 1.0 / ((r as f64) + 1.0).log2();
        }

        if q.category == "B_SemanticTips" {
            rep.semantic_total += 1;
            if first_rank == Some(1) {
                rep.semantic_r1 += 1;
            }
        }
        if q.category == "C_HardNegTips" {
            rep.hardneg_total += 1;
            if first_rank == Some(1) {
                rep.hardneg_r1 += 1;
            }
        }
        if q.category == "E_Supersede" {
            rep.supersede_total += 1;
            let leaked = hit_keys.iter().any(|k| forbidden_set.contains(k));
            if first_rank == Some(1) && !leaked {
                rep.supersede_ok += 1;
            }
        }
        if !q.expected_assoc_keys.is_empty() {
            rep.assoc_total += 1;
            if q.expected_assoc_keys
                .iter()
                .any(|k| assoc_keys.contains(k) || hit_keys.contains(k))
            {
                rep.assoc_hits += 1;
            }
        }

        let leaked_forbidden = hit_keys.iter().any(|k| forbidden_set.contains(k));
        if first_rank != Some(1) || (q.category == "E_Supersede" && leaked_forbidden) {
            let top3: Vec<String> = resp
                .hits
                .iter()
                .take(3)
                .map(|h| {
                    let k = key_map.get(&h.memory.id).copied().unwrap_or("?");
                    let b = h.breakdown.as_ref();
                    format!(
                        "{k}({:.3}|d={:.2},b={:.2},rr={})",
                        h.score,
                        b.map_or(0.0, |x| x.dense),
                        b.map_or(0.0, |x| x.bm25),
                        b.and_then(|x| x.rerank)
                            .map_or("-".to_string(), |v| format!("{v:.2}"))
                    )
                })
                .collect();
            rep.failures.push(format!(
                "[{}|{}] expected={:?} rank={:?} leaked={} | top3=[{}] | query='{}'",
                q.id,
                q.category,
                q.expected_keys,
                first_rank,
                leaked_forbidden,
                top3.join(", "),
                q.query
            ));
        }
    }
    rep
}

fn median(mut v: Vec<f64>) -> f64 {
    if v.is_empty() {
        return 0.0;
    }
    v.sort_by(|a, b| a.total_cmp(b));
    v[v.len() / 2]
}

fn make_lib_info(id: &str, lib_type: LibraryType) -> LibraryInfo {
    LibraryInfo {
        id: id.into(),
        name: id.into(),
        lib_type,
        description: String::new(),
        lifecycle_state: LifecycleState::Ready,
        db_rel_path: String::new(),
        scoring: ScoringConfig::default_for(lib_type),
        created_at: 0,
        updated_at: 0,
        record_count: 0,
        cluster_count: 0,
        bindings: Vec::new(),
    }
}

fn main() {
    println!("================================================================================");
    println!("  Agent Manage RAG Retrieval Quality Evaluation Suite (Release)");
    println!("================================================================================");

    let tips_docs = build_tips_corpus();
    let notes_docs = build_notes_corpus();
    let queries = build_eval_queries();
    println!(
        "Corpus: tips={} docs (21 target + 2 superseded + 140 distractors) | notes={} docs (11 target + 1 superseded + 100 distractors)",
        tips_docs.len(),
        notes_docs.len()
    );
    println!(
        "Queries: {} total ({} positive + {} OOD negative across 6 evaluation categories)\n",
        queries.len(),
        queries.iter().filter(|q| !q.expect_empty).count(),
        queries.iter().filter(|q| q.expect_empty).count()
    );

    // 1. Lexical-only baseline
    let tmp_lex = TempDir::new().unwrap();
    let lex_models = OnnxRagModels::new(Vec::new());
    let tips_lex = LibraryRuntime::open(
        &make_lib_info("tips_lex", LibraryType::Tips),
        tmp_lex.path().join("tips_lex.sqlite"),
        lex_models.clone(),
    )
    .unwrap();
    let notes_lex = LibraryRuntime::open(
        &make_lib_info("notes_lex", LibraryType::Notes),
        tmp_lex.path().join("notes_lex.sqlite"),
        lex_models,
    )
    .unwrap();
    let tips_lex_keys = ingest_corpus(&tips_lex, &tips_docs);
    let notes_lex_keys = ingest_corpus(&notes_lex, &notes_docs);
    let rep_lex = evaluate_mode(
        "1. Lexical Fallback (No ONNX)",
        &tips_lex,
        &tips_lex_keys,
        &notes_lex,
        &notes_lex_keys,
        &queries,
        RerankMode::Off,
    );

    // 2. Real Dual-ONNX Models
    let Some((ort_dirs, embed_dir, rerank_dir)) = locate_real_models() else {
        println!("ERROR: Local ONNX models not found under ~/.agent_manage/rag/models/");
        return;
    };
    let t_init = Instant::now();
    let onnx_models = OnnxRagModels::new(ort_dirs);
    onnx_models.reload_models(Some(embed_dir), Some(rerank_dir));
    let rt_info = onnx_models.runtime_info();
    println!(
        "Real ONNX Ready in {:.1}ms | embed={} ({}) | rerank={}",
        t_init.elapsed().as_secs_f64() * 1000.0,
        rt_info.embed_ready,
        rt_info.embed_space,
        rt_info.rerank_ready
    );

    let tmp_onnx = TempDir::new().unwrap();
    let t_ing = Instant::now();
    let tips_onnx = LibraryRuntime::open(
        &make_lib_info("tips_onnx", LibraryType::Tips),
        tmp_onnx.path().join("tips_onnx.sqlite"),
        onnx_models.clone(),
    )
    .unwrap();
    let notes_onnx = LibraryRuntime::open(
        &make_lib_info("notes_onnx", LibraryType::Notes),
        tmp_onnx.path().join("notes_onnx.sqlite"),
        onnx_models.clone(),
    )
    .unwrap();
    let tips_onnx_keys = ingest_corpus(&tips_onnx, &tips_docs);
    let notes_onnx_keys = ingest_corpus(&notes_onnx, &notes_docs);
    println!(
        "Ingested + Embedded + KMeans/1-hop Rebuilt {} docs in {:.1} ms\n",
        tips_docs.len() + notes_docs.len(),
        t_ing.elapsed().as_secs_f64() * 1000.0
    );

    let rep_off = evaluate_mode(
        "2. Real Embed + BM25 (Rerank=OFF)",
        &tips_onnx,
        &tips_onnx_keys,
        &notes_onnx,
        &notes_onnx_keys,
        &queries,
        RerankMode::Off,
    );
    let rep_auto = evaluate_mode(
        "3. Real Dual-ONNX (Rerank=AUTO)",
        &tips_onnx,
        &tips_onnx_keys,
        &notes_onnx,
        &notes_onnx_keys,
        &queries,
        RerankMode::Auto,
    );
    let rep_on = evaluate_mode(
        "4. Real Dual-ONNX (Rerank=ON)",
        &tips_onnx,
        &tips_onnx_keys,
        &notes_onnx,
        &notes_onnx_keys,
        &queries,
        RerankMode::On,
    );

    // Summary Table
    println!("==================== QUALITY COMPARISON SUMMARY ====================");
    println!(
        "{:<35} | {:>6} | {:>6} | {:>6} | {:>6} | {:>6} | {:>7} | {:>7} | {:>7} | {:>6} | {:>8}",
        "Mode", "R@1", "R@3", "R@5", "MRR@5", "nDCG@5", "Sem R@1", "HNeg R1", "Sup OK", "OOD", "P50(ms)"
    );
    println!("{}", "-".repeat(126));
    for r in [&rep_lex, &rep_off, &rep_auto, &rep_on] {
        let p = r.pos_total as f64;
        println!(
            "{:<35} | {:>5.1}% | {:>5.1}% | {:>5.1}% | {:>6.3} | {:>6.3} | {:>2}/{:<4} | {:>2}/{:<4} | {:>2}/{:<4} | {:>2}/{:<3} | {:>8.2}",
            r.name,
            r.r1 as f64 / p * 100.0,
            r.r3 as f64 / p * 100.0,
            r.r5 as f64 / p * 100.0,
            r.mrr_sum / p,
            r.ndcg_sum / p,
            r.semantic_r1, r.semantic_total,
            r.hardneg_r1, r.hardneg_total,
            r.supersede_ok, r.supersede_total,
            r.ood_rejected, r.ood_total,
            median(r.latencies_ms.clone()),
        );
    }

    println!(
        "\nOne-Hop Association Discovery (Rerank=AUTO): {}/{} | Auto Rerank Skipped: {}/{}",
        rep_auto.assoc_hits,
        rep_auto.assoc_total,
        rep_auto.rerank_skipped,
        queries.len()
    );

    // Extra Check: Archived History Visibility + Feedback Boost + HardMatch Precision
    println!("\n==================== FEATURE INTEGRITY CHECKS ====================");
    // 1. Archived history visible when include_archived=true
    let mut arch_q = RagQueryRequest {
        lib_type: Some(LibraryType::Tips),
        library_id: None,
        query: "127.0.0.1:8080".into(),
        mode: QueryMode::HardMatch,
        top_k: 5,
        include_associations: false,
        rerank: RerankMode::Off,
        sort_by: SortBy::UpdatedAt,
        sort_order: SortOrder::Desc,
        hard_match: Some(HardMatchSpec::default()),
        filters: QueryFilters {
            include_archived: false,
            ..Default::default()
        },
        compact: true,
    };
    let active_8080 = tips_onnx.query(&arch_q, false, false).unwrap();
    arch_q.filters.include_archived = true;
    let archived_8080 = tips_onnx.query(&arch_q, false, false).unwrap();
    println!(
        "Supersede Isolation (query '127.0.0.1:8080'): active_hits={} (expect 0) | include_archived_hits={} (expect >=1)",
        active_8080.hits.len(),
        archived_8080.hits.len()
    );

    // 2. HardMatch Regex on LAN 192.168.0.* hosts (should match exactly the 3 LAN hosts + v100 + minimax)
    let regex_q = RagQueryRequest {
        lib_type: Some(LibraryType::Tips),
        library_id: None,
        query: r"192\.168\.0\.(126|146|200)".into(),
        mode: QueryMode::HardMatch,
        top_k: 10,
        include_associations: false,
        rerank: RerankMode::Off,
        sort_by: SortBy::UpdatedAt,
        sort_order: SortOrder::Desc,
        hard_match: Some(HardMatchSpec {
            match_type: HardMatchType::Regex,
            case_sensitive: false,
            fields: vec![HardMatchField::Content],
        }),
        filters: QueryFilters::default(),
        compact: true,
    };
    let regex_res = tips_onnx.query(&regex_q, false, false).unwrap();
    let regex_keys: Vec<&str> = regex_res
        .hits
        .iter()
        .map(|h| tips_onnx_keys.get(&h.memory.id).copied().unwrap_or("?"))
        .collect();
    println!(
        "HardMatch Regex (10.0.10.21|146|200): {} hits -> {:?}",
        regex_res.hits.len(),
        regex_keys
    );

    // 3. Print Failure / Miss Diagnostics for each mode
    for r in [&rep_lex, &rep_off, &rep_auto, &rep_on] {
        println!("\n--- Diagnostics for {} ({} misses/OOD leaks) ---", r.name, r.failures.len());
        for line in &r.failures {
            println!("  {line}");
        }
    }
}

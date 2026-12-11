use agent_manage_core::AppEngine;
use agent_manage_core::config::InjectionMode;
use agent_manage_core::error::CoreError;
use agent_manage_core::persona::PersonaDraft;
use agent_manage_core::platform::PlatformId;
use agent_manage_core::skill::ConflictPolicy;
use clap::{Parser, Subcommand};
use serde_json::json;
use std::path::PathBuf;
use std::process::{Command, ExitCode};

#[cfg(windows)]
unsafe extern "system" {
    fn SetConsoleOutputCP(wCodePageID: u32) -> i32;
    fn SetConsoleCP(wCodePageID: u32) -> i32;
}

#[cfg(windows)]
fn init_utf8_console() {
    unsafe {
        let _ = SetConsoleOutputCP(65001);
        let _ = SetConsoleCP(65001);
    }
}

#[cfg(not(windows))]
fn init_utf8_console() {}

#[derive(Parser)]
#[command(
    name = "agent-manage",
    version,
    about = "Agent Manage CLI - 智能体平台、Skill 与系统提示词人设管理工具"
)]
struct Cli {
    /// 以结构化 JSON 格式输出（便于 Agent 与脚本调用）
    #[arg(long, global = true)]
    json: bool,

    /// 覆盖默认数据与收容库目录（默认 ~/.agent_manage）
    #[arg(long, global = true)]
    data_dir: Option<PathBuf>,

    #[command(subcommand)]
    command: Option<Commands>,
}

#[derive(Subcommand)]
enum Commands {
    /// 启动图形界面 (agent-manage-gui.exe)
    Gui,

    /// 查看与检测已安装的智能体平台
    Platform {
        #[command(subcommand)]
        action: PlatformCmd,
    },

    /// 查询与统计各平台额度、余额及每日消费/活跃度数据
    Quota {
        /// 实时探测在线额度（Codex app-server / Antigravity agy usage）
        #[arg(long)]
        live: bool,
    },

    /// 统计指定平台系统提示词（人设/非人设）与已启用 Skill 的上下文 Token 占比
    Tokens {
        #[arg(long, default_value = "antigravity")]
        platform: String,
        #[arg(long)]
        max_context: Option<usize>,
        #[arg(long)]
        include_readonly: bool,
    },

    /// Skill 列表、预览、正则限制扫描、启停、跨平台引用与导入导出
    Skill {
        #[command(subcommand)]
        action: SkillCmd,
    },

    /// 系统提示词路径、段落解析、备份与恢复
    Prompt {
        #[command(subcommand)]
        action: PromptCmd,
    },

    /// 人设卡管理（增删改、复制、导入导出、注入到指定位置）
    Persona {
        #[command(subcommand)]
        action: PersonaCmd,
    },

    /// 双库高性能 RAG 知识库与记忆检索系统（tips / notes）
    Rag {
        #[command(subcommand)]
        action: RagCmd,
    },
}

#[derive(Subcommand)]
enum PlatformCmd {
    /// 列出所有平台及其自动发现状态
    List,
    /// 查看指定平台详情
    Info { platform: String },
}

#[derive(Subcommand)]
enum SkillCmd {
    /// 列出 Skill
    List {
        #[arg(long, default_value = "antigravity")]
        platform: String,
        #[arg(long)]
        include_other: bool,
        #[arg(long, default_value_t = true)]
        include_readonly: bool,
    },
    /// 查看 Skill Markdown 内容及正则扫描详情
    Show {
        path: PathBuf,
        #[arg(long, default_value = "antigravity")]
        platform: String,
        #[arg(long)]
        html: bool,
        #[arg(long, default_value = "light")]
        theme: String,
    },
    /// 仅扫描 Skill 是否存在平台限制特征
    Scan {
        path: PathBuf,
        #[arg(long, default_value = "antigravity")]
        platform: String,
        #[arg(long)]
        source_platform: Option<String>,
    },
    /// 启用本平台已停用的 Skill（从收容库移回）
    Enable {
        name: String,
        #[arg(long, default_value = "antigravity")]
        platform: String,
        #[arg(long)]
        force: bool,
        #[arg(long, default_value = "ask")]
        on_conflict: String,
    },
    /// 停用本平台 Skill（移入收容库）
    Disable {
        name: String,
        #[arg(long, default_value = "antigravity")]
        platform: String,
    },
    /// 跨平台启用其他来源的 Skill（安全复制，不破坏原平台）
    EnableExternal {
        #[arg(long, default_value = "antigravity")]
        platform: String,
        #[arg(long)]
        source_platform: String,
        #[arg(long)]
        source_path: PathBuf,
        #[arg(long)]
        force: bool,
        #[arg(long, default_value = "ask")]
        on_conflict: String,
    },
    /// 导入 Skill（支持文件夹 / .zip / .md）
    Import {
        source: PathBuf,
        #[arg(long, default_value = "antigravity")]
        platform: String,
        #[arg(long, default_value = "ask")]
        on_conflict: String,
    },
    /// 导出 Skill（默认导出为 .zip，可用 --no-zip 导出文件夹）
    Export {
        skill_dir: PathBuf,
        dest: PathBuf,
        #[arg(long)]
        no_zip: bool,
    },
    /// 在任意已发现平台上启用或停用内置配套交互 Skill (agent-manage-cli / rag-memory-kb)
    Companion {
        #[arg(long)]
        platform: String,
        #[arg(long, default_value = "agent-manage-cli")]
        name: String,
        #[arg(long, conflicts_with = "disable")]
        enable: bool,
        #[arg(long, conflicts_with = "enable")]
        disable: bool,
    },
}

#[derive(Subcommand)]
enum RagCmd {
    /// 前台运行常驻 RAG HTTP/HTTPS 引擎（默认由 GUI 内嵌自动启动）
    Serve {
        /// 守护进程角色：cli_manual | cli_ephemeral | gui_resident
        #[arg(long, default_value = "cli_manual")]
        role: String,
        /// 空闲自动退出秒数（0 或省略表示不自动退出；仅建议用于 cli_ephemeral）
        #[arg(long)]
        idle_timeout_secs: Option<u64>,
    },
    /// 查看 RAG 引擎、ONNX 模型与知识库状态
    Status {
        #[arg(long, default_value = "antigravity")]
        platform: String,
    },
    /// 列出当前平台有权访问的 RAG 知识库
    Libraries {
        #[arg(long, default_value = "antigravity")]
        platform: String,
        #[arg(long)]
        endpoint: Option<String>,
        #[arg(long)]
        key_file: Option<PathBuf>,
    },
    /// 检索知识库（支持 hybrid 混合检索 / hard_match 硬匹配及自定义排序）
    Query {
        query: String,
        #[arg(long, default_value = "tips")]
        lib: String,
        #[arg(long)]
        library_id: Option<String>,
        #[arg(long, default_value = "antigravity")]
        platform: String,
        #[arg(long, default_value = "hybrid")]
        mode: String,
        #[arg(long, default_value = "contains")]
        match_type: String,
        #[arg(long)]
        case_sensitive: bool,
        #[arg(long, default_value_t = 5)]
        top_k: usize,
        #[arg(long, default_value = "auto")]
        rerank: String,
        #[arg(long)]
        no_assoc: bool,
        #[arg(long, default_value = "score")]
        sort_by: String,
        #[arg(long, default_value = "desc")]
        sort_order: String,
        #[arg(long)]
        scope: Option<String>,
        #[arg(long)]
        subject: Option<String>,
        #[arg(long)]
        tag: Option<String>,
        #[arg(long)]
        include_archived: bool,
        #[arg(long)]
        endpoint: Option<String>,
        #[arg(long)]
        key_file: Option<PathBuf>,
    },
    /// 按 ID 获取单条记忆（Agent 视图）
    Get {
        id: i64,
        #[arg(long, default_value = "tips")]
        lib: String,
        #[arg(long)]
        library_id: Option<String>,
        #[arg(long, default_value = "antigravity")]
        platform: String,
        #[arg(long)]
        endpoint: Option<String>,
        #[arg(long)]
        key_file: Option<PathBuf>,
    },
    /// 分页列出知识库记忆
    List {
        #[arg(long, default_value = "tips")]
        lib: String,
        #[arg(long)]
        library_id: Option<String>,
        #[arg(long, default_value = "antigravity")]
        platform: String,
        #[arg(long, default_value_t = 1)]
        page: usize,
        #[arg(long, default_value_t = 20)]
        page_size: usize,
        #[arg(long)]
        include_archived: bool,
        #[arg(long, default_value = "updated_at")]
        sort_by: String,
        #[arg(long, default_value = "desc")]
        sort_order: String,
        #[arg(long)]
        endpoint: Option<String>,
        #[arg(long)]
        key_file: Option<PathBuf>,
    },
    /// 批量投递多个记忆节点（支持同批混合 tips / notes，默认异步秒返不阻塞对话）
    Ingest {
        /// 当单条记录省略 lib 字段时的默认库类型 (tips / notes)
        #[arg(long)]
        lib: Option<String>,
        #[arg(long)]
        library_id: Option<String>,
        #[arg(long, default_value = "antigravity")]
        platform: String,
        /// 直接传入 JSON 字符串（支持节点数组 [...]、{"items":[...]} 或 {"tips":[...],"notes":[...]}）
        #[arg(long)]
        items_json: Option<String>,
        /// 从 UTF-8 JSON 文件读取待写入节点列表
        #[arg(long)]
        file: Option<PathBuf>,
        /// 从标准输入 (stdin) 读取 JSON 节点列表（未指定 --items-json 和 --file 时自动启用）
        #[arg(long)]
        stdin: bool,
        /// 同步等待入库完成（默认关闭：投递后立即返回 accepted，由后台异步去重入库）
        #[arg(long)]
        sync: bool,
        #[arg(long)]
        endpoint: Option<String>,
        #[arg(long)]
        key_file: Option<PathBuf>,
    },
    /// 查询异步批量投递任务的状态与统计
    IngestStatus {
        job_id: String,
        #[arg(long, default_value = "antigravity")]
        platform: String,
        #[arg(long)]
        endpoint: Option<String>,
        #[arg(long)]
        key_file: Option<PathBuf>,
    },
    /// 内部命令：无守护进程时的独立后台异步入库子进程
    #[command(name = "_ingest-spool", hide = true)]
    IngestSpool {
        #[arg(long)]
        job_id: String,
        #[arg(long, default_value = "antigravity")]
        platform: String,
        #[arg(long)]
        file: PathBuf,
    },
    /// 写入一条新记忆（支持自动去重与 supersede 更新）
    Add {
        #[arg(long, default_value = "tips")]
        lib: String,
        #[arg(long)]
        library_id: Option<String>,
        #[arg(long, default_value = "antigravity")]
        platform: String,
        #[arg(long)]
        content: String,
        #[arg(long, default_value = "")]
        subject: String,
        #[arg(long, default_value = "")]
        fact_key: String,
        #[arg(long, default_value = "global")]
        scope: String,
        #[arg(long)]
        entities: Option<String>,
        #[arg(long)]
        tags: Option<String>,
        #[arg(long, default_value_t = 1.0)]
        weight: f64,
        #[arg(long)]
        external_key: Option<String>,
        #[arg(long, default_value = "auto")]
        on_conflict: String,
        /// 异步投递立即返回（需常驻守护进程运行）
        #[arg(long)]
        async_mode: bool,
        #[arg(long)]
        endpoint: Option<String>,
        #[arg(long)]
        key_file: Option<PathBuf>,
    },
    /// 更新指定 ID 记忆并记录修改历史
    Update {
        id: i64,
        #[arg(long, default_value = "tips")]
        lib: String,
        #[arg(long)]
        library_id: Option<String>,
        #[arg(long, default_value = "antigravity")]
        platform: String,
        #[arg(long)]
        content: Option<String>,
        #[arg(long)]
        subject: Option<String>,
        #[arg(long)]
        fact_key: Option<String>,
        #[arg(long)]
        scope: Option<String>,
        #[arg(long)]
        entities: Option<String>,
        #[arg(long)]
        tags: Option<String>,
        #[arg(long)]
        weight: Option<f64>,
        #[arg(long)]
        note: Option<String>,
        #[arg(long)]
        endpoint: Option<String>,
        #[arg(long)]
        key_file: Option<PathBuf>,
    },
    /// 删除指定 ID 记忆（默认软删除，--hard 物理删除）
    Delete {
        id: i64,
        #[arg(long, default_value = "tips")]
        lib: String,
        #[arg(long)]
        library_id: Option<String>,
        #[arg(long, default_value = "antigravity")]
        platform: String,
        #[arg(long)]
        hard: bool,
        #[arg(long)]
        endpoint: Option<String>,
        #[arg(long)]
        key_file: Option<PathBuf>,
    },
    /// 上报有效命中反馈（逗号分隔 ID 列表）
    Feedback {
        #[arg(long, default_value = "tips")]
        lib: String,
        #[arg(long)]
        library_id: Option<String>,
        #[arg(long, default_value = "antigravity")]
        platform: String,
        #[arg(long)]
        ids: String,
        #[arg(long)]
        endpoint: Option<String>,
        #[arg(long)]
        key_file: Option<PathBuf>,
    },
    /// 游标批量拉取记录（可导出到 JSON 文件）
    Pull {
        #[arg(long, default_value = "tips")]
        lib: String,
        #[arg(long)]
        library_id: Option<String>,
        #[arg(long, default_value = "antigravity")]
        platform: String,
        #[arg(long, default_value_t = 500)]
        limit: usize,
        #[arg(long)]
        after_id: Option<i64>,
        #[arg(long)]
        include_archived: bool,
        #[arg(long)]
        include_vectors: bool,
        #[arg(long)]
        out: Option<PathBuf>,
        #[arg(long)]
        endpoint: Option<String>,
        #[arg(long)]
        key_file: Option<PathBuf>,
    },
    /// 通过 JSON 文件执行批量增删改（支持 --dry-run 预检与幂等 --client-op-id）
    Mutate {
        #[arg(long, default_value = "tips")]
        lib: String,
        #[arg(long)]
        library_id: Option<String>,
        #[arg(long, default_value = "antigravity")]
        platform: String,
        #[arg(long)]
        file: PathBuf,
        #[arg(long)]
        client_op_id: Option<String>,
        #[arg(long)]
        dry_run: bool,
        #[arg(long)]
        non_atomic: bool,
        #[arg(long)]
        endpoint: Option<String>,
        #[arg(long)]
        key_file: Option<PathBuf>,
    },
    /// 查看库级统计摘要
    Stats {
        #[arg(long, default_value = "tips")]
        lib: String,
        #[arg(long)]
        library_id: Option<String>,
        #[arg(long, default_value = "antigravity")]
        platform: String,
        #[arg(long)]
        endpoint: Option<String>,
        #[arg(long)]
        key_file: Option<PathBuf>,
    },
}

#[derive(Subcommand)]
enum PromptCmd {
    /// 查看当前系统提示词路径、基线与人设注入状态
    Info {
        #[arg(long, default_value = "antigravity")]
        platform: String,
    },
    /// 自定义（或重置）目标系统提示词 Markdown 文件路径
    SetPath {
        #[arg(long, default_value = "antigravity")]
        platform: String,
        /// 留空或传 --reset 恢复默认路径
        path: Option<String>,
        #[arg(long)]
        reset: bool,
    },
    /// 解析系统提示词标题与可用注入锚点
    Sections {
        #[arg(long, default_value = "antigravity")]
        platform: String,
    },
    /// 立即创建系统提示词快照备份
    Backup {
        #[arg(long, default_value = "antigravity")]
        platform: String,
        #[arg(long, default_value = "cli_manual")]
        reason: String,
    },
    /// 列出所有可用备份（含原版基线）
    Backups {
        #[arg(long, default_value = "antigravity")]
        platform: String,
    },
    /// 删除指定快照备份（原版基线受保护，支持传入多个 ID 批量删除）
    DeleteBackup {
        #[arg(long, default_value = "antigravity")]
        platform: String,
        backup_ids: Vec<String>,
    },
    /// 从原版基线或指定快照恢复系统提示词
    Restore {
        backup_id: String,
        #[arg(long, default_value = "antigravity")]
        platform: String,
    },
}

#[derive(Subcommand)]
enum PersonaCmd {
    /// 列出所有人设卡
    List,
    /// 查看人设卡详情
    Show { id: String },
    /// 创建新人设卡（仅 name 与 summary 必填）
    Create {
        #[arg(long)]
        name: String,
        #[arg(long)]
        summary: String,
        #[arg(long)]
        role_name: Option<String>,
        #[arg(long)]
        base_persona: Option<String>,
        #[arg(long)]
        reply_rules: Option<String>,
        #[arg(long)]
        tone_style: Option<String>,
        #[arg(long)]
        constraints: Option<String>,
        #[arg(long)]
        tags: Option<String>,
    },
    /// 复制人设卡（自动追加 "(1)" 等递增序号）
    Clone { id: String },
    /// 删除人设卡
    Delete { id: String },
    /// 生成一份参考示例人设卡
    SeedExample,
    /// 将人设卡注入到系统提示词指定位置（同时备份原版）
    Apply {
        id: String,
        #[arg(long, default_value = "antigravity")]
        platform: String,
        /// 注入锚点：top | bottom | before:N | after:N | replace_all
        #[arg(long, default_value = "top")]
        anchor: String,
        /// 注入模式：anchor | replace_all
        #[arg(long, default_value = "anchor")]
        mode: String,
    },
    /// 从系统提示词卸载当前注入的人设卡
    Clear {
        #[arg(long, default_value = "antigravity")]
        platform: String,
    },
    /// 导入人设卡 (.json / .md)
    Import { file: PathBuf },
    /// 导出人设卡
    Export {
        id: String,
        dest: PathBuf,
        #[arg(long, default_value = "json")]
        format: String,
    },
}

fn main() -> ExitCode {
    init_utf8_console();
    let cli = Cli::parse();

    let Some(cmd) = cli.command else {
        return launch_gui(cli.json);
    };

    if matches!(cmd, Commands::Gui) {
        return launch_gui(cli.json);
    }

    match run_command(cli.data_dir, cmd, cli.json) {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            if cli.json {
                let out = json!({
                    "ok": false,
                    "error": err.to_payload(),
                });
                println!("{}", serde_json::to_string_pretty(&out).unwrap_or_default());
            } else {
                eprintln!("错误 [{}]: {}", err.code, err.message);
                if let Some(details) = err.details {
                    eprintln!(
                        "详情: {}",
                        serde_json::to_string_pretty(&details).unwrap_or_default()
                    );
                }
            }
            ExitCode::FAILURE
        }
    }
}

fn launch_gui(json_mode: bool) -> ExitCode {
    let exe_dir = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.to_path_buf()));
    let gui_path = exe_dir.map(|d| d.join("agent-manage-gui.exe"));

    if let Some(path) = gui_path.filter(|p| p.is_file()) {
        match Command::new(&path).spawn() {
            Ok(_) => {
                if json_mode {
                    println!(
                        "{}",
                        json!({ "ok": true, "launched": path.to_string_lossy() })
                    );
                } else {
                    println!("已启动图形界面: {}", path.display());
                }
                return ExitCode::SUCCESS;
            }
            Err(e) => {
                eprintln!("启动图形界面失败 ({}): {e}", path.display());
                return ExitCode::FAILURE;
            }
        }
    }

    eprintln!(
        "未在当前目录找到 agent-manage-gui.exe，请使用 `agent-manage --help` 查看 CLI 子命令。"
    );
    ExitCode::FAILURE
}

fn run_command(
    data_dir: Option<PathBuf>,
    cmd: Commands,
    json_mode: bool,
) -> agent_manage_core::error::Result<()> {
    // Fast-path RAG CLI: skip AppEngine initialization entirely so thin HTTP proxy responds in ~15ms.
    if let Commands::Rag { action } = cmd {
        let roots = agent_manage_core::config::DiscoveryRoots::detect(data_dir)?;
        return run_rag_cmd(action, &roots, json_mode);
    }

    let mut engine = AppEngine::open(data_dir)?;

    match cmd {
        Commands::Gui => unreachable!(),
        Commands::Quota { live } => {
            let analytics = engine.get_quota_analytics(live)?;
            if json_mode {
                print_json(&analytics)?;
            } else {
                for s in &analytics.summaries {
                    println!(
                        "[{}] {} | {} | 详情: {}",
                        s.platform, s.badge_text, s.sub_text,
                        s.error_or_note.as_deref().unwrap_or("正常")
                    );
                }
            }
        }
        Commands::Tokens {
            platform,
            max_context,
            include_readonly,
        } => {
            let pid = PlatformId::parse(&platform)?;
            let stats = engine.get_platform_token_stats(pid, max_context, include_readonly)?;
            if json_mode {
                print_json(&stats)?;
            } else {
                println!(
                    "平台: {} | 模型最大上下文: {} tokens",
                    stats.platform, stats.max_context_tokens
                );
                println!(
                    "系统提示词: {} tok (人设 {} tok / {:.1}%, 非人设 {} tok / {:.1}%)",
                    stats.system_prompt_total_tokens,
                    stats.system_prompt_persona_tokens,
                    stats.system_prompt_persona_pct,
                    stats.system_prompt_base_tokens,
                    stats.system_prompt_base_pct
                );
                println!(
                    "已启用 Skill ({} 个): {} tok | 剩余上下文: {} tok",
                    stats.enabled_skills_count,
                    stats.enabled_skills_total_tokens,
                    stats.remaining_context_tokens
                );
                for sk in stats.skill_breakdown {
                    println!(
                        "  - {}: {} tok (Skill占比 {:.1}% / 上下文 {:.2}%)",
                        sk.name, sk.token_count, sk.share_of_skills_pct, sk.share_of_context_pct
                    );
                }
            }
        }
        Commands::Platform { action } => match action {
            PlatformCmd::List => {
                let list = engine.discover_platforms();
                if json_mode {
                    print_json(&list)?;
                } else {
                    for p in list {
                        println!(
                            "[{}] {} | 已安装: {} | 完整适配: {} | Skills: {}",
                            p.id,
                            p.display_name,
                            if p.installed { "是" } else { "否" },
                            if p.write_supported { "是" } else { "仅只读/配套" },
                            p.skill_count
                        );
                        if let Some(ref eff) = p.effective_prompt_file {
                            println!("  提示词: {eff}");
                        }
                        if let Some(ref sk) = p.user_skills_dir {
                            println!("  Skill目录: {sk}");
                        }
                    }
                }
            }
            PlatformCmd::Info { platform } => {
                let pid = PlatformId::parse(&platform)?;
                let info = engine.discover_platform(pid);
                if json_mode {
                    print_json(&info)?;
                } else {
                    println!("{}", serde_json::to_string_pretty(&info)?);
                }
            }
        },
        Commands::Skill { action } => match action {
            SkillCmd::List {
                platform,
                include_other,
                include_readonly,
            } => {
                let pid = PlatformId::parse(&platform)?;
                let items = engine.list_skills(pid, include_other, include_readonly)?;
                if json_mode {
                    print_json(&items)?;
                } else {
                    for s in items {
                        let status = if s.enabled { "启用" } else { "停用" };
                        let warn = if s.restriction.is_restricted_for_current {
                            " [!] 存在平台限制"
                        } else {
                            ""
                        };
                        println!("- {} [{}] ({}){}", s.name, status, s.source_label, warn);
                        println!("  路径: {}", s.path);
                    }
                }
            }
            SkillCmd::Show {
                path,
                platform,
                html,
                theme,
            } => {
                let pid = PlatformId::parse(&platform)?;
                let detail = engine.read_skill_detail(&path, pid, None, Some(&theme))?;
                if json_mode {
                    print_json(&detail)?;
                } else if html {
                    println!("{}", detail.rendered_html);
                } else {
                    println!("{}", detail.raw_markdown);
                }
            }
            SkillCmd::Scan {
                path,
                platform,
                source_platform,
            } => {
                let pid = PlatformId::parse(&platform)?;
                let res = engine.scan_skill(&path, pid, source_platform.as_deref())?;
                if json_mode {
                    print_json(&res)?;
                } else if res.matches.is_empty() {
                    println!("未检测到明显的平台专属限制特征。");
                } else {
                    println!("{}", res.warning_summary);
                    for m in res.matches {
                        println!(
                            "  - [{}] {} (第 {} 行): {}",
                            m.target_platform, m.rule_name, m.line_number, m.matched_text
                        );
                    }
                }
            }
            SkillCmd::Enable {
                name,
                platform,
                force,
                on_conflict,
            } => {
                let pid = PlatformId::parse(&platform)?;
                let policy = ConflictPolicy::parse(Some(&on_conflict))?;
                let path = engine.set_skill_enabled(pid, &name, true, force, policy)?;
                if json_mode {
                    print_json(&json!({ "ok": true, "path": path }))?;
                } else {
                    println!("已启用 Skill: {path}");
                }
            }
            SkillCmd::Disable { name, platform } => {
                let pid = PlatformId::parse(&platform)?;
                let path =
                    engine.set_skill_enabled(pid, &name, false, false, ConflictPolicy::Ask)?;
                if json_mode {
                    print_json(&json!({ "ok": true, "vault_path": path }))?;
                } else {
                    println!("已停用并移入收容库: {path}");
                }
            }
            SkillCmd::EnableExternal {
                platform,
                source_platform,
                source_path,
                force,
                on_conflict,
            } => {
                let pid = PlatformId::parse(&platform)?;
                let policy = ConflictPolicy::parse(Some(&on_conflict))?;
                let dest = engine.enable_external_skill(
                    pid,
                    &source_platform,
                    &source_path,
                    force,
                    policy,
                )?;
                if json_mode {
                    print_json(&json!({ "ok": true, "installed_path": dest }))?;
                } else {
                    println!("已安全复制并启用跨平台 Skill: {dest}");
                }
            }
            SkillCmd::Import {
                source,
                platform,
                on_conflict,
            } => {
                let pid = PlatformId::parse(&platform)?;
                let policy = ConflictPolicy::parse(Some(&on_conflict))?;
                let res = engine.import_skill(pid, &source, policy)?;
                if json_mode {
                    print_json(&res)?;
                } else {
                    println!("已导入 Skill「{}」-> {}", res.skill_name, res.installed_path);
                    if res.restriction.is_restricted_for_current {
                        println!("提示: {}", res.restriction.warning_summary);
                    }
                }
            }
            SkillCmd::Export {
                skill_dir,
                dest,
                no_zip,
            } => {
                let out = engine.export_skill(&skill_dir, &dest, !no_zip)?;
                if json_mode {
                    print_json(&json!({ "ok": true, "exported_path": out }))?;
                } else {
                    println!("已导出 Skill 至: {out}");
                }
            }
            SkillCmd::Companion {
                platform,
                name,
                enable,
                disable,
            } => {
                if !enable && !disable {
                    return Err(CoreError::invalid_input("请指定 --enable 或 --disable"));
                }
                let pid = PlatformId::parse(&platform)?;
                let path = engine.toggle_companion_skill_named(pid, &name, enable)?;
                if json_mode {
                    print_json(&json!({ "ok": true, "enabled": enable, "skill_name": name, "path": path }))?;
                } else {
                    println!(
                        "{}配套 Skill {} ({}): {}",
                        if enable { "已在平台启用" } else { "已从平台移除" },
                        name,
                        pid.display_name(),
                        path
                    );
                }
            }
        },
        Commands::Prompt { action } => match action {
            PromptCmd::Info { platform } => {
                let pid = PlatformId::parse(&platform)?;
                let info = engine.get_prompt_info(pid)?;
                if json_mode {
                    print_json(&info)?;
                } else {
                    println!("平台: {} | 目标文件: {}", info.platform, info.prompt_path);
                    println!(
                        "存在: {} | 原版基线备份: {} | 当前注入人设: {}",
                        info.exists,
                        info.has_baseline,
                        info.active_persona
                            .as_ref()
                            .map(|a| format!("{} (锚点: {})", a.persona_name, a.anchor))
                            .unwrap_or_else(|| "无".into())
                    );
                }
            }
            PromptCmd::SetPath {
                platform,
                path,
                reset,
            } => {
                let pid = PlatformId::parse(&platform)?;
                let target = if reset { None } else { path };
                let info = engine.set_custom_prompt_path(pid, target)?;
                if json_mode {
                    print_json(&info)?;
                } else {
                    println!("当前生效的系统提示词路径: {}", info.prompt_path);
                }
            }
            PromptCmd::Sections { platform } => {
                let pid = PlatformId::parse(&platform)?;
                let info = engine.get_prompt_info(pid)?;
                if json_mode {
                    print_json(&json!({
                        "sections": info.sections,
                        "anchors": info.anchors,
                    }))?;
                } else {
                    println!("可用注入锚点:");
                    for a in info.anchors {
                        println!("  {:<12} | {}", a.id, a.label);
                    }
                }
            }
            PromptCmd::Backup { platform, reason } => {
                let pid = PlatformId::parse(&platform)?;
                let item = engine.create_prompt_backup(pid, &reason)?;
                if json_mode {
                    print_json(&item)?;
                } else {
                    println!("已创建备份 [{}]: {}", item.id, item.path);
                }
            }
            PromptCmd::Backups { platform } => {
                let pid = PlatformId::parse(&platform)?;
                let items = engine.list_prompt_backups(pid)?;
                if json_mode {
                    print_json(&items)?;
                } else {
                    for b in items {
                        println!("- {} [{}] {} ({} bytes)", b.id, b.kind, b.reason, b.size_bytes);
                    }
                }
            }
            PromptCmd::DeleteBackup {
                platform,
                backup_ids,
            } => {
                let pid = PlatformId::parse(&platform)?;
                let result = engine.delete_prompt_backups(pid, &backup_ids)?;
                if json_mode {
                    print_json(&result)?;
                } else {
                    for id in result.deleted_ids {
                        println!("已删除快照 [{id}]");
                    }
                    for id in result.missing_ids {
                        println!("未找到快照 [{id}]");
                    }
                }
            }
            PromptCmd::Restore {
                backup_id,
                platform,
            } => {
                let pid = PlatformId::parse(&platform)?;
                let info = engine.restore_prompt_backup(pid, &backup_id)?;
                if json_mode {
                    print_json(&info)?;
                } else {
                    println!("已恢复备份 [{backup_id}] 至 {}", info.prompt_path);
                }
            }
        },
        Commands::Persona { action } => match action {
            PersonaCmd::List => {
                let list = engine.list_personas()?;
                if json_mode {
                    print_json(&list)?;
                } else {
                    for c in list {
                        println!("- [{}] {} — {}", c.id, c.name, c.summary);
                    }
                }
            }
            PersonaCmd::Show { id } => {
                let card = engine.get_persona(&id)?;
                if json_mode {
                    print_json(&card)?;
                } else {
                    println!("{}", serde_json::to_string_pretty(&card)?);
                }
            }
            PersonaCmd::Create {
                name,
                summary,
                role_name,
                base_persona,
                reply_rules,
                tone_style,
                constraints,
                tags,
            } => {
                let tag_vec = tags
                    .map(|t| {
                        t.split(',')
                            .map(|x| x.trim().to_string())
                            .filter(|x| !x.is_empty())
                            .collect()
                    })
                    .unwrap_or_default();
                let card = engine.upsert_persona(PersonaDraft {
                    id: None,
                    name,
                    summary,
                    role_name,
                    base_persona,
                    reply_rules,
                    tone_style,
                    constraints,
                    extra_sections: vec![],
                    tags: tag_vec,
                    accent_color: None,
                })?;
                if json_mode {
                    print_json(&card)?;
                } else {
                    println!("已创建人设卡 [{}]: {}", card.id, card.name);
                }
            }
            PersonaCmd::Clone { id } => {
                let card = engine.clone_persona(&id)?;
                if json_mode {
                    print_json(&card)?;
                } else {
                    println!("已复制生成人设卡 [{}]: {}", card.id, card.name);
                }
            }
            PersonaCmd::Delete { id } => {
                let result = engine.delete_persona(&id)?;
                if json_mode {
                    print_json(&result)?;
                } else {
                    println!("已删除人设卡 [{}]", result.deleted);
                    for platform in result.restored_platforms {
                        println!("已为 {platform} 恢复原版基线");
                    }
                }
            }
            PersonaCmd::SeedExample => {
                let card = engine.create_example_persona()?;
                if json_mode {
                    print_json(&card)?;
                } else {
                    println!("已生成参考示例人设卡 [{}]: {}", card.id, card.name);
                }
            }
            PersonaCmd::Apply {
                id,
                platform,
                anchor,
                mode,
            } => {
                let pid = PlatformId::parse(&platform)?;
                let inj_mode = if mode.eq_ignore_ascii_case("replace_all")
                    || anchor.eq_ignore_ascii_case("replace_all")
                {
                    InjectionMode::ReplaceAll
                } else {
                    InjectionMode::Anchor
                };
                let info = engine.apply_persona(pid, &id, &anchor, inj_mode)?;
                if json_mode {
                    print_json(&info)?;
                } else {
                    println!(
                        "已自动备份原版并注入人设至 {} (锚点: {})",
                        info.prompt_path, anchor
                    );
                }
            }
            PersonaCmd::Clear { platform } => {
                let pid = PlatformId::parse(&platform)?;
                let info = engine.clear_persona(pid)?;
                if json_mode {
                    print_json(&info)?;
                } else {
                    println!("已卸载当前人设卡，系统提示词位置: {}", info.prompt_path);
                }
            }
            PersonaCmd::Import { file } => {
                let card = engine.import_persona(&file)?;
                if json_mode {
                    print_json(&card)?;
                } else {
                    println!("已导入人设卡 [{}]: {}", card.id, card.name);
                }
            }
            PersonaCmd::Export { id, dest, format } => {
                let out = engine.export_persona(&id, &dest, &format)?;
                if json_mode {
                    print_json(&json!({ "ok": true, "exported_path": out }))?;
                } else {
                    println!("已导出人设卡至: {out}");
                }
            }
        },
        Commands::Rag { action } => run_rag_cmd(action, &engine.roots, json_mode)?,
    }

    Ok(())
}

fn parse_csv_opt(input: Option<String>) -> Vec<String> {
    input
        .map(|s| {
            s.split(',')
                .map(|x| x.trim().to_string())
                .filter(|x| !x.is_empty())
                .collect()
        })
        .unwrap_or_default()
}

fn parse_lib_type_cli(lib: &str) -> agent_manage_core::error::Result<agent_manage_core::rag::types::LibraryType> {
    match lib.trim().to_ascii_lowercase().as_str() {
        "tips" => Ok(agent_manage_core::rag::types::LibraryType::Tips),
        "notes" => Ok(agent_manage_core::rag::types::LibraryType::Notes),
        other => Err(CoreError::invalid_input(format!("无效的库类型: {other} (可选: tips / notes)"))),
    }
}

fn run_rag_cmd(
    action: RagCmd,
    roots: &agent_manage_core::config::DiscoveryRoots,
    json_mode: bool,
) -> agent_manage_core::error::Result<()> {
    use agent_manage_core::rag::server::{
        CliClientConfig, DaemonRole, RagCliClient, run_foreground_daemon_with_options,
    };
    use agent_manage_core::rag::types::*;

    let make_client = |platform: String, endpoint: Option<String>, key_file: Option<PathBuf>| {
        RagCliClient::new(CliClientConfig {
            roots: roots.clone(),
            platform,
            endpoint,
            key_file,
        })
    };

    let output = match action {
        RagCmd::Serve { role, idle_timeout_secs } => {
            let role = match role.as_str() {
                "cli_ephemeral" => DaemonRole::CliEphemeral,
                "gui_resident" => DaemonRole::GuiResident,
                "cli_manual" => DaemonRole::CliManual,
                _ => return Err(CoreError::invalid_input(format!("Unknown daemon role: {role}"))),
            };
            run_foreground_daemon_with_options(roots, role, idle_timeout_secs)?;
            return Ok(());
        }
        RagCmd::Status { platform } => make_client(platform, None, None).status()?,
        RagCmd::Libraries {
            platform,
            endpoint,
            key_file,
        } => make_client(platform, endpoint, key_file).libraries()?,
        RagCmd::Query {
            query,
            lib,
            library_id,
            platform,
            mode,
            match_type,
            case_sensitive,
            top_k,
            rerank,
            no_assoc,
            sort_by,
            sort_order,
            scope,
            subject,
            tag,
            include_archived,
            endpoint,
            key_file,
        } => {
            let lt = parse_lib_type_cli(&lib)?;
            let qmode: QueryMode = serde_json::from_value(serde_json::Value::String(mode))
                .map_err(|_| CoreError::invalid_input("无效的 --mode (可选: hybrid / hard_match)"))?;
            let mtype: HardMatchType = serde_json::from_value(serde_json::Value::String(match_type))
                .map_err(|_| CoreError::invalid_input("无效的 --match-type (可选: exact / contains / prefix / regex)"))?;
            let rmode: RerankMode = serde_json::from_value(serde_json::Value::String(rerank))
                .map_err(|_| CoreError::invalid_input("无效的 --rerank (可选: auto / on / off)"))?;
            let sb: SortBy = serde_json::from_value(serde_json::Value::String(sort_by))
                .map_err(|_| CoreError::invalid_input("无效的 --sort-by"))?;
            let so: SortOrder = serde_json::from_value(serde_json::Value::String(sort_order))
                .map_err(|_| CoreError::invalid_input("无效的 --sort-order (asc / desc)"))?;
            let req = RagQueryRequest {
                lib_type: Some(lt),
                library_id,
                query,
                mode: qmode,
                top_k,
                include_associations: !no_assoc,
                rerank: rmode,
                sort_by: sb,
                sort_order: so,
                hard_match: (qmode == QueryMode::HardMatch).then(|| HardMatchSpec {
                    match_type: mtype,
                    case_sensitive,
                    ..Default::default()
                }),
                filters: QueryFilters {
                    scope,
                    subject,
                    tags_any: tag.into_iter().collect(),
                    include_archived,
                    ..Default::default()
                },
                compact: true,
            };
            make_client(platform, endpoint, key_file).query(&req)?
        }
        RagCmd::Get {
            id,
            lib,
            library_id,
            platform,
            endpoint,
            key_file,
        } => make_client(platform, endpoint, key_file).get_memory(
            id,
            Some(parse_lib_type_cli(&lib)?),
            library_id.as_deref(),
        )?,
        RagCmd::List {
            lib,
            library_id,
            platform,
            page,
            page_size,
            include_archived,
            sort_by,
            sort_order,
            endpoint,
            key_file,
        } => {
            let sb: SortBy = serde_json::from_value(serde_json::Value::String(sort_by))
                .unwrap_or(SortBy::UpdatedAt);
            let so: SortOrder = serde_json::from_value(serde_json::Value::String(sort_order))
                .unwrap_or(SortOrder::Desc);
            make_client(platform, endpoint, key_file).list_memories(
                Some(parse_lib_type_cli(&lib)?),
                library_id.as_deref(),
                page,
                page_size,
                include_archived,
                sb,
                so,
            )?
        }
        RagCmd::Ingest {
            lib,
            library_id,
            platform,
            items_json,
            file,
            stdin,
            sync,
            endpoint,
            key_file,
        } => {
            use std::io::Read;
            let raw = if let Some(inline) = items_json {
                inline
            } else if let Some(path) = file {
                std::fs::read_to_string(&path)?
            } else {
                let _ = stdin;
                let mut buf = String::new();
                std::io::stdin().read_to_string(&mut buf)?;
                buf
            };
            let trimmed = raw.trim().trim_start_matches('\u{feff}');
            if trimmed.is_empty() {
                return Err(CoreError::invalid_input(
                    "未提供待写入的 JSON 内容（请传入 --items-json、--file 或通过管道 stdin 输入）",
                ));
            }
            let val: serde_json::Value = serde_json::from_str(trimmed)?;
            let default_lib = match lib.as_deref() {
                Some(s) if !s.trim().is_empty() => Some(parse_lib_type_cli(s)?),
                _ => None,
            };
            let mut items: Vec<IngestNodeItem> = Vec::new();
            if val.is_array() {
                items = serde_json::from_value(val)?;
            } else if let Some(obj) = val.as_object() {
                if let Some(arr) = obj.get("items") {
                    items = serde_json::from_value(arr.clone())?;
                } else {
                    if let Some(tips_arr) = obj.get("tips") {
                        let mut tips_items: Vec<IngestNodeItem> =
                            serde_json::from_value(tips_arr.clone())?;
                        for it in &mut tips_items {
                            if it.lib_type.is_none() {
                                it.lib_type = Some(LibraryType::Tips);
                            }
                        }
                        items.extend(tips_items);
                    }
                    if let Some(notes_arr) = obj.get("notes") {
                        let mut notes_items: Vec<IngestNodeItem> =
                            serde_json::from_value(notes_arr.clone())?;
                        for it in &mut notes_items {
                            if it.lib_type.is_none() {
                                it.lib_type = Some(LibraryType::Notes);
                            }
                        }
                        items.extend(notes_items);
                    }
                    if items.is_empty() && obj.contains_key("content") {
                        items.push(serde_json::from_value(val)?);
                    }
                }
            } else {
                return Err(CoreError::invalid_input(
                    "JSON 格式须为节点数组 [...]、{\"items\":[...]} 或 {\"tips\":[...],\"notes\":[...]}",
                ));
            }
            let req = BatchIngestRequest {
                default_lib_type: default_lib,
                default_library_id: library_id,
                items,
                sync,
            };
            make_client(platform, endpoint, key_file).ingest(&req)?
        }
        RagCmd::IngestStatus {
            job_id,
            platform,
            endpoint,
            key_file,
        } => make_client(platform, endpoint, key_file).ingest_status(&job_id)?,
        RagCmd::IngestSpool {
            job_id,
            platform,
            file,
        } => agent_manage_core::rag::server::run_spool_ingest_job(
            &roots,
            &platform,
            &job_id,
            &file,
        )?,
        RagCmd::Add {
            lib,
            library_id,
            platform,
            content,
            subject,
            fact_key,
            scope,
            entities,
            tags,
            weight,
            external_key,
            on_conflict,
            async_mode,
            endpoint,
            key_file,
        } => {
            let conflict: ConflictAction =
                serde_json::from_value(serde_json::Value::String(on_conflict))
                    .unwrap_or(ConflictAction::Auto);
            let req = AddMemoryRequest {
                lib_type: Some(parse_lib_type_cli(&lib)?),
                library_id,
                content,
                external_key,
                subject,
                fact_key,
                scope,
                entities: parse_csv_opt(entities),
                tags: parse_csv_opt(tags),
                effective_at: None,
                verified_at: None,
                weight,
                on_conflict: conflict,
            };
            make_client(platform, endpoint, key_file).add_memory_with_mode(&req, async_mode)?
        }
        RagCmd::Update {
            id,
            lib,
            library_id,
            platform,
            content,
            subject,
            fact_key,
            scope,
            entities,
            tags,
            weight,
            note,
            endpoint,
            key_file,
        } => {
            let req = UpdateMemoryRequest {
                lib_type: Some(parse_lib_type_cli(&lib)?),
                library_id,
                content,
                subject,
                fact_key,
                scope,
                entities: entities.map(|s| parse_csv_opt(Some(s))),
                tags: tags.map(|s| parse_csv_opt(Some(s))),
                effective_at: None,
                verified_at: None,
                weight,
                change_note: note,
            };
            make_client(platform, endpoint, key_file).update_memory(id, &req)?
        }
        RagCmd::Delete {
            id,
            lib,
            library_id,
            platform,
            hard,
            endpoint,
            key_file,
        } => make_client(platform, endpoint, key_file).delete_memory(
            id,
            Some(parse_lib_type_cli(&lib)?),
            library_id.as_deref(),
            hard,
        )?,
        RagCmd::Feedback {
            lib,
            library_id,
            platform,
            ids,
            endpoint,
            key_file,
        } => {
            let parsed_ids: Vec<i64> = ids
                .split(',')
                .filter_map(|s| s.trim().parse::<i64>().ok())
                .collect();
            make_client(platform, endpoint, key_file).feedback(
                Some(parse_lib_type_cli(&lib)?),
                library_id.as_deref(),
                &parsed_ids,
            )?
        }
        RagCmd::Pull {
            lib,
            library_id,
            platform,
            limit,
            after_id,
            include_archived,
            include_vectors,
            out,
            endpoint,
            key_file,
        } => {
            let req = BatchPullRequest {
                lib_type: Some(parse_lib_type_cli(&lib)?),
                library_id,
                cursor: after_id.map(|id| BatchCursor { id, updated_at: 0 }),
                limit,
                include_archived,
                include_vectors,
                snapshot_version: None,
            };
            let val = make_client(platform, endpoint, key_file).batch_pull(&req)?;
            if let Some(dest) = out {
                std::fs::write(&dest, serde_json::to_vec_pretty(&val)?)?;
                json!({ "saved_path": dest, "count": val["items"].as_array().map(|a| a.len()).unwrap_or(0) })
            } else {
                val
            }
        }
        RagCmd::Mutate {
            lib,
            library_id,
            platform,
            file,
            client_op_id,
            dry_run,
            non_atomic,
            endpoint,
            key_file,
        } => {
            let raw = std::fs::read_to_string(&file)?;
            let parsed: serde_json::Value = serde_json::from_str(&raw)?;
            let ops: Vec<BatchMutateOp> = if let Ok(v) = serde_json::from_value(parsed.clone()) {
                v
            } else if let Some(arr) = parsed.get("ops") {
                serde_json::from_value(arr.clone())?
            } else {
                return Err(CoreError::invalid_input("批量修改 JSON 需为操作数组或含 ops 字段的对象"));
            };
            let op_id = client_op_id.unwrap_or_else(|| {
                format!("cli_{}", chrono::Utc::now().timestamp_millis())
            });
            let req = BatchMutateRequest {
                lib_type: Some(parse_lib_type_cli(&lib)?),
                library_id,
                client_op_id: op_id,
                atomic: !non_atomic,
                dry_run,
                ops,
            };
            make_client(platform, endpoint, key_file).batch_mutate(&req)?
        }
        RagCmd::Stats {
            lib,
            library_id,
            platform,
            endpoint,
            key_file,
        } => make_client(platform, endpoint, key_file).stats(
            Some(parse_lib_type_cli(&lib)?),
            library_id.as_deref(),
        )?,
    };

    if json_mode {
        print_json(&output)?;
    } else {
        println!("{}", serde_json::to_string_pretty(&output)?);
    }
    Ok(())
}

fn print_json<T: serde::Serialize>(val: &T) -> agent_manage_core::error::Result<()> {
    println!("{}", serde_json::to_string_pretty(val)?);
    Ok(())
}

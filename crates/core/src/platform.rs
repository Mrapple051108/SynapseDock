use crate::config::{AppConfig, DiscoveryRoots};
use crate::error::{CoreError, Result};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PlatformId {
    Antigravity,
    Codex,
    Dsh,
}

impl PlatformId {
    pub fn all() -> [PlatformId; 3] {
        [PlatformId::Antigravity, PlatformId::Codex, PlatformId::Dsh]
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            PlatformId::Antigravity => "antigravity",
            PlatformId::Codex => "codex",
            PlatformId::Dsh => "dsh",
        }
    }

    pub fn display_name(&self) -> &'static str {
        match self {
            PlatformId::Antigravity => "反重力 (Antigravity)",
            PlatformId::Codex => "Codex",
            PlatformId::Dsh => "dsh",
        }
    }

    pub fn short_name(&self) -> &'static str {
        match self {
            PlatformId::Antigravity => "Antigravity",
            PlatformId::Codex => "Codex",
            PlatformId::Dsh => "dsh",
        }
    }

    pub fn from_str_opt(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "antigravity" | "agy" | "gemini" => Some(PlatformId::Antigravity),
            "codex" => Some(PlatformId::Codex),
            "dsh" => Some(PlatformId::Dsh),
            _ => None,
        }
    }

    pub fn parse(s: &str) -> Result<Self> {
        Self::from_str_opt(s)
            .ok_or_else(|| CoreError::invalid_input(format!("未知的智能体平台: {s}")))
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlatformInfo {
    pub id: String,
    pub display_name: String,
    pub short_name: String,
    pub installed: bool,
    pub write_supported: bool,
    pub cli_path: Option<String>,
    pub icon_path: Option<String>,
    pub app_exe_path: Option<String>,
    pub config_dir: Option<String>,
    pub user_skills_dir: Option<String>,
    pub prompt_file: Option<String>,
    pub custom_prompt_file: Option<String>,
    pub effective_prompt_file: Option<String>,
    pub skill_count: usize,
    pub status_note: String,
}

#[derive(Debug, Clone)]
pub struct ReadonlySkillRoot {
    pub path: PathBuf,
    pub scope_tag: &'static str,
    pub label: String,
}

pub trait PlatformAdapter {
    fn id(&self) -> PlatformId;
    fn cli_candidates(&self) -> &'static [&'static str];
    fn config_dir(&self, roots: &DiscoveryRoots) -> PathBuf;
    fn user_skills_dir(&self, roots: &DiscoveryRoots) -> PathBuf;
    fn default_prompt_file(&self, roots: &DiscoveryRoots) -> PathBuf;
    fn readonly_skill_roots(&self, roots: &DiscoveryRoots) -> Vec<ReadonlySkillRoot>;
    fn write_supported(&self) -> bool;
    fn status_note(&self, installed: bool) -> String;
}

pub struct AntigravityAdapter;
pub struct CodexAdapter;
pub struct DshAdapter;

pub fn adapter_for(platform: PlatformId) -> Box<dyn PlatformAdapter> {
    match platform {
        PlatformId::Antigravity => Box::new(AntigravityAdapter),
        PlatformId::Codex => Box::new(CodexAdapter),
        PlatformId::Dsh => Box::new(DshAdapter),
    }
}

impl PlatformAdapter for AntigravityAdapter {
    fn id(&self) -> PlatformId {
        PlatformId::Antigravity
    }

    fn cli_candidates(&self) -> &'static [&'static str] {
        &["agy.exe", "agy"]
    }

    fn config_dir(&self, roots: &DiscoveryRoots) -> PathBuf {
        roots.home_dir.join(".gemini")
    }

    fn user_skills_dir(&self, roots: &DiscoveryRoots) -> PathBuf {
        roots.home_dir.join(".gemini").join("config").join("skills")
    }

    fn default_prompt_file(&self, roots: &DiscoveryRoots) -> PathBuf {
        roots
            .home_dir
            .join(".gemini")
            .join("config")
            .join("GEMINI.md")
    }

    fn readonly_skill_roots(&self, roots: &DiscoveryRoots) -> Vec<ReadonlySkillRoot> {
        let mut out = Vec::new();
        let plugins_dir = roots.home_dir.join(".gemini").join("config").join("plugins");
        if plugins_dir.is_dir() {
            if let Ok(entries) = std::fs::read_dir(&plugins_dir) {
                for entry in entries.flatten() {
                    let p = entry.path().join("skills");
                    if p.is_dir() {
                        let plugin_name = entry.file_name().to_string_lossy().to_string();
                        out.push(ReadonlySkillRoot {
                            path: p,
                            scope_tag: "plugin",
                            label: format!("插件 ({plugin_name})"),
                        });
                    }
                }
            }
        }
        let builtin_dir = roots
            .home_dir
            .join(".gemini")
            .join("antigravity")
            .join("builtin")
            .join("skills");
        if builtin_dir.is_dir() {
            out.push(ReadonlySkillRoot {
                path: builtin_dir,
                scope_tag: "builtin",
                label: "反重力内置".to_string(),
            });
        }
        out
    }

    fn write_supported(&self) -> bool {
        true
    }

    fn status_note(&self, installed: bool) -> String {
        if installed {
            "完整适配已就绪（Skill 启停 / 跨平台引入 / 系统提示词备份与人设注入）".to_string()
        } else {
            "未检测到本地反重力配置目录 (~/.gemini)".to_string()
        }
    }
}

impl PlatformAdapter for CodexAdapter {
    fn id(&self) -> PlatformId {
        PlatformId::Codex
    }

    fn cli_candidates(&self) -> &'static [&'static str] {
        &["codex.exe", "codex.cmd", "codex.ps1", "codex"]
    }

    fn config_dir(&self, roots: &DiscoveryRoots) -> PathBuf {
        roots.home_dir.join(".codex")
    }

    fn user_skills_dir(&self, roots: &DiscoveryRoots) -> PathBuf {
        roots.home_dir.join(".codex").join("skills")
    }

    fn default_prompt_file(&self, roots: &DiscoveryRoots) -> PathBuf {
        roots.home_dir.join(".codex").join("AGENTS.md")
    }

    fn readonly_skill_roots(&self, roots: &DiscoveryRoots) -> Vec<ReadonlySkillRoot> {
        let mut out = Vec::new();
        let sys_dir = self.user_skills_dir(roots).join(".system");
        if sys_dir.is_dir() {
            out.push(ReadonlySkillRoot {
                path: sys_dir,
                scope_tag: "builtin",
                label: "Codex 系统内置".to_string(),
            });
        }
        out
    }

    fn write_supported(&self) -> bool {
        true
    }

    fn status_note(&self, installed: bool) -> String {
        if installed {
            "完整适配已就绪（Skill 启停 / 跨平台引入 / AGENTS.md 备份与人设注入）"
                .to_string()
        } else {
            "未检测到本地 Codex 配置目录 (~/.codex)".to_string()
        }
    }
}

impl PlatformAdapter for DshAdapter {
    fn id(&self) -> PlatformId {
        PlatformId::Dsh
    }

    fn cli_candidates(&self) -> &'static [&'static str] {
        &["dsh.exe", "dsh.cmd", "dsh.ps1", "dsh"]
    }

    fn config_dir(&self, roots: &DiscoveryRoots) -> PathBuf {
        roots.home_dir.join(".dsh")
    }

    fn user_skills_dir(&self, roots: &DiscoveryRoots) -> PathBuf {
        roots.home_dir.join(".dsh").join("skills")
    }

    fn default_prompt_file(&self, roots: &DiscoveryRoots) -> PathBuf {
        roots.home_dir.join(".dsh").join("prompt-inject.md")
    }

    fn readonly_skill_roots(&self, _roots: &DiscoveryRoots) -> Vec<ReadonlySkillRoot> {
        Vec::new()
    }

    fn write_supported(&self) -> bool {
        true
    }

    fn status_note(&self, installed: bool) -> String {
        if installed {
            "完整适配已就绪（Skill 启停 / 跨平台引入 / prompt-inject.md 备份与人设注入）"
                .to_string()
        } else {
            "未检测到本地 dsh 配置目录 (~/.dsh)".to_string()
        }
    }
}

pub fn shared_agents_skills_dir(roots: &DiscoveryRoots) -> PathBuf {
    roots.home_dir.join(".agents").join("skills")
}

pub fn discover_platform(
    platform: PlatformId,
    roots: &DiscoveryRoots,
    config: &AppConfig,
) -> PlatformInfo {
    let adapter = adapter_for(platform);
    let config_dir = adapter.config_dir(roots);
    let user_skills_dir = adapter.user_skills_dir(roots);
    let default_prompt = adapter.default_prompt_file(roots);

    let cli_path = find_cli_for_platform(platform, adapter.cli_candidates(), roots);
    let (icon_path, app_exe_path) =
        discover_platform_icon_and_app(platform, roots, cli_path.as_deref());
    let has_config = config_dir.is_dir();
    let has_skills = user_skills_dir.is_dir();
    let installed = has_config || cli_path.is_some() || app_exe_path.is_some();

    let custom_prompt = config
        .custom_prompt_paths
        .get(platform.as_str())
        .cloned()
        .filter(|s| !s.trim().is_empty());

    let effective_prompt = custom_prompt
        .as_ref()
        .map(PathBuf::from)
        .unwrap_or_else(|| default_prompt.clone());

    let mut skill_count = count_skills_in_dir(&user_skills_dir);
    for ro in adapter.readonly_skill_roots(roots) {
        skill_count += count_skills_in_dir(&ro.path);
    }

    PlatformInfo {
        id: platform.as_str().to_string(),
        display_name: platform.display_name().to_string(),
        short_name: platform.short_name().to_string(),
        installed,
        write_supported: adapter.write_supported(),
        cli_path: cli_path.map(|p| p.to_string_lossy().to_string()),
        icon_path: icon_path.map(|p| p.to_string_lossy().to_string()),
        app_exe_path: app_exe_path.map(|p| p.to_string_lossy().to_string()),
        config_dir: has_config.then(|| config_dir.to_string_lossy().to_string()),
        user_skills_dir: has_skills.then(|| user_skills_dir.to_string_lossy().to_string()),
        prompt_file: default_prompt
            .exists()
            .then(|| default_prompt.to_string_lossy().to_string()),
        custom_prompt_file: custom_prompt,
        effective_prompt_file: Some(effective_prompt.to_string_lossy().to_string()),
        skill_count,
        status_note: adapter.status_note(installed),
    }
}

pub fn discover_all_platforms(roots: &DiscoveryRoots, config: &AppConfig) -> Vec<PlatformInfo> {
    PlatformId::all()
        .iter()
        .map(|p| discover_platform(*p, roots, config))
        .collect()
}

pub fn ensure_write_supported(platform: PlatformId) -> Result<()> {
    let adapter = adapter_for(platform);
    if !adapter.write_supported() {
        return Err(CoreError::unsupported_platform(format!(
            "当前平台 {} 暂未开放写操作",
            platform.display_name()
        )));
    }
    Ok(())
}

pub fn effective_prompt_path(
    platform: PlatformId,
    roots: &DiscoveryRoots,
    config: &AppConfig,
) -> PathBuf {
    if let Some(custom) = config.custom_prompt_paths.get(platform.as_str()) {
        if !custom.trim().is_empty() {
            return PathBuf::from(custom.trim());
        }
    }
    adapter_for(platform).default_prompt_file(roots)
}

pub fn find_codex_windowsapps_dirs() -> Vec<PathBuf> {
    let winapps = PathBuf::from(r"C:\Program Files\WindowsApps");
    let Ok(entries) = std::fs::read_dir(&winapps) else {
        return Vec::new();
    };
    let mut dirs: Vec<PathBuf> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.is_dir()
                && p.file_name()
                    .and_then(|n| n.to_str())
                    .is_some_and(|n| n.starts_with("OpenAI.Codex_"))
        })
        .collect();
    dirs.sort();
    dirs.reverse();
    dirs
}

fn read_codex_cli_path_from_config(roots: &DiscoveryRoots) -> Option<PathBuf> {
    let cfg_path = roots.home_dir.join(".codex").join("config.toml");
    let content = std::fs::read_to_string(&cfg_path).ok()?;
    for line in content.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with("CODEX_CLI_PATH") {
            if let Some((_, rhs)) = trimmed.split_once('=') {
                let cleaned = rhs.trim().trim_matches('"').trim_matches('\'');
                let p = PathBuf::from(cleaned);
                if p.is_file() {
                    return Some(p);
                }
            }
        }
    }
    None
}

fn discover_platform_icon_and_app(
    platform: PlatformId,
    roots: &DiscoveryRoots,
    cli_path: Option<&Path>,
) -> (Option<PathBuf>, Option<PathBuf>) {
    match platform {
        PlatformId::Antigravity => {
            let exe = roots
                .home_dir
                .join("AppData")
                .join("Local")
                .join("Programs")
                .join("antigravity")
                .join("Antigravity.exe");
            if exe.is_file() {
                return (Some(exe.clone()), Some(exe));
            }
            let agy_cli = roots
                .home_dir
                .join("AppData")
                .join("Local")
                .join("agy")
                .join("bin")
                .join("agy.exe");
            if agy_cli.is_file() {
                return (Some(agy_cli.clone()), Some(agy_cli));
            }
            (None, None)
        }
        PlatformId::Codex => {
            let mut candidate_roots = find_codex_windowsapps_dirs();
            if let Some(cli) = cli_path.or(read_codex_cli_path_from_config(roots).as_deref()) {
                // e.g. ...\OpenAI.Codex_*\app\resources\codex.exe -> grandparent of parent is package root
                if let Some(app_dir) = cli.parent().and_then(|p| p.parent()) {
                    if let Some(pkg_root) = app_dir.parent() {
                        candidate_roots.insert(0, pkg_root.to_path_buf());
                    }
                }
            }
            for dir in candidate_roots {
                let app_exe = dir.join("app").join("Codex.exe");
                let icon_candidates = [
                    dir.join("assets").join("icon.png"),
                    dir.join("app").join("resources").join("icon-chatgpt.ico"),
                    dir.join("app").join("resources").join("chatgpt-app-light.ico"),
                    app_exe.clone(),
                ];
                let icon = icon_candidates.into_iter().find(|p| p.is_file());
                let exe = app_exe.is_file().then_some(app_exe);
                if icon.is_some() || exe.is_some() {
                    return (icon, exe);
                }
            }
            (None, None)
        }
        PlatformId::Dsh => {
            let dsh_roots = [
                PathBuf::from(r"D:\DSH"),
                roots
                    .home_dir
                    .join("AppData")
                    .join("Local")
                    .join("Programs")
                    .join("DeepSeek Harness"),
                PathBuf::from(r"C:\Program Files\DeepSeek Harness"),
            ];
            for dir in dsh_roots {
                let exe = dir.join("DeepSeek Harness.exe");
                let icon_candidates = [
                    dir.join("resources").join("icon.png"),
                    dir.join("resources").join("tray.ico"),
                    exe.clone(),
                ];
                let icon = icon_candidates.into_iter().find(|p| p.is_file());
                let found_exe = exe.is_file().then_some(exe);
                if icon.is_some() || found_exe.is_some() {
                    return (icon, found_exe);
                }
            }
            (None, None)
        }
    }
}

fn find_cli_for_platform(
    platform: PlatformId,
    candidates: &[&str],
    roots: &DiscoveryRoots,
) -> Option<PathBuf> {
    if platform == PlatformId::Antigravity {
        let local_agy = roots
            .home_dir
            .join("AppData")
            .join("Local")
            .join("agy")
            .join("bin")
            .join("agy.exe");
        if local_agy.is_file() {
            return Some(local_agy);
        }
    } else if platform == PlatformId::Codex {
        for dir in find_codex_windowsapps_dirs() {
            let c = dir.join("app").join("resources").join("codex.exe");
            if c.is_file() {
                return Some(c);
            }
        }
        if let Some(cfg_bin) = read_codex_cli_path_from_config(roots) {
            return Some(cfg_bin);
        }
        let local_codex = roots
            .home_dir
            .join("AppData")
            .join("Local")
            .join("Programs")
            .join("OpenAI")
            .join("Codex")
            .join("bin")
            .join("codex.exe");
        if local_codex.is_file() {
            return Some(local_codex);
        }
    }

    if let Some(path_var) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&path_var) {
            for name in candidates {
                let candidate = dir.join(name);
                if candidate.is_file() {
                    return Some(candidate);
                }
            }
        }
    }

    let npm_bin = roots.home_dir.join("AppData").join("Roaming").join("npm");
    for name in candidates {
        let candidate = npm_bin.join(name);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

fn count_skills_in_dir(dir: &Path) -> usize {
    if !dir.is_dir() {
        return 0;
    }
    let Ok(entries) = std::fs::read_dir(dir) else {
        return 0;
    };
    entries
        .flatten()
        .filter(|entry| {
            let p = entry.path();
            if !p.is_dir() {
                return false;
            }
            let name = entry.file_name();
            let name_str = name.to_string_lossy();
            if name_str.starts_with('.') {
                return false;
            }
            p.join("SKILL.md").is_file() || p.join("skill.md").is_file()
        })
        .count()
}

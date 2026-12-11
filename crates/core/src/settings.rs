use crate::config::DiscoveryRoots;
use chrono::Local;
use serde::{Deserialize, Serialize};
use std::backtrace::Backtrace;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, SystemTime};

pub const SETTING_YML_NAME: &str = "setting.yml";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct AdvancedSettings {
    pub debug: bool,
    pub debug_verbose: bool,
    pub log_retention_days: u32,
    pub ort_dylib_path: String,
    pub onnx_intra_threads: usize,
    pub reranker_idle_release_secs: u64,
    pub download_connect_timeout_secs: u64,
    pub download_read_timeout_secs: u64,
    pub rag_max_body_mb: usize,
    pub rag_cli_auto_daemon: bool,
    pub rag_cli_idle_timeout_secs: u64,
}

impl Default for AdvancedSettings {
    fn default() -> Self {
        Self {
            debug: false,
            debug_verbose: false,
            log_retention_days: 14,
            ort_dylib_path: String::new(),
            onnx_intra_threads: 0,
            reranker_idle_release_secs: 600,
            download_connect_timeout_secs: 15,
            download_read_timeout_secs: 60,
            rag_max_body_mb: 16,
            rag_cli_auto_daemon: true,
            rag_cli_idle_timeout_secs: 600,
        }
    }
}

pub fn default_setting_yml_template() -> &'static str {
    r#"# Agent Manage 高级配置（仅面向开发者与排障使用，普通用户无需修改）
# 文件位置：<data_dir>/setting.yml（默认 ~/.agent_manage/setting.yml）
# 修改后保存即可生效（部分运行时参数如 ONNX 路径/线程数需重启生效）

# 是否开启 Debug 报错日志（默认 false）
# 开启后，内核报错、未捕获 Panic 堆栈、ONNX 加载诊断、模型下载错误及 Qt/QML 警告
# 将输出至同级 logs/error_YYYY-MM-DD.txt
debug: false

# 当 debug 为 true 时，是否同时记录常规 INFO/WARN 诊断信息（默认 false，仅记录错误与异常）
debug_verbose: false

# logs/ 目录下旧日志保留天数（超出后启动时自动清理，默认 14）
log_retention_days: 14

# 手动指定 onnxruntime.dll 绝对路径（留空则自动探测兼容版本 >= 1.24 的运行库）
ort_dylib_path: ""

# ONNX 推理线程数上限（0 表示自动按 CPU 核心数的一半并限制在 1..=4）
onnx_intra_threads: 0

# Reranker 闲置自动释放内存的秒数（默认 600）
reranker_idle_release_secs: 600

# 模型下载网络超时（秒）
download_connect_timeout_secs: 15
download_read_timeout_secs: 60

# RAG HTTP 接口单次请求最大体积（MB，默认 16）
rag_max_body_mb: 16

# CLI 按需启动 RAG 守护进程（默认 true）
# rag_cli_auto_daemon: true
# CLI 守护进程空闲退出秒数（默认 600，0 表示禁用自动退出）
# rag_cli_idle_timeout_secs: 600
"#
}

struct CachedSettings {
    data_dir: PathBuf,
    modified: Option<SystemTime>,
    settings: AdvancedSettings,
}

fn global_cache() -> &'static Mutex<Option<CachedSettings>> {
    static CACHE: OnceLock<Mutex<Option<CachedSettings>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(None))
}

fn log_write_lock() -> &'static Mutex<()> {
    static LOCK: OnceLock<Mutex<()>> = OnceLock::new();
    LOCK.get_or_init(|| Mutex::new(()))
}

fn panic_hook_installed() -> &'static OnceLock<()> {
    static HOOK: OnceLock<()> = OnceLock::new();
    &HOOK
}

pub fn ensure_setting_yml_exists(data_dir: &Path) -> PathBuf {
    let path = data_dir.join(SETTING_YML_NAME);
    if !path.exists() {
        let _ = fs::create_dir_all(data_dir);
        let _ = fs::write(&path, default_setting_yml_template().as_bytes());
    }
    path
}

fn parse_bool(val: &str) -> Option<bool> {
    match val.trim().to_ascii_lowercase().as_str() {
        "true" | "yes" | "on" | "1" => Some(true),
        "false" | "no" | "off" | "0" => Some(false),
        _ => None,
    }
}

fn unquote_yaml_value(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.len() >= 2
        && ((trimmed.starts_with('"') && trimmed.ends_with('"'))
            || (trimmed.starts_with('\'') && trimmed.ends_with('\'')))
    {
        return trimmed[1..trimmed.len() - 1].to_string();
    }
    // Strip inline `# comment` when unquoted
    match trimmed.find(" #") {
        Some(idx) => trimmed[..idx].trim().to_string(),
        None => trimmed.to_string(),
    }
}

pub fn parse_setting_yml(content: &str) -> AdvancedSettings {
    let mut cfg = AdvancedSettings::default();
    for line in content.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let Some((key, val_raw)) = trimmed.split_once(':') else {
            continue;
        };
        let key = key.trim().to_ascii_lowercase();
        let val = unquote_yaml_value(val_raw);
        match key.as_str() {
            "debug" => {
                if let Some(b) = parse_bool(&val) {
                    cfg.debug = b;
                }
            }
            "debug_verbose" => {
                if let Some(b) = parse_bool(&val) {
                    cfg.debug_verbose = b;
                }
            }
            "log_retention_days" => {
                if let Ok(n) = val.parse::<u32>() {
                    cfg.log_retention_days = n.clamp(1, 365);
                }
            }
            "ort_dylib_path" => cfg.ort_dylib_path = val,
            "onnx_intra_threads" => {
                if let Ok(n) = val.parse::<usize>() {
                    cfg.onnx_intra_threads = n.min(64);
                }
            }
            "reranker_idle_release_secs" => {
                if let Ok(n) = val.parse::<u64>() {
                    cfg.reranker_idle_release_secs = n.clamp(30, 86_400);
                }
            }
            "download_connect_timeout_secs" => {
                if let Ok(n) = val.parse::<u64>() {
                    cfg.download_connect_timeout_secs = n.clamp(5, 300);
                }
            }
            "download_read_timeout_secs" => {
                if let Ok(n) = val.parse::<u64>() {
                    cfg.download_read_timeout_secs = n.clamp(10, 600);
                }
            }
            "rag_max_body_mb" => {
                if let Ok(n) = val.parse::<usize>() {
                    cfg.rag_max_body_mb = n.clamp(1, 128);
                }
            }
            "rag_cli_auto_daemon" => {
                if let Some(enabled) = parse_bool(&val) {
                    cfg.rag_cli_auto_daemon = enabled;
                }
            }
            "rag_cli_idle_timeout_secs" => {
                if let Ok(secs) = val.parse::<u64>() {
                    cfg.rag_cli_idle_timeout_secs = if secs == 0 { 0 } else { secs.clamp(10, 86_400) };
                }
            }
            _ => {}
        }
    }
    cfg
}

pub fn load_settings_for_dir(data_dir: &Path) -> AdvancedSettings {
    fs::read_to_string(data_dir.join(SETTING_YML_NAME))
        .map(|raw| parse_setting_yml(&raw))
        .unwrap_or_default()
}

pub fn load_for_data_dir(data_dir: &Path) -> AdvancedSettings {
    let path = ensure_setting_yml_exists(data_dir);
    let mtime = fs::metadata(&path).and_then(|m| m.modified()).ok();
    {
        let guard = global_cache().lock().unwrap_or_else(|e| e.into_inner());
        if let Some(cached) = guard.as_ref() {
            if cached.data_dir == data_dir && cached.modified == mtime {
                return cached.settings.clone();
            }
        }
    }
    let settings = load_settings_for_dir(data_dir);
    let mut guard = global_cache().lock().unwrap_or_else(|e| e.into_inner());
    *guard = Some(CachedSettings {
        data_dir: data_dir.to_path_buf(),
        modified: mtime,
        settings: settings.clone(),
    });
    settings
}

pub fn current_settings() -> (Option<PathBuf>, AdvancedSettings) {
    let cached_dir = {
        let guard = global_cache().lock().unwrap_or_else(|e| e.into_inner());
        guard.as_ref().map(|c| c.data_dir.clone())
    };
    if let Some(dir) = cached_dir {
        let s = load_for_data_dir(&dir);
        return (Some(dir), s);
    }
    if let Ok(roots) = DiscoveryRoots::detect(None) {
        let s = load_for_data_dir(&roots.data_dir);
        return (Some(roots.data_dir), s);
    }
    (None, AdvancedSettings::default())
}

pub fn init_runtime_settings(roots: &DiscoveryRoots) -> AdvancedSettings {
    install_panic_hook();
    let settings = load_for_data_dir(&roots.data_dir);
    if settings.debug {
        cleanup_old_logs(&roots.logs_dir(), settings.log_retention_days);
    }
    settings
}

pub fn install_panic_hook() {
    panic_hook_installed().get_or_init(|| {
        let prev = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            let payload = if let Some(s) = info.payload().downcast_ref::<&str>() {
                (*s).to_string()
            } else if let Some(s) = info.payload().downcast_ref::<String>() {
                s.clone()
            } else {
                "non-string panic payload".to_string()
            };
            let loc = info
                .location()
                .map(|l| format!("{}:{}:{}", l.file(), l.line(), l.column()))
                .unwrap_or_else(|| "<unknown>".to_string());
            let thread = std::thread::current()
                .name()
                .unwrap_or("unnamed")
                .to_string();
            let bt = Backtrace::force_capture();
            log_error(
                "PANIC",
                &format!("thread={thread} location={loc} message={payload}\nBacktrace:\n{bt}"),
            );
            prev(info);
        }));
    });
}

fn current_log_file_for(data_dir: &Path) -> PathBuf {
    let date = Local::now().format("%Y-%m-%d").to_string();
    data_dir.join("logs").join(format!("error_{date}.txt"))
}

pub fn active_log_file_path() -> Option<PathBuf> {
    let (dir, settings) = current_settings();
    if !settings.debug {
        return None;
    }
    dir.map(|d| current_log_file_for(&d))
}

fn append_log_entry(data_dir: &Path, level: &str, category: &str, message: &str) {
    let _guard = log_write_lock().lock().unwrap_or_else(|e| e.into_inner());
    let logs_dir = data_dir.join("logs");
    if fs::create_dir_all(&logs_dir).is_err() {
        return;
    }
    let path = current_log_file_for(data_dir);
    let ts = Local::now().format("%Y-%m-%d %H:%M:%S%.3f");
    let pid = std::process::id();
    let thread = std::thread::current()
        .name()
        .unwrap_or("unnamed")
        .to_string();
    if let Ok(mut f) = OpenOptions::new().create(true).append(true).open(&path) {
        let _ = writeln!(f, "[{ts}] [{level}] [{category}] [pid={pid} tid={thread}] {message}");
    }
}

pub fn log_error(category: &str, message: &str) {
    let (Some(dir), settings) = current_settings() else {
        return;
    };
    if !settings.debug {
        return;
    }
    append_log_entry(&dir, "ERROR", category, message);
}

pub fn log_error_in(data_dir: &Path, category: &str, message: &str) {
    let settings = load_for_data_dir(data_dir);
    if !settings.debug {
        return;
    }
    append_log_entry(data_dir, "ERROR", category, message);
}

pub fn log_verbose(category: &str, message: &str) {
    let (Some(dir), settings) = current_settings() else {
        return;
    };
    if !settings.debug || !settings.debug_verbose {
        return;
    }
    append_log_entry(&dir, "INFO", category, message);
}

pub fn log_external(level: &str, category: &str, message: &str) {
    let (Some(dir), settings) = current_settings() else {
        return;
    };
    if !settings.debug {
        return;
    }
    if level.eq_ignore_ascii_case("INFO") && !settings.debug_verbose {
        return;
    }
    append_log_entry(&dir, level, category, message);
}

fn cleanup_old_logs(logs_dir: &Path, retention_days: u32) {
    if !logs_dir.is_dir() {
        return;
    }
    let max_age = Duration::from_secs(u64::from(retention_days) * 86_400);
    let now = SystemTime::now();
    if let Ok(entries) = fs::read_dir(logs_dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().is_some_and(|e| e == "txt") {
                if let Ok(meta) = fs::metadata(&path) {
                    if let Ok(modified) = meta.modified() {
                        if let Ok(age) = now.duration_since(modified) {
                            if age > max_age {
                                let _ = fs::remove_file(&path);
                            }
                        }
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn p1b_setting_yml_parses_cli_auto_daemon_and_idle_timeout() {
        let tmp = TempDir::new().unwrap();
        let defaults = load_settings_for_dir(tmp.path());
        assert!(defaults.rag_cli_auto_daemon);
        assert_eq!(defaults.rag_cli_idle_timeout_secs, 600);
        assert!(!tmp.path().join(SETTING_YML_NAME).exists());

        fs::write(
            tmp.path().join(SETTING_YML_NAME),
            "rag_cli_auto_daemon: false\nrag_cli_idle_timeout_secs: 120\n",
        )
        .unwrap();
        let custom = load_settings_for_dir(tmp.path());
        assert!(!custom.rag_cli_auto_daemon);
        assert_eq!(custom.rag_cli_idle_timeout_secs, 120);
        for (configured, expected) in [(5, 10), (0, 0), (90_000, 86_400)] {
            let settings = parse_setting_yml(&format!("rag_cli_idle_timeout_secs: {configured}"));
            assert_eq!(settings.rag_cli_idle_timeout_secs, expected);
        }
    }

    #[test]
    fn setting_yml_defaults_debug_off_and_writes_logs_only_when_enabled() {
        let tmp = TempDir::new().unwrap();
        let dir = tmp.path();
        let s = load_for_data_dir(dir);
        assert!(!s.debug);
        assert!(dir.join(SETTING_YML_NAME).is_file());

        // debug=false must NOT create logs/
        log_error_in(dir, "TEST", "should not appear");
        assert!(!dir.join("logs").exists());

        // Enable debug: true in setting.yml
        fs::write(
            dir.join(SETTING_YML_NAME),
            "debug: true\ndebug_verbose: false\nort_dylib_path: \"C:/custom/onnxruntime.dll\"\n",
        )
        .unwrap();
        // Force cache miss by resetting cache
        *global_cache().lock().unwrap() = None;
        let s2 = load_for_data_dir(dir);
        assert!(s2.debug);
        assert_eq!(s2.ort_dylib_path, "C:/custom/onnxruntime.dll");

        log_error_in(dir, "DOWNLOAD", "simulated failure");
        let log_file = current_log_file_for(dir);
        assert!(log_file.is_file());
        let txt = fs::read_to_string(&log_file).unwrap();
        assert!(txt.contains("[ERROR] [DOWNLOAD]"));
        assert!(txt.contains("simulated failure"));
    }
}

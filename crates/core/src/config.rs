use crate::error::{CoreError, Result};
use crate::platform::PlatformId;
use crate::scanner::{RestrictionRule, default_restriction_rules};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone)]
pub struct DiscoveryRoots {
    pub home_dir: PathBuf,
    pub data_dir: PathBuf,
    pub exe_dir: Option<PathBuf>,
}

impl DiscoveryRoots {
    pub fn detect(data_dir_override: Option<PathBuf>) -> Result<Self> {
        let home_dir = detect_home_dir()
            .ok_or_else(|| CoreError::internal("无法定位当前用户主目录 (USERPROFILE/HOME)"))?;
        let exe_dir = std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(|parent| parent.to_path_buf()));

        let data_dir = if let Some(override_dir) = data_dir_override {
            override_dir
        } else if let Some(env_dir) = std::env::var_os("AGENT_MANAGE_HOME").filter(|v| !v.is_empty()) {
            PathBuf::from(env_dir)
        } else if let Some(ref exe) = exe_dir {
            if exe.join("portable.flag").exists() {
                exe.join("data")
            } else {
                home_dir.join(".agent_manage")
            }
        } else {
            home_dir.join(".agent_manage")
        };

        Ok(Self {
            home_dir,
            data_dir,
            exe_dir,
        })
    }

    pub fn for_tests(home_dir: impl Into<PathBuf>, data_dir: impl Into<PathBuf>) -> Self {
        Self {
            home_dir: home_dir.into(),
            data_dir: data_dir.into(),
            exe_dir: None,
        }
    }

    pub fn config_file(&self) -> PathBuf {
        self.data_dir.join("config.json")
    }

    pub fn setting_yml_file(&self) -> PathBuf {
        self.data_dir.join("setting.yml")
    }

    pub fn logs_dir(&self) -> PathBuf {
        self.data_dir.join("logs")
    }

    pub fn vault_disabled_dir(&self, platform: PlatformId) -> PathBuf {
        self.data_dir
            .join("vault")
            .join(platform.as_str())
            .join("disabled")
    }

    pub fn backups_dir(&self, platform: PlatformId) -> PathBuf {
        self.data_dir.join("backups").join(platform.as_str())
    }

    pub fn baseline_file(&self, platform: PlatformId) -> PathBuf {
        self.backups_dir(platform).join("baseline.md")
    }

    pub fn baseline_meta_file(&self, platform: PlatformId) -> PathBuf {
        self.backups_dir(platform).join("baseline.meta.json")
    }

    pub fn snapshots_dir(&self, platform: PlatformId) -> PathBuf {
        self.backups_dir(platform).join("snapshots")
    }

    pub fn personas_dir(&self) -> PathBuf {
        self.data_dir.join("personas")
    }

    pub fn rag_dir(&self) -> PathBuf {
        self.data_dir.join("rag")
    }

    pub fn rag_registry_file(&self) -> PathBuf {
        self.rag_dir().join("rag_registry.sqlite")
    }

    pub fn rag_libraries_dir(&self) -> PathBuf {
        self.rag_dir().join("libraries")
    }

    pub fn rag_models_dir(&self) -> PathBuf {
        self.rag_dir().join("models")
    }

    pub fn rag_keys_dir(&self) -> PathBuf {
        self.rag_dir().join("keys")
    }

    pub fn rag_runtime_file(&self) -> PathBuf {
        self.rag_dir().join("rag_runtime.json")
    }

    pub fn rag_lock_file(&self) -> PathBuf {
        self.rag_dir().join("rag.lock")
    }

    pub fn ensure_base_dirs(&self) -> Result<()> {
        fs::create_dir_all(&self.data_dir)?;
        fs::create_dir_all(self.personas_dir())?;
        for platform in [PlatformId::Antigravity, PlatformId::Codex, PlatformId::Dsh] {
            fs::create_dir_all(self.vault_disabled_dir(platform))?;
            fs::create_dir_all(self.snapshots_dir(platform))?;
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum InjectionMode {
    Anchor,
    ReplaceAll,
}

impl Default for InjectionMode {
    fn default() -> Self {
        Self::Anchor
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ActivePersonaState {
    pub persona_id: String,
    pub persona_name: String,
    pub anchor: String,
    #[serde(default)]
    pub mode: InjectionMode,
    pub applied_at: String,
    pub target_prompt_path: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SkillOriginRecord {
    pub target_platform: String,
    pub skill_name: String,
    pub source_platform: String,
    pub source_path: String,
    pub copied_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppConfig {
    #[serde(default = "default_theme")]
    pub theme: String,
    #[serde(default)]
    pub custom_prompt_paths: BTreeMap<String, String>,
    #[serde(default)]
    pub active_personas: BTreeMap<String, ActivePersonaState>,
    #[serde(default)]
    pub restriction_rules: Vec<RestrictionRule>,
    #[serde(default)]
    pub skill_origins: BTreeMap<String, SkillOriginRecord>,
}

fn default_theme() -> String {
    "light".to_string()
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            theme: default_theme(),
            custom_prompt_paths: BTreeMap::new(),
            active_personas: BTreeMap::new(),
            restriction_rules: default_restriction_rules(),
            skill_origins: BTreeMap::new(),
        }
    }
}

impl AppConfig {
    pub fn load_or_init(roots: &DiscoveryRoots) -> Result<Self> {
        roots.ensure_base_dirs()?;
        let path = roots.config_file();
        if path.exists() {
            let content = fs::read_to_string(&path)?;
            let mut cfg: AppConfig = serde_json::from_str(&content)?;
            let mut dirty = false;
            if cfg.theme != "light" && cfg.theme != "dark" {
                cfg.theme = default_theme();
                dirty = true;
            }
            if cfg.restriction_rules.is_empty() {
                cfg.restriction_rules = default_restriction_rules();
                dirty = true;
            }
            if dirty {
                cfg.save(roots)?;
            }
            Ok(cfg)
        } else {
            let cfg = Self::default();
            cfg.save(roots)?;
            Ok(cfg)
        }
    }

    pub fn save(&self, roots: &DiscoveryRoots) -> Result<()> {
        roots.ensure_base_dirs()?;
        let json = serde_json::to_string_pretty(self)?;
        write_atomic(&roots.config_file(), json.as_bytes())?;
        Ok(())
    }

    pub fn skill_origin_key(platform: PlatformId, skill_name: &str) -> String {
        format!("{}:{}", platform.as_str(), skill_name)
    }
}

pub fn write_atomic(path: &Path, bytes: &[u8]) -> Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let tmp_name = format!(
        ".{}.tmp.{}",
        path.file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("file"),
        std::process::id()
    );
    let tmp_path = path.with_file_name(tmp_name);
    fs::write(&tmp_path, bytes)?;
    if path.exists() {
        let _ = fs::remove_file(path);
    }
    if fs::rename(&tmp_path, path).is_err() {
        fs::copy(&tmp_path, path)?;
        let _ = fs::remove_file(&tmp_path);
    }
    Ok(())
}

fn detect_home_dir() -> Option<PathBuf> {
    std::env::var_os("USERPROFILE")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .or_else(|| {
            std::env::var_os("HOME")
                .filter(|v| !v.is_empty())
                .map(PathBuf::from)
        })
}

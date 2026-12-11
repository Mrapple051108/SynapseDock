use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock, RwLock};

use chrono::Utc;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use uuid::Uuid;

use crate::config::DiscoveryRoots;
use crate::error::{CoreError, Result};

use super::auth::{
    GeneratedKeyBundle, LocalKeyFile, RateLimiter, generate_ed25519_keypair, load_local_key_file,
    save_local_key_file,
};
use super::db::{LibraryDb, LibraryStats, PaginatedFilter, RegistryDb};
use super::download::{DownloadPhase, ModelDetails, ModelManager};
use super::engine::LibraryRuntime;
use super::locks::RootFileLock;
use super::onnx::OnnxRagModels;
use super::types::*;

pub const DEFAULT_PLATFORMS: [&str; 3] = ["antigravity", "codex", "dsh"];
const SETTINGS_KEY: &str = "rag_settings_json";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct RagSettings {
    pub local_port: u16,
    pub lan_enabled: bool,
    pub lan_port: u16,
    pub lan_tls: bool,
    pub lan_cidrs: Vec<String>,
    pub custom_embed_dir: Option<String>,
    pub custom_rerank_dir: Option<String>,
    pub mirror_base: Option<String>,
    pub reranker_variant: String,
}

impl Default for RagSettings {
    fn default() -> Self {
        Self {
            local_port: 17654,
            lan_enabled: false,
            lan_port: 17655,
            lan_tls: true,
            lan_cidrs: vec![
                "192.168.0.0/16".into(),
                "10.0.0.0/8".into(),
                "172.16.0.0/12".into(),
            ],
            custom_embed_dir: None,
            custom_rerank_dir: None,
            mirror_base: None,
            reranker_variant: "q8".into(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DaemonStatusInfo {
    pub running: bool,
    pub instance_id: Option<String>,
    pub pid: u32,
    pub local_endpoint: Option<String>,
    pub lan_endpoint: Option<String>,
    pub tls_fingerprint: Option<String>,
    pub embed_space: String,
    pub embed_ready: bool,
    pub rerank_ready: bool,
    pub ort_loaded: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RagModelStatusItem {
    pub model_key: String,
    pub role: ModelRole,
    pub label: String,
    pub ready: bool,
    pub local_dir: Option<String>,
    pub onnx_file: Option<String>,
    pub total_bytes_on_disk: u64,
    pub phase: String,
    pub downloaded_bytes: u64,
    pub total_bytes: Option<u64>,
    pub percent: Option<f64>,
    pub current_file: Option<String>,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RagOverviewPayload {
    pub daemon: DaemonStatusInfo,
    pub settings: RagSettings,
    pub models: Vec<RagModelStatusItem>,
    pub libraries: Vec<LibraryInfo>,
    pub key_count: usize,
    pub active_key_count: usize,
    pub data_dir: String,
    pub models_dir: String,
}

pub struct RagManager {
    roots: DiscoveryRoots,
    models: OnnxRagModels,
    model_manager: ModelManager,
    runtimes: RwLock<HashMap<String, Arc<LibraryRuntime>>>,
    rate_limiter: Arc<RateLimiter>,
    daemon_info: Mutex<Option<DaemonStatusInfo>>,
    lifecycle_lock: Mutex<()>,
    last_attempted_models: Mutex<(Option<PathBuf>, Option<PathBuf>)>,
    settings_cache: RwLock<Option<RagSettings>>,
    keys_cache: RwLock<Option<HashMap<String, AuthKeyInfo>>>,
    libraries_cache: RwLock<Option<Vec<LibraryInfo>>>,
    audit_flusher: Mutex<Option<Arc<dyn Fn() + Send + Sync>>>,
}

fn global_managers() -> &'static Mutex<HashMap<PathBuf, Arc<RagManager>>> {
    static REGISTRY: OnceLock<Mutex<HashMap<PathBuf, Arc<RagManager>>>> = OnceLock::new();
    REGISTRY.get_or_init(|| Mutex::new(HashMap::new()))
}

pub fn get_or_init_manager(roots: &DiscoveryRoots) -> Result<Arc<RagManager>> {
    fs::create_dir_all(roots.rag_dir())?;
    let key = fs::canonicalize(&roots.data_dir).unwrap_or_else(|_| roots.data_dir.clone());
    if let Some(manager) = global_managers()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(&key)
        .cloned()
    {
        return Ok(manager);
    }
    let startup_lock = RootFileLock::acquire_startup(roots)?;
    get_or_init_manager_with_startup_lock(roots, &startup_lock)
}

pub(super) fn get_or_init_manager_with_startup_lock(
    roots: &DiscoveryRoots,
    startup_lock: &RootFileLock,
) -> Result<Arc<RagManager>> {
    let key = fs::canonicalize(&roots.data_dir).unwrap_or_else(|_| roots.data_dir.clone());
    let mut map = global_managers()
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    if let Some(existing) = map.get(&key) {
        return Ok(existing.clone());
    }
    let manager = Arc::new(RagManager::new_with_registry(roots.clone(), Some(startup_lock), false)?);
    map.insert(key, manager.clone());
    Ok(manager)
}

pub fn reset_global_manager(roots: &DiscoveryRoots) {
    let key = fs::canonicalize(&roots.data_dir).unwrap_or_else(|_| roots.data_dir.clone());
    global_managers()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .remove(&key);
}

fn default_ort_dirs(roots: &DiscoveryRoots) -> Vec<PathBuf> {
    let mut dirs = vec![roots.rag_dir().join("runtime"), roots.rag_models_dir()];
    if let Some(exe_dir) = &roots.exe_dir {
        dirs.push(exe_dir.clone());
    }
    // Well-known local Windows runtime locations (newest compatible ORT first)
    for candidate in [
        roots.home_dir.join("MediaASR").join("media_asr").join("vendor").join("onnxruntime"),
        roots.home_dir.join(".lingma").join("vscode").join("sharedClientCache").join("cache").join("env"),
    ] {
        if candidate.is_dir() {
            dirs.push(candidate);
        }
    }
    dirs
}

fn phase_str(phase: DownloadPhase) -> &'static str {
    match phase {
        DownloadPhase::Idle => "idle",
        DownloadPhase::Downloading => "downloading",
        DownloadPhase::Completed => "completed",
        DownloadPhase::Failed => "failed",
        DownloadPhase::Cancelled => "cancelled",
    }
}

fn details_to_status_item(d: &ModelDetails) -> RagModelStatusItem {
    RagModelStatusItem {
        model_key: d.model_key.to_string(),
        role: d.asset.role,
        label: d.label.to_string(),
        ready: d.asset.ready,
        local_dir: d.dir.as_ref().map(|p| p.to_string_lossy().to_string()),
        onnx_file: d.onnx_file.as_ref().map(|p| p.to_string_lossy().to_string()),
        total_bytes_on_disk: d.total_bytes_on_disk,
        phase: phase_str(d.download_state.phase).to_string(),
        downloaded_bytes: d.download_state.progress.downloaded_bytes,
        total_bytes: d.download_state.progress.total_bytes,
        percent: d.download_state.percent,
        current_file: d.download_state.progress.current_file.clone(),
        error: d.download_state.error.clone().or_else(|| d.asset.error.clone()),
    }
}

impl RagManager {
    pub fn new(roots: DiscoveryRoots) -> Result<Self> {
        Self::new_configured(roots, true, false)
    }

    pub fn new_with_recovery(roots: DiscoveryRoots, run_recovery: bool) -> Result<Self> {
        Self::new_configured(roots, run_recovery, false)
    }

    pub fn new_configured(
        roots: DiscoveryRoots,
        run_recovery: bool,
        eager_load_embed: bool,
    ) -> Result<Self> {
        let startup_lock = run_recovery
            .then(|| RootFileLock::acquire_startup(&roots))
            .transpose()?;
        Self::new_with_registry(roots, startup_lock.as_ref(), eager_load_embed)
    }

    fn new_with_registry(
        roots: DiscoveryRoots,
        startup_lock: Option<&RootFileLock>,
        eager_load_embed: bool,
    ) -> Result<Self> {
        fs::create_dir_all(roots.rag_dir())?;
        fs::create_dir_all(roots.rag_libraries_dir())?;
        fs::create_dir_all(roots.rag_models_dir())?;
        fs::create_dir_all(roots.rag_keys_dir())?;

        let registry = RegistryDb::open(&roots)?;
        if startup_lock.is_some() {
            registry.recover_incomplete_libraries()?;
        }
        drop(registry);

        let models = OnnxRagModels::new(default_ort_dirs(&roots));
        let mgr = Self {
            roots,
            models,
            model_manager: ModelManager::new(),
            runtimes: RwLock::new(HashMap::new()),
            rate_limiter: Arc::new(RateLimiter::new(120.0, 20.0)),
            daemon_info: Mutex::new(None),
            lifecycle_lock: Mutex::new(()),
            last_attempted_models: Mutex::new((None, None)),
            settings_cache: RwLock::new(None),
            keys_cache: RwLock::new(None),
            libraries_cache: RwLock::new(None),
            audit_flusher: Mutex::new(None),
        };
        let _ = mgr.model_status();
        if eager_load_embed {
            mgr.models.prewarm_embed();
        }
        Ok(mgr)
    }

    pub fn roots(&self) -> &DiscoveryRoots {
        &self.roots
    }

    pub fn models(&self) -> &OnnxRagModels {
        &self.models
    }

    pub fn model_manager(&self) -> &ModelManager {
        &self.model_manager
    }

    pub fn rate_limiter(&self) -> &Arc<RateLimiter> {
        &self.rate_limiter
    }

    pub fn open_registry(&self) -> Result<RegistryDb> {
        RegistryDb::open(&self.roots)
    }

    pub fn set_daemon_info(&self, info: Option<DaemonStatusInfo>) {
        *self.daemon_info.lock().unwrap_or_else(|e| e.into_inner()) = info;
    }

    pub fn daemon_status(&self) -> DaemonStatusInfo {
        let rt = self.models.runtime_info();
        if let Some(mut info) = self
            .daemon_info
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
        {
            info.embed_space = rt.embed_space;
            info.embed_ready = rt.embed_ready;
            info.rerank_ready = rt.rerank_ready;
            info.ort_loaded = rt.ort_loaded;
            return info;
        }
        DaemonStatusInfo {
            running: false,
            instance_id: None,
            pid: std::process::id(),
            local_endpoint: None,
            lan_endpoint: None,
            tls_fingerprint: None,
            embed_space: rt.embed_space,
            embed_ready: rt.embed_ready,
            rerank_ready: rt.rerank_ready,
            ort_loaded: rt.ort_loaded,
        }
    }

    pub fn set_audit_flusher(&self, flusher: Option<Arc<dyn Fn() + Send + Sync>>) {
        *self.audit_flusher.lock().unwrap_or_else(|e| e.into_inner()) = flusher;
    }

    pub fn flush_audit_logs(&self) {
        let flusher = self
            .audit_flusher
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        if let Some(f) = flusher {
            f();
        }
    }

    fn invalidate_libraries_cache(&self) {
        *self.libraries_cache.write().unwrap_or_else(|e| e.into_inner()) = None;
    }

    fn invalidate_keys_cache(&self) {
        *self.keys_cache.write().unwrap_or_else(|e| e.into_inner()) = None;
    }

    pub fn get_settings_cached(&self) -> Result<RagSettings> {
        if let Some(cached) = self
            .settings_cache
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
        {
            return Ok(cached);
        }
        let loaded = self.get_settings()?;
        *self.settings_cache.write().unwrap_or_else(|e| e.into_inner()) = Some(loaded.clone());
        Ok(loaded)
    }

    pub fn get_auth_key_cached(&self, key_id: &str) -> Result<Option<AuthKeyInfo>> {
        {
            let guard = self.keys_cache.read().unwrap_or_else(|e| e.into_inner());
            if let Some(map) = guard.as_ref() {
                if let Some(info) = map.get(key_id) {
                    return Ok(Some(info.clone()));
                }
            }
        }
        let reg = self.open_registry()?;
        let all_keys = reg.list_auth_keys()?;
        let mut map = HashMap::with_capacity(all_keys.len());
        for k in all_keys {
            map.insert(k.key_id.clone(), k);
        }
        let found = map.get(key_id).cloned();
        *self.keys_cache.write().unwrap_or_else(|e| e.into_inner()) = Some(map);
        Ok(found)
    }

    fn load_libraries_cached(&self) -> Result<Vec<LibraryInfo>> {
        if let Some(cached) = self
            .libraries_cache
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
        {
            return Ok(cached);
        }
        let reg = self.open_registry()?;
        let libs = reg.list_libraries()?;
        *self.libraries_cache.write().unwrap_or_else(|e| e.into_inner()) = Some(libs.clone());
        Ok(libs)
    }

    pub fn get_settings(&self) -> Result<RagSettings> {
        let reg = self.open_registry()?;
        let settings = match reg.get_setting(SETTINGS_KEY)? {
            Some(raw) => serde_json::from_str(&raw).unwrap_or_default(),
            None => RagSettings::default(),
        };
        *self.settings_cache.write().unwrap_or_else(|e| e.into_inner()) = Some(settings.clone());
        Ok(settings)
    }

    pub fn update_settings(&self, next: RagSettings) -> Result<RagSettings> {
        let prev = self.get_settings().unwrap_or_default();
        let reg = self.open_registry()?;
        reg.set_setting(SETTINGS_KEY, &serde_json::to_string(&next)?)?;
        *self.settings_cache.write().unwrap_or_else(|e| e.into_inner()) = Some(next.clone());
        if prev.custom_embed_dir != next.custom_embed_dir
            || prev.custom_rerank_dir != next.custom_rerank_dir
        {
            let _ = self.reload_models();
        }
        Ok(next)
    }

    fn probe_models(&self) -> Vec<ModelDetails> {
        let settings = self.get_settings().unwrap_or_default();
        let custom_e = settings
            .custom_embed_dir
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .map(PathBuf::from);
        let custom_r = settings
            .custom_rerank_dir
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .map(PathBuf::from);
        self.model_manager.probe_model_details(
            &self.roots,
            custom_e.as_deref(),
            custom_r.as_deref(),
        )
    }

    fn ready_model_dirs(details: &[ModelDetails]) -> (Option<PathBuf>, Option<PathBuf>) {
        let dir = |key| details.iter().find(|d| d.model_key == key && d.asset.ready)
            .and_then(|d| d.dir.clone());
        (dir("embed"), dir("rerank"))
    }

    pub fn reload_models(&self) -> Result<Vec<RagModelStatusItem>> {
        let details = self.probe_models();
        let (embed_dir, rerank_dir) = Self::ready_model_dirs(&details);
        *self.last_attempted_models.lock().unwrap_or_else(|e| e.into_inner()) =
            (embed_dir.clone(), rerank_dir.clone());
        self.models.reload_models(embed_dir, rerank_dir);
        Ok(details.iter().map(details_to_status_item).collect())
    }

    pub fn model_status(&self) -> Result<Vec<RagModelStatusItem>> {
        let details = self.probe_models();
        let dirs = Self::ready_model_dirs(&details);
        let mut previous = self.last_attempted_models.lock().unwrap_or_else(|e| e.into_inner());
        if dirs != *previous {
            self.models.configure_models(dirs.0.clone(), dirs.1.clone());
            *previous = dirs;
        }
        Ok(details.iter().map(details_to_status_item).collect())
    }

    pub fn start_model_download(
        &self,
        model_key: &str,
        variant: Option<&str>,
        force: bool,
    ) -> Result<DownloadProgress> {
        let settings = self.get_settings().unwrap_or_default();
        let chosen_variant = variant.or_else(|| {
            if model_key == "rerank" {
                Some(settings.reranker_variant.as_str())
            } else {
                Some("q8")
            }
        });
        self.model_manager.start_download(
            &self.roots,
            model_key,
            settings.mirror_base.as_deref(),
            chosen_variant,
            force,
        )
    }

    pub fn cancel_model_download(&self, model_key: &str) -> bool {
        self.model_manager.cancel_download(model_key)
    }

    pub fn set_model_dir(
        &self,
        model_key: &str,
        dir: Option<String>,
    ) -> Result<Vec<RagModelStatusItem>> {
        let mut settings = self.get_settings()?;
        let clean = dir.and_then(|s| {
            let t = s.trim().to_string();
            (!t.is_empty()).then_some(t)
        });
        match model_key {
            "embed" => settings.custom_embed_dir = clean,
            "rerank" => settings.custom_rerank_dir = clean,
            other => {
                return Err(CoreError::invalid_input(format!(
                    "Unknown model_key: {other}"
                )));
            }
        }
        self.update_settings(settings)?;
        self.reload_models()
    }

    pub fn get_overview(&self) -> Result<RagOverviewPayload> {
        let settings = self.get_settings()?;
        let models = self.model_status()?;
        let libraries = self.list_libraries()?;
        let keys = self.list_keys()?;
        let active_key_count = keys.iter().filter(|k| k.revoked_at.is_none()).count();
        Ok(RagOverviewPayload {
            daemon: self.daemon_status(),
            settings,
            models,
            libraries,
            key_count: keys.len(),
            active_key_count,
            data_dir: self.roots.rag_dir().to_string_lossy().to_string(),
            models_dir: self.roots.rag_models_dir().to_string_lossy().to_string(),
        })
    }

    fn library_db_path(&self, info: &LibraryInfo) -> PathBuf {
        self.roots.rag_dir().join(&info.db_rel_path)
    }

    fn hydrate_library_counts(&self, info: &mut LibraryInfo) {
        let path = self.library_db_path(info);
        if path.is_file() {
            if let Ok(db) = LibraryDb::open(&path) {
                if let Ok(stats) = db.library_stats() {
                    info.record_count = stats.active_memories as u64;
                    info.cluster_count = stats.cluster_count as u32;
                }
            }
        }
    }

    pub fn list_libraries(&self) -> Result<Vec<LibraryInfo>> {
        let reg = self.open_registry()?;
        let mut libs = reg.list_libraries()?;
        for lib in &mut libs {
            self.hydrate_library_counts(lib);
        }
        Ok(libs)
    }

    pub fn get_library(&self, id: &str) -> Result<Option<LibraryInfo>> {
        let reg = self.open_registry()?;
        let mut lib = reg.get_library(id)?;
        if let Some(ref mut info) = lib {
            self.hydrate_library_counts(info);
        }
        Ok(lib)
    }

    pub fn create_library(
        &self,
        name: &str,
        lib_type: LibraryType,
        description: &str,
        allowed_platforms: Option<Vec<String>>,
        activate_for_platform: Option<&str>,
    ) -> Result<LibraryInfo> {
        let _startup = RootFileLock::acquire_startup(&self.roots)?;
        let _guard = self.lifecycle_lock.lock().unwrap_or_else(|e| e.into_inner());
        let trimmed = name.trim();
        if trimmed.is_empty() {
            return Err(CoreError::invalid_input("知识库名称不能为空"));
        }
        let now = Utc::now().timestamp();
        let id = format!(
            "{}_{}",
            lib_type.as_str(),
            &Uuid::new_v4().simple().to_string()[..8]
        );
        let reg = self.open_registry()?;
        let info = reg.create_library_begin(&id, trimmed, lib_type, description.trim(), now)?;
        let db_path = self.library_db_path(&info);
        LibraryDb::open(&db_path)?;

        let allowed_set: Vec<String> = allowed_platforms.unwrap_or_else(|| {
            DEFAULT_PLATFORMS.iter().map(|s| (*s).to_string()).collect()
        });
        let mut bindings = Vec::with_capacity(DEFAULT_PLATFORMS.len());
        for plat in DEFAULT_PLATFORMS {
            let is_allowed = allowed_set.iter().any(|p| p == plat);
            let has_active = reg.get_active_library_for(plat, lib_type)?.is_some();
            let should_activate = is_allowed
                && (activate_for_platform == Some(plat) || !has_active);
            bindings.push(LibraryBindingInfo {
                id: 0,
                library_id: id.clone(),
                lib_type,
                platform_id: plat.to_string(),
                is_allowed,
                is_active: should_activate,
                perm_mask: PermMask(PRESET_FULL_AGENT),
                updated_at: now,
            });
        }
        reg.commit_library_ready_with_bindings(&id, lib_type, &bindings, now)?;

        self.invalidate_libraries_cache();
        let mut created = reg
            .get_library(&id)?
            .ok_or_else(|| CoreError::internal("创建知识库后读取失败"))?;
        self.hydrate_library_counts(&mut created);
        Ok(created)
    }

    pub fn update_library(
        &self,
        id: &str,
        name: Option<&str>,
        description: Option<&str>,
        scoring: Option<ScoringConfig>,
    ) -> Result<LibraryInfo> {
        let reg = self.open_registry()?;
        let existing = reg
            .get_library(id)?
            .ok_or_else(|| CoreError::not_found(format!("Library {id}")))?;
        let now = Utc::now().timestamp();
        let next_name = name.map(str::trim).filter(|s| !s.is_empty()).unwrap_or(&existing.name);
        let next_desc = description.unwrap_or(&existing.description);
        reg.update_library_meta(id, Some(next_name), Some(next_desc), now)?;
        if let Some(sc) = scoring {
            reg.update_library_scoring(id, &sc, now)?;
            if let Some(rt) = self
                .runtimes
                .read()
                .unwrap_or_else(|e| e.into_inner())
                .get(id)
                .cloned()
            {
                rt.update_scoring(sc);
            }
        }
        self.invalidate_libraries_cache();
        let mut updated = reg
            .get_library(id)?
            .ok_or_else(|| CoreError::not_found(format!("Library {id}")))?;
        self.hydrate_library_counts(&mut updated);
        Ok(updated)
    }

    pub fn delete_library(&self, id: &str) -> Result<()> {
        let _startup = RootFileLock::acquire_startup(&self.roots)?;
        let _guard = self.lifecycle_lock.lock().unwrap_or_else(|e| e.into_inner());
        let reg = self.open_registry()?;
        let info = reg
            .get_library(id)?
            .ok_or_else(|| CoreError::not_found(format!("Library {id}")))?;
        let now = Utc::now().timestamp();
        reg.delete_library_begin(id, now)?;
        self.invalidate_libraries_cache();
        let runtime = self.runtimes.write().unwrap_or_else(|e| e.into_inner()).remove(id);
        if let Some(runtime) = runtime {
            runtime.flush_pending_recalls();
            drop(runtime);
        }
        let db_path = self.library_db_path(&info);
        let mut errors = Vec::new();
        for suffix in ["", "-wal", "-shm", "-journal"] {
            let mut candidate = db_path.clone().into_os_string();
            candidate.push(suffix);
            if let Err(err) = fs::remove_file(&candidate)
                && err.kind() != std::io::ErrorKind::NotFound
            {
                errors.push(format!("{} ({err})", Path::new(&candidate).display()));
            }
        }
        if !errors.is_empty() {
            return Err(CoreError::internal(format!("Failed to remove library {id} files: {}", errors.join(", "))));
        }
        reg.finalize_library_delete(id)?;
        Ok(())
    }

    pub fn flush_all_pending_recalls(&self) {
        for runtime in self.runtimes.read().unwrap_or_else(|e| e.into_inner()).values() {
            runtime.flush_pending_recalls();
        }
    }

    pub fn set_binding(
        &self,
        library_id: &str,
        platform_id: &str,
        is_allowed: bool,
        is_active: bool,
        perm_mask: PermMask,
    ) -> Result<LibraryInfo> {
        let reg = self.open_registry()?;
        let info = reg
            .get_library(library_id)?
            .ok_or_else(|| CoreError::not_found(format!("Library {library_id}")))?;
        let now = Utc::now().timestamp();
        reg.upsert_binding(&LibraryBindingInfo {
            id: 0,
            library_id: library_id.to_string(),
            lib_type: info.lib_type,
            platform_id: platform_id.to_string(),
            is_allowed,
            is_active: is_allowed && is_active,
            perm_mask,
            updated_at: now,
        })?;
        self.invalidate_libraries_cache();
        let mut updated = reg
            .get_library(library_id)?
            .ok_or_else(|| CoreError::not_found(format!("Library {library_id}")))?;
        self.hydrate_library_counts(&mut updated);
        Ok(updated)
    }

    pub fn set_active_library(
        &self,
        platform_id: &str,
        lib_type: LibraryType,
        library_id: &str,
        active: bool,
    ) -> Result<LibraryInfo> {
        let reg = self.open_registry()?;
        reg.set_platform_active_library(platform_id, lib_type, library_id, active)?;
        self.invalidate_libraries_cache();
        let mut updated = reg
            .get_library(library_id)?
            .ok_or_else(|| CoreError::not_found(format!("Library {library_id}")))?;
        self.hydrate_library_counts(&mut updated);
        Ok(updated)
    }

    pub(super) fn cached_runtime(&self, library_id: &str) -> Option<Arc<LibraryRuntime>> {
        self.runtimes
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .get(library_id)
            .cloned()
    }

    #[cfg(test)]
    pub(super) fn lock_library_lifecycle(&self) -> std::sync::MutexGuard<'_, ()> {
        self.lifecycle_lock.lock().unwrap()
    }

    pub fn get_runtime(&self, library_id: &str) -> Result<Arc<LibraryRuntime>> {
        if let Some(rt) = self.cached_runtime(library_id) {
            return Ok(rt);
        }
        let _guard = self.lifecycle_lock.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(rt) = self.cached_runtime(library_id) {
            return Ok(rt);
        }
        let reg = self.open_registry()?;
        let info = reg
            .get_library(library_id)?
            .ok_or_else(|| CoreError::not_found(format!("Library {library_id}")))?;
        if info.lifecycle_state != LifecycleState::Ready {
            return Err(CoreError::invalid_input(format!(
                "Library {library_id} is not ready"
            )));
        }
        let db_path = self.library_db_path(&info);
        let rt = Arc::new(LibraryRuntime::open(&info, db_path, self.models.clone())?);
        let mut map = self.runtimes.write().unwrap_or_else(|e| e.into_inner());
        let entry = map.entry(library_id.to_string()).or_insert_with(|| rt.clone());
        Ok(entry.clone())
    }

    pub fn resolve_library_for_platform(
        &self,
        platform_id: &str,
        lib_type: Option<LibraryType>,
        library_id: Option<&str>,
    ) -> Result<(LibraryInfo, LibraryBindingInfo, Arc<LibraryRuntime>)> {
        let (info, binding) = self.resolve_library_meta_for_platform(platform_id, lib_type, library_id)?;
        let rt = self.get_runtime(&info.id)?;
        Ok((info, binding, rt))
    }

    pub fn resolve_library_meta_for_platform(
        &self,
        platform_id: &str,
        lib_type: Option<LibraryType>,
        library_id: Option<&str>,
    ) -> Result<(LibraryInfo, LibraryBindingInfo)> {
        let libs = self.load_libraries_cached()?;
        let info = if let Some(lid) = library_id.filter(|s| !s.trim().is_empty()) {
            libs.into_iter()
                .find(|l| l.id == lid)
                .ok_or_else(|| CoreError::not_found(format!("Library {lid}")))?
        } else {
            let lt = lib_type.unwrap_or(LibraryType::Tips);
            libs.into_iter()
                .find(|l| {
                    l.lib_type == lt
                        && l.lifecycle_state == LifecycleState::Ready
                        && l.bindings
                            .iter()
                            .any(|b| b.platform_id == platform_id && b.is_allowed && b.is_active)
                })
                .ok_or_else(|| {
                    CoreError::new(
                        "NO_ACTIVE_LIBRARY",
                        format!("平台 {platform_id} 尚未激活 {} 类型的知识库", lt.as_str()),
                    )
                })?
        };
        let binding = info
            .bindings
            .iter()
            .find(|b| b.platform_id == platform_id)
            .cloned()
            .ok_or_else(|| {
                CoreError::new(
                    "FORBIDDEN_PLATFORM",
                    format!("平台 {platform_id} 未绑定知识库 {}", info.id),
                )
            })?;
        if info.lifecycle_state != LifecycleState::Ready {
            return Err(CoreError::invalid_input(format!("Library {} is not ready", info.id)));
        }
        Ok((info, binding))
    }

    pub fn list_keys(&self) -> Result<Vec<AuthKeyInfo>> {
        self.open_registry()?.list_auth_keys()
    }

    pub fn create_key(
        &self,
        label: &str,
        key_mode: KeyMode,
        allowed_platforms: Vec<String>,
        max_perm_mask: PermMask,
        allow_lan: bool,
        expires_at: Option<i64>,
    ) -> Result<GeneratedKeyBundle> {
        let now = Utc::now().timestamp();
        let mut bundle = generate_ed25519_keypair(
            label,
            key_mode,
            allowed_platforms,
            max_perm_mask,
            allow_lan,
            expires_at,
            now,
        )?;
        let reg = self.open_registry()?;
        reg.insert_auth_key(&bundle.key_info)?;
        self.invalidate_keys_cache();
        let saved = save_local_key_file(&self.roots.rag_keys_dir(), &bundle)?;
        bundle.key_file_path = Some(saved.to_string_lossy().to_string());
        Ok(bundle)
    }

    pub fn revoke_key(&self, key_id: &str) -> Result<()> {
        let now = Utc::now().timestamp();
        self.open_registry()?.revoke_auth_key(key_id, now)?;
        self.invalidate_keys_cache();
        Ok(())
    }

    pub fn ensure_local_cli_key(&self, platform_id: &str) -> Result<LocalKeyFile> {
        let reg = self.open_registry()?;
        let keys_dir = self.roots.rag_keys_dir();
        let now = Utc::now().timestamp();
        if keys_dir.is_dir() {
            if let Ok(entries) = fs::read_dir(&keys_dir) {
                for entry in entries.flatten() {
                    let path = entry.path();
                    if path.extension().is_some_and(|e| e == "json") {
                        if let Ok(local) = load_local_key_file(&path) {
                            if let Ok(Some(info)) = reg.get_auth_key(&local.key_id) {
                                let valid = info.revoked_at.is_none()
                                    && info.expires_at.is_none_or(|e| e > now)
                                    && info.allowed_platforms.iter().any(|p| {
                                        p == platform_id || (p == "*" && info.key_mode == KeyMode::Shared)
                                    });
                                if valid {
                                    return Ok(local);
                                }
                            }
                        }
                    }
                }
            }
        }
        let bundle = self.create_key(
            "Local CLI Auto Key",
            KeyMode::Shared,
            DEFAULT_PLATFORMS.iter().map(|s| (*s).to_string()).collect(),
            PermMask(PRESET_FULL_AGENT),
            false,
            None,
        )?;
        let path = PathBuf::from(bundle.key_file_path.unwrap_or_default());
        load_local_key_file(&path)
    }

    pub fn list_audit_logs(&self, limit: usize) -> Result<Vec<AuditLogItem>> {
        self.flush_audit_logs();
        self.open_registry()?.list_audit_logs(limit.clamp(1, 500))
    }

    pub fn export_library_json(
        &self,
        library_id: &str,
        dest_path: &Path,
        include_archived: bool,
    ) -> Result<usize> {
        let info = self
            .get_library(library_id)?
            .ok_or_else(|| CoreError::not_found(format!("Library {library_id}")))?;
        let rt = self.get_runtime(library_id)?;
        let mut cursor = None;
        let mut all_items = Vec::new();
        loop {
            let page = rt.batch_pull(&BatchPullRequest {
                lib_type: Some(info.lib_type),
                library_id: Some(info.id.clone()),
                cursor,
                limit: 500,
                include_archived,
                include_vectors: false,
                snapshot_version: None,
            })?;
            all_items.extend(page.items);
            if page.next_cursor.is_none() {
                break;
            }
            cursor = page.next_cursor;
        }
        if let Some(parent) = dest_path.parent() {
            fs::create_dir_all(parent)?;
        }
        let payload = serde_json::json!({
            "library_id": info.id,
            "name": info.name,
            "lib_type": info.lib_type,
            "exported_at": Utc::now().to_rfc3339(),
            "count": all_items.len(),
            "items": all_items,
        });
        fs::write(dest_path, serde_json::to_vec_pretty(&payload)?)?;
        Ok(all_items.len())
    }

    pub fn import_library_json(
        &self,
        library_id: &str,
        src_path: &Path,
        editor_platform: &str,
    ) -> Result<BatchMutateResponse> {
        let rt = self.get_runtime(library_id)?;
        let raw = fs::read_to_string(src_path)?;
        let val: Value = serde_json::from_str(&raw)?;
        let ops: Vec<BatchMutateOp> = if let Ok(direct_ops) =
            serde_json::from_value::<Vec<BatchMutateOp>>(val.clone())
        {
            direct_ops
        } else {
            let arr = val
                .get("items")
                .and_then(Value::as_array)
                .or_else(|| val.as_array())
                .ok_or_else(|| CoreError::invalid_input("JSON 须为记录数组或含 items 字段的导出文件"))?;
            let mut out = Vec::with_capacity(arr.len());
            for item in arr {
                if let Ok(op) = serde_json::from_value::<BatchMutateOp>(item.clone()) {
                    out.push(op);
                } else if let Ok(add) = serde_json::from_value::<AddMemoryRequest>(item.clone()) {
                    out.push(BatchMutateOp::Upsert(add));
                } else if let Some(content) = item.get("content").and_then(Value::as_str) {
                    out.push(BatchMutateOp::Upsert(AddMemoryRequest {
                        lib_type: None,
                        library_id: Some(library_id.to_string()),
                        content: content.to_string(),
                        external_key: item
                            .get("external_key")
                            .and_then(Value::as_str)
                            .map(str::to_string),
                        subject: item
                            .get("subject")
                            .and_then(Value::as_str)
                            .unwrap_or_default()
                            .to_string(),
                        fact_key: item
                            .get("fact_key")
                            .and_then(Value::as_str)
                            .unwrap_or_default()
                            .to_string(),
                        scope: item
                            .get("scope")
                            .and_then(Value::as_str)
                            .unwrap_or("global")
                            .to_string(),
                        entities: item
                            .get("entities")
                            .and_then(|v| serde_json::from_value(v.clone()).ok())
                            .unwrap_or_default(),
                        tags: item
                            .get("tags")
                            .and_then(|v| serde_json::from_value(v.clone()).ok())
                            .unwrap_or_default(),
                        effective_at: None,
                        verified_at: None,
                        weight: item.get("weight").and_then(Value::as_f64).unwrap_or(1.0),
                        on_conflict: ConflictAction::Auto,
                    }));
                }
            }
            out
        };
        if ops.is_empty() {
            return Err(CoreError::invalid_input("导入文件中未发现可写入记录"));
        }
        let client_op_id = format!("import_{}", Uuid::new_v4().simple());
        rt.batch_mutate(
            &BatchMutateRequest {
                lib_type: None,
                library_id: Some(library_id.to_string()),
                client_op_id,
                atomic: false,
                dry_run: false,
                ops,
            },
            editor_platform,
            "",
        )
    }

    pub fn list_nodes_paginated_gui(
        &self,
        library_id: &str,
        filter: &PaginatedFilter,
    ) -> Result<(Vec<GuiMemorySummary>, usize)> {
        self.get_runtime(library_id)?.list_nodes_paginated_gui(filter)
    }

    pub fn get_node_detail_gui(&self, library_id: &str, id: i64) -> Result<Option<GuiMemoryDetail>> {
        self.get_runtime(library_id)?.get_node_detail_gui(id)
    }

    pub fn rebuild_library(&self, library_id: &str) -> Result<LibraryStats> {
        self.get_runtime(library_id)?.rebuild_index_sync()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn manager_creates_dual_libraries_enforces_single_active_and_exports_json() {
        let tmp = TempDir::new().unwrap();
        let roots = DiscoveryRoots::for_tests(tmp.path(), tmp.path().join("data"));
        let mgr = RagManager::new(roots).unwrap();

        let t1 = mgr
            .create_library("默认 Tips", LibraryType::Tips, "事实与路径库", None, Some("antigravity"))
            .unwrap();
        let t2 = mgr
            .create_library("项目 Tips", LibraryType::Tips, "第二 Tips", None, Some("antigravity"))
            .unwrap();
        let n1 = mgr
            .create_library("默认 Notes", LibraryType::Notes, "用户画像库", None, Some("antigravity"))
            .unwrap();

        // Activating t2 deactivated t1 for antigravity while keeping n1 active
        let (act_tips, _, rt_t2) = mgr
            .resolve_library_for_platform("antigravity", Some(LibraryType::Tips), None)
            .unwrap();
        assert_eq!(act_tips.id, t2.id);
        let (act_notes, _, _) = mgr
            .resolve_library_for_platform("antigravity", Some(LibraryType::Notes), None)
            .unwrap();
        assert_eq!(act_notes.id, n1.id);

        rt_t2
            .add_memory(
                &AddMemoryRequest {
                    lib_type: None,
                    library_id: None,
                    content: "SSH 主机位于 192.168.0.126".into(),
                    external_key: None,
                    subject: "mrapple".into(),
                    fact_key: "infra:ssh:mrapple".into(),
                    scope: "env:lan".into(),
                    entities: vec!["192.168.0.126".into()],
                    tags: vec!["ssh".into()],
                    effective_at: None,
                    verified_at: None,
                    weight: 1.0,
                    on_conflict: ConflictAction::Auto,
                },
                "antigravity",
                "k1",
            )
            .unwrap();

        let export_path = tmp.path().join("export.json");
        let count = mgr.export_library_json(&t2.id, &export_path, false).unwrap();
        assert_eq!(count, 1);

        let imported = mgr.import_library_json(&t1.id, &export_path, "gui_user").unwrap();
        assert!(imported.committed);
        assert_eq!(mgr.get_runtime(&t1.id).unwrap().stats().unwrap().active_memories, 1);
    }

    #[test]
    fn manager_provisions_local_cli_key_and_persists_settings() {
        let tmp = TempDir::new().unwrap();
        let roots = DiscoveryRoots::for_tests(tmp.path(), tmp.path().join("data"));
        let mgr = RagManager::new(roots).unwrap();

        let k1 = mgr.ensure_local_cli_key("antigravity").unwrap();
        let k2 = mgr.ensure_local_cli_key("codex").unwrap();
        assert_eq!(k1.key_id, k2.key_id);

        let mut s = mgr.get_settings().unwrap();
        s.lan_enabled = true;
        s.lan_port = 18888;
        mgr.update_settings(s).unwrap();
        let loaded = mgr.get_settings().unwrap();
        assert!(loaded.lan_enabled);
        assert_eq!(loaded.lan_port, 18888);
    }
}

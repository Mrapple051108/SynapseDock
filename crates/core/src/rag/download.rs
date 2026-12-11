use std::collections::HashMap;
use std::fs::{self, OpenOptions};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use crate::config::DiscoveryRoots;
use crate::error::{CoreError, Result};

use super::types::{DownloadProgress, ModelAssetStatus, ModelRole};

pub const DEFAULT_MIRROR_BASE: &str = "https://hf-mirror.com";
const PROBE_TTL: Duration = Duration::from_secs(5);
const Q8: &str = "onnx/model_quantized.onnx";
const FP16: &str = "onnx/model_fp16.onnx";
const Q4F16: &str = "onnx/model_q4f16.onnx";
const SUPPORT_FILES: [&str; 3] = ["config.json", "tokenizer.json", "tokenizer_config.json"];

struct Model {
    key: &'static str,
    role: ModelRole,
    label: &'static str,
    repo: &'static str,
    directory: &'static str,
    name_matches: &'static [&'static str],
}

const MODELS: [Model; 2] = [
    Model {
        key: "embed",
        role: ModelRole::Embedding,
        label: "Embedding (q8 ~24 MB)",
        repo: "Xenova/bge-small-zh-v1.5",
        directory: "bge-small-zh-v1.5",
        name_matches: &["bge-small", "embed"],
    },
    Model {
        key: "rerank",
        role: ModelRole::Reranker,
        label: "Reranker (q8 ~266 MB)",
        repo: "Xenova/bge-reranker-base",
        directory: "bge-reranker-base",
        name_matches: &["rerank"],
    },
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DownloadPhase {
    Idle,
    Downloading,
    Completed,
    Failed,
    Cancelled,
}

#[derive(Debug, Clone)]
pub struct ModelDownloadState {
    pub phase: DownloadPhase,
    pub progress: DownloadProgress,
    pub percent: Option<f64>,
    pub error: Option<String>,
}

impl Default for ModelDownloadState {
    fn default() -> Self {
        Self {
            phase: DownloadPhase::Idle,
            progress: DownloadProgress {
                downloaded_bytes: 0,
                total_bytes: None,
                current_file: None,
            },
            percent: None,
            error: None,
        }
    }
}

#[derive(Debug, Clone)]
pub struct ModelDetails {
    pub model_key: &'static str,
    pub label: &'static str,
    pub dir: Option<PathBuf>,
    pub onnx_file: Option<PathBuf>,
    pub total_bytes_on_disk: u64,
    pub download_state: ModelDownloadState,
    pub asset: ModelAssetStatus,
}

struct Job {
    state: ModelDownloadState,
    cancel: Arc<AtomicBool>,
}

#[derive(PartialEq, Eq)]
struct ProbePaths {
    models_dir: PathBuf,
    custom_dirs: [Option<PathBuf>; 2],
}

struct ProbeCache {
    paths: ProbePaths,
    checked_at: Instant,
    models: Vec<ModelDetails>,
}

#[derive(Default)]
struct State {
    cache: Option<ProbeCache>,
    jobs: HashMap<&'static str, Job>,
}

/// Share a manager (or its clone) between the UI actions and status polling.
#[derive(Clone, Default)]
pub struct ModelManager {
    state: Arc<Mutex<State>>,
}

impl ModelManager {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn probe_models(
        &self,
        roots: &DiscoveryRoots,
        custom_embed_dir: Option<&Path>,
        custom_rerank_dir: Option<&Path>,
    ) -> Vec<ModelAssetStatus> {
        self.probe_model_details(roots, custom_embed_dir, custom_rerank_dir)
            .into_iter()
            .map(|details| details.asset)
            .collect()
    }

    /// Asset metadata is cached; download progress is read live on every call.
    pub fn probe_model_details(
        &self,
        roots: &DiscoveryRoots,
        custom_embed_dir: Option<&Path>,
        custom_rerank_dir: Option<&Path>,
    ) -> Vec<ModelDetails> {
        let paths = ProbePaths {
            models_dir: roots.rag_models_dir(),
            custom_dirs: [
                custom_embed_dir.map(Path::to_owned),
                custom_rerank_dir.map(Path::to_owned),
            ],
        };
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        if !state
            .cache
            .as_ref()
            .is_some_and(|cache| cache.paths == paths && cache.checked_at.elapsed() < PROBE_TTL)
        {
            let models = scan_models(&paths);
            state.cache = Some(ProbeCache {
                paths,
                checked_at: Instant::now(),
                models,
            });
        }
        let mut models = state.cache.as_ref().unwrap().models.clone();
        for details in &mut models {
            if let Some(job) = state.jobs.get(details.model_key) {
                details.download_state = job.state.clone();
                details.asset.download = Some(job.state.progress.clone());
                details.asset.error = job.state.error.clone();
            }
        }
        models
    }

    pub fn start_download(
        &self,
        roots: &DiscoveryRoots,
        model_key: &str,
        mirror_base: Option<&str>,
        variant: Option<&str>,
        force: bool,
    ) -> Result<DownloadProgress> {
        let model = MODELS
            .iter()
            .find(|model| model.key == model_key)
            .ok_or_else(|| CoreError::invalid_input(format!("Unknown model key: {model_key}")))?;
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(job) = state.jobs.get(model.key) {
            if job.state.phase == DownloadPhase::Downloading {
                return Ok(job.state.progress.clone());
            }
        }
        let onnx = match (model.role, variant.unwrap_or("q8")) {
            (_, "q8") => Q8,
            (ModelRole::Reranker, "fp16") => FP16,
            (ModelRole::Reranker, "q4f16") => Q4F16,
            (_, variant) => {
                return Err(CoreError::invalid_input(format!(
                    "Unsupported variant {variant} for {model_key}"
                )));
            }
        };
        let mirror = mirror_base
            .unwrap_or(DEFAULT_MIRROR_BASE)
            .trim()
            .trim_end_matches('/');
        if !mirror.starts_with("https://") && !mirror.starts_with("http://") {
            return Err(CoreError::invalid_input(
                "Model mirror must use HTTP or HTTPS",
            ));
        }
        let url_base = format!("{mirror}/{}/resolve/main", model.repo);
        let models_dir = roots.rag_models_dir();
        let dest_dir = models_dir.join(model.directory);
        let cancel = Arc::new(AtomicBool::new(false));
        let mut job = Job {
            state: ModelDownloadState::default(),
            cancel: cancel.clone(),
        };
        job.state.phase = DownloadPhase::Downloading;
        let initial = job.state.progress.clone();
        let manager = self.clone();
        // Keep the lock until the worker is registered so polling and starts are ordered.
        thread::Builder::new()
            .name(format!("rag-download-{}", model.key))
            .spawn(move || {
                let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    download_files(
                        &dest_dir,
                        &url_base,
                        onnx,
                        force,
                        &cancel,
                        |progress, percent| {
                            let mut state = manager.state.lock().unwrap_or_else(|e| e.into_inner());
                            if let Some(job) = state.jobs.get_mut(model.key) {
                                job.state.progress = progress;
                                job.state.percent = percent;
                            }
                        },
                    )
                }));
                let result = match outcome {
                    Ok(r) => r,
                    Err(payload) => {
                        let pmsg = if let Some(s) = payload.downcast_ref::<&str>() {
                            (*s).to_string()
                        } else if let Some(s) = payload.downcast_ref::<String>() {
                            s.clone()
                        } else {
                            "unknown thread panic".to_string()
                        };
                        crate::settings::log_error(
                            "MODEL_DOWNLOAD",
                            &format!("model={} worker panic: {}", model.key, pmsg),
                        );
                        Err(CoreError::new("DOWNLOAD_PANIC", format!("下载线程异常: {pmsg}")))
                    }
                };
                if let Err(ref err) = result {
                    if err.code != "DOWNLOAD_CANCELLED" {
                        crate::settings::log_error(
                            "MODEL_DOWNLOAD",
                            &format!("model={} code={} error={}", model.key, err.code, err.message),
                        );
                    }
                }
                let mut state = manager.state.lock().unwrap_or_else(|e| e.into_inner());
                if let Some(cache) = &mut state.cache {
                    if cache.paths.models_dir == models_dir {
                        cache.models = scan_models(&cache.paths);
                        cache.checked_at = Instant::now();
                    }
                } else if result.is_ok() {
                    let paths = ProbePaths {
                        models_dir,
                        custom_dirs: [None, None],
                    };
                    let models = scan_models(&paths);
                    state.cache = Some(ProbeCache {
                        paths,
                        checked_at: Instant::now(),
                        models,
                    });
                }
                if let Some(job) = state.jobs.get_mut(model.key) {
                    let status = &mut job.state;
                    status.progress.current_file = None;
                    match result {
                        Ok(()) => {
                            status.phase = DownloadPhase::Completed;
                            status.progress.total_bytes = Some(status.progress.downloaded_bytes);
                            status.percent = Some(100.0);
                            status.error = None;
                        }
                        Err(error) => {
                            status.phase = if error.code == "DOWNLOAD_CANCELLED" {
                                DownloadPhase::Cancelled
                            } else {
                                DownloadPhase::Failed
                            };
                            status.error = Some(error.message);
                        }
                    }
                }
            })?;
        state.jobs.insert(model.key, job);
        Ok(initial)
    }

    pub fn get_download_progress(&self, model_key: &str) -> DownloadProgress {
        self.get_download_state(model_key).progress
    }

    pub fn get_download_state(&self, model_key: &str) -> ModelDownloadState {
        self.state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .jobs
            .get(model_key)
            .map(|job| job.state.clone())
            .unwrap_or_default()
    }

    pub fn cancel_download(&self, model_key: &str) -> bool {
        let state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        state.jobs.get(model_key).is_some_and(|job| {
            job.state.phase == DownloadPhase::Downloading
                && !job.cancel.swap(true, Ordering::Relaxed)
        })
    }
}

fn scan_models(paths: &ProbePaths) -> Vec<ModelDetails> {
    MODELS
        .iter()
        .zip(&paths.custom_dirs)
        .map(|(model, custom_dir)| {
            let default_dir = paths.models_dir.join(model.directory);
            let found = custom_dir
                .as_deref()
                .and_then(inspect_dir)
                .or_else(|| inspect_dir(&default_dir))
                .or_else(|| {
                    let mut candidates = directory_entries(&paths.models_dir);
                    candidates.sort_unstable();
                    candidates
                        .into_iter()
                        .filter(|dir| {
                            let name = dir
                                .file_name()
                                .unwrap_or_default()
                                .to_string_lossy()
                                .to_ascii_lowercase();
                            model.name_matches.iter().any(|part| name.contains(*part))
                        })
                        .find_map(|dir| inspect_dir(&dir))
                });
            let mut details = ModelDetails {
                model_key: model.key,
                label: model.label,
                dir: None,
                onnx_file: None,
                total_bytes_on_disk: 0,
                download_state: ModelDownloadState::default(),
                asset: ModelAssetStatus {
                    role: model.role,
                    model_id: model.repo.to_owned(),
                    local_dir: None,
                    ready: false,
                    fingerprint: None,
                    error: None,
                    download: None,
                },
            };
            if let Some((dir, onnx, bytes, fingerprint)) = found {
                details.asset.ready = true;
                details.asset.local_dir = Some(dir.to_string_lossy().into_owned());
                details.asset.fingerprint = Some(fingerprint);
                details.dir = Some(dir);
                details.onnx_file = Some(onnx);
                details.total_bytes_on_disk = bytes;
            }
            details
        })
        .collect()
}

fn directory_entries(dir: &Path) -> Vec<PathBuf> {
    fs::read_dir(dir)
        .into_iter()
        .flatten()
        .filter_map(|entry| entry.ok())
        .map(|entry| entry.path())
        .collect()
}

fn inspect_dir(dir: &Path) -> Option<(PathBuf, PathBuf, u64, String)> {
    let config = dir.join("config.json");
    let tokenizer = dir.join("tokenizer.json");
    if !config.is_file() || !tokenizer.is_file() {
        return None;
    }
    let mut onnx_candidates = directory_entries(&dir.join("onnx"));
    onnx_candidates.extend(directory_entries(dir));
    // Prefer the most recently installed variant when several weights coexist.
    let (onnx, _) = onnx_candidates
        .into_iter()
        .filter_map(|path| {
            if !path.extension()?.eq_ignore_ascii_case("onnx") {
                return None;
            }
            let meta = fs::metadata(&path).ok()?;
            meta.is_file().then(|| (path, meta.modified().ok()))
        })
        .max_by(|(a, a_time), (b, b_time)| a_time.cmp(b_time).then_with(|| b.cmp(a)))?;
    let mut hasher = DefaultHasher::new();
    let mut total = 0_u64;
    let mut files = vec![config, tokenizer, onnx.clone()];
    let tokenizer_config = dir.join("tokenizer_config.json");
    if tokenizer_config.is_file() {
        files.push(tokenizer_config);
    }
    for file in files {
        let meta = fs::metadata(&file).ok()?;
        total = total.saturating_add(meta.len());
        file.hash(&mut hasher);
        meta.len().hash(&mut hasher);
        meta.modified().ok().hash(&mut hasher);
    }
    Some((
        dir.to_owned(),
        onnx,
        total,
        format!("{:016x}", hasher.finish()),
    ))
}

fn check_cancelled(cancel: &AtomicBool) -> Result<()> {
    if cancel.load(Ordering::Relaxed) {
        return Err(CoreError::new(
            "DOWNLOAD_CANCELLED",
            "Model download cancelled",
        ));
    }
    Ok(())
}

fn download_files(
    dir: &Path,
    url_base: &str,
    onnx: &str,
    force: bool,
    cancel: &AtomicBool,
    mut report: impl FnMut(DownloadProgress, Option<f64>),
) -> Result<()> {
    let (_, adv) = crate::settings::current_settings();
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_connect(Some(Duration::from_secs(adv.download_connect_timeout_secs.max(5))))
        .timeout_recv_response(Some(Duration::from_secs(adv.download_read_timeout_secs.max(15))))
        .timeout_per_read(Some(Duration::from_secs(adv.download_read_timeout_secs.max(15))))
        .build()
        .into();
    // Install weights last so a fresh directory becomes discoverable only after its JSON files.
    let files: Vec<_> = SUPPORT_FILES
        .into_iter()
        .chain([onnx])
        .filter(|file| {
            force
                || !fs::metadata(dir.join(file)).is_ok_and(|meta| meta.is_file() && meta.len() > 0)
        })
        .collect();
    let mut downloaded = 0;
    let mut buffer = [0; 64 * 1024];
    for (index, file) in files.iter().enumerate() {
        check_cancelled(cancel)?;
        report(
            DownloadProgress {
                downloaded_bytes: downloaded,
                total_bytes: None,
                current_file: Some((*file).to_owned()),
            },
            None,
        );
        let dest = dir.join(file);
        if let Some(parent) = dest.parent() {
            fs::create_dir_all(parent)?;
        }
        let part = dir.join(format!("{file}.part"));
        if part.exists() {
            let _ = fs::remove_file(&part);
        }
        let mut output = OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .open(&part)?;
        let result = (|| {
            let mut response = agent
                .get(format!("{url_base}/{file}"))
                .header("Accept-Encoding", "identity")
                .call()
                .map_err(|error| CoreError::new("DOWNLOAD_FAILED", format!("{file}: {error}")))?;
            if response.status().as_u16() != 200 {
                return Err(CoreError::new(
                    "DOWNLOAD_FAILED",
                    format!("{file}: HTTP {}", response.status()),
                ));
            }
            let length = response
                .headers()
                .get("Content-Length")
                .and_then(|value| value.to_str().ok())
                .and_then(|value| value.parse::<u64>().ok());
            let total = if index + 1 == files.len() {
                length.map(|length| downloaded + length)
            } else {
                None
            };
            let base = downloaded;
            let mut reader = response.body_mut().as_reader();
            loop {
                let received = downloaded - base;
                let percent = total
                    .filter(|&total| total > 0)
                    .map(|total| (downloaded as f64 / total as f64 * 100.0).min(99.9));
                report(
                    DownloadProgress {
                        downloaded_bytes: downloaded,
                        total_bytes: total,
                        current_file: Some((*file).to_owned()),
                    },
                    percent,
                );
                check_cancelled(cancel)?;
                let count = reader.read(&mut buffer)?;
                if count == 0 {
                    if received == 0 || length.is_some_and(|length| received != length) {
                        return Err(CoreError::new(
                            "DOWNLOAD_FAILED",
                            format!("{file}: incomplete response"),
                        ));
                    }
                    break;
                }
                output.write_all(&buffer[..count])?;
                downloaded += count as u64;
            }
            output.flush()?;
            drop(output);
            check_cancelled(cancel)?;
            if dest.exists() {
                let _ = fs::remove_file(&dest);
            }
            fs::rename(&part, &dest)?;
            Ok(())
        })();
        if let Err(error) = result {
            if let Err(cleanup) = fs::remove_file(&part) {
                return Err(CoreError::new(
                    error.code,
                    format!(
                        "{}; cannot remove {}: {cleanup}",
                        error.message,
                        part.display()
                    ),
                ));
            }
            check_cancelled(cancel)?;
            return Err(error);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write_model(dir: &Path, onnx: &str) -> PathBuf {
        let onnx = dir.join(onnx);
        fs::create_dir_all(onnx.parent().unwrap()).unwrap();
        fs::write(dir.join("config.json"), "{}").unwrap();
        fs::write(dir.join("tokenizer.json"), "{}").unwrap();
        fs::write(&onnx, b"weights").unwrap();
        onnx
    }

    #[test]
    fn empty_directory_has_no_ready_models() {
        let temp = tempfile::tempdir().unwrap();
        let roots = DiscoveryRoots::for_tests(temp.path(), temp.path());
        fs::create_dir_all(roots.rag_models_dir()).unwrap();
        let statuses = ModelManager::new().probe_models(&roots, None, None);
        assert_eq!(statuses.len(), 2);
        assert!(statuses.iter().all(|status| !status.ready));
    }

    #[test]
    fn finds_default_and_discovered_model_paths() {
        let temp = tempfile::tempdir().unwrap();
        let roots = DiscoveryRoots::for_tests(temp.path(), temp.path());
        let embed = roots.rag_models_dir().join("bge-small-zh-v1.5");
        let rerank = roots.rag_models_dir().join("local-reranker");
        let embed_onnx = write_model(&embed, Q8);
        let rerank_onnx = write_model(&rerank, "model.onnx");
        let statuses = ModelManager::new().probe_model_details(&roots, None, None);
        for (status, dir, onnx) in [
            (&statuses[0], embed, embed_onnx),
            (&statuses[1], rerank, rerank_onnx),
        ] {
            assert!(status.asset.ready);
            assert_eq!(status.dir.as_deref(), Some(dir.as_path()));
            assert_eq!(status.onnx_file.as_deref(), Some(onnx.as_path()));
            assert_eq!(status.total_bytes_on_disk, 11);
        }
    }

    #[test]
    fn custom_directories_take_precedence_over_cached_defaults() {
        let temp = tempfile::tempdir().unwrap();
        let roots = DiscoveryRoots::for_tests(temp.path(), temp.path());
        let manager = ModelManager::new();
        for model in &MODELS {
            write_model(&roots.rag_models_dir().join(model.directory), Q8);
        }
        assert!(
            manager
                .probe_models(&roots, None, None)
                .iter()
                .all(|status| status.ready)
        );
        let embed = temp.path().join("custom-encoder");
        let rerank = temp.path().join("custom-cross-encoder");
        let embed_onnx = write_model(&embed, "encoder.onnx");
        let rerank_onnx = write_model(&rerank, FP16);
        let statuses = manager.probe_model_details(&roots, Some(&embed), Some(&rerank));
        assert!(statuses.iter().all(|status| status.asset.ready));
        assert_eq!(statuses[0].onnx_file.as_ref(), Some(&embed_onnx));
        assert_eq!(statuses[1].onnx_file.as_ref(), Some(&rerank_onnx));
    }
}

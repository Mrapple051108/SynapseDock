use std::collections::{BTreeMap, HashMap, VecDeque};
use std::fs;
use std::net::{IpAddr, SocketAddr};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{SyncSender, TrySendError};
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::time::{Duration, Instant};

use bytes::Bytes;
use chrono::Utc;
use http_body_util::{BodyExt, Full};
use hyper::body::Incoming;
use hyper::service::service_fn;
use hyper::{Method, Request, Response, StatusCode};
use hyper_util::rt::TokioIo;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use tokio::net::TcpListener;
use tokio::sync::{Notify, oneshot, watch};
use tokio_rustls::TlsAcceptor;
use uuid::Uuid;

use crate::CORE_VERSION;
use crate::config::DiscoveryRoots;
use crate::error::{CoreError, Result};

use super::auth::{
    AuthRequestMeta, LocalKeyFile, VerifiedCaller, check_library_permission,
    generate_ed25519_keypair, load_local_key_file, save_local_key_file, sign_request,
    verify_am1_request_with,
};
use super::db::RegistryDb;
use super::engine::LibraryRuntime;
use super::locks::{RootFileLock, RootLockKind};
use super::manager::{
    DEFAULT_PLATFORMS, DaemonStatusInfo, RagManager, RagSettings, get_or_init_manager,
    get_or_init_manager_with_startup_lock, reset_global_manager,
};
use super::types::*;

const MAX_BODY_BYTES: usize = 16 * 1024 * 1024;
const NONCE_BATCH_MAX: usize = 64;
const NONCE_PURGE_INTERVAL_SECS: u64 = 15;
const AUDIT_QUEUE_CAP: usize = 4096;
const AUDIT_BATCH_MAX: usize = 64;
const AUDIT_FLUSH_MS: u64 = 50;
const INGEST_QUEUE_CAP: usize = 512;
const INGEST_JOB_HISTORY_CAP: usize = 256;
const INGEST_MAX_ITEMS_PER_REQ: usize = 500;
const CONTROL_TOKEN_FILE: &str = "rag_control.token";
const HANDOFF_PATH: &str = "/v1/internal/handoff";
const INSTANCE_ID_HEADER: &str = "x-am-instance-id";
const CONTROL_TOKEN_HEADER: &str = "x-am-control-token";

struct NonceJob {
    key_id: String,
    nonce: String,
    expires_at: i64,
    now: i64,
    reply: std::sync::mpsc::SyncSender<Result<bool>>,
}

struct NonceBatcher {
    seen: Arc<Mutex<HashMap<(String, String), i64>>>,
    tx: std::sync::mpsc::Sender<NonceJob>,
}

impl NonceBatcher {
    fn spawn(roots: DiscoveryRoots) -> Result<Self> {
        // Validate DB open eagerly on startup so thread has a live persistent handle
        let reg = RegistryDb::open(&roots)?;
        let seen = Arc::new(Mutex::new(HashMap::<(String, String), i64>::new()));
        let seen_bg = seen.clone();
        let (tx, rx) = std::sync::mpsc::channel::<NonceJob>();
        std::thread::Builder::new()
            .name("rag-nonce-writer".into())
            .spawn(move || {
                let mut last_purge = Instant::now();
                let mut batch: Vec<NonceJob> = Vec::with_capacity(NONCE_BATCH_MAX);
                loop {
                    batch.clear();
                    match rx.recv_timeout(Duration::from_secs(NONCE_PURGE_INTERVAL_SECS)) {
                        Ok(first) => {
                            batch.push(first);
                            while batch.len() < NONCE_BATCH_MAX {
                                match rx.try_recv() {
                                    Ok(next) => batch.push(next),
                                    Err(_) => break,
                                }
                            }
                            let batch_now = batch.iter().map(|j| j.now).max().unwrap_or_else(|| Utc::now().timestamp());
                            let items: Vec<(String, String, i64)> = batch
                                .iter()
                                .map(|j| (j.key_id.clone(), j.nonce.clone(), j.expires_at))
                                .collect();
                            match reg.try_register_nonces_batch(&items, batch_now) {
                                Ok(results) => {
                                    for (job, accepted) in batch.drain(..).zip(results.into_iter()) {
                                        let _ = job.reply.send(Ok(accepted));
                                    }
                                }
                                Err(err) => {
                                    let msg = err.message.clone();
                                    let code = err.code;
                                    if let Ok(mut guard) = seen_bg.lock() {
                                        for job in &batch {
                                            guard.remove(&(job.key_id.clone(), job.nonce.clone()));
                                        }
                                    }
                                    for job in batch.drain(..) {
                                        let _ = job.reply.send(Err(CoreError::new(code, msg.clone())));
                                    }
                                }
                            }
                            if last_purge.elapsed() >= Duration::from_secs(NONCE_PURGE_INTERVAL_SECS) {
                                let now = Utc::now().timestamp();
                                let _ = reg.purge_expired_nonces(now, 2000);
                                if let Ok(mut guard) = seen_bg.lock() {
                                    guard.retain(|_, exp| *exp > now);
                                }
                                last_purge = Instant::now();
                            }
                        }
                        Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
                            let now = Utc::now().timestamp();
                            let _ = reg.purge_expired_nonces(now, 2000);
                            if let Ok(mut guard) = seen_bg.lock() {
                                guard.retain(|_, exp| *exp > now);
                            }
                            last_purge = Instant::now();
                        }
                        Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
                    }
                }
            })
            .map_err(|e| CoreError::internal(format!("启动 Nonce 持久化线程失败: {e}")))?;
        Ok(Self { seen, tx })
    }

    fn register(&self, key_id: &str, nonce: &str, expires_at: i64, now: i64) -> Result<bool> {
        let key = (key_id.to_string(), nonce.to_string());
        {
            let mut guard = self.seen.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(&existing_exp) = guard.get(&key) {
                if existing_exp > now {
                    return Ok(false);
                }
            }
            if guard.len() > 8192 {
                guard.retain(|_, exp| *exp > now);
            }
            guard.insert(key.clone(), expires_at);
        }
        let (reply_tx, reply_rx) = std::sync::mpsc::sync_channel(1);
        if self
            .tx
            .send(NonceJob {
                key_id: key.0.clone(),
                nonce: key.1.clone(),
                expires_at,
                now,
                reply: reply_tx,
            })
            .is_err()
        {
            let mut guard = self.seen.lock().unwrap_or_else(|e| e.into_inner());
            guard.remove(&key);
            return Err(CoreError::internal("Nonce 写入队列已关闭"));
        }
        reply_rx
            .recv()
            .map_err(|_| CoreError::internal("等待 Nonce 持久化结果失败"))?
    }
}

enum AuditMsg {
    Log(AuditLogItem),
    Flush(std::sync::mpsc::SyncSender<()>),
}

struct AuditBatcher {
    tx: std::sync::mpsc::SyncSender<AuditMsg>,
}

impl AuditBatcher {
    fn spawn(roots: DiscoveryRoots) -> Result<Self> {
        let reg = RegistryDb::open(&roots)?;
        let (tx, rx) = std::sync::mpsc::sync_channel::<AuditMsg>(AUDIT_QUEUE_CAP);
        std::thread::Builder::new()
            .name("rag-audit-writer".into())
            .spawn(move || {
                let mut buf: Vec<AuditLogItem> = Vec::with_capacity(AUDIT_BATCH_MAX);
                let mut flush_deadline: Option<Instant> = None;
                loop {
                    let msg = if buf.is_empty() {
                        match rx.recv() {
                            Ok(m) => Some(m),
                            Err(_) => break,
                        }
                    } else {
                        let wait = flush_deadline
                            .map(|d| d.saturating_duration_since(Instant::now()))
                            .unwrap_or_else(|| Duration::from_millis(AUDIT_FLUSH_MS));
                        match rx.recv_timeout(wait) {
                            Ok(m) => Some(m),
                            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => None,
                            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => {
                                if !buf.is_empty() {
                                    let _ = reg.append_audit_logs_batch(&buf);
                                    buf.clear();
                                }
                                break;
                            }
                        }
                    };

                    match msg {
                        Some(AuditMsg::Log(item)) => {
                            if buf.is_empty() {
                                flush_deadline = Some(Instant::now() + Duration::from_millis(AUDIT_FLUSH_MS));
                            }
                            buf.push(item);
                            if buf.len() >= AUDIT_BATCH_MAX {
                                let _ = reg.append_audit_logs_batch(&buf);
                                buf.clear();
                                flush_deadline = None;
                            }
                        }
                        Some(AuditMsg::Flush(done)) => {
                            while let Ok(extra) = rx.try_recv() {
                                match extra {
                                    AuditMsg::Log(item) => buf.push(item),
                                    AuditMsg::Flush(other_done) => {
                                        if !buf.is_empty() {
                                            let _ = reg.append_audit_logs_batch(&buf);
                                            buf.clear();
                                        }
                                        let _ = other_done.send(());
                                    }
                                }
                            }
                            if !buf.is_empty() {
                                let _ = reg.append_audit_logs_batch(&buf);
                                buf.clear();
                            }
                            flush_deadline = None;
                            let _ = done.send(());
                        }
                        None => {
                            if !buf.is_empty() {
                                let _ = reg.append_audit_logs_batch(&buf);
                                buf.clear();
                            }
                            flush_deadline = None;
                        }
                    }
                }
            })
            .map_err(|e| CoreError::internal(format!("启动审计日志写入线程失败: {e}")))?;
        Ok(Self { tx })
    }

    fn enqueue(&self, item: AuditLogItem) {
        let _ = self.tx.try_send(AuditMsg::Log(item));
    }

    fn flush(&self) {
        let (done_tx, done_rx) = std::sync::mpsc::sync_channel(1);
        if self.tx.send(AuditMsg::Flush(done_tx)).is_ok() {
            let _ = done_rx.recv_timeout(Duration::from_secs(2));
        }
    }
}

struct PreparedIngestGroup {
    group: PersistedIngestGroup,
    runtime: Result<Arc<LibraryRuntime>>,
}

#[derive(Serialize, Deserialize)]
struct PersistedIngestJob {
    job_id: String,
    platform_id: String,
    key_id: String,
    groups: Vec<PersistedIngestGroup>,
    created_at: i64,
}

#[derive(Serialize, Deserialize)]
struct PersistedIngestGroup {
    library_id: String,
    lib_type: LibraryType,
    items: Vec<AddMemoryRequest>,
}

impl PersistedIngestJob {
    fn queued_status(&self) -> IngestJobStatus {
        let mut by_library = BTreeMap::new();
        for group in &self.groups {
            *by_library.entry(group.library_id.clone()).or_insert(0) += group.items.len();
        }
        let mut status = queued_ingest_status(
            &self.job_id,
            by_library.values().sum(),
            self.created_at,
        );
        status.by_library = by_library;
        status
    }
}

fn queued_ingest_status(job_id: &str, queued_count: usize, created_at: i64) -> IngestJobStatus {
    IngestJobStatus {
        job_id: job_id.to_owned(),
        state: IngestJobState::Queued,
        queued_count,
        inserted: 0,
        skipped: 0,
        superseded: 0,
        merged: 0,
        failed: 0,
        ids: Vec::new(),
        by_library: BTreeMap::new(),
        created_at,
        finished_at: None,
        duration_ms: None,
        error: None,
    }
}

type IngestOutcome = std::result::Result<(usize, usize, usize, usize, usize, Vec<i64>), String>;

fn finish_ingest_status(status: &mut IngestJobStatus, started: Instant, outcome: IngestOutcome) {
    status.finished_at = Some(Utc::now().timestamp());
    status.duration_ms = Some(started.elapsed().as_millis() as u64);
    match outcome {
        Ok((inserted, skipped, superseded, merged, failed, ids)) => {
            status.state = IngestJobState::Completed;
            status.inserted = inserted;
            status.skipped = skipped;
            status.superseded = superseded;
            status.merged = merged;
            status.failed = failed;
            status.ids = ids;
        }
        Err(msg) => {
            status.state = IngestJobState::Failed;
            status.failed = status.queued_count;
            status.error = Some(msg);
        }
    }
}

fn is_terminal_ingest(state: IngestJobState) -> bool {
    matches!(state, IngestJobState::Completed | IngestJobState::Failed)
}

struct GateState {
    draining: bool,
    in_flight_requests: usize,
    active_jobs: usize,
    last_activity: Instant,
}

struct AdmissionGate {
    state: Mutex<GateState>,
    changed: Condvar,
}

fn draining_error() -> CoreError {
    CoreError::new("DAEMON_DRAINING", "RAG 守护进程正在排空退出，请重试")
}

impl AdmissionGate {
    fn new() -> Self {
        Self {
            state: Mutex::new(GateState {
                draining: false,
                in_flight_requests: 0,
                active_jobs: 0,
                last_activity: Instant::now(),
            }),
            changed: Condvar::new(),
        }
    }

    fn try_admit_request(self: &Arc<Self>, count_as_activity: bool) -> Option<RequestAdmissionGuard> {
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        if state.draining {
            return None;
        }
        state.in_flight_requests += 1;
        if count_as_activity {
            state.last_activity = Instant::now();
        }
        Some(RequestAdmissionGuard(self.clone()))
    }

    fn begin_job(&self) -> Result<()> {
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        if state.draining {
            return Err(draining_error());
        }
        state.active_jobs += 1;
        state.last_activity = Instant::now();
        Ok(())
    }

    fn finish_job(&self) {
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        state.active_jobs -= 1;
        state.last_activity = Instant::now();
        self.changed.notify_all();
    }

    fn try_begin_idle_drain(&self, idle_timeout: Duration) -> bool {
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        if !state.draining
            && state.in_flight_requests == 0
            && state.active_jobs == 0
            && state.last_activity.elapsed() >= idle_timeout
        {
            state.draining = true;
            return true;
        }
        false
    }

    fn begin_drain(&self) {
        self.state.lock().unwrap_or_else(|e| e.into_inner()).draining = true;
        self.changed.notify_all();
    }

    fn wait_in_flight_requests_zero(&self, timeout: Duration) -> bool {
        let state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        let (state, _) = self.changed
            .wait_timeout_while(state, timeout, |state| state.in_flight_requests != 0)
            .unwrap_or_else(|e| e.into_inner());
        state.in_flight_requests == 0
    }
}

struct RequestAdmissionGuard(Arc<AdmissionGate>);

impl Drop for RequestAdmissionGuard {
    fn drop(&mut self) {
        let mut state = self.0.state.lock().unwrap_or_else(|e| e.into_inner());
        state.in_flight_requests -= 1;
        self.0.changed.notify_all();
    }
}

struct JobAdmissionGuard(Arc<AdmissionGate>);

impl Drop for JobAdmissionGuard {
    fn drop(&mut self) {
        self.0.finish_job();
    }
}

struct IngestWork {
    status: IngestJobStatus,
    platform_id: String,
    key_id: String,
    groups: Vec<PersistedIngestGroup>,
    _admission: JobAdmissionGuard,
}

struct IngestJobStore {
    jobs: HashMap<String, IngestJobStatus>,
    terminal_order: VecDeque<String>,
}

impl IngestJobStore {
    fn new() -> Self {
        Self {
            jobs: HashMap::new(),
            terminal_order: VecDeque::new(),
        }
    }

    fn insert(&mut self, status: IngestJobStatus) {
        let id = status.job_id.clone();
        let terminal = is_terminal_ingest(status.state);
        let was_terminal = self.jobs.insert(id.clone(), status)
            .is_some_and(|previous| is_terminal_ingest(previous.state));
        if terminal && !was_terminal {
            self.terminal_order.push_back(id);
            if self.terminal_order.len() > INGEST_JOB_HISTORY_CAP
                && let Some(oldest) = self.terminal_order.pop_front()
            {
                self.jobs.remove(&oldest);
            }
        } else if was_terminal && !terminal {
            self.terminal_order.retain(|entry| entry != &id);
        }
    }
}

struct IngestWorker {
    roots: DiscoveryRoots,
    gate: Arc<AdmissionGate>,
    tx: Mutex<Option<SyncSender<IngestWork>>>,
    thread: Mutex<Option<std::thread::JoinHandle<()>>>,
    store: Arc<Mutex<IngestJobStore>>,
}

fn execute_ingest_groups(
    job_id: &str,
    platform_id: &str,
    key_id: &str,
    groups: impl IntoIterator<Item = PreparedIngestGroup>,
) -> IngestOutcome {
    let mut inserted = 0usize;
    let mut skipped = 0usize;
    let mut superseded = 0usize;
    let mut merged = 0usize;
    let mut failed = 0usize;
    let mut ids = Vec::new();
    let mut first_err: Option<String> = None;

    for PreparedIngestGroup { group, runtime } in groups {
        let ops: Vec<BatchMutateOp> = group.items.into_iter().map(BatchMutateOp::Upsert).collect();
        let op_count = ops.len();
        let req = BatchMutateRequest {
            lib_type: Some(group.lib_type),
            library_id: Some(group.library_id.clone()),
            client_op_id: format!("{job_id}_{}", group.library_id),
            atomic: false,
            dry_run: false,
            ops,
        };
        match runtime.and_then(|rt| rt.batch_mutate(&req, platform_id, key_id)) {
            Ok(resp) => {
                for item in resp.results {
                    if item.applied {
                        if let Some(id) = item.id {
                            ids.push(id);
                        }
                        match item.action {
                            Some(ConflictAction::Skip) => skipped += 1,
                            Some(ConflictAction::Supersede) => superseded += 1,
                            Some(ConflictAction::Merge) => merged += 1,
                            _ => inserted += 1,
                        }
                    } else {
                        failed += 1;
                        if first_err.is_none() {
                            first_err = item.message;
                        }
                    }
                }
            }
            Err(err) => {
                failed += op_count;
                if first_err.is_none() {
                    first_err = Some(err.message);
                }
            }
        }
    }

    if inserted + skipped + superseded + merged == 0 && failed > 0 {
        Err(first_err.unwrap_or_else(|| "批量入库失败".into()))
    } else {
        Ok((inserted, skipped, superseded, merged, failed, ids))
    }
}

impl IngestWorker {
    fn spawn(manager: Arc<RagManager>, gate: Arc<AdmissionGate>) -> Result<Self> {
        let roots = manager.roots().clone();
        let store = Arc::new(Mutex::new(IngestJobStore::new()));
        let store_bg = store.clone();
        let (tx, rx) = std::sync::mpsc::sync_channel::<IngestWork>(INGEST_QUEUE_CAP);
        let thread = std::thread::Builder::new()
            .name("rag-ingest-worker".into())
            .spawn(move || {
                for work in rx {
                    let IngestWork { mut status, platform_id, key_id, groups, _admission } = work;
                    let started = Instant::now();
                    status.state = IngestJobState::Processing;
                    store_bg.lock().unwrap_or_else(|e| e.into_inner()).insert(status.clone());
                    let roots = manager.roots();
                    let status_path = spool_dir(roots).join(format!("{}.status.json", status.job_id));
                    let payload_path = spool_dir(roots).join(format!("{}.job.json", status.job_id));
                    let _ = write_json_atomic(&status_path, &status);
                    let _ = manager.models().ensure_embed_loaded(Duration::from_secs(60));
                    let groups = groups.into_iter().map(|group| PreparedIngestGroup {
                        runtime: manager.get_runtime(&group.library_id),
                        group,
                    });
                    let outcome = execute_ingest_groups(&status.job_id, &platform_id, &key_id, groups);
                    finish_ingest_status(&mut status, started, outcome);
                    if let Err(err) = persist_terminal_ingest(&status_path, &payload_path, &status) {
                        eprintln!("[rag-ingest] could not finalize job {}: {err}", status.job_id);
                    }
                    store_bg.lock().unwrap_or_else(|e| e.into_inner()).insert(status);
                }
            })
            .map_err(|e| CoreError::internal(format!("启动异步入库线程失败: {e}")))?;
        Ok(Self { roots, gate, tx: Mutex::new(Some(tx)), thread: Mutex::new(Some(thread)), store })
    }

    fn enqueue(
        &self,
        job_id: String,
        platform_id: String,
        key_id: String,
        groups: Vec<PersistedIngestGroup>,
    ) -> Result<IngestJobStatus> {
        let job = PersistedIngestJob {
            job_id,
            platform_id,
            key_id,
            groups,
            created_at: Utc::now().timestamp(),
        };
        let status = job.queued_status();
        let status_path = spool_status_path(&self.roots, &job.job_id)?;
        let payload_path = spool_dir(&self.roots).join(format!("{}.job.json", job.job_id));

        let result = (|| {
            write_json_atomic(&payload_path, &job)?;
            write_json_atomic(&status_path, &status)?;
            self.gate.begin_job()?;
            let work = IngestWork {
                status: status.clone(),
                platform_id: job.platform_id,
                key_id: job.key_id,
                groups: job.groups,
                _admission: JobAdmissionGuard(self.gate.clone()),
            };
            let sender = self.tx.lock().unwrap_or_else(|e| e.into_inner());
            let sender = sender.as_ref().ok_or_else(draining_error)?;
            self.store.lock().unwrap_or_else(|e| e.into_inner()).insert(status.clone());
            match sender.try_send(work) {
                Ok(()) => Ok(()),
                Err(TrySendError::Full(_)) => {
                    Err(CoreError::new("INGEST_QUEUE_FULL", "异步入库队列已满，请稍后重试"))
                }
                Err(TrySendError::Disconnected(_)) => {
                    Err(CoreError::internal("异步入库后台线程已停止"))
                }
            }
        })();
        if let Err(err) = result {
            self.store.lock().unwrap_or_else(|e| e.into_inner()).jobs.remove(&status.job_id);
            let _ = fs::remove_file(payload_path);
            let _ = fs::remove_file(status_path);
            return Err(err);
        }
        Ok(status)
    }

    fn get_job(&self, job_id: &str) -> Option<IngestJobStatus> {
        self.store.lock().unwrap_or_else(|e| e.into_inner()).jobs.get(job_id).cloned()
    }

    fn shutdown_and_join(&self) {
        self.tx.lock().unwrap_or_else(|e| e.into_inner()).take();
        if let Some(thread) = self.thread.lock().unwrap_or_else(|e| e.into_inner()).take()
            && thread.join().is_err()
        {
            eprintln!("[rag-ingest] worker panicked");
        }
    }
}

/// Fast OS-level check whether a local PID is still alive (< 0.05 ms on Windows).
/// Avoids wasting TCP SYN timeout when `rag_runtime.json` is left behind by a dead process.
#[cfg(windows)]
fn is_pid_alive(pid: u32) -> bool {
    if pid == 0 {
        return false;
    }
    const PROCESS_QUERY_LIMITED_INFORMATION: u32 = 0x1000;
    const STILL_ACTIVE: u32 = 259;
    unsafe extern "system" {
        fn OpenProcess(
            desired_access: u32,
            inherit_handle: i32,
            process_id: u32,
        ) -> *mut std::ffi::c_void;
        fn GetExitCodeProcess(handle: *mut std::ffi::c_void, exit_code: *mut u32) -> i32;
        fn CloseHandle(handle: *mut std::ffi::c_void) -> i32;
    }
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if handle.is_null() {
            return false;
        }
        let mut exit_code: u32 = 0;
        let ok = GetExitCodeProcess(handle, &mut exit_code) != 0;
        CloseHandle(handle);
        ok && exit_code == STILL_ACTIVE
    }
}

#[cfg(unix)]
fn is_pid_alive(pid: u32) -> bool {
    unsafe extern "C" {
        fn kill(pid: std::ffi::c_int, sig: std::ffi::c_int) -> std::ffi::c_int;
    }
    let Ok(pid) = i32::try_from(pid) else { return false };
    pid > 0 && (unsafe { kill(pid, 0) } == 0
        || std::io::Error::last_os_error().kind() == std::io::ErrorKind::PermissionDenied)
}

#[cfg(not(any(unix, windows)))]
fn is_pid_alive(pid: u32) -> bool {
    pid != 0
}

fn is_loopback_endpoint(endpoint: &str) -> bool {
    endpoint.parse::<hyper::Uri>().is_ok_and(|uri| {
        uri.host().is_some_and(|host| {
            host.eq_ignore_ascii_case("localhost")
                || host.trim_matches(['[', ']']).parse::<IpAddr>().is_ok_and(|ip| ip.is_loopback())
        })
    })
}

fn is_strict_loopback_http(endpoint: &str) -> bool {
    endpoint.strip_prefix("http://127.0.0.1:").is_some_and(|port| {
        !port.is_empty() && port.bytes().all(|b| b.is_ascii_digit())
            && port.parse::<u16>().is_ok_and(|port| port != 0)
    })
}

fn find_valid_local_key_in_registry(
    reg: &RegistryDb,
    keys_dir: &Path,
    platform_id: &str,
    now: i64,
) -> Option<LocalKeyFile> {
    if !keys_dir.is_dir() {
        return None;
    }
    let entries = fs::read_dir(keys_dir).ok()?;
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
                        return Some(local);
                    }
                }
            }
        }
    }
    None
}

/// Lightweight local CLI key lookup that NEVER initializes RagManager or loads ONNX Runtime,
/// and uses a zero-write read-only SQLite connection on the hot path!
fn ensure_local_cli_key_lightweight(
    roots: &DiscoveryRoots,
    platform_id: &str,
) -> Result<LocalKeyFile> {
    let keys_dir = roots.rag_keys_dir();
    let now = Utc::now().timestamp();
    if let Some(reg_ro) = RegistryDb::open_readonly(roots)? {
        if let Some(local) = find_valid_local_key_in_registry(&reg_ro, &keys_dir, platform_id, now) {
            return Ok(local);
        }
    }
    let reg = RegistryDb::open(roots)?;
    if let Some(local) = find_valid_local_key_in_registry(&reg, &keys_dir, platform_id, now) {
        return Ok(local);
    }
    let bundle = generate_ed25519_keypair(
        "Local CLI Auto Key",
        KeyMode::Shared,
        DEFAULT_PLATFORMS.iter().map(|s| (*s).to_string()).collect(),
        PermMask(PRESET_FULL_AGENT),
        false,
        None,
        now,
    )?;
    reg.insert_auth_key(&bundle.key_info)?;
    let saved = save_local_key_file(&keys_dir, &bundle)?;
    load_local_key_file(&saved)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum DaemonRole {
    #[default]
    GuiResident,
    CliEphemeral,
    CliManual,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RuntimeDiscoveryFile {
    pub instance_id: String,
    pub pid: u32,
    pub local_endpoint: String,
    pub lan_endpoint: Option<String>,
    pub tls_fingerprint: Option<String>,
    pub started_at: i64,
    pub version: String,
    #[serde(default)]
    pub role: DaemonRole,
    #[serde(default)]
    pub protocol_version: u32,
}

#[derive(Deserialize, Serialize)]
struct ControlTokenFile {
    instance_id: String,
    token: String,
}

pub struct DaemonHandle {
    pub status: DaemonStatusInfo,
    shutdown_tx: Option<oneshot::Sender<()>>,
    finished: Option<watch::Receiver<bool>>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl DaemonHandle {
    pub fn shutdown(&mut self) {
        if let Some(tx) = self.shutdown_tx.take() {
            let _ = tx.send(());
        }
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
            self.status.running = false;
        }
    }

    pub async fn wait_finished(&self) {
        if let Some(mut finished) = self.finished.clone() {
            let _ = finished.wait_for(|done| *done).await;
        }
    }
}

impl Drop for DaemonHandle {
    fn drop(&mut self) {
        self.shutdown();
    }
}

fn global_daemons() -> &'static Mutex<HashMap<PathBuf, Arc<Mutex<DaemonHandle>>>> {
    static HANDLES: OnceLock<Mutex<HashMap<PathBuf, Arc<Mutex<DaemonHandle>>>>> = OnceLock::new();
    HANDLES.get_or_init(|| Mutex::new(HashMap::new()))
}

/// Gracefully shuts down all embedded daemons in this process (draining async ingest
/// queues and deleting `rag_runtime.json`). Called by GUI right before process exit.
pub fn shutdown_all_embedded_daemons() {
    let handles: Vec<Arc<Mutex<DaemonHandle>>> = {
        let mut guard = global_daemons().lock().unwrap_or_else(|e| e.into_inner());
        guard.drain().map(|(_, h)| h).collect()
    };
    for h in handles {
        h.lock().unwrap_or_else(|e| e.into_inner()).shutdown();
    }
}

pub fn ensure_embedded_daemon_running(roots: &DiscoveryRoots) -> Result<DaemonStatusInfo> {
    let startup_lock = RootFileLock::acquire_startup(roots)?;
    let key = fs::canonicalize(&roots.data_dir).unwrap_or_else(|_| roots.data_dir.clone());
    let mut guard = global_daemons().lock().unwrap_or_else(|e| e.into_inner());
    if let Some(existing) = guard.get(&key) {
        let existing = existing.lock().unwrap_or_else(|e| e.into_inner());
        if existing.thread.as_ref().is_some_and(|thread| !thread.is_finished()) {
            return Ok(existing.status.clone());
        }
    }
    guard.remove(&key);
    drop(guard);

    if let Some(info) = read_runtime_file(&roots.rag_runtime_file()).filter(|i| is_pid_alive(i.pid)) {
        if info.role != DaemonRole::CliEphemeral
            || (!request_ephemeral_handoff(roots, &info)
                && RootFileLock::is_locked(roots, RootLockKind::Owner))
        {
            return Ok(DaemonStatusInfo {
                running: true,
                instance_id: Some(info.instance_id),
                pid: info.pid,
                local_endpoint: Some(info.local_endpoint),
                lan_endpoint: info.lan_endpoint,
                tls_fingerprint: info.tls_fingerprint,
                embed_space: String::new(),
                embed_ready: false,
                rerank_ready: false,
                ort_loaded: false,
            });
        }
        reset_global_manager(roots);
    }

    let mgr = get_or_init_manager_with_startup_lock(roots, &startup_lock)?;
    let handle = start_embedded_daemon_with_role(mgr, DaemonRole::GuiResident, None)?;
    let status = handle.status.clone();
    global_daemons().lock().unwrap_or_else(|e| e.into_inner())
        .insert(key, Arc::new(Mutex::new(handle)));
    Ok(status)
}

pub fn restart_embedded_daemon(roots: &DiscoveryRoots) -> Result<DaemonStatusInfo> {
    let startup_lock = RootFileLock::acquire_startup(roots)?;
    let key = fs::canonicalize(&roots.data_dir).unwrap_or_else(|_| roots.data_dir.clone());
    let mut guard = global_daemons().lock().unwrap_or_else(|e| e.into_inner());
    if let Some(existing) = guard.remove(&key) {
        existing.lock().unwrap_or_else(|e| e.into_inner()).shutdown();
    }
    std::thread::sleep(Duration::from_millis(80));
    let mgr = get_or_init_manager_with_startup_lock(roots, &startup_lock)?;
    let handle = start_embedded_daemon(mgr)?;
    let status = handle.status.clone();
    guard.insert(key, Arc::new(Mutex::new(handle)));
    Ok(status)
}

pub fn ensure_lan_tls_identity(rag_dir: &Path) -> Result<(Vec<u8>, Vec<u8>, String)> {
    let tls_dir = rag_dir.join("tls");
    fs::create_dir_all(&tls_dir)?;
    let cert_path = tls_dir.join("server.crt.pem");
    let key_path = tls_dir.join("server.key.pem");

    let (cert_pem, key_pem) = if cert_path.is_file() && key_path.is_file() {
        (fs::read(&cert_path)?, fs::read(&key_path)?)
    } else {
        let mut sans = vec![
            "localhost".to_string(),
            "127.0.0.1".to_string(),
            "::1".to_string(),
        ];
        if let Ok(host) = std::env::var("COMPUTERNAME").or_else(|_| std::env::var("HOSTNAME")) {
            let trimmed = host.trim();
            if !trimmed.is_empty() {
                sans.push(trimmed.to_string());
            }
        }
        let cert = rcgen::generate_simple_self_signed(sans)
            .map_err(|e| CoreError::internal(format!("生成自签名 TLS 证书失败: {e}")))?;
        let cert_str = cert
            .serialize_pem()
            .map_err(|e| CoreError::internal(format!("序列化证书失败: {e}")))?;
        let key_str = cert.serialize_private_key_pem();
        fs::write(&cert_path, cert_str.as_bytes())?;
        fs::write(&key_path, key_str.as_bytes())?;
        (cert_str.into_bytes(), key_str.into_bytes())
    };

    let mut cert_reader = std::io::Cursor::new(&cert_pem);
    let certs = rustls_pemfile::certs(&mut cert_reader)
        .map_err(|e| CoreError::internal(format!("解析 TLS 证书失败: {e}")))?;
    let first_der = certs
        .first()
        .ok_or_else(|| CoreError::internal("TLS 证书为空"))?;
    let digest = Sha256::digest(first_der);
    let fp = digest
        .iter()
        .map(|b| format!("{b:02X}"))
        .collect::<Vec<_>>()
        .join(":");
    Ok((cert_pem, key_pem, fp))
}

fn build_tls_acceptor(cert_pem: &[u8], key_pem: &[u8]) -> Result<TlsAcceptor> {
    #[allow(deprecated)]
    let _ = rustls::crypto::ring::default_provider().install_default();
    let mut cert_reader = std::io::Cursor::new(cert_pem);
    let certs: Vec<rustls::pki_types::CertificateDer<'static>> =
        rustls_pemfile::certs(&mut cert_reader)
            .map_err(|e| CoreError::internal(format!("读取证书失败: {e}")))?
            .into_iter()
            .map(rustls::pki_types::CertificateDer::from)
            .collect();
    let mut key_reader = std::io::Cursor::new(key_pem);
    let mut keys = rustls_pemfile::pkcs8_private_keys(&mut key_reader)
        .map_err(|e| CoreError::internal(format!("读取私钥失败: {e}")))?;
    let key_der = keys
        .pop()
        .ok_or_else(|| CoreError::internal("未找到 PKCS8 私钥"))?;
    let key = rustls::pki_types::PrivateKeyDer::Pkcs8(key_der.into());
    let cfg = rustls::ServerConfig::builder()
        .with_no_client_auth()
        .with_single_cert(certs, key)
        .map_err(|e| CoreError::internal(format!("配置 rustls ServerConfig 失败: {e}")))?;
    Ok(TlsAcceptor::from(Arc::new(cfg)))
}

fn write_runtime_file_atomic(path: &Path, file: &RuntimeDiscoveryFile) -> Result<()> {
    write_json_atomic(path, file)
}

fn read_runtime_file(path: &Path) -> Option<RuntimeDiscoveryFile> {
    serde_json::from_slice(&fs::read(path).ok()?).ok()
}

fn read_control_token(path: &Path) -> Option<ControlTokenFile> {
    serde_json::from_slice(&fs::read(path).ok()?).ok()
}

fn remove_runtime_file_if_owned(path: &Path, expected_instance_id: &str) {
    if read_runtime_file(path).is_some_and(|info| info.instance_id == expected_instance_id) {
        let _ = fs::remove_file(path);
    }
    let token_path = path.with_file_name(CONTROL_TOKEN_FILE);
    if read_control_token(&token_path).is_some_and(|info| info.instance_id == expected_instance_id) {
        let _ = fs::remove_file(token_path);
    }
}

fn remove_stale_discovery(roots: &DiscoveryRoots, path: &Path) {
    if let Ok(Some(_owner)) = RootFileLock::try_acquire(roots, RootLockKind::Owner)
        && let Some(info) = read_runtime_file(path).filter(|info| !is_pid_alive(info.pid))
    {
        remove_runtime_file_if_owned(path, &info.instance_id);
    }
}

fn request_ephemeral_handoff(roots: &DiscoveryRoots, info: &RuntimeDiscoveryFile) -> bool {
    if !is_strict_loopback_http(&info.local_endpoint) {
        return false;
    }
    let token_path = roots.rag_dir().join(CONTROL_TOKEN_FILE);
    let Some(control) = read_control_token(&token_path).filter(|c| c.instance_id == info.instance_id)
    else {
        return false;
    };
    let deadline = Instant::now() + Duration::from_secs(4);
    let agent = ureq::Agent::new_with_config(
        ureq::Agent::config_builder()
            .proxy(None)
            .max_redirects(0)
            .timeout_connect(Some(Duration::from_millis(300)))
            .timeout_global(Some(Duration::from_secs(1)))
            .http_status_as_error(false)
            .build(),
    );
    let response = agent.post(&format!("{}{HANDOFF_PATH}", info.local_endpoint))
        .header(INSTANCE_ID_HEADER, &info.instance_id)
        .header(CONTROL_TOKEN_HEADER, &control.token)
        .send_empty();
    if !response.is_ok_and(|r| {
        r.status() == StatusCode::OK
            && r.headers().get(INSTANCE_ID_HEADER).is_some_and(|id| id == info.instance_id.as_str())
    }) {
        return false;
    }
    while RootFileLock::is_locked(roots, RootLockKind::Owner) {
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            return false;
        }
        std::thread::sleep(remaining.min(Duration::from_millis(15)));
    }
    true
}

pub fn probe_running_daemon(roots: &DiscoveryRoots) -> Option<RuntimeDiscoveryFile> {
    let path = roots.rag_runtime_file();
    let info = read_runtime_file(&path)?;
    if !is_pid_alive(info.pid) {
        remove_stale_discovery(roots, &path);
        return None;
    }
    if !is_strict_loopback_http(info.local_endpoint.trim_end_matches('/')) {
        return None;
    }
    let agent = ureq::Agent::new_with_config(
        ureq::Agent::config_builder()
            .proxy(None)
            .max_redirects(0)
            .timeout_connect(Some(Duration::from_millis(120)))
            .timeout_global(Some(Duration::from_millis(300)))
            .http_status_as_error(false)
            .build(),
    );
    let url = format!("{}/v1/health", info.local_endpoint.trim_end_matches('/'));
    let resp = agent.get(&url).call().ok()?;
    if resp.status().as_u16() != 200 {
        return None;
    }
    let body = resp.into_body().read_to_string().ok()?;
    let val: Value = serde_json::from_str(&body).ok()?;
    let remote_id = val
        .get("data")
        .and_then(|d| d.get("instance_id"))
        .and_then(Value::as_str)?;
    (remote_id == info.instance_id).then_some(info)
}

pub fn start_embedded_daemon(manager: Arc<RagManager>) -> Result<DaemonHandle> {
    start_embedded_daemon_with_role(manager, DaemonRole::GuiResident, None)
}

pub fn start_embedded_daemon_with_role(
    manager: Arc<RagManager>,
    role: DaemonRole,
    idle_timeout_secs: Option<u64>,
) -> Result<DaemonHandle> {
    let Some(owner_lock) = RootFileLock::try_acquire(manager.roots(), RootLockKind::Owner)? else {
        let started = Instant::now();
        let existing = loop {
            if let Some(info) = probe_running_daemon(manager.roots()) {
                break info;
            }
            if started.elapsed() >= Duration::from_millis(300) {
                return Err(CoreError::new(
                    "OWNER_LOCK_HELD",
                    "RAG owner lock is held, but the daemon did not respond to its health probe",
                ));
            }
            std::thread::sleep(Duration::from_millis(15));
        };
        let rt_info = manager.models().runtime_info();
        let status = DaemonStatusInfo {
            running: true,
            instance_id: Some(existing.instance_id),
            pid: existing.pid,
            local_endpoint: Some(existing.local_endpoint),
            lan_endpoint: existing.lan_endpoint,
            tls_fingerprint: existing.tls_fingerprint,
            embed_space: rt_info.embed_space,
            embed_ready: rt_info.embed_ready,
            rerank_ready: rt_info.rerank_ready,
            ort_loaded: rt_info.ort_loaded,
        };
        return Ok(DaemonHandle {
            status,
            shutdown_tx: None,
            finished: None,
            thread: None,
        });
    };

    let settings = manager.get_settings().unwrap_or_default();
    let instance_id = format!("rag_{}", &Uuid::new_v4().simple().to_string()[..12]);
    let (ready_tx, ready_rx) = std::sync::mpsc::channel::<Result<DaemonStatusInfo>>();
    let (finished_tx, finished) = watch::channel(false);
    let (shutdown_tx, shutdown_rx) = oneshot::channel::<()>();

    let thread = std::thread::Builder::new()
        .name("agent-manage-rag-daemon".into())
        .spawn(move || {
            let owner_lock = owner_lock;
            let run = || -> Result<()> {
                let rt = tokio::runtime::Builder::new_multi_thread()
                    .worker_threads(4)
                    .enable_all()
                    .build()?;
                rt.block_on(run_server_loop(
                    manager, settings, instance_id, role, idle_timeout_secs, &ready_tx, shutdown_rx,
                ))
            };
            if let Err(err) = run() {
                let _ = ready_tx.send(Err(err));
            }
            drop(owner_lock);
            let _ = finished_tx.send(true);
        })
        .map_err(|e| CoreError::internal(format!("启动 RAG 守护线程失败: {e}")))?;

    match ready_rx.recv_timeout(Duration::from_secs(10)) {
        Ok(Ok(status)) => Ok(DaemonHandle {
            status,
            shutdown_tx: Some(shutdown_tx),
            finished: Some(finished),
            thread: Some(thread),
        }),
        result => {
            let _ = shutdown_tx.send(());
            let _ = thread.join();
            Err(match result {
                Ok(Err(err)) => err,
                Err(err) => CoreError::internal(format!("等待 RAG 守护进程就绪失败: {err}")),
                Ok(Ok(_)) => unreachable!(),
            })
        }
    }
}

pub fn run_foreground_daemon(roots: &DiscoveryRoots) -> Result<()> {
    run_foreground_daemon_with_options(roots, DaemonRole::CliManual, None)
}

pub fn run_foreground_daemon_with_options(
    roots: &DiscoveryRoots,
    role: DaemonRole,
    idle_timeout_secs: Option<u64>,
) -> Result<()> {
    // The auto-spawning CLI holds the startup lock until the child publishes discovery.
    let mgr = if role == DaemonRole::CliEphemeral {
        match RootFileLock::try_acquire(roots, RootLockKind::Startup)? {
            Some(lock) => get_or_init_manager_with_startup_lock(roots, &lock)?,
            None => Arc::new(RagManager::new_with_recovery(roots.clone(), false)?),
        }
    } else {
        get_or_init_manager(roots)?
    };
    let mut handle = start_embedded_daemon_with_role(mgr, role, idle_timeout_secs)?;
    eprintln!(
        "Agent Manage RAG Daemon running at {}{}",
        handle.status.local_endpoint.as_deref().unwrap_or(""),
        handle
            .status
            .lan_endpoint
            .as_deref()
            .map(|e| format!(" | LAN: {e}"))
            .unwrap_or_default()
    );
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|e| CoreError::internal(e.to_string()))?;
    rt.block_on(async {
        tokio::select! {
            _ = async {
                if tokio::signal::ctrl_c().await.is_err() {
                    std::future::pending::<()>().await;
                }
            } => {}
            _ = handle.wait_finished() => {}
        }
    });
    handle.shutdown();
    Ok(())
}

async fn run_server_loop(
    manager: Arc<RagManager>,
    settings: RagSettings,
    instance_id: String,
    role: DaemonRole,
    idle_timeout_secs: Option<u64>,
    ready_tx: &std::sync::mpsc::Sender<Result<DaemonStatusInfo>>,
    mut shutdown_rx: oneshot::Receiver<()>,
) -> Result<()> {
    let local_bind = format!("127.0.0.1:{}", settings.local_port);
    let local_listener = match TcpListener::bind(&local_bind).await {
        Ok(l) => l,
        Err(e) if e.kind() == std::io::ErrorKind::AddrInUse => TcpListener::bind("127.0.0.1:0")
            .await
            .map_err(|e| CoreError::internal(format!("绑定本地监听端口失败: {e}")))?,
        Err(e) => return Err(CoreError::internal(format!("绑定本地监听端口失败: {e}"))),
    };
    let local_addr = local_listener
        .local_addr()
        .map_err(|e| CoreError::internal(e.to_string()))?;
    let local_endpoint = format!("http://127.0.0.1:{}", local_addr.port());

    let mut lan_listener = None;
    let mut lan_tls_acceptor = None;
    let mut lan_endpoint = None;
    let mut tls_fingerprint = None;

    if settings.lan_enabled {
        let lan_bind = format!("0.0.0.0:{}", settings.lan_port);
        match TcpListener::bind(&lan_bind).await {
            Ok(l) => {
                let port = l.local_addr().map(|a| a.port()).unwrap_or(settings.lan_port);
                if settings.lan_tls {
                    match ensure_lan_tls_identity(&manager.roots().rag_dir())
                        .and_then(|(c, k, fp)| build_tls_acceptor(&c, &k).map(|acc| (acc, fp)))
                    {
                        Ok((acc, fp)) => {
                            lan_tls_acceptor = Some(acc);
                            tls_fingerprint = Some(fp);
                            lan_endpoint = Some(format!("https://0.0.0.0:{port}"));
                            lan_listener = Some(l);
                        }
                        Err(e) => eprintln!("[rag-daemon] LAN TLS init failed: {e}"),
                    }
                } else {
                    lan_endpoint = Some(format!("http://0.0.0.0:{port}"));
                    lan_listener = Some(l);
                }
            }
            Err(e) => eprintln!("[rag-daemon] LAN bind failed on {lan_bind}: {e}"),
        }
    }

    let nonce_batcher = Arc::new(NonceBatcher::spawn(manager.roots().clone())?);
    let audit_batcher = Arc::new(AuditBatcher::spawn(manager.roots().clone())?);
    let discovery = RuntimeDiscoveryFile {
        instance_id: instance_id.clone(),
        pid: std::process::id(),
        local_endpoint: local_endpoint.clone(),
        lan_endpoint: lan_endpoint.clone(),
        tls_fingerprint: tls_fingerprint.clone(),
        started_at: Utc::now().timestamp(),
        version: CORE_VERSION.to_string(),
        role,
        protocol_version: 2,
    };
    let runtime_path = manager.roots().rag_runtime_file();
    let gate = Arc::new(AdmissionGate::new());
    let ingest_worker = Arc::new(IngestWorker::spawn(manager.clone(), gate.clone())?);
    let control_token = if role == DaemonRole::CliEphemeral {
        use ring::rand::{SecureRandom, SystemRandom};
        let mut bytes = [0u8; 32];
        SystemRandom::new().fill(&mut bytes)
            .map_err(|_| CoreError::internal("Could not generate RAG control token"))?;
        let control = ControlTokenFile { instance_id: instance_id.clone(), token: hex::encode(bytes) };
        write_json_atomic(&runtime_path.with_file_name(CONTROL_TOKEN_FILE), &control)?;
        Some(control.token)
    } else {
        None
    };
    if let Err(err) = write_runtime_file_atomic(&runtime_path, &discovery) {
        remove_runtime_file_if_owned(&runtime_path, &instance_id);
        return Err(err);
    }
    let audit_flusher = audit_batcher.clone();
    manager.set_audit_flusher(Some(Arc::new(move || audit_flusher.flush())));

    let rt_info = manager.models().runtime_info();
    let status = DaemonStatusInfo {
        running: true,
        instance_id: Some(instance_id.clone()),
        pid: discovery.pid,
        local_endpoint: Some(local_endpoint),
        lan_endpoint,
        tls_fingerprint: tls_fingerprint.clone(),
        embed_space: rt_info.embed_space,
        embed_ready: rt_info.embed_ready,
        rerank_ready: rt_info.rerank_ready,
        ort_loaded: rt_info.ort_loaded,
    };
    manager.set_daemon_info(Some(status.clone()));
    let _ = ready_tx.send(Ok(status));
    let models = manager.models().clone();
    if let Err(err) = std::thread::Builder::new()
        .name("rag-model-warmup".into())
        .spawn(move || {
            models.prewarm_embed();
            if role == DaemonRole::GuiResident {
                models.prewarm_reranker();
            }
        })
    {
        eprintln!("[rag-daemon] could not start model warmup: {err}");
    }
    let recovery_thread = recover_orphaned_spool_jobs(manager.clone());

    // Periodic idle reranker cleanup
    let idle_mgr = manager.clone();
    let idle_task = tokio::spawn(async move {
        let mut ticker = tokio::time::interval(Duration::from_secs(60));
        loop {
            ticker.tick().await;
            let _ = idle_mgr.models().release_idle_reranker();
        }
    });

    let (close_connections, close_rx) = watch::channel(false);
    let http = Arc::new(DaemonHttp {
        manager: manager.clone(),
        nonce_batcher,
        audit_batcher: audit_batcher.clone(),
        ingest_worker: ingest_worker.clone(),
        instance_id: instance_id.clone(),
        tls_fingerprint,
        role: discovery.role,
        protocol_version: discovery.protocol_version,
        control_token,
        handoff_notify: Notify::new(),
    });

    let mut connections = tokio::task::JoinSet::new();
    let idle_timeout = idle_timeout_secs.filter(|secs| *secs > 0).map(Duration::from_secs);
    let mut idle_ticker = tokio::time::interval(Duration::from_millis(100));
    loop {
        let (stream, peer, tls) = tokio::select! {
            _ = &mut shutdown_rx => break,
            _ = http.handoff_notify.notified() => break,
            _ = idle_ticker.tick(), if idle_timeout.is_some() => {
                if idle_timeout.is_some_and(|timeout| gate.try_begin_idle_drain(timeout)) {
                    break;
                }
                continue;
            }
            _ = connections.join_next(), if !connections.is_empty() => continue,
            accepted = local_listener.accept() => {
                let Ok((stream, peer)) = accepted else { break; };
                (stream, peer, None)
            }
            accepted = async { lan_listener.as_ref().unwrap().accept().await }, if lan_listener.is_some() => {
                let Ok((stream, peer)) = accepted else {
                    lan_listener = None;
                    continue;
                };
                (stream, peer, lan_tls_acceptor.clone())
            }
        };
        let http = http.clone();
        let mut close = close_rx.clone();
        connections.spawn(async move {
            if let Some(tls) = tls {
                let handshake = tokio::select! {
                    _ = close.wait_for(|closed| *closed) => return,
                    handshake = tls.accept(stream) => handshake,
                };
                if let Ok(stream) = handshake {
                    http.serve(stream, peer, close).await;
                }
            } else {
                http.serve(stream, peer, close).await;
            }
        });
    }

    gate.begin_drain();
    idle_task.abort();
    drop(lan_listener);
    drop(local_listener);
    let requests_finished = gate.wait_in_flight_requests_zero(Duration::from_secs(5));
    let _ = close_connections.send(true);
    // Let Hyper flush the handoff acknowledgement and any other completed response.
    if tokio::time::timeout(Duration::from_millis(300), async {
        while connections.join_next().await.is_some() {}
    }).await.is_err() {
        connections.shutdown().await;
    }
    ingest_worker.shutdown_and_join();
    if let Some(thread) = recovery_thread {
        let _ = thread.join();
    }
    // Closing connections cancels pending body reads. Blocking dispatches keep
    // their admission guards until their work and audit enqueue are complete.
    if !requests_finished {
        while !gate.wait_in_flight_requests_zero(Duration::from_secs(5)) {}
    }
    manager.flush_all_pending_recalls();
    audit_batcher.flush();
    manager.set_audit_flusher(None);
    manager.set_daemon_info(None);
    remove_runtime_file_if_owned(&manager.roots().rag_runtime_file(), &instance_id);
    Ok(())
}

struct DaemonHttp {
    manager: Arc<RagManager>,
    nonce_batcher: Arc<NonceBatcher>,
    audit_batcher: Arc<AuditBatcher>,
    ingest_worker: Arc<IngestWorker>,
    instance_id: String,
    tls_fingerprint: Option<String>,
    role: DaemonRole,
    protocol_version: u32,
    control_token: Option<String>,
    handoff_notify: Notify,
}

impl DaemonHttp {
    async fn serve(
        self: Arc<Self>,
        stream: impl tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin + Send + 'static,
        peer: SocketAddr,
        mut close: watch::Receiver<bool>,
    ) {
        let svc = service_fn(|req| handle_http_request(self.clone(), peer, req));
        let connection = hyper::server::conn::http1::Builder::new()
            .serve_connection(TokioIo::new(stream), svc);
        tokio::pin!(connection);
        tokio::select! {
            _ = &mut connection => {}
            _ = async { let _ = close.wait_for(|closed| *closed).await; } => {
                connection.as_mut().graceful_shutdown();
                let _ = connection.await;
            }
        }
    }
}

fn json_response(status: StatusCode, body: Value) -> Response<Full<Bytes>> {
    let bytes = serde_json::to_vec(&body).unwrap_or_else(|_| b"{\"ok\":false}".to_vec());
    Response::builder()
        .status(status)
        .header("content-type", "application/json; charset=utf-8")
        .body(Full::new(Bytes::from(bytes)))
        .unwrap()
}

fn error_status(code: &str) -> StatusCode {
    match code {
        "UNAUTHORIZED" | "UNAUTHORIZED_KEY" | "UNAUTHORIZED_PLATFORM"
        | "UNAUTHORIZED_TIMESTAMP" | "UNAUTHORIZED_NONCE" | "INVALID_SIGNATURE"
        | "REVOKED_KEY" | "EXPIRED_KEY" | "REPLAY_DETECTED" => StatusCode::UNAUTHORIZED,
        "FORBIDDEN_IP" | "FORBIDDEN_HOST" | "FORBIDDEN_ORIGIN" | "FORBIDDEN_LAN_KEY"
        | "FORBIDDEN_PLATFORM" | "FORBIDDEN_PERMISSION" => StatusCode::FORBIDDEN,
        "NOT_FOUND" | "NO_ACTIVE_LIBRARY" => StatusCode::NOT_FOUND,
        "IDEMPOTENCY_CONFLICT" | "INSTANCE_MISMATCH" | "HANDOFF_REJECTED" => StatusCode::CONFLICT,
        "DAEMON_DRAINING" | "MODEL_WARMING" => StatusCode::SERVICE_UNAVAILABLE,
        "RATE_LIMITED" => StatusCode::TOO_MANY_REQUESTS,
        "PAYLOAD_TOO_LARGE" => StatusCode::PAYLOAD_TOO_LARGE,
        "INVALID_INPUT" | "JSON_ERROR" | "REGEX_ERROR" | "REGEX_TIMEOUT" => StatusCode::BAD_REQUEST,
        _ => StatusCode::INTERNAL_SERVER_ERROR,
    }
}

fn header_str<'a>(req: &'a Request<Incoming>, name: &str) -> Option<&'a str> {
    req.headers().get(name).and_then(|v| v.to_str().ok())
}

fn parse_query_params(query: Option<&str>) -> HashMap<String, String> {
    let mut out = HashMap::new();
    let Some(q) = query else { return out };
    for pair in q.split('&') {
        if let Some((k, v)) = pair.split_once('=') {
            out.insert(k.to_string(), v.to_string());
        }
    }
    out
}

fn parse_lib_type_opt(s: Option<&str>) -> Option<LibraryType> {
    match s.map(|v| v.trim().to_ascii_lowercase()).as_deref() {
        Some("tips") => Some(LibraryType::Tips),
        Some("notes") => Some(LibraryType::Notes),
        _ => None,
    }
}

fn instance_mismatch() -> CoreError {
    CoreError::new("INSTANCE_MISMATCH", "Request targets a different RAG daemon instance")
}

fn error_response(error: CoreError) -> Response<Full<Bytes>> {
    json_response(error_status(error.code), json!({ "ok": false, "error": error.to_payload() }))
}

#[allow(deprecated)]
fn control_tokens_match(expected: &str, supplied: &str) -> bool {
    ring::constant_time::verify_slices_are_equal(expected.as_bytes(), supplied.as_bytes()).is_ok()
}

fn accept_handoff(http: &DaemonHttp, peer: SocketAddr, req: &Request<Incoming>) -> Result<()> {
    if !peer.ip().is_loopback() {
        return Err(CoreError::new("FORBIDDEN_IP", "Handoff requires a loopback connection"));
    }
    if http.role != DaemonRole::CliEphemeral {
        return Err(CoreError::new("HANDOFF_REJECTED", "Only cli_ephemeral daemon accepts handoff"));
    }
    if header_str(req, INSTANCE_ID_HEADER) != Some(http.instance_id.as_str()) {
        return Err(instance_mismatch());
    }
    if !http.control_token.as_deref().zip(header_str(req, CONTROL_TOKEN_HEADER))
        .is_some_and(|(expected, supplied)| control_tokens_match(expected, supplied))
    {
        return Err(CoreError::new("UNAUTHORIZED", "Invalid RAG control token"));
    }
    http.handoff_notify.notify_one();
    Ok(())
}

async fn handle_http_request(
    http: Arc<DaemonHttp>,
    peer: SocketAddr,
    req: Request<Incoming>,
) -> std::result::Result<Response<Full<Bytes>>, std::convert::Infallible> {
    let instance_id = hyper::header::HeaderValue::from_str(&http.instance_id)
        .expect("generated daemon instance ID is a valid header value");
    let mut response = route_http_request(http, peer, req).await;
    response.headers_mut().insert(INSTANCE_ID_HEADER, instance_id);
    Ok(response)
}

async fn route_http_request(
    http: Arc<DaemonHttp>,
    peer: SocketAddr,
    req: Request<Incoming>,
) -> Response<Full<Bytes>> {
    let started = Instant::now();
    let method = req.method().clone();
    let path = req.uri().path().to_string();
    let query_str = req.uri().query().map(str::to_string);
    let path_and_query = req
        .uri()
        .path_and_query()
        .map(|pq| pq.as_str().to_string())
        .unwrap_or_else(|| path.clone());

    let is_health = method == Method::GET && path == "/v1/health";
    let Some(admission) = http.ingest_worker.gate.try_admit_request(!is_health) else {
        return error_response(draining_error());
    };
    if is_health {
        let rt_info = http.manager.models().runtime_info();
        let settings = http.manager.get_settings_cached().unwrap_or_default();
        return json_response(
            StatusCode::OK,
            json!({
                "ok": true,
                "data": {
                    "instance_id": http.instance_id,
                    "pid": std::process::id(),
                    "version": CORE_VERSION,
                    "embed_space": rt_info.embed_space,
                    "embed_ready": rt_info.embed_ready,
                    "embed_state": rt_info.embed_state,
                    "rerank_ready": rt_info.rerank_ready,
                    "rerank_state": rt_info.rerank_state,
                    "ort_loaded": rt_info.ort_loaded,
                    "role": http.role,
                    "protocol_version": http.protocol_version,
                    "lan_enabled": settings.lan_enabled,
                    "tls_fingerprint": http.tls_fingerprint,
                }
            }),
        );
    }

    if method == Method::POST && path == HANDOFF_PATH {
        return match accept_handoff(&http, peer, &req) {
            Ok(()) => json_response(StatusCode::OK, json!({
                "ok": true,
                "data": { "handoff": "accepted", "instance_id": http.instance_id },
            })),
            Err(err) => error_response(err),
        };
    }
    if req.headers().get_all(INSTANCE_ID_HEADER).iter().any(|value| value != http.instance_id.as_str()) {
        return error_response(instance_mismatch());
    }

    let auth_header = header_str(&req, "authorization").map(str::to_string);
    let platform_header = header_str(&req, "x-am-platform").map(str::to_string);
    let ts_header = header_str(&req, "x-am-timestamp").map(str::to_string);
    let nonce_header = header_str(&req, "x-am-nonce").map(str::to_string);
    let host_header = header_str(&req, "host").map(str::to_string);
    let origin_header = header_str(&req, "origin").map(str::to_string);

    let collected = match req.into_body().collect().await {
        Ok(b) => b.to_bytes(),
        Err(e) => {
            return json_response(
                StatusCode::BAD_REQUEST,
                json!({ "ok": false, "error": { "code": "BODY_READ_ERROR", "message": e.to_string() } }),
            );
        }
    };
    let (_, adv) = crate::settings::current_settings();
    let max_body = adv.rag_max_body_mb.clamp(1, 128) * 1024 * 1024;
    if collected.len() > max_body.max(MAX_BODY_BYTES.min(max_body)) {
        return json_response(
            StatusCode::PAYLOAD_TOO_LARGE,
            json!({ "ok": false, "error": { "code": "PAYLOAD_TOO_LARGE", "message": format!("Request body exceeds {}MB limit", adv.rag_max_body_mb) } }),
        );
    }

    let remote_ip: IpAddr = peer.ip();
    let body_vec = collected.to_vec();
    let method_str = method.as_str().to_string();
    let action_label = format!("{method_str} {path}");

    let result = tokio::task::spawn_blocking(move || {
        let _admission = admission;
        let result = dispatch_authed_route(
            &http.manager,
            &http.nonce_batcher,
            &http.ingest_worker,
            &method_str,
            &path,
            query_str.as_deref(),
            &path_and_query,
            auth_header.as_deref(),
            platform_header.as_deref(),
            ts_header.as_deref(),
            nonce_header.as_deref(),
            host_header.as_deref(),
            origin_header.as_deref(),
            remote_ip,
            &body_vec,
        );
        finish_http_request(&http.audit_batcher, result, started, action_label, remote_ip)
    }).await;

    result.unwrap_or_else(|err| error_response(CoreError::internal(err.to_string())))
}

fn finish_http_request(
    audit_batcher: &AuditBatcher,
    result: (Result<(Value, VerifiedCaller, Option<String>)>, Option<VerifiedCaller>),
    started: Instant,
    action_label: String,
    remote_ip: IpAddr,
) -> Response<Full<Bytes>> {
    let latency_ms = started.elapsed().as_millis() as u64;
    let (status, payload, audit_meta) = match result {
        (Ok((data, caller, lib_id)), _) => {
            let http_st = if data.get("status").and_then(Value::as_str) == Some("accepted") {
                StatusCode::ACCEPTED
            } else {
                StatusCode::OK
            };
            (
                http_st,
                json!({ "ok": true, "data": data }),
                (Some(caller.key_id), caller.platform_id, lib_id, None),
            )
        }
        (Err(err), maybe_caller) => {
            let st = error_status(err.code);
            let (kid, plat) = match maybe_caller {
                Some(c) => (Some(c.key_id), c.platform_id),
                None => (None, String::new()),
            };
            let code = err.code.to_string();
            (
                st,
                json!({ "ok": false, "error": err.to_payload() }),
                (kid, plat, None, Some(code)),
            )
        }
    };

    let model_warming = audit_meta.3.as_deref() == Some("MODEL_WARMING");
    audit_batcher.enqueue(AuditLogItem {
        id: 0,
        ts: Utc::now().timestamp(),
        key_id: audit_meta.0,
        claimed_platform: audit_meta.1,
        remote_ip: remote_ip.to_string(),
        library_id: audit_meta.2,
        action: action_label,
        status_code: status.as_u16(),
        error_code: audit_meta.3,
        latency_ms,
        detail: None,
    });

    let mut response = json_response(status, payload);
    if model_warming {
        response.headers_mut().insert(hyper::header::RETRY_AFTER, hyper::header::HeaderValue::from_static("1"));
    }
    response
}

#[allow(clippy::too_many_arguments)]
fn dispatch_authed_route(
    manager: &RagManager,
    nonce_batcher: &NonceBatcher,
    ingest_worker: &IngestWorker,
    method: &str,
    path: &str,
    query: Option<&str>,
    path_and_query: &str,
    authorization: Option<&str>,
    platform_header: Option<&str>,
    timestamp_header: Option<&str>,
    nonce_header: Option<&str>,
    host_header: Option<&str>,
    origin_header: Option<&str>,
    remote_ip: IpAddr,
    body: &[u8],
) -> (Result<(Value, VerifiedCaller, Option<String>)>, Option<VerifiedCaller>) {
    let settings = match manager.get_settings_cached() {
        Ok(s) => s,
        Err(e) => return (Err(e), None),
    };
    let meta = AuthRequestMeta {
        method,
        path_and_query,
        authorization,
        platform_header,
        timestamp_header,
        nonce_header,
        host_header,
        origin_header,
        remote_ip,
        body,
    };
    let caller = match verify_am1_request_with(
        &meta,
        settings.lan_enabled,
        &settings.lan_cidrs,
        Utc::now().timestamp(),
        |key_id| manager.get_auth_key_cached(key_id),
        |key_id, nonce, expires_at, now| nonce_batcher.register(key_id, nonce, expires_at, now),
    ) {
        Ok(c) => c,
        Err(e) => return (Err(e), None),
    };
    if !manager.rate_limiter().allow(&caller.key_id, 1.0) {
        return (
            Err(CoreError::new("RATE_LIMITED", "Too many requests for this key")),
            Some(caller),
        );
    }

    let params = parse_query_params(query);
    let route_res = execute_rag_route(manager, ingest_worker, &caller, method, path, &params, body);
    match route_res {
        Ok((val, lib_id)) => (Ok((val, caller, lib_id)), None),
        Err(err) => (Err(err), Some(caller)),
    }
}

fn prepare_ingest_groups(
    manager: &RagManager,
    caller: &VerifiedCaller,
    req: BatchIngestRequest,
) -> Result<(Vec<PersistedIngestGroup>, Option<String>)> {
    if req.items.is_empty() {
        return Err(CoreError::invalid_input("items 不能为空，至少需要提供 1 条待记录节点"));
    }
    if req.items.len() > INGEST_MAX_ITEMS_PER_REQ {
        return Err(CoreError::invalid_input(format!(
            "单次批量投递最多支持 {INGEST_MAX_ITEMS_PER_REQ} 条节点（当前 {} 条）",
            req.items.len()
        )));
    }
    let mut group_order: Vec<String> = Vec::new();
    let mut group_map: HashMap<String, PersistedIngestGroup> = HashMap::new();

    for (idx, item) in req.items.into_iter().enumerate() {
        if item.content.trim().is_empty() || item.content.len() > 32768 {
            return Err(CoreError::invalid_input(format!(
                "第 {} 条节点 content 不能为空且须不超过 32768 字节",
                idx + 1
            )));
        }
        let target_lib_type = item.lib_type.or(req.default_lib_type);
        let target_lib_id = item
            .library_id
            .as_deref()
            .or(req.default_library_id.as_deref());
        let (info, binding) = manager.resolve_library_meta_for_platform(
            &caller.platform_id,
            target_lib_type,
            target_lib_id,
        )?;
        check_library_permission(caller, &binding, PERM_CREATE)?;
        let mut add_req = AddMemoryRequest::from(item);
        add_req.lib_type = Some(info.lib_type);
        add_req.library_id = Some(info.id.clone());
        if let Some(g) = group_map.get_mut(&info.id) {
            g.items.push(add_req);
        } else {
            group_order.push(info.id.clone());
            group_map.insert(
                info.id.clone(),
                PersistedIngestGroup {
                    library_id: info.id,
                    lib_type: info.lib_type,
                    items: vec![add_req],
                },
            );
        }
    }

    let first_lib = group_order.first().cloned();
    let groups = group_order
        .into_iter()
        .filter_map(|id| group_map.remove(&id))
        .collect();
    Ok((groups, first_lib))
}

fn execute_rag_route(
    manager: &RagManager,
    ingest_worker: &IngestWorker,
    caller: &VerifiedCaller,
    method: &str,
    path: &str,
    params: &HashMap<String, String>,
    body: &[u8],
) -> Result<(Value, Option<String>)> {
    if method == "GET" && path == "/v1/rag/libraries" {
        let libs = manager.list_libraries()?;
        let mut visible = Vec::new();
        for lib in libs {
            if let Some(binding) = lib.bindings.iter().find(|b| b.platform_id == caller.platform_id)
            {
                if binding.is_allowed {
                    let eff = caller.key_max_perm_mask.intersection(binding.perm_mask);
                    visible.push(json!({
                        "id": lib.id,
                        "name": lib.name,
                        "lib_type": lib.lib_type,
                        "description": lib.description,
                        "is_active": binding.is_active,
                        "effective_perm_mask": eff.bits(),
                        "record_count": lib.record_count,
                        "cluster_count": lib.cluster_count,
                    }));
                }
            }
        }
        return Ok((json!({ "libraries": visible }), None));
    }

    if method == "POST" && path == "/v1/rag/query" {
        let req: RagQueryRequest = serde_json::from_slice(body)?;
        let (info, binding) = manager.resolve_library_meta_for_platform(
            &caller.platform_id,
            req.lib_type,
            req.library_id.as_deref(),
        )?;
        let required = if req.mode == QueryMode::HardMatch {
            PERM_READ | PERM_HARD_QUERY
        } else {
            PERM_READ
        };
        check_library_permission(caller, &binding, required)?;
        if req.mode == QueryMode::Hybrid {
            manager.models().ensure_embed_loaded(Duration::from_secs(15)).map_err(|code| {
                CoreError::new(code, "Embedding 模型正在预热中，请稍后重试")
            })?;
        }
        let rt = manager.get_runtime(&info.id)?;
        let resp = rt.query(&req, true, false)?;
        return Ok((serde_json::to_value(resp)?, Some(info.id)));
    }

    if method == "POST" && path == "/v1/rag/ingest" {
        let req: BatchIngestRequest = serde_json::from_slice(body)?;
        let sync = req.sync;
        let (groups, first_lib) = prepare_ingest_groups(manager, caller, req)?;
        let job_id = format!("ing_{}", &Uuid::new_v4().simple().to_string()[..12]);
        if !sync {
            let queued = ingest_worker.enqueue(
                job_id,
                caller.platform_id.clone(),
                caller.key_id.clone(),
                groups,
            )?;
            return Ok((
                json!({
                    "status": "accepted",
                    "async": true,
                    "job_id": queued.job_id,
                    "queued_count": queued.queued_count,
                    "by_library": queued.by_library,
                    "message": "已接收节点并进入后台异步去重/向量化入库队列，无需等待，可立即继续回复用户。",
                }),
                first_lib,
            ));
        }
        let started = Instant::now();
        let mut by_library = BTreeMap::new();
        let mut total = 0usize;
        for g in &groups {
            total += g.items.len();
            *by_library.entry(g.library_id.clone()).or_insert(0) += g.items.len();
        }
        let groups = groups.into_iter().map(|group| {
            let runtime = manager.get_runtime(&group.library_id)?;
            Ok(PreparedIngestGroup { group, runtime: Ok(runtime) })
        }).collect::<Result<Vec<_>>>()?;
        let (inserted, skipped, superseded, merged, failed, ids) =
            execute_ingest_groups(&job_id, &caller.platform_id, &caller.key_id, groups)
                .map_err(CoreError::internal)?;
        return Ok((
            json!({
                "status": "completed",
                "async": false,
                "job_id": job_id,
                "queued_count": total,
                "inserted": inserted,
                "skipped": skipped,
                "superseded": superseded,
                "merged": merged,
                "failed": failed,
                "ids": ids,
                "by_library": by_library,
                "duration_ms": started.elapsed().as_millis() as u64,
            }),
            first_lib,
        ));
    }

    if method == "GET" {
        if let Some(job_id) = path.strip_prefix("/v1/rag/ingest/") {
            let status = match ingest_worker.get_job(job_id) {
                Some(status) => Some(status),
                None => read_spool_ingest_status(manager.roots(), job_id)?,
            }.ok_or_else(|| CoreError::not_found(format!("Ingest job {job_id} not found")))?;
            return Ok((serde_json::to_value(status)?, None));
        }
    }

    if method == "POST" && path == "/v1/rag/memories" {
        let req: AddMemoryRequest = serde_json::from_slice(body)?;
        let (info, binding) = manager.resolve_library_meta_for_platform(
            &caller.platform_id,
            req.lib_type,
            req.library_id.as_deref(),
        )?;
        check_library_permission(caller, &binding, PERM_CREATE)?;
        let async_mode = params
            .get("async")
            .is_some_and(|v| v == "true" || v == "1");
        if async_mode {
            if req.content.trim().is_empty() || req.content.len() > 32768 {
                return Err(CoreError::invalid_input("content 不能为空且须不超过 32768 字节"));
            }
            let job_id = format!("ing_{}", &Uuid::new_v4().simple().to_string()[..12]);
            let group = PersistedIngestGroup {
                library_id: info.id.clone(),
                lib_type: info.lib_type,
                items: vec![req],
            };
            let queued = ingest_worker.enqueue(
                job_id,
                caller.platform_id.clone(),
                caller.key_id.clone(),
                vec![group],
            )?;
            return Ok((
                json!({
                    "status": "accepted",
                    "async": true,
                    "job_id": queued.job_id,
                    "queued_count": 1,
                    "by_library": queued.by_library,
                }),
                Some(info.id),
            ));
        }
        let rt = manager.get_runtime(&info.id)?;
        let res = rt.add_memory(&req, &caller.platform_id, &caller.key_id)?;
        return Ok((serde_json::to_value(res)?, Some(info.id)));
    }

    if method == "GET" && path == "/v1/rag/memories" {
        let lib_type = parse_lib_type_opt(params.get("lib_type").map(String::as_str));
        let library_id = params.get("library_id").map(String::as_str);
        let (info, binding, rt) =
            manager.resolve_library_for_platform(&caller.platform_id, lib_type, library_id)?;
        check_library_permission(caller, &binding, PERM_READ)?;
        let page = params
            .get("page")
            .and_then(|v| v.parse::<usize>().ok())
            .unwrap_or(1);
        let page_size = params
            .get("page_size")
            .and_then(|v| v.parse::<usize>().ok())
            .unwrap_or(50);
        let include_archived = params
            .get("include_archived")
            .is_some_and(|v| v == "true" || v == "1");
        let sort_by = params
            .get("sort_by")
            .and_then(|v| serde_json::from_value(Value::String(v.clone())).ok())
            .unwrap_or(SortBy::UpdatedAt);
        let sort_order = params
            .get("sort_order")
            .and_then(|v| serde_json::from_value(Value::String(v.clone())).ok())
            .unwrap_or(SortOrder::Desc);
        let (items, total) =
            rt.list_memories_agent(page, page_size, include_archived, sort_by, sort_order)?;
        return Ok((
            json!({ "library_id": info.id, "items": items, "total": total, "page": page, "page_size": page_size }),
            Some(info.id),
        ));
    }

    if let Some(id_str) = path.strip_prefix("/v1/rag/memories/") {
        let id: i64 = id_str
            .parse()
            .map_err(|_| CoreError::invalid_input(format!("Invalid memory id: {id_str}")))?;
        match method {
            "GET" => {
                let lib_type = parse_lib_type_opt(params.get("lib_type").map(String::as_str));
                let library_id = params.get("library_id").map(String::as_str);
                let (info, binding, rt) = manager.resolve_library_for_platform(
                    &caller.platform_id,
                    lib_type,
                    library_id,
                )?;
                check_library_permission(caller, &binding, PERM_READ)?;
                let rec = rt
                    .get_memory(id)?
                    .ok_or_else(|| CoreError::not_found(format!("Memory {id}")))?;
                return Ok((serde_json::to_value(AgentMemoryView::from(&rec))?, Some(info.id)));
            }
            "PATCH" => {
                let req: UpdateMemoryRequest = serde_json::from_slice(body)?;
                let lib_type = req
                    .lib_type
                    .or_else(|| parse_lib_type_opt(params.get("lib_type").map(String::as_str)));
                let library_id = req
                    .library_id
                    .as_deref()
                    .or_else(|| params.get("library_id").map(String::as_str));
                let (info, binding, rt) = manager.resolve_library_for_platform(
                    &caller.platform_id,
                    lib_type,
                    library_id,
                )?;
                check_library_permission(caller, &binding, PERM_UPDATE)?;
                let rec = rt.update_memory(
                    id,
                    &req,
                    &caller.platform_id,
                    &caller.key_id,
                    RevisionChangeType::Edit,
                )?;
                return Ok((serde_json::to_value(AgentMemoryView::from(&rec))?, Some(info.id)));
            }
            "DELETE" => {
                let lib_type = parse_lib_type_opt(params.get("lib_type").map(String::as_str));
                let library_id = params.get("library_id").map(String::as_str);
                let hard = params.get("hard").is_some_and(|v| v == "true" || v == "1");
                let (info, binding, rt) = manager.resolve_library_for_platform(
                    &caller.platform_id,
                    lib_type,
                    library_id,
                )?;
                check_library_permission(caller, &binding, PERM_DELETE)?;
                rt.delete_memory(id, hard)?;
                return Ok((json!({ "deleted": id, "hard": hard }), Some(info.id)));
            }
            _ => {}
        }
    }

    if method == "POST" && path == "/v1/rag/feedback" {
        #[derive(Deserialize)]
        struct FeedbackReq {
            lib_type: Option<LibraryType>,
            library_id: Option<String>,
            hit_ids: Vec<i64>,
        }
        let req: FeedbackReq = serde_json::from_slice(body)?;
        let (info, binding, rt) = manager.resolve_library_for_platform(
            &caller.platform_id,
            req.lib_type,
            req.library_id.as_deref(),
        )?;
        check_library_permission(caller, &binding, PERM_READ)?;
        let recorded = rt.record_feedback(&req.hit_ids)?;
        return Ok((json!({ "recorded": recorded }), Some(info.id)));
    }

    if method == "POST" && path == "/v1/rag/batch/pull" {
        let req: BatchPullRequest = serde_json::from_slice(body)?;
        let (info, binding, rt) = manager.resolve_library_for_platform(
            &caller.platform_id,
            req.lib_type,
            req.library_id.as_deref(),
        )?;
        check_library_permission(caller, &binding, PERM_EXPORT)?;
        let resp = rt.batch_pull(&req)?;
        return Ok((serde_json::to_value(resp)?, Some(info.id)));
    }

    if method == "POST" && path == "/v1/rag/batch/mutate" {
        let req: BatchMutateRequest = serde_json::from_slice(body)?;
        let (info, binding, rt) = manager.resolve_library_for_platform(
            &caller.platform_id,
            req.lib_type,
            req.library_id.as_deref(),
        )?;
        check_library_permission(caller, &binding, PERM_BATCH_WRITE)?;
        let resp = rt.batch_mutate(&req, &caller.platform_id, &caller.key_id)?;
        return Ok((serde_json::to_value(resp)?, Some(info.id)));
    }

    if method == "GET" && path == "/v1/rag/stats" {
        let lib_type = parse_lib_type_opt(params.get("lib_type").map(String::as_str));
        let library_id = params.get("library_id").map(String::as_str);
        let (info, binding, rt) =
            manager.resolve_library_for_platform(&caller.platform_id, lib_type, library_id)?;
        check_library_permission(caller, &binding, PERM_READ)?;
        let stats = rt.stats()?;
        return Ok((
            json!({
                "library_id": info.id,
                "lib_type": info.lib_type,
                "active_memories": stats.active_memories,
                "archived_memories": stats.archived_memories,
                "cluster_count": stats.cluster_count,
                "edge_count": stats.edge_count,
                "term_count": stats.term_count,
                "embed_space": stats.embed_space,
            }),
            Some(info.id),
        ));
    }

    Err(CoreError::not_found(format!("Unknown endpoint {method} {path}")))
}

#[derive(Debug, Clone)]
pub struct CliClientConfig {
    pub roots: DiscoveryRoots,
    pub platform: String,
    pub endpoint: Option<String>,
    pub key_file: Option<PathBuf>,
}

pub struct RagCliClient {
    cfg: CliClientConfig,
}

fn try_auto_spawn_ephemeral_daemon(roots: &DiscoveryRoots) -> Result<Option<RuntimeDiscoveryFile>> {
    let adv = crate::settings::load_settings_for_dir(&roots.data_dir);
    if !adv.rag_cli_auto_daemon {
        return Ok(None);
    }
    let Ok(exe_path) = std::env::current_exe() else {
        return Ok(None);
    };
    let is_cli_binary = exe_path
        .file_stem()
        .and_then(|s| s.to_str())
        .is_some_and(|s| s.eq_ignore_ascii_case("agent-manage"));
    if !is_cli_binary {
        return Ok(None);
    }

    let Some(_startup_lock) =
        RootFileLock::acquire_timeout(roots, RootLockKind::Startup, Duration::from_secs(3))?
    else {
        return Ok(read_runtime_file(&roots.rag_runtime_file()).filter(|i| is_pid_alive(i.pid)));
    };

    // Re-check discovery after acquiring startup.lock in case a racing CLI just spawned one.
    if let Some(info) = read_runtime_file(&roots.rag_runtime_file()) {
        if is_pid_alive(info.pid) && is_strict_loopback_http(&info.local_endpoint) {
            return Ok(Some(info));
        }
    }

    let mut cmd = std::process::Command::new(&exe_path);
    cmd.arg("--data-dir")
        .arg(&roots.data_dir)
        .arg("rag")
        .arg("serve")
        .arg("--role")
        .arg("cli_ephemeral")
        .arg("--idle-timeout-secs")
        .arg(adv.rag_cli_idle_timeout_secs.to_string())
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const DETACHED_PROCESS: u32 = 0x0000_0008;
        const CREATE_BREAKAWAY_FROM_JOB: u32 = 0x0100_0000;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(DETACHED_PROCESS | CREATE_NO_WINDOW | CREATE_BREAKAWAY_FROM_JOB);
    }

    let mut child = match cmd.spawn() {
        Ok(child) => child,
        Err(_) => return Ok(None), // Strict Job Object denied breakaway -> caller falls back locally
    };

    let started = Instant::now();
    while started.elapsed() < Duration::from_millis(2500) {
        if let Some(info) = read_runtime_file(&roots.rag_runtime_file()) {
            if is_pid_alive(info.pid)
                && info.protocol_version >= 2
                && is_strict_loopback_http(&info.local_endpoint)
            {
                return Ok(Some(info));
            }
        }
        if matches!(child.try_wait(), Ok(Some(_))) {
            break;
        }
        std::thread::sleep(Duration::from_millis(15));
    }
    Ok(read_runtime_file(&roots.rag_runtime_file())
        .filter(|i| is_pid_alive(i.pid) && is_strict_loopback_http(&i.local_endpoint)))
}

enum HttpCallError {
    PreDispatchRetryable(CoreError),
    Terminal(CoreError),
}

impl RagCliClient {
    pub fn new(cfg: CliClientConfig) -> Self {
        Self { cfg }
    }

    fn load_client_key(&self) -> Result<LocalKeyFile> {
        if let Some(kf) = &self.cfg.key_file {
            load_local_key_file(kf)
        } else {
            ensure_local_cli_key_lightweight(&self.cfg.roots, &self.cfg.platform)
        }
    }

    fn resolve_target(
        &self,
        allow_auto_spawn: bool,
    ) -> Result<Option<(String, Option<String>, LocalKeyFile)>> {
        if let Some(ep) = &self.cfg.endpoint {
            let key = self.load_client_key()?;
            return Ok(Some((ep.trim_end_matches('/').to_string(), None, key)));
        }
        let runtime_path = self.cfg.roots.rag_runtime_file();
        if let Some(info) = read_runtime_file(&runtime_path) {
            if is_pid_alive(info.pid) {
                if info.protocol_version >= 2 && is_strict_loopback_http(&info.local_endpoint) {
                    let key = self.load_client_key()?;
                    return Ok(Some((
                        info.local_endpoint.trim_end_matches('/').to_string(),
                        Some(info.instance_id),
                        key,
                    )));
                }
                if let Some(verified) = probe_running_daemon(&self.cfg.roots) {
                    let key = self.load_client_key()?;
                    return Ok(Some((
                        verified.local_endpoint.trim_end_matches('/').to_string(),
                        None,
                        key,
                    )));
                }
            } else if let Ok(Some(_owner)) =
                RootFileLock::try_acquire(&self.cfg.roots, RootLockKind::Owner)
                && read_runtime_file(&runtime_path)
                    .is_some_and(|rechecked| !is_pid_alive(rechecked.pid))
            {
                let _ = fs::remove_file(&runtime_path);
            }
        }
        if allow_auto_spawn {
            if let Some(info) = try_auto_spawn_ephemeral_daemon(&self.cfg.roots)? {
                let key = self.load_client_key()?;
                return Ok(Some((
                    info.local_endpoint.trim_end_matches('/').to_string(),
                    Some(info.instance_id),
                    key,
                )));
            }
        }
        Ok(None)
    }

    fn send_http_once(
        &self,
        endpoint: &str,
        expected_instance_id: Option<&str>,
        key: &LocalKeyFile,
        method: &str,
        path_and_query: &str,
        body: Option<&[u8]>,
    ) -> std::result::Result<Value, HttpCallError> {
        let body_bytes = body.unwrap_or(&[]);
        let ts = Utc::now().timestamp();
        let nonce = Uuid::new_v4().simple().to_string();
        let signed = sign_request(
            &key.key_id,
            &key.pkcs8_b64,
            method,
            path_and_query,
            &self.cfg.platform,
            ts,
            &nonce,
            body_bytes,
        )
        .map_err(HttpCallError::Terminal)?;
        let url = format!("{endpoint}{path_and_query}");
        let mut cfg_builder = ureq::Agent::config_builder()
            .timeout_connect(Some(Duration::from_secs(3)))
            .timeout_global(Some(Duration::from_secs(30)))
            .http_status_as_error(false)
            .tls_config(
                ureq::tls::TlsConfig::builder()
                    .disable_verification(true)
                    .build(),
            );
        if expected_instance_id.is_some() || is_loopback_endpoint(endpoint) {
            cfg_builder = cfg_builder.proxy(None).max_redirects(0);
        }
        let agent = ureq::Agent::new_with_config(cfg_builder.build());
        let call_res = match method {
            "GET" => {
                let mut req = agent
                    .get(&url)
                    .header("Authorization", &signed.authorization)
                    .header("X-AM-Platform", &signed.platform)
                    .header("X-AM-Timestamp", &signed.timestamp)
                    .header("X-AM-Nonce", &signed.nonce);
                if let Some(inst) = expected_instance_id {
                    req = req.header(INSTANCE_ID_HEADER, inst);
                }
                req.call()
            }
            "DELETE" => {
                let mut req = agent
                    .delete(&url)
                    .header("Authorization", &signed.authorization)
                    .header("X-AM-Platform", &signed.platform)
                    .header("X-AM-Timestamp", &signed.timestamp)
                    .header("X-AM-Nonce", &signed.nonce);
                if let Some(inst) = expected_instance_id {
                    req = req.header(INSTANCE_ID_HEADER, inst);
                }
                req.call()
            }
            "POST" => {
                let mut req = agent
                    .post(&url)
                    .header("Content-Type", "application/json")
                    .header("Authorization", &signed.authorization)
                    .header("X-AM-Platform", &signed.platform)
                    .header("X-AM-Timestamp", &signed.timestamp)
                    .header("X-AM-Nonce", &signed.nonce);
                if let Some(inst) = expected_instance_id {
                    req = req.header(INSTANCE_ID_HEADER, inst);
                }
                req.send(body_bytes)
            }
            "PATCH" => {
                let mut req = agent
                    .patch(&url)
                    .header("Content-Type", "application/json")
                    .header("Authorization", &signed.authorization)
                    .header("X-AM-Platform", &signed.platform)
                    .header("X-AM-Timestamp", &signed.timestamp)
                    .header("X-AM-Nonce", &signed.nonce);
                if let Some(inst) = expected_instance_id {
                    req = req.header(INSTANCE_ID_HEADER, inst);
                }
                req.send(body_bytes)
            }
            other => {
                return Err(HttpCallError::Terminal(CoreError::invalid_input(format!(
                    "Unsupported HTTP method {other}"
                ))));
            }
        };

        let resp = match call_res {
            Ok(r) => r,
            Err(e) => {
                let is_connect_failure = matches!(
                    e,
                    ureq::Error::ConnectionFailed | ureq::Error::Timeout(ureq::Timeout::Connect)
                ) || matches!(&e, ureq::Error::Io(io) if matches!(
                    io.kind(),
                    std::io::ErrorKind::ConnectionRefused
                        | std::io::ErrorKind::ConnectionReset
                        | std::io::ErrorKind::AddrNotAvailable
                ));
                let err = CoreError::new("HTTP_ERROR", format!("RAG 请求失败: {e}"));
                return Err(if is_connect_failure {
                    HttpCallError::PreDispatchRetryable(err)
                } else {
                    HttpCallError::Terminal(err)
                });
            }
        };

        let raw = resp
            .into_body()
            .read_to_string()
            .map_err(|e| HttpCallError::Terminal(CoreError::new("HTTP_ERROR", e.to_string())))?;
        let parsed: Value = serde_json::from_str(&raw)
            .map_err(|e| HttpCallError::Terminal(CoreError::from(e)))?;
        if parsed.get("ok").and_then(Value::as_bool) == Some(true) {
            Ok(parsed.get("data").cloned().unwrap_or(Value::Null))
        } else {
            let code = parsed
                .get("error")
                .and_then(|e| e.get("code"))
                .and_then(Value::as_str)
                .unwrap_or("HTTP_ERROR");
            let msg = parsed
                .get("error")
                .and_then(|e| e.get("message"))
                .and_then(Value::as_str)
                .unwrap_or("RAG server returned an error");
            let core_err = CoreError::new(
                Box::leak(code.to_string().into_boxed_str()),
                msg,
            );
            if matches!(code, "INSTANCE_MISMATCH" | "DAEMON_DRAINING") {
                Err(HttpCallError::PreDispatchRetryable(core_err))
            } else {
                Err(HttpCallError::Terminal(core_err))
            }
        }
    }

    fn send_discovered_http(
        &self,
        allow_auto_spawn: bool,
        method: &str,
        path_and_query: &str,
        body: Option<&[u8]>,
    ) -> Result<Option<Value>> {
        let Some((ep, expected_id, key)) = self.resolve_target(allow_auto_spawn)? else {
            return Ok(None);
        };
        match self.send_http_once(&ep, expected_id.as_deref(), &key, method, path_and_query, body) {
            Ok(val) => Ok(Some(val)),
            Err(HttpCallError::Terminal(err)) => Err(err),
            Err(HttpCallError::PreDispatchRetryable(err)) => {
                if self.cfg.endpoint.is_some() {
                    return Err(err);
                }
                // Re-read discovery once after brief wait (e.g. GUI handoff or idle exit in flight).
                std::thread::sleep(Duration::from_millis(35));
                let Some((ep2, expected_id2, key2)) = self.resolve_target(allow_auto_spawn)? else {
                    return Ok(None);
                };
                match self.send_http_once(
                    &ep2,
                    expected_id2.as_deref(),
                    &key2,
                    method,
                    path_and_query,
                    body,
                ) {
                    Ok(val) => Ok(Some(val)),
                    Err(HttpCallError::PreDispatchRetryable(_)) => Ok(None),
                    Err(HttpCallError::Terminal(err2)) => Err(err2),
                }
            }
        }
    }

    fn local_manager(&self) -> Result<Arc<RagManager>> {
        get_or_init_manager(&self.cfg.roots)
    }

    fn check_local_binding(binding: &LibraryBindingInfo, required: u64) -> Result<()> {
        if !binding.is_allowed {
            return Err(CoreError::new("FORBIDDEN_PLATFORM", "Platform not allowed for library"));
        }
        if !binding.perm_mask.contains(required) {
            return Err(CoreError::new("FORBIDDEN_PERMISSION", "Required library permission missing"));
        }
        Ok(())
    }

    pub fn status(&self) -> Result<Value> {
        let daemon = probe_running_daemon(&self.cfg.roots);
        let reg_opt = RegistryDb::open_readonly(&self.cfg.roots)?;
        let lib_count = match &reg_opt {
            Some(reg) => reg.list_libraries()?.len(),
            None => 0,
        };
        if let Some(ref d) = daemon {
            return Ok(json!({
                "daemon_running": true,
                "daemon": d,
                "library_count": lib_count,
            }));
        }
        let settings: RagSettings = reg_opt
            .as_ref()
            .and_then(|r| r.get_setting("rag_settings_json").ok().flatten())
            .and_then(|raw| serde_json::from_str(&raw).ok())
            .unwrap_or_default();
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
        let details = super::download::ModelManager::default().probe_model_details(
            &self.cfg.roots,
            custom_e.as_deref(),
            custom_r.as_deref(),
        );
        let models: Vec<Value> = details
            .iter()
            .map(|d| {
                json!({
                    "model_key": d.model_key,
                    "label": d.label,
                    "ready": d.asset.ready,
                    "local_dir": d.dir.as_ref().map(|p| p.to_string_lossy().to_string()),
                    "onnx_file": d.onnx_file.as_ref().map(|p| p.to_string_lossy().to_string()),
                    "total_bytes_on_disk": d.total_bytes_on_disk,
                })
            })
            .collect();
        Ok(json!({
            "daemon_running": false,
            "daemon": daemon,
            "models": models,
            "library_count": lib_count,
        }))
    }

    pub fn libraries(&self) -> Result<Value> {
        if let Some(val) = self.send_discovered_http(true, "GET", "/v1/rag/libraries", None)? {
            return Ok(val);
        }
        let mgr = self.local_manager()?;
        let libs = mgr.list_libraries()?;
        let mut visible = Vec::new();
        for lib in libs {
            if let Some(b) = lib.bindings.iter().find(|b| b.platform_id == self.cfg.platform) {
                if b.is_allowed {
                    visible.push(json!({
                        "id": lib.id,
                        "name": lib.name,
                        "lib_type": lib.lib_type,
                        "description": lib.description,
                        "is_active": b.is_active,
                        "effective_perm_mask": b.perm_mask.bits(),
                        "record_count": lib.record_count,
                        "cluster_count": lib.cluster_count,
                    }));
                }
            }
        }
        Ok(json!({ "libraries": visible }))
    }

    pub fn query(&self, req: &RagQueryRequest) -> Result<Value> {
        let body = serde_json::to_vec(req)?;
        if let Some(val) = self.send_discovered_http(true, "POST", "/v1/rag/query", Some(&body))? {
            return Ok(val);
        }
        let mgr = self.local_manager()?;
        let (_, binding, rt) = mgr.resolve_library_for_platform(
            &self.cfg.platform,
            req.lib_type,
            req.library_id.as_deref(),
        )?;
        let required = if req.mode == QueryMode::HardMatch {
            PERM_READ | PERM_HARD_QUERY
        } else {
            PERM_READ
        };
        Self::check_local_binding(&binding, required)?;
        Ok(serde_json::to_value(rt.query(req, true, false)?)?)
    }

    pub fn get_memory(
        &self,
        id: i64,
        lib_type: Option<LibraryType>,
        library_id: Option<&str>,
    ) -> Result<Value> {
        let mut qs = Vec::new();
        if let Some(lt) = lib_type {
            qs.push(format!("lib_type={}", lt.as_str()));
        }
        if let Some(lid) = library_id {
            qs.push(format!("library_id={lid}"));
        }
        let pq = if qs.is_empty() {
            format!("/v1/rag/memories/{id}")
        } else {
            format!("/v1/rag/memories/{id}?{}", qs.join("&"))
        };
        if let Some(val) = self.send_discovered_http(true, "GET", &pq, None)? {
            return Ok(val);
        }
        let mgr = self.local_manager()?;
        let (_, binding, rt) =
            mgr.resolve_library_for_platform(&self.cfg.platform, lib_type, library_id)?;
        Self::check_local_binding(&binding, PERM_READ)?;
        let rec = rt
            .get_memory(id)?
            .ok_or_else(|| CoreError::not_found(format!("Memory {id}")))?;
        Ok(serde_json::to_value(AgentMemoryView::from(&rec))?)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn list_memories(
        &self,
        lib_type: Option<LibraryType>,
        library_id: Option<&str>,
        page: usize,
        page_size: usize,
        include_archived: bool,
        sort_by: SortBy,
        sort_order: SortOrder,
    ) -> Result<Value> {
        let mut qs = vec![
            format!("page={page}"),
            format!("page_size={page_size}"),
            format!("include_archived={include_archived}"),
        ];
        if let Some(lt) = lib_type {
            qs.push(format!("lib_type={}", lt.as_str()));
        }
        if let Some(lid) = library_id {
            qs.push(format!("library_id={lid}"));
        }
        if let Ok(sb) = serde_json::to_value(sort_by) {
            if let Some(s) = sb.as_str() {
                qs.push(format!("sort_by={s}"));
            }
        }
        if let Ok(so) = serde_json::to_value(sort_order) {
            if let Some(s) = so.as_str() {
                qs.push(format!("sort_order={s}"));
            }
        }
        let pq = format!("/v1/rag/memories?{}", qs.join("&"));
        if let Some(val) = self.send_discovered_http(true, "GET", &pq, None)? {
            return Ok(val);
        }
        let mgr = self.local_manager()?;
        let (info, binding, rt) =
            mgr.resolve_library_for_platform(&self.cfg.platform, lib_type, library_id)?;
        Self::check_local_binding(&binding, PERM_READ)?;
        let (items, total) =
            rt.list_memories_agent(page, page_size, include_archived, sort_by, sort_order)?;
        Ok(json!({ "library_id": info.id, "items": items, "total": total, "page": page, "page_size": page_size }))
    }

    pub fn add_memory(&self, req: &AddMemoryRequest) -> Result<Value> {
        self.add_memory_with_mode(req, false)
    }

    pub fn add_memory_with_mode(&self, req: &AddMemoryRequest, async_mode: bool) -> Result<Value> {
        let body = serde_json::to_vec(req)?;
        let path = if async_mode {
            "/v1/rag/memories?async=true"
        } else {
            "/v1/rag/memories"
        };
        if let Some(val) = self.send_discovered_http(true, "POST", path, Some(&body))? {
            return Ok(val);
        }
        if async_mode {
            let batch = BatchIngestRequest {
                default_lib_type: req.lib_type,
                default_library_id: req.library_id.clone(),
                items: vec![IngestNodeItem {
                    lib_type: req.lib_type,
                    library_id: req.library_id.clone(),
                    content: req.content.clone(),
                    external_key: req.external_key.clone(),
                    subject: req.subject.clone(),
                    fact_key: req.fact_key.clone(),
                    scope: req.scope.clone(),
                    entities: req.entities.clone(),
                    tags: req.tags.clone(),
                    effective_at: req.effective_at,
                    verified_at: req.verified_at,
                    weight: req.weight,
                    on_conflict: req.on_conflict,
                }],
                sync: false,
            };
            return self.ingest(&batch);
        }
        let mgr = self.local_manager()?;
        let (_, binding, rt) = mgr.resolve_library_for_platform(
            &self.cfg.platform,
            req.lib_type,
            req.library_id.as_deref(),
        )?;
        Self::check_local_binding(&binding, PERM_CREATE)?;
        Ok(serde_json::to_value(rt.add_memory(req, &self.cfg.platform, "local_cli")?)?)
    }

    pub fn ingest(&self, req: &BatchIngestRequest) -> Result<Value> {
        let body = serde_json::to_vec(req)?;
        if let Some(val) = self.send_discovered_http(true, "POST", "/v1/rag/ingest", Some(&body))? {
            return Ok(val);
        }
        if req.items.is_empty() {
            return Err(CoreError::invalid_input("items 不能为空，至少需要提供 1 条待记录节点"));
        }
        if req.items.len() > INGEST_MAX_ITEMS_PER_REQ {
            return Err(CoreError::invalid_input(format!(
                "单次批量投递最多支持 {INGEST_MAX_ITEMS_PER_REQ} 条节点（当前 {} 条）",
                req.items.len()
            )));
        }
        for (idx, item) in req.items.iter().enumerate() {
            if item.content.trim().is_empty() || item.content.len() > 32768 {
                return Err(CoreError::invalid_input(format!(
                    "第 {} 条节点的 content 不能为空且须不超过 32768 字节",
                    idx + 1
                )));
            }
        }

        // Only try detached spool worker when auto-daemon is disabled (when auto-daemon was
        // enabled and returned None, breakaway was already denied by a strict Job Object).
        let adv = crate::settings::load_settings_for_dir(&self.cfg.roots.data_dir);
        if !req.sync && self.cfg.endpoint.is_none() && !adv.rag_cli_auto_daemon {
            if let Some(accepted) =
                try_enqueue_detached_spool_ingest(&self.cfg.roots, &self.cfg.platform, req)?
            {
                return Ok(accepted);
            }
        }

        let mgr = self.local_manager()?;
        let started = Instant::now();
        let job_id = format!("ing_local_{}", &Uuid::new_v4().simple().to_string()[..10]);
        let (groups, by_library) =
            prepare_local_ingest_groups(&mgr, &self.cfg.platform, req)?;
        let (inserted, skipped, superseded, merged, failed, ids) =
            execute_ingest_groups(&job_id, &self.cfg.platform, "local_cli", groups)
                .map_err(CoreError::internal)?;
        Ok(json!({
            "status": "completed",
            "async": false,
            "mode": "local_sync_fallback",
            "job_id": job_id,
            "queued_count": req.items.len(),
            "inserted": inserted,
            "skipped": skipped,
            "superseded": superseded,
            "merged": merged,
            "failed": failed,
            "ids": ids,
            "by_library": by_library,
            "duration_ms": started.elapsed().as_millis() as u64,
        }))
    }

    pub fn ingest_status(&self, job_id: &str) -> Result<Value> {
        if let Ok(Some(val)) =
            self.send_discovered_http(false, "GET", &format!("/v1/rag/ingest/{job_id}"), None)
        {
            return Ok(val);
        }
        if let Some(status) = read_spool_ingest_status(&self.cfg.roots, job_id)? {
            return Ok(serde_json::to_value(status)?);
        }
        Err(CoreError::not_found(format!("未找到异步入库任务 {job_id}")))
    }

    pub fn update_memory(&self, id: i64, req: &UpdateMemoryRequest) -> Result<Value> {
        let body = serde_json::to_vec(req)?;
        if let Some(val) = self.send_discovered_http(
            true,
            "PATCH",
            &format!("/v1/rag/memories/{id}"),
            Some(&body),
        )? {
            return Ok(val);
        }
        let mgr = self.local_manager()?;
        let (_, binding, rt) = mgr.resolve_library_for_platform(
            &self.cfg.platform,
            req.lib_type,
            req.library_id.as_deref(),
        )?;
        Self::check_local_binding(&binding, PERM_UPDATE)?;
        let rec = rt.update_memory(id, req, &self.cfg.platform, "local_cli", RevisionChangeType::Edit)?;
        Ok(serde_json::to_value(AgentMemoryView::from(&rec))?)
    }

    pub fn delete_memory(
        &self,
        id: i64,
        lib_type: Option<LibraryType>,
        library_id: Option<&str>,
        hard: bool,
    ) -> Result<Value> {
        let mut qs = vec![format!("hard={hard}")];
        if let Some(lt) = lib_type {
            qs.push(format!("lib_type={}", lt.as_str()));
        }
        if let Some(lid) = library_id {
            qs.push(format!("library_id={lid}"));
        }
        let pq = format!("/v1/rag/memories/{id}?{}", qs.join("&"));
        if let Some(val) = self.send_discovered_http(true, "DELETE", &pq, None)? {
            return Ok(val);
        }
        let mgr = self.local_manager()?;
        let (_, binding, rt) =
            mgr.resolve_library_for_platform(&self.cfg.platform, lib_type, library_id)?;
        Self::check_local_binding(&binding, PERM_DELETE)?;
        rt.delete_memory(id, hard)?;
        Ok(json!({ "deleted": id, "hard": hard }))
    }

    pub fn feedback(
        &self,
        lib_type: Option<LibraryType>,
        library_id: Option<&str>,
        hit_ids: &[i64],
    ) -> Result<Value> {
        let body = serde_json::to_vec(&json!({
            "lib_type": lib_type,
            "library_id": library_id,
            "hit_ids": hit_ids,
        }))?;
        if let Some(val) = self.send_discovered_http(true, "POST", "/v1/rag/feedback", Some(&body))? {
            return Ok(val);
        }
        let mgr = self.local_manager()?;
        let (_, binding, rt) =
            mgr.resolve_library_for_platform(&self.cfg.platform, lib_type, library_id)?;
        Self::check_local_binding(&binding, PERM_READ)?;
        let recorded = rt.record_feedback(hit_ids)?;
        Ok(json!({ "recorded": recorded }))
    }

    pub fn batch_pull(&self, req: &BatchPullRequest) -> Result<Value> {
        let body = serde_json::to_vec(req)?;
        if let Some(val) = self.send_discovered_http(true, "POST", "/v1/rag/batch/pull", Some(&body))? {
            return Ok(val);
        }
        let mgr = self.local_manager()?;
        let (_, binding, rt) = mgr.resolve_library_for_platform(
            &self.cfg.platform,
            req.lib_type,
            req.library_id.as_deref(),
        )?;
        Self::check_local_binding(&binding, PERM_EXPORT)?;
        Ok(serde_json::to_value(rt.batch_pull(req)?)?)
    }

    pub fn batch_mutate(&self, req: &BatchMutateRequest) -> Result<Value> {
        let body = serde_json::to_vec(req)?;
        if let Some(val) = self.send_discovered_http(true, "POST", "/v1/rag/batch/mutate", Some(&body))? {
            return Ok(val);
        }
        let mgr = self.local_manager()?;
        let (_, binding, rt) = mgr.resolve_library_for_platform(
            &self.cfg.platform,
            req.lib_type,
            req.library_id.as_deref(),
        )?;
        Self::check_local_binding(&binding, PERM_BATCH_WRITE)?;
        Ok(serde_json::to_value(rt.batch_mutate(req, &self.cfg.platform, "local_cli")?)?)
    }

    pub fn stats(
        &self,
        lib_type: Option<LibraryType>,
        library_id: Option<&str>,
    ) -> Result<Value> {
        let mut qs = Vec::new();
        if let Some(lt) = lib_type {
            qs.push(format!("lib_type={}", lt.as_str()));
        }
        if let Some(lid) = library_id {
            qs.push(format!("library_id={lid}"));
        }
        let pq = if qs.is_empty() {
            "/v1/rag/stats".to_string()
        } else {
            format!("/v1/rag/stats?{}", qs.join("&"))
        };
        if let Some(val) = self.send_discovered_http(true, "GET", &pq, None)? {
            return Ok(val);
        }
        let mgr = self.local_manager()?;
        let (info, binding, rt) =
            mgr.resolve_library_for_platform(&self.cfg.platform, lib_type, library_id)?;
        Self::check_local_binding(&binding, PERM_READ)?;
        let stats = rt.stats()?;
        Ok(json!({
            "library_id": info.id,
            "lib_type": info.lib_type,
            "active_memories": stats.active_memories,
            "archived_memories": stats.archived_memories,
            "cluster_count": stats.cluster_count,
            "edge_count": stats.edge_count,
            "term_count": stats.term_count,
            "embed_space": stats.embed_space,
        }))
    }
}

fn spool_dir(roots: &DiscoveryRoots) -> PathBuf {
    roots.rag_dir().join("spool")
}

fn spool_status_path(roots: &DiscoveryRoots, job_id: &str) -> Result<PathBuf> {
    if job_id.is_empty()
        || !job_id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
    {
        return Err(CoreError::invalid_input(format!("无效的任务 ID: {job_id}")));
    }
    Ok(spool_dir(roots).join(format!("{job_id}.status.json")))
}

fn write_json_atomic(path: &Path, val: &impl Serialize) -> Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let tmp = path.with_extension(format!("{}.tmp", Uuid::new_v4().simple()));
    let bytes = serde_json::to_vec(val)?;
    let mut options = fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    if path.file_name().is_some_and(|name| name == CONTROL_TOKEN_FILE) {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let result = (|| {
        use std::io::Write;
        options.open(&tmp)?.write_all(&bytes)?;
        fs::rename(&tmp, path)
    })();
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    Ok(result?)
}

fn prune_spool_status_files(dir: &Path, keep: usize) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let mut files: Vec<(std::time::SystemTime, PathBuf)> = entries
        .flatten()
        .filter_map(|e| {
            let p = e.path();
            if p.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.ends_with(".status.json"))
            {
                let mtime = e
                    .metadata()
                    .and_then(|m| m.modified())
                    .unwrap_or(std::time::SystemTime::UNIX_EPOCH);
                Some((mtime, p))
            } else {
                None
            }
        })
        .collect();
    if files.len() <= keep {
        return;
    }
    files.sort_by(|a, b| b.0.cmp(&a.0));
    for (_, old_path) in files.into_iter().skip(keep) {
        let _ = fs::remove_file(old_path);
    }
}

fn resolve_library_binding_readonly(
    reg: &RegistryDb,
    platform_id: &str,
    lib_type: Option<LibraryType>,
    library_id: Option<&str>,
) -> Result<(LibraryInfo, LibraryBindingInfo)> {
    let info = if let Some(lid) = library_id {
        let lib = reg
            .get_library(lid)?
            .ok_or_else(|| CoreError::not_found(format!("RAG 库 {lid} 不存在")))?;
        if lib.lifecycle_state != LifecycleState::Ready {
            return Err(CoreError::not_found(format!("RAG 库 {lid} 未就绪")));
        }
        lib
    } else {
        let lt = lib_type.unwrap_or(LibraryType::Tips);
        reg.get_active_library_for(platform_id, lt)?.ok_or_else(|| {
            CoreError::new(
                "NO_ACTIVE_LIBRARY",
                format!("平台 {platform_id} 当前未激活任何 {} 库", lt.as_str()),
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
                format!("平台 {platform_id} 未绑定库 {}", info.id),
            )
        })?;
    Ok((info, binding))
}

fn prepare_local_ingest_groups(
    mgr: &RagManager,
    platform: &str,
    req: &BatchIngestRequest,
) -> Result<(Vec<PreparedIngestGroup>, BTreeMap<String, usize>)> {
    let mut group_order: Vec<String> = Vec::new();
    let mut group_map: HashMap<String, PreparedIngestGroup> = HashMap::new();
    let mut by_library = BTreeMap::new();
    for item in &req.items {
        let lt = item.lib_type.or(req.default_lib_type);
        let lid = item
            .library_id
            .as_deref()
            .or(req.default_library_id.as_deref());
        let (info, binding, rt) = mgr.resolve_library_for_platform(platform, lt, lid)?;
        RagCliClient::check_local_binding(&binding, PERM_CREATE)?;
        *by_library.entry(info.id.clone()).or_insert(0) += 1;
        let mut add_req = AddMemoryRequest::from(item.clone());
        add_req.lib_type = Some(info.lib_type);
        add_req.library_id = Some(info.id.clone());
        if let Some(g) = group_map.get_mut(&info.id) {
            g.group.items.push(add_req);
        } else {
            group_order.push(info.id.clone());
            group_map.insert(
                info.id.clone(),
                PreparedIngestGroup {
                    group: PersistedIngestGroup {
                        library_id: info.id,
                        lib_type: info.lib_type,
                        items: vec![add_req],
                    },
                    runtime: Ok(rt),
                },
            );
        }
    }
    let groups: Vec<PreparedIngestGroup> = group_order
        .into_iter()
        .filter_map(|id| group_map.remove(&id))
        .collect();
    Ok((groups, by_library))
}

/// Validates permissions using zero-ONNX read-only SQLite, writes a spool payload,
/// and spawns a detached CLI worker so `rag ingest` returns `accepted` in < 30ms
/// even when the GUI / resident daemon is NOT running.
fn try_enqueue_detached_spool_ingest(
    roots: &DiscoveryRoots,
    platform: &str,
    req: &BatchIngestRequest,
) -> Result<Option<Value>> {
    let Ok(exe_path) = std::env::current_exe() else {
        return Ok(None);
    };
    let is_cli_binary = exe_path
        .file_stem()
        .and_then(|s| s.to_str())
        .is_some_and(|s| s.eq_ignore_ascii_case("agent-manage"));
    if !is_cli_binary {
        return Ok(None);
    }

    let reg = match RegistryDb::open_readonly(roots)? {
        Some(r) => r,
        None => RegistryDb::open(roots)?,
    };
    let mut by_library = BTreeMap::new();
    for item in &req.items {
        let lt = item.lib_type.or(req.default_lib_type);
        let lid = item
            .library_id
            .as_deref()
            .or(req.default_library_id.as_deref());
        let (info, binding) = resolve_library_binding_readonly(&reg, platform, lt, lid)?;
        RagCliClient::check_local_binding(&binding, PERM_CREATE)?;
        *by_library.entry(info.id).or_insert(0) += 1;
    }
    drop(reg);

    let job_id = format!("ing_bg_{}", &Uuid::new_v4().simple().to_string()[..12]);
    let sdir = spool_dir(roots);
    fs::create_dir_all(&sdir)?;
    let req_path = sdir.join(format!("{job_id}.req.json"));
    let status_path = spool_status_path(roots, &job_id)?;

    let mut spool_req = req.clone();
    spool_req.sync = true;
    write_json_atomic(&req_path, &spool_req)?;

    let initial_status = IngestJobStatus {
        job_id: job_id.clone(),
        state: IngestJobState::Queued,
        queued_count: req.items.len(),
        inserted: 0,
        skipped: 0,
        superseded: 0,
        merged: 0,
        failed: 0,
        ids: Vec::new(),
        by_library: by_library.clone(),
        error: None,
        created_at: Utc::now().timestamp(),
        finished_at: None,
        duration_ms: None,
    };
    write_json_atomic(&status_path, &initial_status)?;

    let mut cmd = std::process::Command::new(&exe_path);
    cmd.arg("--data-dir")
        .arg(&roots.data_dir)
        .arg("rag")
        .arg("_ingest-spool")
        .arg("--job-id")
        .arg(&job_id)
        .arg("--platform")
        .arg(platform)
        .arg("--file")
        .arg(&req_path)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const DETACHED_PROCESS: u32 = 0x0000_0008;
        const CREATE_BREAKAWAY_FROM_JOB: u32 = 0x0100_0000;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        // Require CREATE_BREAKAWAY_FROM_JOB so the detached worker survives parent
        // shell/runner Job Object termination (KILL_ON_JOB_CLOSE). If the host Job
        // Object forbids breakaway, spawn returns Err and the caller safely falls
        // back to single-batch local commit instead of silently losing writes.
        cmd.creation_flags(DETACHED_PROCESS | CREATE_NO_WINDOW | CREATE_BREAKAWAY_FROM_JOB);
    }

    match cmd.spawn() {
        Ok(_child) => Ok(Some(json!({
            "status": "accepted",
            "async": true,
            "mode": "detached_worker",
            "job_id": job_id,
            "queued_count": req.items.len(),
            "by_library": by_library,
            "message": "已接收节点并交由后台独立进程异步去重/向量化入库，无需等待，可立即继续回复用户。",
        }))),
        Err(_) => {
            let _ = fs::remove_file(&req_path);
            let _ = fs::remove_file(&status_path);
            Ok(None)
        }
    }
}

fn read_spool_ingest_status(roots: &DiscoveryRoots, job_id: &str) -> Result<Option<IngestJobStatus>> {
    let path = spool_status_path(roots, job_id)?;
    if !path.is_file() {
        return Ok(None);
    }
    let raw = fs::read_to_string(&path)?;
    let status: IngestJobStatus = serde_json::from_str(&raw)?;
    Ok(Some(status))
}

/// Executed by the detached `_ingest-spool` worker process.
pub fn run_spool_ingest_job(
    roots: &DiscoveryRoots,
    platform: &str,
    job_id: &str,
    req_file: &Path,
) -> Result<Value> {
    let started = Instant::now();
    let created_at = Utc::now().timestamp();
    let status_path = spool_status_path(roots, job_id)?;
    let raw = fs::read_to_string(req_file)?;
    let req: BatchIngestRequest = serde_json::from_str(&raw)?;
    let queued_count = req.items.len();

    let mut status = read_spool_ingest_status(roots, job_id)?.unwrap_or(IngestJobStatus {
        job_id: job_id.to_string(),
        state: IngestJobState::Processing,
        queued_count,
        inserted: 0,
        skipped: 0,
        superseded: 0,
        merged: 0,
        failed: 0,
        ids: Vec::new(),
        by_library: BTreeMap::new(),
        error: None,
        created_at,
        finished_at: None,
        duration_ms: None,
    });
    status.state = IngestJobState::Processing;
    let _ = write_json_atomic(&status_path, &status);

    let outcome = (|| -> Result<(usize, usize, usize, usize, usize, Vec<i64>, BTreeMap<String, usize>)> {
        let mgr = get_or_init_manager(roots)?;
        let (groups, by_library) = prepare_local_ingest_groups(&mgr, platform, &req)?;
        let (inserted, skipped, superseded, merged, failed, ids) =
            execute_ingest_groups(job_id, platform, "local_cli_bg", groups)
                .map_err(CoreError::internal)?;
        Ok((inserted, skipped, superseded, merged, failed, ids, by_library))
    })();

    let duration_ms = started.elapsed().as_millis() as u64;
    let finished_at = Utc::now().timestamp();
    match outcome {
        Ok((inserted, skipped, superseded, merged, failed, ids, by_library)) => {
            status.state = IngestJobState::Completed;
            status.inserted = inserted;
            status.skipped = skipped;
            status.superseded = superseded;
            status.merged = merged;
            status.failed = failed;
            status.ids = ids;
            status.by_library = by_library;
            status.error = None;
            status.finished_at = Some(finished_at);
            status.duration_ms = Some(duration_ms);
        }
        Err(err) => {
            status.state = IngestJobState::Failed;
            status.failed = queued_count;
            status.error = Some(err.to_string());
            status.finished_at = Some(finished_at);
            status.duration_ms = Some(duration_ms);
        }
    }
    let _ = write_json_atomic(&status_path, &status);
    let _ = fs::remove_file(req_file);
    prune_spool_status_files(&spool_dir(roots), 64);
    Ok(serde_json::to_value(status)?)
}

fn persist_terminal_ingest(
    status_path: &Path,
    payload_path: &Path,
    status: &IngestJobStatus,
) -> Result<()> {
    write_json_atomic(status_path, status)?;
    let _ = fs::remove_file(payload_path);
    if let Some(dir) = status_path.parent() {
        prune_spool_status_files(dir, INGEST_JOB_HISTORY_CAP);
    }
    Ok(())
}

/// Drains any orphaned `<job_id>.job.json` (durable persisted jobs with original platform
/// & pinned library IDs) and safely handles legacy `<job_id>.req.json` files under owner lock.
fn recover_orphaned_spool_jobs(manager: Arc<RagManager>) -> Option<std::thread::JoinHandle<()>> {
    let roots = manager.roots().clone();
    let sdir = spool_dir(&roots);
    if !sdir.is_dir() {
        return None;
    }
    let Ok(entries) = fs::read_dir(&sdir) else {
        return None;
    };
    let mut job_files = Vec::new();
    let mut legacy_req_files = Vec::new();
    for path in entries.flatten().map(|e| e.path()) {
        if let Some(name) = path.file_name().and_then(|n| n.to_str()) {
            if name.ends_with(".job.json") {
                job_files.push(path);
            } else if name.ends_with(".req.json") {
                legacy_req_files.push(path);
            }
        }
    }
    if job_files.is_empty() && legacy_req_files.is_empty() {
        return None;
    }
    std::thread::Builder::new()
        .name("rag-spool-recovery".into())
        .spawn(move || {
            for job_path in job_files {
                let Some(fname) = job_path.file_name().and_then(|n| n.to_str()) else {
                    continue;
                };
                let job_id = fname.trim_end_matches(".job.json").to_string();
                let Ok(status_path) = spool_status_path(&roots, &job_id) else {
                    continue;
                };
                let started = Instant::now();
                let parsed: Result<PersistedIngestJob> = fs::read_to_string(&job_path)
                    .map_err(CoreError::from)
                    .and_then(|raw| serde_json::from_str(&raw).map_err(CoreError::from));
                let job = match parsed {
                    Ok(j) => j,
                    Err(err) => {
                        let failed = IngestJobStatus {
                            job_id: job_id.clone(),
                            state: IngestJobState::Failed,
                            queued_count: 0,
                            inserted: 0,
                            skipped: 0,
                            superseded: 0,
                            merged: 0,
                            failed: 0,
                            ids: Vec::new(),
                            by_library: BTreeMap::new(),
                            created_at: Utc::now().timestamp(),
                            finished_at: Some(Utc::now().timestamp()),
                            duration_ms: Some(started.elapsed().as_millis() as u64),
                            error: Some(format!("无法解析持久化入库任务: {err}")),
                        };
                        let _ = persist_terminal_ingest(&status_path, &job_path, &failed);
                        continue;
                    }
                };
                let mut status = job.queued_status();
                status.state = IngestJobState::Processing;
                let _ = write_json_atomic(&status_path, &status);

                let outcome = (|| -> IngestOutcome {
                    let mut prepared = Vec::with_capacity(job.groups.len());
                    for grp in job.groups {
                        let (info, binding, rt) = manager
                            .resolve_library_for_platform(
                                &job.platform_id,
                                Some(grp.lib_type),
                                Some(&grp.library_id),
                            )
                            .map_err(|e| e.message)?;
                        RagCliClient::check_local_binding(&binding, PERM_CREATE)
                            .map_err(|e| e.message)?;
                        prepared.push(PreparedIngestGroup {
                            group: PersistedIngestGroup {
                                library_id: info.id,
                                lib_type: info.lib_type,
                                items: grp.items,
                            },
                            runtime: Ok(rt),
                        });
                    }
                    execute_ingest_groups(&job.job_id, &job.platform_id, &job.key_id, prepared)
                })();
                finish_ingest_status(&mut status, started, outcome);
                let _ = persist_terminal_ingest(&status_path, &job_path, &status);
            }

            for req_path in legacy_req_files {
                let Some(fname) = req_path.file_name().and_then(|n| n.to_str()) else {
                    continue;
                };
                let job_id = fname.trim_end_matches(".req.json");
                let Ok(status_path) = spool_status_path(&roots, job_id) else {
                    continue;
                };
                let now = Utc::now().timestamp();
                let failed = IngestJobStatus {
                    job_id: job_id.to_string(),
                    state: IngestJobState::Failed,
                    queued_count: 0,
                    inserted: 0,
                    skipped: 0,
                    superseded: 0,
                    merged: 0,
                    failed: 0,
                    ids: Vec::new(),
                    by_library: BTreeMap::new(),
                    created_at: now,
                    finished_at: Some(now),
                    duration_ms: Some(0),
                    error: Some(
                        "旧版离线队列文件缺少来源平台与锁定库元数据，为避免跨平台误路由已终止恢复，请重新投递。"
                            .to_string(),
                    ),
                };
                let _ = persist_terminal_ingest(&status_path, &req_path, &failed);
            }
        })
        .ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn p1a_async_ingest_admits_without_opening_library_runtime_eagerly() {
        let tmp = TempDir::new().unwrap();
        let roots = DiscoveryRoots::for_tests(tmp.path(), tmp.path().join("data"));
        let mgr = Arc::new(RagManager::new(roots.clone()).unwrap());
        let mut settings = mgr.get_settings().unwrap();
        settings.local_port = 0;
        mgr.update_settings(settings).unwrap();
        let library = mgr.create_library("Async Tips", LibraryType::Tips, "", None, Some("codex")).unwrap();
        let mut handle = start_embedded_daemon(mgr.clone()).unwrap();
        let client = RagCliClient::new(CliClientConfig {
            roots,
            platform: "codex".into(),
            endpoint: handle.status.local_endpoint.clone(),
            key_file: None,
        });
        let (endpoint, _, key) = client.resolve_target(false).unwrap().unwrap();
        let agent = ureq::Agent::new_with_config(
            ureq::Agent::config_builder()
                .proxy(None)
                .timeout_global(Some(Duration::from_secs(3)))
                .build(),
        );

        // A cold runtime cannot open until the test releases the lifecycle lock.
        let lifecycle = mgr.lock_library_lifecycle();
        assert!(mgr.cached_runtime(&library.id).is_none());
        let mut jobs = Vec::new();
        for (path, body) in [
            ("/v1/rag/ingest", json!({
                "sync": false,
                "items": [{ "content": "Batch ingest admission", "fact_key": "admission:batch" }],
            })),
            ("/v1/rag/memories?async=true", json!({
                "content": "Single memory admission", "fact_key": "admission:single",
            })),
        ] {
            let body = serde_json::to_vec(&body).unwrap();
            let signed = sign_request(
                &key.key_id, &key.pkcs8_b64, "POST", path, "codex",
                Utc::now().timestamp(), &Uuid::new_v4().simple().to_string(), &body,
            ).unwrap();
            let mut response = agent.post(&format!("{endpoint}{path}"))
                .header("Content-Type", "application/json")
                .header("Authorization", &signed.authorization)
                .header("X-AM-Platform", &signed.platform)
                .header("X-AM-Timestamp", &signed.timestamp)
                .header("X-AM-Nonce", &signed.nonce)
                .send(&body[..]).unwrap();
            assert_eq!(response.status().as_u16(), 202);
            let payload: Value = serde_json::from_str(&response.body_mut().read_to_string().unwrap()).unwrap();
            assert_eq!(payload["data"]["status"], "accepted");
            let job_id = payload["data"]["job_id"].as_str().unwrap();
            assert!(spool_dir(mgr.roots()).join(format!("{job_id}.job.json")).is_file());
            assert!(spool_status_path(mgr.roots(), job_id).unwrap().is_file());
            jobs.push(job_id.to_owned());
        }
        assert!(mgr.cached_runtime(&library.id).is_none());
        drop(lifecycle);

        for job_id in jobs {
            let deadline = Instant::now() + Duration::from_secs(5);
            loop {
                let status = client.ingest_status(&job_id).unwrap();
                if status["state"] == "completed" {
                    assert_eq!(status["inserted"], 1);
                    break;
                }
                assert!(status["state"] != "failed" && Instant::now() < deadline, "{status}");
                std::thread::sleep(Duration::from_millis(25));
            }
        }
        assert!(mgr.cached_runtime(&library.id).is_some());
        handle.shutdown();
    }

    #[test]
    fn p1a_health_exposes_model_states_and_role() {
        let tmp = TempDir::new().unwrap();
        let roots = DiscoveryRoots::for_tests(tmp.path(), tmp.path().join("data"));
        let mgr = Arc::new(RagManager::new(roots).unwrap());
        let mut settings = mgr.get_settings().unwrap();
        settings.local_port = 0;
        mgr.update_settings(settings).unwrap();
        let mut handle = start_embedded_daemon_with_role(mgr, DaemonRole::CliEphemeral, None).unwrap();
        let endpoint = handle.status.local_endpoint.as_deref().unwrap();
        let agent = ureq::Agent::new_with_config(ureq::Agent::config_builder().proxy(None).build());
        let mut response = agent.get(&format!("{endpoint}/v1/health")).call().unwrap();
        assert_eq!(response.status().as_u16(), 200);
        let payload: Value = serde_json::from_str(&response.body_mut().read_to_string().unwrap()).unwrap();
        assert_eq!(payload["data"]["role"], "cli_ephemeral");
        assert_eq!(payload["data"]["protocol_version"], 2);
        assert_eq!(payload["data"]["embed_state"], "unavailable");
        assert_eq!(payload["data"]["rerank_state"], "unavailable");
        handle.shutdown();
    }

    #[test]
    fn embedded_http_daemon_handles_signed_add_query_feedback_and_rejects_unsigned() {
        let tmp = TempDir::new().unwrap();
        let roots = DiscoveryRoots::for_tests(tmp.path(), tmp.path().join("data"));
        let mgr = Arc::new(RagManager::new(roots.clone()).unwrap());
        let mut s = mgr.get_settings().unwrap();
        s.local_port = 0; // ephemeral port
        mgr.update_settings(s).unwrap();
        mgr.create_library("Tips Test", LibraryType::Tips, "", None, Some("antigravity"))
            .unwrap();

        let mut handle = start_embedded_daemon(mgr.clone()).unwrap();
        let ep = handle.status.local_endpoint.clone().unwrap();

        // Unsigned request must be rejected with 401
        let agent = ureq::Agent::new_with_config(
            ureq::Agent::config_builder()
                .http_status_as_error(false)
                .build(),
        );
        let unauth = agent.get(&format!("{ep}/v1/rag/libraries")).call().unwrap();
        assert_eq!(unauth.status().as_u16(), 401);

        // Signed CLI client routes through running daemon
        let client = RagCliClient::new(CliClientConfig {
            roots: roots.clone(),
            platform: "antigravity".into(),
            endpoint: Some(ep),
            key_file: None,
        });
        let added = client
            .add_memory(&AddMemoryRequest {
                lib_type: Some(LibraryType::Tips),
                library_id: None,
                content: "服务器 mrapple IP 为 192.168.0.126".into(),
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
            })
            .unwrap();
        let mem_id = added["memory"]["id"].as_i64().unwrap();

        let qres = client
            .query(&RagQueryRequest {
                lib_type: Some(LibraryType::Tips),
                library_id: None,
                query: "192.168.0.126".into(),
                mode: QueryMode::Hybrid,
                top_k: 5,
                include_associations: true,
                rerank: RerankMode::Auto,
                sort_by: SortBy::Score,
                sort_order: SortOrder::Desc,
                hard_match: None,
                filters: QueryFilters::default(),
                compact: true,
            })
            .unwrap();
        assert_eq!(qres["hits"][0]["id"].as_i64(), Some(mem_id));

        let fb = client
            .feedback(Some(LibraryType::Tips), None, &[mem_id])
            .unwrap();
        assert_eq!(fb["recorded"].as_u64(), Some(1));

        // Audit logs recorded
        assert!(!mgr.list_audit_logs(20).unwrap().is_empty());
        handle.shutdown();
    }

    #[test]
    fn cli_client_falls_back_locally_when_daemon_not_running() {
        let tmp = TempDir::new().unwrap();
        let roots = DiscoveryRoots::for_tests(tmp.path(), tmp.path().join("data"));
        let mgr = get_or_init_manager(&roots).unwrap();
        mgr.create_library("Notes Test", LibraryType::Notes, "", None, Some("codex"))
            .unwrap();

        let client = RagCliClient::new(CliClientConfig {
            roots,
            platform: "codex".into(),
            endpoint: None,
            key_file: None,
        });
        let added = client
            .add_memory(&AddMemoryRequest {
                lib_type: Some(LibraryType::Notes),
                library_id: None,
                content: "用户偏好简洁中文汇报".into(),
                external_key: None,
                subject: "user".into(),
                fact_key: "pref:comm:style".into(),
                scope: "global".into(),
                entities: Vec::new(),
                tags: vec!["preference".into()],
                effective_at: None,
                verified_at: None,
                weight: 1.0,
                on_conflict: ConflictAction::Auto,
            })
            .unwrap();
        assert!(added["memory"]["id"].as_i64().is_some());
        let libs = client.libraries().unwrap();
        assert_eq!(libs["libraries"].as_array().unwrap().len(), 1);
    }

    #[test]
    fn embedded_http_daemon_handles_async_multi_library_batch_ingest_immediately() {
        let tmp = TempDir::new().unwrap();
        let roots = DiscoveryRoots::for_tests(tmp.path(), tmp.path().join("data"));
        let mgr = Arc::new(RagManager::new(roots.clone()).unwrap());
        let mut s = mgr.get_settings().unwrap();
        s.local_port = 0;
        mgr.update_settings(s).unwrap();
        mgr.create_library("Tips Async", LibraryType::Tips, "", None, Some("antigravity"))
            .unwrap();
        mgr.create_library("Notes Async", LibraryType::Notes, "", None, Some("antigravity"))
            .unwrap();

        let mut handle = start_embedded_daemon(mgr.clone()).unwrap();
        let ep = handle.status.local_endpoint.clone().unwrap();

        let client = RagCliClient::new(CliClientConfig {
            roots: roots.clone(),
            platform: "antigravity".into(),
            endpoint: Some(ep),
            key_file: None,
        });

        let ack = client
            .ingest(&BatchIngestRequest {
                default_lib_type: Some(LibraryType::Tips),
                default_library_id: None,
                sync: false,
                items: vec![
                    IngestNodeItem {
                        lib_type: Some(LibraryType::Tips),
                        library_id: None,
                        content: "服务器 mrapple 位于 192.168.0.126，配 V100 显卡".into(),
                        external_key: None,
                        subject: "mrapple".into(),
                        fact_key: "infra:ssh:mrapple".into(),
                        scope: "env:lan".into(),
                        entities: vec!["192.168.0.126".into()],
                        tags: vec!["ssh".into(), "gpu".into()],
                        effective_at: None,
                        verified_at: None,
                        weight: 1.2,
                        on_conflict: ConflictAction::Auto,
                    },
                    IngestNodeItem {
                        lib_type: Some(LibraryType::Tips),
                        library_id: None,
                        content: "服务器 mrapple 位于 192.168.0.126，配 V100 显卡".into(),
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
                    IngestNodeItem {
                        lib_type: Some(LibraryType::Notes),
                        library_id: None,
                        content: "用户偏好液态玻璃折射界面与简洁中文回报".into(),
                        external_key: None,
                        subject: "user".into(),
                        fact_key: "pref:ui:style".into(),
                        scope: "global".into(),
                        entities: Vec::new(),
                        tags: vec!["ui".into(), "preference".into()],
                        effective_at: None,
                        verified_at: None,
                        weight: 1.5,
                        on_conflict: ConflictAction::Auto,
                    },
                ],
            })
            .unwrap();

        assert_eq!(ack["status"].as_str(), Some("accepted"));
        assert_eq!(ack["queued_count"].as_u64(), Some(3));
        let job_id = ack["job_id"].as_str().unwrap().to_string();

        // Poll async job until completed
        let mut final_st = Value::Null;
        for _ in 0..80 {
            let st = client.ingest_status(&job_id).unwrap();
            if st["state"].as_str() == Some("completed") {
                final_st = st;
                break;
            }
            std::thread::sleep(Duration::from_millis(25));
        }
        assert_eq!(final_st["state"].as_str(), Some("completed"));
        assert_eq!(final_st["inserted"].as_u64(), Some(2));
        assert_eq!(final_st["skipped"].as_u64(), Some(1));
        assert_eq!(final_st["failed"].as_u64(), Some(0));

        // Verify both libraries are immediately searchable
        let q_tips = client
            .query(&RagQueryRequest {
                lib_type: Some(LibraryType::Tips),
                library_id: None,
                query: "192.168.0.126".into(),
                mode: QueryMode::Hybrid,
                top_k: 5,
                include_associations: false,
                rerank: RerankMode::Off,
                sort_by: SortBy::Score,
                sort_order: SortOrder::Desc,
                hard_match: None,
                filters: QueryFilters::default(),
                compact: true,
            })
            .unwrap();
        assert_eq!(q_tips["hits"].as_array().unwrap().len(), 1);

        let q_notes = client
            .query(&RagQueryRequest {
                lib_type: Some(LibraryType::Notes),
                library_id: None,
                query: "液态玻璃".into(),
                mode: QueryMode::Hybrid,
                top_k: 5,
                include_associations: false,
                rerank: RerankMode::Off,
                sort_by: SortBy::Score,
                sort_order: SortOrder::Desc,
                hard_match: None,
                filters: QueryFilters::default(),
                compact: true,
            })
            .unwrap();
        assert_eq!(q_notes["hits"].as_array().unwrap().len(), 1);

        handle.shutdown();
    }

    #[test]
    fn p0_owner_lock_prevents_dual_listeners_and_preserves_discovery() {
        let tmp = TempDir::new().unwrap();
        let roots = DiscoveryRoots::for_tests(tmp.path(), tmp.path().join("data"));
        let mgr = Arc::new(RagManager::new(roots.clone()).unwrap());
        let mut s = mgr.get_settings().unwrap();
        s.local_port = 0;
        mgr.update_settings(s).unwrap();

        let mut h1 = start_embedded_daemon_with_role(mgr.clone(), DaemonRole::GuiResident, None).unwrap();
        let id1 = h1.status.instance_id.clone().unwrap();
        let ep1 = h1.status.local_endpoint.clone().unwrap();
        assert!(RootFileLock::is_locked(&roots, RootLockKind::Owner));

        // Second start on same canonical root must attach to h1 without overwriting discovery
        let h2 = start_embedded_daemon_with_role(mgr.clone(), DaemonRole::CliEphemeral, Some(60)).unwrap();
        assert_eq!(h2.status.instance_id.as_deref(), Some(id1.as_str()));
        assert_eq!(h2.status.local_endpoint.as_deref(), Some(ep1.as_str()));
        drop(h2);

        // Dropping non-owning handle must NOT remove discovery or release owner lock
        let disc = read_runtime_file(&roots.rag_runtime_file()).unwrap();
        assert_eq!(disc.instance_id, id1);
        assert!(probe_running_daemon(&roots).is_some());

        h1.shutdown();
        assert!(!roots.rag_runtime_file().exists());
        assert!(!RootFileLock::is_locked(&roots, RootLockKind::Owner));
    }

    #[test]
    fn p0_ordinary_registry_open_preserves_creating_library_and_atomic_commit() {
        let tmp = TempDir::new().unwrap();
        let roots = DiscoveryRoots::for_tests(tmp.path(), tmp.path().join("data"));
        let reg1 = RegistryDb::open_and_recover(&roots).unwrap();
        let now = Utc::now().timestamp();
        let creating = reg1
            .create_library_begin("tips_creating_test", "Creating Lib", LibraryType::Tips, "", now)
            .unwrap();
        let db_path = roots.rag_dir().join(&creating.db_rel_path);
        super::super::db::LibraryDb::open(&db_path).unwrap();

        // Ordinary open MUST NOT run crash recovery or delete the creating library
        let reg2 = RegistryDb::open(&roots).unwrap();
        let still_there = reg2.get_library("tips_creating_test").unwrap().unwrap();
        assert_eq!(still_there.lifecycle_state, LifecycleState::Creating);
        assert!(db_path.is_file());

        // Atomic ready + bindings commit
        let binding = LibraryBindingInfo {
            id: 0,
            library_id: "tips_creating_test".into(),
            lib_type: LibraryType::Tips,
            platform_id: "codex".into(),
            is_allowed: true,
            is_active: true,
            perm_mask: PermMask(PRESET_FULL_AGENT),
            updated_at: now,
        };
        reg1.commit_library_ready_with_bindings("tips_creating_test", LibraryType::Tips, &[binding], now)
            .unwrap();
        let committed = reg2.get_library("tips_creating_test").unwrap().unwrap();
        assert_eq!(committed.lifecycle_state, LifecycleState::Ready);
        assert_eq!(committed.bindings.len(), 1);
        assert!(committed.bindings[0].is_active);
    }

    #[test]
    fn p0_ingest_job_store_never_evicts_live_jobs_and_persists_status_across_restart() {
        let mut store = IngestJobStore::new();
        let make = |id: &str, state: IngestJobState| IngestJobStatus {
            job_id: id.into(),
            state,
            queued_count: 1,
            inserted: 0,
            skipped: 0,
            superseded: 0,
            merged: 0,
            failed: 0,
            ids: Vec::new(),
            by_library: BTreeMap::new(),
            created_at: 1,
            finished_at: None,
            duration_ms: None,
            error: None,
        };
        store.insert(make("live_queued", IngestJobState::Queued));
        store.insert(make("live_proc", IngestJobState::Processing));
        for i in 0..(INGEST_JOB_HISTORY_CAP + 20) {
            store.insert(make(&format!("done_{i}"), IngestJobState::Completed));
        }
        assert!(store.jobs.contains_key("live_queued"));
        assert!(store.jobs.contains_key("live_proc"));
        assert!(!store.jobs.contains_key("done_0"));
        assert!(store.jobs.contains_key(&format!("done_{}", INGEST_JOB_HISTORY_CAP + 19)));

        // Verify persisted status survives daemon restart
        let tmp = TempDir::new().unwrap();
        let roots = DiscoveryRoots::for_tests(tmp.path(), tmp.path().join("data"));
        let mgr1 = Arc::new(RagManager::new(roots.clone()).unwrap());
        let mut s = mgr1.get_settings().unwrap();
        s.local_port = 0;
        mgr1.update_settings(s).unwrap();
        mgr1.create_library("Tips Persist", LibraryType::Tips, "", None, Some("antigravity"))
            .unwrap();

        let mut h1 = start_embedded_daemon(mgr1).unwrap();
        let ep1 = h1.status.local_endpoint.clone().unwrap();
        let client1 = RagCliClient::new(CliClientConfig {
            roots: roots.clone(),
            platform: "antigravity".into(),
            endpoint: Some(ep1),
            key_file: None,
        });
        let ack = client1
            .ingest(&BatchIngestRequest {
                default_lib_type: Some(LibraryType::Tips),
                default_library_id: None,
                items: vec![IngestNodeItem {
                    lib_type: Some(LibraryType::Tips),
                    library_id: None,
                    content: "持久化异步任务状态测试节点".into(),
                    external_key: None,
                    subject: "test".into(),
                    fact_key: "test:persist".into(),
                    scope: "global".into(),
                    entities: vec![],
                    tags: vec![],
                    effective_at: None,
                    verified_at: None,
                    weight: 1.0,
                    on_conflict: ConflictAction::Auto,
                }],
                sync: false,
            })
            .unwrap();
        let job_id = ack["job_id"].as_str().unwrap().to_string();
        h1.shutdown(); // Must drain job and persist terminal status before returning

        // Start brand-new daemon #2 on same roots and query job status
        let mgr2 = Arc::new(RagManager::new(roots.clone()).unwrap());
        let mut h2 = start_embedded_daemon(mgr2).unwrap();
        let ep2 = h2.status.local_endpoint.clone().unwrap();
        let client2 = RagCliClient::new(CliClientConfig {
            roots: roots.clone(),
            platform: "antigravity".into(),
            endpoint: Some(ep2),
            key_file: None,
        });
        let st = client2.ingest_status(&job_id).unwrap();
        assert_eq!(st["state"].as_str(), Some("completed"));
        assert_eq!(st["inserted"].as_u64(), Some(1));
        h2.shutdown();
    }

    #[test]
    fn p0_persisted_job_recovery_preserves_original_platform_and_idempotency() {
        let tmp = TempDir::new().unwrap();
        let roots = DiscoveryRoots::for_tests(tmp.path(), tmp.path().join("data"));
        let mgr = Arc::new(RagManager::new(roots.clone()).unwrap());
        let mut s = mgr.get_settings().unwrap();
        s.local_port = 0;
        mgr.update_settings(s).unwrap();
        let codex_lib = mgr
            .create_library(
                "Codex Only Tips",
                LibraryType::Tips,
                "",
                Some(vec!["codex".into()]),
                Some("codex"),
            )
            .unwrap();

        let job = PersistedIngestJob {
            job_id: "ing_recover_codex_01".into(),
            platform_id: "codex".into(),
            key_id: "key_codex_test".into(),
            groups: vec![PersistedIngestGroup {
                library_id: codex_lib.id.clone(),
                lib_type: LibraryType::Tips,
                items: vec![AddMemoryRequest {
                    lib_type: Some(LibraryType::Tips),
                    library_id: Some(codex_lib.id.clone()),
                    content: "Codex 专属构建路径为 C:\\work\\codex_app".into(),
                    external_key: None,
                    subject: "codex".into(),
                    fact_key: "proj:codex:path".into(),
                    scope: "global".into(),
                    entities: vec![],
                    tags: vec!["codex".into()],
                    effective_at: None,
                    verified_at: None,
                    weight: 1.0,
                    on_conflict: ConflictAction::Auto,
                }],
            }],
            created_at: Utc::now().timestamp(),
        };
        let job_path = spool_dir(&roots).join("ing_recover_codex_01.job.json");
        write_json_atomic(&job_path, &job).unwrap();

        let mut handle = start_embedded_daemon(mgr.clone()).unwrap();
        let mut final_st = None;
        for _ in 0..80 {
            if let Ok(Some(st)) = read_spool_ingest_status(&roots, "ing_recover_codex_01") {
                if is_terminal_ingest(st.state) {
                    final_st = Some(st);
                    break;
                }
            }
            std::thread::sleep(Duration::from_millis(25));
        }
        let st = final_st.expect("persisted job should recover to terminal state");
        assert_eq!(st.state, IngestJobState::Completed);
        assert_eq!(st.inserted, 1);
        assert!(!job_path.exists());

        let rt = mgr.get_runtime(&codex_lib.id).unwrap();
        let (rows, total) = rt
            .list_memories_agent(1, 10, false, SortBy::CreatedAt, SortOrder::Desc)
            .unwrap();
        assert_eq!(total, 1);
        let full = rt.get_memory(rows[0].id).unwrap().unwrap();
        assert_eq!(full.created_by_platform, "codex");

        // Idempotent replay with same client_op_id must not create a duplicate
        let replay = rt
            .batch_mutate(
                &BatchMutateRequest {
                    lib_type: Some(LibraryType::Tips),
                    library_id: Some(codex_lib.id.clone()),
                    client_op_id: format!("ing_recover_codex_01_{}", codex_lib.id),
                    atomic: false,
                    dry_run: false,
                    ops: vec![BatchMutateOp::Upsert(job.groups[0].items[0].clone())],
                },
                "codex",
                "key_codex_test",
            )
            .unwrap();
        assert!(replay.committed);
        assert_eq!(rt.stats().unwrap().active_memories, 1);
        handle.shutdown();
    }

    #[test]
    fn p0_idle_timeout_drains_and_cleans_discovery_and_exits() {
        let tmp = TempDir::new().unwrap();
        let roots = DiscoveryRoots::for_tests(tmp.path(), tmp.path().join("data"));
        let mgr = Arc::new(RagManager::new(roots.clone()).unwrap());
        let mut s = mgr.get_settings().unwrap();
        s.local_port = 0;
        mgr.update_settings(s).unwrap();

        let mut handle =
            start_embedded_daemon_with_role(mgr, DaemonRole::CliEphemeral, Some(1)).unwrap();
        assert!(roots.rag_runtime_file().is_file());
        assert!(RootFileLock::is_locked(&roots, RootLockKind::Owner));

        let mut exited = false;
        for _ in 0..80 {
            if !RootFileLock::is_locked(&roots, RootLockKind::Owner) {
                exited = true;
                break;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        assert!(exited, "cli_ephemeral daemon should exit after 1s idle timeout");
        assert!(!roots.rag_runtime_file().exists());
        handle.shutdown();
    }

    #[test]
    fn p1b_pre_dispatch_instance_mismatch_blocks_mutation_and_echoes_header() {
        let tmp = TempDir::new().unwrap();
        let roots = DiscoveryRoots::for_tests(tmp.path(), tmp.path().join("data"));
        let mgr = Arc::new(RagManager::new(roots.clone()).unwrap());
        let mut s = mgr.get_settings().unwrap();
        s.local_port = 0;
        mgr.update_settings(s).unwrap();
        let lib = mgr
            .create_library("Tips Mismatch", LibraryType::Tips, "", None, Some("antigravity"))
            .unwrap();
        let key = ensure_local_cli_key_lightweight(&roots, "antigravity").unwrap();

        let mut handle = start_embedded_daemon_with_role(mgr.clone(), DaemonRole::CliManual, None).unwrap();
        let ep = handle.status.local_endpoint.clone().unwrap();
        let actual_id = handle.status.instance_id.clone().unwrap();

        let body = serde_json::to_vec(&AddMemoryRequest {
            lib_type: Some(LibraryType::Tips),
            library_id: None,
            content: "这条写入必须被错误 instance_id 拦截".into(),
            external_key: None,
            subject: "test".into(),
            fact_key: "test:blocked".into(),
            scope: "global".into(),
            entities: vec![],
            tags: vec![],
            effective_at: None,
            verified_at: None,
            weight: 1.0,
            on_conflict: ConflictAction::Auto,
        })
        .unwrap();
        let ts = Utc::now().timestamp();
        let nonce = Uuid::new_v4().simple().to_string();
        let signed = sign_request(
            &key.key_id,
            &key.pkcs8_b64,
            "POST",
            "/v1/rag/memories",
            "antigravity",
            ts,
            &nonce,
            &body,
        )
        .unwrap();

        let agent = ureq::Agent::new_with_config(
            ureq::Agent::config_builder()
                .proxy(None)
                .http_status_as_error(false)
                .build(),
        );
        let resp = agent
            .post(&format!("{ep}/v1/rag/memories"))
            .header("Content-Type", "application/json")
            .header("Authorization", &signed.authorization)
            .header("X-AM-Platform", &signed.platform)
            .header("X-AM-Timestamp", &signed.timestamp)
            .header("X-AM-Nonce", &signed.nonce)
            .header(INSTANCE_ID_HEADER, "rag_wrong_instance")
            .send(&body)
            .unwrap();
        assert_eq!(resp.status().as_u16(), 409);
        assert_eq!(
            resp.headers()
                .get(INSTANCE_ID_HEADER)
                .and_then(|v| v.to_str().ok()),
            Some(actual_id.as_str())
        );
        let payload: Value = serde_json::from_str(&resp.into_body().read_to_string().unwrap()).unwrap();
        assert_eq!(payload["error"]["code"].as_str(), Some("INSTANCE_MISMATCH"));
        assert_eq!(mgr.get_runtime(&lib.id).unwrap().stats().unwrap().active_memories, 0);

        // Also verify CliManual rejects handoff with 409 HANDOFF_REJECTED
        let handoff = agent
            .post(&format!("{ep}{HANDOFF_PATH}"))
            .header(INSTANCE_ID_HEADER, &actual_id)
            .header(CONTROL_TOKEN_HEADER, "invalid")
            .send(&[] as &[u8])
            .unwrap();
        assert_eq!(handoff.status().as_u16(), 409);
        let hp: Value = serde_json::from_str(&handoff.into_body().read_to_string().unwrap()).unwrap();
        assert_eq!(hp["error"]["code"].as_str(), Some("HANDOFF_REJECTED"));

        handle.shutdown();
    }

    #[test]
    fn p1b_gui_handoff_transfers_authority_from_cli_ephemeral_and_preserves_jobs() {
        let tmp = TempDir::new().unwrap();
        let roots = DiscoveryRoots::for_tests(tmp.path(), tmp.path().join("data"));
        let mgr_eph = Arc::new(RagManager::new(roots.clone()).unwrap());
        let mut s = mgr_eph.get_settings().unwrap();
        s.local_port = 0;
        mgr_eph.update_settings(s).unwrap();
        mgr_eph
            .create_library("Tips Handoff", LibraryType::Tips, "", None, Some("antigravity"))
            .unwrap();

        let mut eph =
            start_embedded_daemon_with_role(mgr_eph, DaemonRole::CliEphemeral, Some(600)).unwrap();
        let eph_id = eph.status.instance_id.clone().unwrap();
        let eph_ep = eph.status.local_endpoint.clone().unwrap();

        // Reject invalid control token with 401
        let agent = ureq::Agent::new_with_config(
            ureq::Agent::config_builder()
                .proxy(None)
                .http_status_as_error(false)
                .build(),
        );
        let bad_tok = agent
            .post(&format!("{eph_ep}{HANDOFF_PATH}"))
            .header(INSTANCE_ID_HEADER, &eph_id)
            .header(CONTROL_TOKEN_HEADER, "wrong_token")
            .send(&[] as &[u8])
            .unwrap();
        assert_eq!(bad_tok.status().as_u16(), 401);

        // Submit async ingest via direct loopback client (zero /v1/health probe!)
        let client = RagCliClient::new(CliClientConfig {
            roots: roots.clone(),
            platform: "antigravity".into(),
            endpoint: None,
            key_file: None,
        });
        let ack = client
            .ingest(&BatchIngestRequest {
                default_lib_type: Some(LibraryType::Tips),
                default_library_id: None,
                items: vec![IngestNodeItem {
                    lib_type: Some(LibraryType::Tips),
                    library_id: None,
                    content: "交接测试事实：NAS 位于 192.168.0.200".into(),
                    external_key: None,
                    subject: "nas".into(),
                    fact_key: "infra:nas:handoff".into(),
                    scope: "global".into(),
                    entities: vec!["192.168.0.200".into()],
                    tags: vec!["nas".into()],
                    effective_at: None,
                    verified_at: None,
                    weight: 1.0,
                    on_conflict: ConflictAction::Auto,
                }],
                sync: false,
            })
            .unwrap();
        let job_id = ack["job_id"].as_str().unwrap().to_string();

        // GUI takes over authority from cli_ephemeral!
        let gui_status = ensure_embedded_daemon_running(&roots).unwrap();
        let gui_id = gui_status.instance_id.clone().unwrap();
        assert_ne!(gui_id, eph_id);

        let disc = read_runtime_file(&roots.rag_runtime_file()).unwrap();
        assert_eq!(disc.role, DaemonRole::GuiResident);
        assert_eq!(disc.instance_id, gui_id);

        // Persisted job status & ingested record must both be visible through the new GUI daemon!
        let st = client.ingest_status(&job_id).unwrap();
        assert_eq!(st["state"].as_str(), Some("completed"));
        assert_eq!(st["inserted"].as_u64(), Some(1));

        let q = client
            .query(&RagQueryRequest {
                lib_type: Some(LibraryType::Tips),
                library_id: None,
                query: "192.168.0.200".into(),
                mode: QueryMode::Hybrid,
                top_k: 5,
                include_associations: false,
                rerank: RerankMode::Off,
                sort_by: SortBy::Score,
                sort_order: SortOrder::Desc,
                hard_match: None,
                filters: QueryFilters::default(),
                compact: true,
            })
            .unwrap();
        assert_eq!(q["hits"].as_array().unwrap().len(), 1);

        // Clean up global embedded daemon & ephemeral thread handle
        shutdown_all_embedded_daemons();
        eph.shutdown();
    }
}

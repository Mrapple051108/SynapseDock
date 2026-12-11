use std::collections::HashMap;
use std::fs::{self, File, OpenOptions, TryLockError};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use crate::config::DiscoveryRoots;
use crate::error::{CoreError, Result};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RootLockKind {
    Startup,
    Owner,
}

type ProcessLocks = Mutex<HashMap<PathBuf, Arc<Mutex<bool>>>>;
static PROCESS_LOCKS: OnceLock<ProcessLocks> = OnceLock::new();

struct InProcessGuard(Arc<Mutex<bool>>);

impl Drop for InProcessGuard {
    fn drop(&mut self) {
        *self.0.lock().unwrap_or_else(|e| e.into_inner()) = false;
    }
}

pub struct RootFileLock {
    file: File,
    _process_guard: InProcessGuard,
}

impl RootFileLock {
    pub fn try_acquire(roots: &DiscoveryRoots, kind: RootLockKind) -> Result<Option<Self>> {
        let dir = roots.rag_dir();
        fs::create_dir_all(&dir)?;
        let path = fs::canonicalize(dir)?.join(match kind {
            RootLockKind::Startup => "rag_startup.lock",
            RootLockKind::Owner => "rag_owner.lock",
        });
        let state = PROCESS_LOCKS
            .get_or_init(|| Mutex::new(HashMap::new()))
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .entry(path.clone())
            .or_default()
            .clone();
        {
            let mut held = state.lock().unwrap_or_else(|e| e.into_inner());
            if *held {
                return Ok(None);
            }
            *held = true;
        }
        let process_guard = InProcessGuard(state);
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(path)?;
        match file.try_lock() {
            Ok(()) => Ok(Some(Self { file, _process_guard: process_guard })),
            Err(TryLockError::WouldBlock) => Ok(None),
            Err(TryLockError::Error(err)) => Err(err.into()),
        }
    }

    pub fn acquire_timeout(
        roots: &DiscoveryRoots,
        kind: RootLockKind,
        timeout: Duration,
    ) -> Result<Option<Self>> {
        let started = Instant::now();
        loop {
            if let Some(lock) = Self::try_acquire(roots, kind)? {
                return Ok(Some(lock));
            }
            let remaining = timeout.saturating_sub(started.elapsed());
            if remaining.is_zero() {
                return Ok(None);
            }
            std::thread::sleep(remaining.min(Duration::from_millis(15)));
        }
    }

    pub fn is_locked(roots: &DiscoveryRoots, kind: RootLockKind) -> bool {
        !matches!(Self::try_acquire(roots, kind), Ok(Some(_)))
    }

    pub(super) fn acquire_startup(roots: &DiscoveryRoots) -> Result<Self> {
        Self::acquire_timeout(roots, RootLockKind::Startup, Duration::from_secs(10))?
            .ok_or_else(|| CoreError::new("STARTUP_LOCK_HELD", "RAG startup lock is held"))
    }
}

impl Drop for RootFileLock {
    fn drop(&mut self) {
        let _ = self.file.unlock();
        // Fields drop in order, closing the handle before releasing the process guard.
    }
}

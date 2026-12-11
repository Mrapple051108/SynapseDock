const REGISTRY_SCHEMA: &str = r#"
CREATE TABLE IF NOT EXISTS libraries (
    id              TEXT PRIMARY KEY,
    name            TEXT NOT NULL,
    lib_type        TEXT NOT NULL CHECK (lib_type IN ('tips', 'notes')),
    description     TEXT NOT NULL DEFAULT '',
    lifecycle_state TEXT NOT NULL DEFAULT 'creating'
                    CHECK (lifecycle_state IN ('creating', 'ready', 'deleting')),
    db_rel_path     TEXT NOT NULL,
    scoring_json    TEXT NOT NULL DEFAULT '{}',
    created_at      INTEGER NOT NULL,
    updated_at      INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS library_bindings (
    id              INTEGER PRIMARY KEY AUTOINCREMENT,
    library_id      TEXT NOT NULL REFERENCES libraries(id) ON DELETE CASCADE,
    lib_type        TEXT NOT NULL CHECK (lib_type IN ('tips', 'notes')),
    platform_id     TEXT NOT NULL,
    is_allowed      INTEGER NOT NULL DEFAULT 1 CHECK (is_allowed IN (0, 1)),
    is_active       INTEGER NOT NULL DEFAULT 0 CHECK (is_active IN (0, 1)),
    perm_mask       INTEGER NOT NULL DEFAULT 1,
    updated_at      INTEGER NOT NULL,
    UNIQUE(library_id, platform_id)
);

CREATE UNIQUE INDEX IF NOT EXISTS uq_active_lib_per_platform_type
    ON library_bindings(platform_id, lib_type)
    WHERE is_active = 1;

CREATE TABLE IF NOT EXISTS auth_keys (
    key_id              TEXT PRIMARY KEY,
    label               TEXT NOT NULL,
    key_mode            TEXT NOT NULL CHECK (key_mode IN ('per_platform', 'shared')),
    public_key_b64      TEXT NOT NULL,
    allowed_platforms   TEXT NOT NULL,
    max_perm_mask       INTEGER NOT NULL,
    allow_lan           INTEGER NOT NULL DEFAULT 0 CHECK (allow_lan IN (0, 1)),
    created_at          INTEGER NOT NULL,
    expires_at          INTEGER,
    revoked_at          INTEGER
);

CREATE TABLE IF NOT EXISTS auth_nonces (
    key_id      TEXT NOT NULL,
    nonce       TEXT NOT NULL,
    expires_at  INTEGER NOT NULL,
    PRIMARY KEY (key_id, nonce)
);
CREATE INDEX IF NOT EXISTS idx_auth_nonces_exp ON auth_nonces(expires_at);

CREATE TABLE IF NOT EXISTS rag_settings (
    k   TEXT PRIMARY KEY,
    v   TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS audit_logs (
    id               INTEGER PRIMARY KEY AUTOINCREMENT,
    ts               INTEGER NOT NULL,
    key_id           TEXT,
    claimed_platform TEXT NOT NULL,
    remote_ip        TEXT NOT NULL,
    library_id       TEXT,
    action           TEXT NOT NULL,
    status_code      INTEGER NOT NULL,
    error_code       TEXT,
    latency_ms       INTEGER NOT NULL,
    detail_json      TEXT
);
CREATE INDEX IF NOT EXISTS idx_audit_ts ON audit_logs(ts DESC);
"#;

const LIBRARY_SCHEMA: &str = r#"
CREATE TABLE IF NOT EXISTS memories (
    id                  INTEGER PRIMARY KEY AUTOINCREMENT,
    external_key        TEXT,
    content             TEXT NOT NULL,
    subject             TEXT NOT NULL DEFAULT '',
    fact_key            TEXT NOT NULL DEFAULT '',
    scope               TEXT NOT NULL DEFAULT 'global',
    entities_json       TEXT NOT NULL DEFAULT '[]',
    tags_json           TEXT NOT NULL DEFAULT '[]',
    created_by_platform TEXT NOT NULL DEFAULT 'unknown',
    created_by_key_id   TEXT NOT NULL DEFAULT '',
    updated_by_platform TEXT NOT NULL DEFAULT 'unknown',
    updated_by_key_id   TEXT NOT NULL DEFAULT '',
    status              TEXT NOT NULL DEFAULT 'active'
                        CHECK (status IN ('active', 'superseded', 'archived', 'deleted')),
    supersedes_id       INTEGER REFERENCES memories(id),
    weight              REAL NOT NULL DEFAULT 1.0,
    recall_count        INTEGER NOT NULL DEFAULT 0,
    hit_count           INTEGER NOT NULL DEFAULT 0,
    decayed_recall      REAL NOT NULL DEFAULT 0.0,
    decayed_hit         REAL NOT NULL DEFAULT 0.0,
    last_hit_at         INTEGER,
    effective_at        INTEGER NOT NULL,
    verified_at         INTEGER NOT NULL,
    created_at          INTEGER NOT NULL,
    updated_at          INTEGER NOT NULL,
    archived_at         INTEGER,
    content_hash        TEXT NOT NULL,
    cluster_id          INTEGER,
    embed_space         TEXT NOT NULL DEFAULT '',
    vec                 BLOB
);

CREATE TABLE IF NOT EXISTS memory_revisions (
    rev_id              INTEGER PRIMARY KEY AUTOINCREMENT,
    mem_id              INTEGER NOT NULL REFERENCES memories(id) ON DELETE CASCADE,
    rev_no              INTEGER NOT NULL,
    prev_content        TEXT NOT NULL,
    new_content         TEXT NOT NULL,
    prev_meta_json      TEXT NOT NULL DEFAULT '{}',
    new_meta_json       TEXT NOT NULL DEFAULT '{}',
    editor_platform     TEXT NOT NULL,
    editor_key_id       TEXT NOT NULL DEFAULT '',
    change_type         TEXT NOT NULL CHECK (change_type IN ('edit', 'merge', 'supersede', 'gui_edit', 'batch_update')),
    change_note         TEXT NOT NULL DEFAULT '',
    edited_at           INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_revisions_mem ON memory_revisions(mem_id, rev_no DESC);

CREATE UNIQUE INDEX IF NOT EXISTS uq_mem_active_hash
    ON memories(content_hash) WHERE archived_at IS NULL AND status = 'active';
CREATE UNIQUE INDEX IF NOT EXISTS uq_mem_external_key
    ON memories(external_key) WHERE external_key IS NOT NULL;
CREATE INDEX IF NOT EXISTS idx_mem_active_fact_key
    ON memories(fact_key, id) WHERE archived_at IS NULL AND fact_key <> '';
CREATE INDEX IF NOT EXISTS idx_mem_active_verified
    ON memories(verified_at DESC, id DESC) WHERE archived_at IS NULL;
CREATE INDEX IF NOT EXISTS idx_mem_active_effective
    ON memories(effective_at DESC, id DESC) WHERE archived_at IS NULL;
CREATE INDEX IF NOT EXISTS idx_mem_cluster
    ON memories(cluster_id) WHERE archived_at IS NULL;
CREATE INDEX IF NOT EXISTS idx_mem_supersedes ON memories(supersedes_id);
CREATE INDEX IF NOT EXISTS idx_mem_status_updated
    ON memories(status, updated_at DESC, id DESC);
CREATE INDEX IF NOT EXISTS idx_mem_status_created
    ON memories(status, created_at DESC, id DESC);

CREATE TABLE IF NOT EXISTS clusters (
    id          INTEGER PRIMARY KEY,
    centroid    BLOB NOT NULL,
    size        INTEGER NOT NULL DEFAULT 0,
    label       TEXT NOT NULL DEFAULT '',
    updated_at  INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS edges (
    src         INTEGER NOT NULL REFERENCES memories(id) ON DELETE CASCADE,
    dst         INTEGER NOT NULL REFERENCES memories(id) ON DELETE CASCADE,
    edge_type   TEXT NOT NULL DEFAULT 'semantic'
                CHECK (edge_type IN ('semantic', 'same_entity', 'next_step', 'same_context')),
    sim         REAL NOT NULL,
    PRIMARY KEY (src, dst, edge_type)
);
CREATE INDEX IF NOT EXISTS idx_edges_dst ON edges(dst);

CREATE TABLE IF NOT EXISTS terms (
    term_id     INTEGER PRIMARY KEY AUTOINCREMENT,
    term        TEXT NOT NULL UNIQUE,
    df          INTEGER NOT NULL DEFAULT 0
);
CREATE TABLE IF NOT EXISTS postings (
    term_id     INTEGER NOT NULL REFERENCES terms(term_id) ON DELETE CASCADE,
    mem_id      INTEGER NOT NULL REFERENCES memories(id) ON DELETE CASCADE,
    tf          INTEGER NOT NULL,
    PRIMARY KEY (term_id, mem_id)
) WITHOUT ROWID;
CREATE INDEX IF NOT EXISTS idx_postings_mem ON postings(mem_id);

CREATE TABLE IF NOT EXISTS docstats (
    mem_id      INTEGER PRIMARY KEY REFERENCES memories(id) ON DELETE CASCADE,
    doc_len     INTEGER NOT NULL
) WITHOUT ROWID;

CREATE TABLE IF NOT EXISTS batch_ops (
    client_op_id TEXT NOT NULL,
    caller_id    TEXT NOT NULL,
    payload_hash TEXT NOT NULL,
    result_json  TEXT NOT NULL,
    created_at   INTEGER NOT NULL,
    PRIMARY KEY (client_op_id, caller_id)
);

CREATE TABLE IF NOT EXISTS meta (
    k   TEXT PRIMARY KEY,
    v   TEXT NOT NULL
);
"#;

use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use rusqlite::{
    Connection, OptionalExtension, Params, Row, Transaction, TransactionBehavior, params,
    types::Type,
};
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

use crate::config::DiscoveryRoots;
use crate::error::{CoreError, Result};

use super::simd::Row512;
use super::types::{
    AuditLogItem, AuthKeyInfo, EdgeType, KeyMode, LibraryBindingInfo, LibraryInfo, LibraryType,
    LifecycleState, MemoryRecord, MemoryRevision, MemoryStatus, PermMask, RevisionChangeType,
    ScoringConfig, SortBy, SortOrder,
};

impl From<rusqlite::Error> for CoreError {
    fn from(error: rusqlite::Error) -> Self {
        Self::new("SQLITE_ERROR", error.to_string())
    }
}

pub fn open_wal_db(path: &Path) -> Result<Connection> {
    let conn = Connection::open(path)?;
    conn.busy_timeout(Duration::from_millis(4000))?;
    let mode: String = conn.pragma_update_and_check(None, "journal_mode", "WAL", |row| row.get(0))?;
    if !mode.eq_ignore_ascii_case("wal") {
        return Err(CoreError::internal(format!("SQLite journal mode is {mode} for {path:?}")));
    }
    conn.pragma_update(None, "synchronous", "NORMAL")?;
    conn.pragma_update(None, "foreign_keys", true)?;
    let _ = conn.pragma_update(None, "cache_size", -16000i64);
    let _ = conn.pragma_update(None, "temp_store", "MEMORY");
    Ok(conn)
}

fn immediate(conn: &Connection) -> Result<Transaction<'_>> {
    Ok(Transaction::new_unchecked(conn, TransactionBehavior::Immediate)?)
}

fn query_all<T>(
    conn: &Connection,
    sql: &str,
    params: impl Params,
    map: impl FnMut(&Row<'_>) -> rusqlite::Result<T>,
) -> Result<Vec<T>> {
    let mut stmt = conn.prepare_cached(sql)?;
    Ok(stmt.query_map(params, map)?.collect::<rusqlite::Result<_>>()?)
}

fn decode_json<T: DeserializeOwned>(value: &str, column: usize) -> rusqlite::Result<T> {
    serde_json::from_str(value).map_err(|err| {
        rusqlite::Error::FromSqlConversionFailure(column, Type::Text, Box::new(err))
    })
}

fn read_json<T: DeserializeOwned>(row: &Row<'_>, column: usize) -> rusqlite::Result<T> {
    decode_json(row.get_ref(column)?.as_str()?, column)
}

fn read_optional_json<T: DeserializeOwned>(row: &Row<'_>, column: usize) -> rusqlite::Result<Option<T>> {
    row.get::<_, Option<String>>(column)?
        .map(|value| decode_json(&value, column))
        .transpose()
}

fn read_enum<T: DeserializeOwned>(row: &Row<'_>, column: usize) -> rusqlite::Result<T> {
    // The SQL CHECK constraints and the wire format share the same enum names.
    read_enum_value(row.get_ref(column)?.as_str()?, column)
}

fn read_enum_value<T: DeserializeOwned>(value: &str, column: usize) -> rusqlite::Result<T> {
    use serde::de::value::{Error, StrDeserializer};
    T::deserialize(StrDeserializer::<Error>::new(value)).map_err(|err| {
        rusqlite::Error::FromSqlConversionFailure(column, Type::Text, Box::new(err))
    })
}

fn library_rel_path(id: &str) -> Result<String> {
    if id.is_empty()
        || !id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    {
        return Err(CoreError::invalid_input(format!("Invalid library id: {id}")));
    }
    Ok(format!("libraries/{id}.sqlite"))
}

fn remove_if_present(path: &Path) -> Result<()> {
    match fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(err) => Err(err.into()),
    }
}

const LIBRARY_COLUMNS: &str =
    "l.id, l.name, l.lib_type, l.description, l.lifecycle_state, l.db_rel_path,
     l.scoring_json, l.created_at, l.updated_at";
const BINDING_COLUMNS: &str =
    "id, library_id, lib_type, platform_id, is_allowed, is_active, perm_mask, updated_at";
const AUTH_KEY_COLUMNS: &str =
    "key_id, label, key_mode, public_key_b64, allowed_platforms, max_perm_mask, allow_lan,
     created_at, expires_at, revoked_at";

pub struct RegistryDb {
    conn: Connection,
    rag_dir: PathBuf,
}

impl RegistryDb {
    pub fn open(roots: &DiscoveryRoots) -> Result<Self> {
        fs::create_dir_all(roots.rag_libraries_dir())?;
        let conn = open_wal_db(&roots.rag_registry_file())?;
        conn.execute_batch(REGISTRY_SCHEMA)?;
        Ok(Self { conn, rag_dir: roots.rag_dir() })
    }

    pub fn open_and_recover(roots: &DiscoveryRoots) -> Result<Self> {
        let _startup = super::locks::RootFileLock::acquire_startup(roots)?;
        let db = Self::open(roots)?;
        db.recover_incomplete_libraries()?;
        Ok(db)
    }

    /// Lightweight read-only registry open for thin CLI fast paths (zero DDL, zero write locks).
    pub fn open_readonly(roots: &DiscoveryRoots) -> Result<Option<Self>> {
        let path = roots.rag_registry_file();
        if !path.is_file() {
            return Ok(None);
        }
        let flags = rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY
            | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX;
        let conn = Connection::open_with_flags(&path, flags)?;
        conn.busy_timeout(Duration::from_millis(2000))?;
        let _ = conn.pragma_update(None, "query_only", true);
        Ok(Some(Self { conn, rag_dir: roots.rag_dir() }))
    }

    /// Run at engine startup while holding the engine's process lock.
    pub fn recover_incomplete_libraries(&self) -> Result<()> {
        let tx = immediate(&self.conn)?;
        let incomplete = query_all(
            &tx,
            "SELECT id, db_rel_path FROM libraries WHERE lifecycle_state IN ('creating','deleting')",
            [],
            |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)),
        )?;
        for (id, rel_path) in incomplete {
            if rel_path != library_rel_path(&id)? {
                return Err(CoreError::internal(format!("Invalid database path for library {id}")));
            }
            let db_path = self.rag_dir.join(rel_path);
            for suffix in ["", "-wal", "-shm", "-journal"] {
                let mut filename = OsString::from(db_path.as_os_str());
                filename.push(suffix);
                remove_if_present(Path::new(&filename))?;
            }
            tx.execute("DELETE FROM libraries WHERE id = ?1", [&id])?;
        }
        tx.commit()?;
        Ok(())
    }

    pub fn create_library_begin(
        &self,
        id: &str,
        name: &str,
        lib_type: LibraryType,
        description: &str,
        now: i64,
    ) -> Result<LibraryInfo> {
        let db_rel_path = library_rel_path(id)?;
        self.conn.execute(
            "INSERT INTO libraries (id, name, lib_type, description, db_rel_path, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?6)",
            params![id, name, lib_type.as_str(), description, db_rel_path, now],
        )?;
        Ok(LibraryInfo {
            id: id.into(),
            name: name.into(),
            lib_type,
            description: description.into(),
            lifecycle_state: LifecycleState::Creating,
            db_rel_path,
            scoring: ScoringConfig::default_for(lib_type),
            created_at: now,
            updated_at: now,
            record_count: 0,
            cluster_count: 0,
            bindings: Vec::new(),
        })
    }

    /// Call after the library database has been initialized.
    pub fn mark_library_ready(&self, id: &str, now: i64) -> Result<()> {
        let changed = self.conn.execute(
            "UPDATE libraries SET lifecycle_state = 'ready', updated_at = ?2
             WHERE id = ?1 AND lifecycle_state = 'creating'",
            params![id, now],
        )?;
        if changed == 0 {
            match self.get_library(id)? {
                Some(library) if library.lifecycle_state == LifecycleState::Ready => {}
                Some(_) => return Err(CoreError::invalid_input(format!("Library {id} is being deleted"))),
                None => return Err(CoreError::not_found(format!("Library {id}"))),
            }
        }
        Ok(())
    }

    pub fn commit_library_ready_with_bindings(
        &self,
        id: &str,
        lib_type: LibraryType,
        bindings: &[LibraryBindingInfo],
        now: i64,
    ) -> Result<()> {
        let tx = immediate(&self.conn)?;
        if binding_target(&tx, id, lib_type)? == LifecycleState::Deleting {
            return Err(CoreError::invalid_input(format!("Library {id} is being deleted")));
        }
        tx.execute(
            "UPDATE libraries SET lifecycle_state = 'ready', updated_at = ?2 WHERE id = ?1",
            params![id, now],
        )?;
        for binding in bindings {
            if binding.library_id != id || binding.lib_type != lib_type {
                return Err(CoreError::invalid_input("Binding does not target the library being committed"));
            }
            if binding.is_active {
                validate_activation(LifecycleState::Ready, binding.is_allowed)?;
                deactivate_siblings(&tx, &binding.platform_id, lib_type, id, now)?;
            }
            upsert_binding_row(&tx, binding)?;
        }
        tx.commit()?;
        Ok(())
    }

    pub fn list_libraries(&self) -> Result<Vec<LibraryInfo>> {
        let tx = self.conn.unchecked_transaction()?;
        let mut libraries = query_all(
            &tx,
            &format!("SELECT {LIBRARY_COLUMNS} FROM libraries l WHERE l.lifecycle_state = 'ready'
                      ORDER BY l.created_at, l.id"),
            [],
            read_library,
        )?;
        let bindings = query_all(
            &tx,
            &format!("SELECT {BINDING_COLUMNS} FROM library_bindings ORDER BY platform_id"),
            [],
            read_binding,
        )?;
        let mut by_library = BTreeMap::<String, Vec<LibraryBindingInfo>>::new();
        for binding in bindings {
            by_library.entry(binding.library_id.clone()).or_default().push(binding);
        }
        for library in &mut libraries {
            library.bindings = by_library.remove(&library.id).unwrap_or_default();
        }
        tx.commit()?;
        Ok(libraries)
    }

    pub fn get_library(&self, id: &str) -> Result<Option<LibraryInfo>> {
        let tx = self.conn.unchecked_transaction()?;
        let mut library = tx.query_row(
            &format!("SELECT {LIBRARY_COLUMNS} FROM libraries l WHERE l.id = ?1"),
            [id],
            read_library,
        ).optional()?;
        if let Some(library) = &mut library {
            library.bindings = query_bindings(&tx, id)?;
        }
        tx.commit()?;
        Ok(library)
    }

    pub fn update_library_meta(
        &self,
        id: &str,
        name: Option<&str>,
        description: Option<&str>,
        now: i64,
    ) -> Result<()> {
        let changed = self.conn.execute(
            "UPDATE libraries
             SET name = COALESCE(?2, name), description = COALESCE(?3, description), updated_at = ?4
             WHERE id = ?1 AND lifecycle_state = 'ready'",
            params![id, name, description, now],
        )?;
        require_changed(changed, "Ready library", id)
    }

    pub fn update_library_scoring(&self, id: &str, scoring: &ScoringConfig, now: i64) -> Result<()> {
        let changed = self.conn.execute(
            "UPDATE libraries SET scoring_json = ?2, updated_at = ?3
             WHERE id = ?1 AND lifecycle_state = 'ready'",
            params![id, serde_json::to_string(scoring)?, now],
        )?;
        require_changed(changed, "Ready library", id)
    }

    pub fn delete_library_begin(&self, id: &str, now: i64) -> Result<()> {
        let tx = immediate(&self.conn)?;
        let changed = tx.execute(
            "UPDATE libraries SET lifecycle_state = 'deleting', updated_at = ?2
             WHERE id = ?1 AND lifecycle_state = 'ready'",
            params![id, now],
        )?;
        if changed == 0 {
            let state = tx.query_row(
                "SELECT lifecycle_state FROM libraries WHERE id = ?1", [id],
                |row| read_enum::<LifecycleState>(row, 0),
            ).optional()?;
            if state != Some(LifecycleState::Deleting) {
                return require_changed(changed, "Ready library", id);
            }
        } else {
            tx.execute(
                "UPDATE library_bindings SET is_allowed = 0, is_active = 0, updated_at = ?2
                 WHERE library_id = ?1",
                params![id, now],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    /// Call after the library files have been removed or moved.
    pub fn finalize_library_delete(&self, id: &str) -> Result<()> {
        let tx = immediate(&self.conn)?;
        let changed = tx.execute(
            "DELETE FROM libraries WHERE id = ?1 AND lifecycle_state = 'deleting'", [id],
        )?;
        if changed == 0 && tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM libraries WHERE id = ?1)", [id], |row| row.get(0),
        )? {
            return Err(CoreError::invalid_input(format!("Library {id} is not being deleted")));
        }
        tx.commit()?;
        Ok(())
    }

    pub fn upsert_binding(&self, binding: &LibraryBindingInfo) -> Result<()> {
        let tx = immediate(&self.conn)?;
        let state = binding_target(&tx, &binding.library_id, binding.lib_type)?;
        if state == LifecycleState::Deleting {
            return Err(CoreError::invalid_input("Library is being deleted"));
        }
        if binding.is_active {
            validate_activation(state, binding.is_allowed)?;
            deactivate_siblings(
                &tx, &binding.platform_id, binding.lib_type, &binding.library_id, binding.updated_at,
            )?;
        }
        upsert_binding_row(&tx, binding)?;
        tx.commit()?;
        Ok(())
    }

    pub fn set_platform_active_library(
        &self,
        platform_id: &str,
        lib_type: LibraryType,
        library_id: &str,
        active: bool,
    ) -> Result<()> {
        let tx = immediate(&self.conn)?;
        let state = binding_target(&tx, library_id, lib_type)?;
        let now = chrono::Utc::now().timestamp();
        if active {
            let allowed = tx.query_row(
                "SELECT is_allowed FROM library_bindings WHERE library_id = ?1 AND platform_id = ?2",
                params![library_id, platform_id], |row| row.get(0),
            ).optional()?.unwrap_or(true);
            validate_activation(state, allowed)?;
            deactivate_siblings(&tx, platform_id, lib_type, library_id, now)?;
            tx.execute(
                "INSERT INTO library_bindings (library_id, lib_type, platform_id, is_active, updated_at)
                 VALUES (?1, ?2, ?3, 1, ?4)
                 ON CONFLICT(library_id, platform_id) DO UPDATE SET is_active = 1, updated_at = ?4",
                params![library_id, lib_type.as_str(), platform_id, now],
            )?;
        } else {
            tx.execute(
                "UPDATE library_bindings SET is_active = 0, updated_at = ?3
                 WHERE library_id = ?1 AND platform_id = ?2 AND is_active = 1",
                params![library_id, platform_id, now],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    pub fn get_active_library_for(&self, platform_id: &str, lib_type: LibraryType) -> Result<Option<LibraryInfo>> {
        let tx = self.conn.unchecked_transaction()?;
        let mut library = tx.query_row(
            &format!("SELECT {LIBRARY_COLUMNS} FROM libraries l JOIN library_bindings b ON b.library_id = l.id
                      WHERE b.platform_id = ?1 AND b.lib_type = ?2 AND b.is_active = 1
                        AND b.is_allowed = 1 AND l.lifecycle_state = 'ready' AND l.lib_type = b.lib_type"),
            params![platform_id, lib_type.as_str()],
            read_library,
        ).optional()?;
        if let Some(library) = &mut library {
            library.bindings = query_bindings(&tx, &library.id)?;
        }
        tx.commit()?;
        Ok(library)
    }

    pub fn list_bindings_for_library(&self, library_id: &str) -> Result<Vec<LibraryBindingInfo>> {
        query_bindings(&self.conn, library_id)
    }

    pub fn get_binding(&self, library_id: &str, platform_id: &str) -> Result<Option<LibraryBindingInfo>> {
        Ok(self.conn.query_row(
            &format!("SELECT {BINDING_COLUMNS} FROM library_bindings WHERE library_id = ?1 AND platform_id = ?2"),
            params![library_id, platform_id],
            read_binding,
        ).optional()?)
    }

    pub fn insert_auth_key(&self, key: &AuthKeyInfo) -> Result<()> {
        let key_mode = match key.key_mode {
            KeyMode::PerPlatform => "per_platform",
            KeyMode::Shared => "shared",
        };
        self.conn.execute(
            "INSERT INTO auth_keys
                (key_id, label, key_mode, public_key_b64, allowed_platforms, max_perm_mask,
                 allow_lan, created_at, expires_at, revoked_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
            params![
                key.key_id, key.label, key_mode, key.public_key_b64,
                serde_json::to_string(&key.allowed_platforms)?, key.max_perm_mask.bits() as i64,
                key.allow_lan, key.created_at, key.expires_at, key.revoked_at,
            ],
        )?;
        Ok(())
    }

    pub fn list_auth_keys(&self) -> Result<Vec<AuthKeyInfo>> {
        query_all(
            &self.conn,
            &format!("SELECT {AUTH_KEY_COLUMNS} FROM auth_keys ORDER BY created_at DESC, key_id"),
            [],
            read_auth_key,
        )
    }

    pub fn get_auth_key(&self, key_id: &str) -> Result<Option<AuthKeyInfo>> {
        Ok(self.conn.query_row(
            &format!("SELECT {AUTH_KEY_COLUMNS} FROM auth_keys WHERE key_id = ?1"),
            [key_id], read_auth_key,
        ).optional()?)
    }

    pub fn revoke_auth_key(&self, key_id: &str, now: i64) -> Result<()> {
        let changed = self.conn.execute(
            "UPDATE auth_keys SET revoked_at = COALESCE(revoked_at, ?2) WHERE key_id = ?1",
            params![key_id, now],
        )?;
        require_changed(changed, "Auth key", key_id)
    }

    pub fn try_register_nonce(&self, key_id: &str, nonce: &str, expires_at: i64, now: i64) -> Result<bool> {
        if expires_at <= now {
            return Ok(false);
        }
        let tx = immediate(&self.conn)?;
        // The expiry index bounds cleanup to expired entries. Both changes commit together.
        tx.execute("DELETE FROM auth_nonces WHERE expires_at <= ?1", [now])?;
        let inserted = tx.execute(
            "INSERT INTO auth_nonces (key_id, nonce, expires_at) VALUES (?1, ?2, ?3)
             ON CONFLICT(key_id, nonce) DO NOTHING",
            params![key_id, nonce, expires_at],
        )?;
        tx.commit()?;
        Ok(inserted == 1)
    }

    /// Group-commit durable nonce registration without inline expiry deletion.
    /// Ensures crash-safe replay protection (synchronous=FULL on WAL) while amortizing fsync across batches.
    pub fn try_register_nonces_batch(&self, items: &[(String, String, i64)], now: i64) -> Result<Vec<bool>> {
        if items.is_empty() {
            return Ok(Vec::new());
        }
        let _ = self.conn.pragma_update(None, "synchronous", "FULL");
        let tx = immediate(&self.conn)?;
        let mut results = Vec::with_capacity(items.len());
        {
            let mut stmt = tx.prepare_cached(
                "INSERT INTO auth_nonces (key_id, nonce, expires_at) VALUES (?1, ?2, ?3)
                 ON CONFLICT(key_id, nonce) DO NOTHING",
            )?;
            for (key_id, nonce, expires_at) in items {
                if *expires_at <= now {
                    results.push(false);
                    continue;
                }
                let inserted = stmt.execute(params![key_id, nonce, *expires_at])?;
                results.push(inserted == 1);
            }
        }
        tx.commit()?;
        let _ = self.conn.pragma_update(None, "synchronous", "NORMAL");
        Ok(results)
    }

    pub fn purge_expired_nonces(&self, now: i64, limit: usize) -> Result<usize> {
        let tx = immediate(&self.conn)?;
        let removed = tx.execute(
            "DELETE FROM auth_nonces WHERE rowid IN (SELECT rowid FROM auth_nonces WHERE expires_at <= ?1 LIMIT ?2)",
            params![now, limit.max(1) as i64],
        )?;
        tx.commit()?;
        Ok(removed)
    }

    pub fn append_audit_logs_batch(&self, items: &[AuditLogItem]) -> Result<()> {
        if items.is_empty() {
            return Ok(());
        }
        let tx = immediate(&self.conn)?;
        {
            let mut stmt = tx.prepare_cached(
                "INSERT INTO audit_logs (ts, key_id, claimed_platform, remote_ip, library_id,
                                         action, status_code, error_code, latency_ms, detail_json)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
            )?;
            for item in items {
                let detail = item.detail.as_ref().map(serde_json::to_string).transpose()?;
                stmt.execute(params![
                    item.ts,
                    item.key_id,
                    item.claimed_platform,
                    item.remote_ip,
                    item.library_id,
                    item.action,
                    item.status_code,
                    item.error_code,
                    item.latency_ms as i64,
                    detail,
                ])?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    pub fn get_setting(&self, key: &str) -> Result<Option<String>> {
        Ok(self.conn.query_row(
            "SELECT v FROM rag_settings WHERE k = ?1", [key], |row| row.get(0),
        ).optional()?)
    }

    pub fn set_setting(&self, key: &str, value: &str) -> Result<()> {
        self.conn.execute(
            "INSERT INTO rag_settings (k, v) VALUES (?1, ?2) ON CONFLICT(k) DO UPDATE SET v = excluded.v",
            params![key, value],
        )?;
        Ok(())
    }

    pub fn get_all_settings(&self) -> Result<BTreeMap<String, String>> {
        let rows = query_all(&self.conn, "SELECT k, v FROM rag_settings", [], |row| {
            Ok((row.get(0)?, row.get(1)?))
        })?;
        Ok(rows.into_iter().collect())
    }

    pub fn append_audit_log(&self, item: &AuditLogItem) -> Result<i64> {
        let detail = item.detail.as_ref().map(serde_json::to_string).transpose()?;
        Ok(self.conn.query_row(
            "INSERT INTO audit_logs (ts, key_id, claimed_platform, remote_ip, library_id,
                                     action, status_code, error_code, latency_ms, detail_json)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10) RETURNING id",
            params![
                item.ts, item.key_id, item.claimed_platform, item.remote_ip, item.library_id,
                item.action, item.status_code, item.error_code, item.latency_ms as i64, detail,
            ],
            |row| row.get(0),
        )?)
    }

    pub fn list_audit_logs(&self, limit: usize) -> Result<Vec<AuditLogItem>> {
        query_all(
            &self.conn,
            "SELECT id, ts, key_id, claimed_platform, remote_ip, library_id, action, status_code,
                    error_code, latency_ms, detail_json
             FROM audit_logs ORDER BY ts DESC, id DESC LIMIT ?1",
            [limit as i64],
            |row| Ok(AuditLogItem {
                id: row.get(0)?, ts: row.get(1)?, key_id: row.get(2)?,
                claimed_platform: row.get(3)?, remote_ip: row.get(4)?, library_id: row.get(5)?,
                action: row.get(6)?, status_code: row.get(7)?, error_code: row.get(8)?,
                latency_ms: row.get::<_, i64>(9)?.max(0) as u64, detail: read_optional_json(row, 10)?,
            }),
        )
    }
}

fn upsert_binding_row(conn: &Connection, binding: &LibraryBindingInfo) -> Result<()> {
    conn.execute(
        "INSERT INTO library_bindings
            (library_id, lib_type, platform_id, is_allowed, is_active, perm_mask, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
         ON CONFLICT(library_id, platform_id) DO UPDATE SET
             is_allowed = excluded.is_allowed, is_active = excluded.is_active,
             perm_mask = excluded.perm_mask, updated_at = excluded.updated_at",
        params![
            binding.library_id, binding.lib_type.as_str(), binding.platform_id,
            binding.is_allowed, binding.is_active, binding.perm_mask.bits() as i64, binding.updated_at,
        ],
    )?;
    Ok(())
}

fn require_changed(count: usize, what: &str, id: impl std::fmt::Display) -> Result<()> {
    if count == 0 {
        return Err(CoreError::not_found(format!("{what} {id}")));
    }
    Ok(())
}

fn binding_target(conn: &Connection, library_id: &str, lib_type: LibraryType) -> Result<LifecycleState> {
    let (actual, state) = conn.query_row(
        "SELECT lib_type, lifecycle_state FROM libraries WHERE id = ?1",
        [library_id],
        |row| Ok((read_enum::<LibraryType>(row, 0)?, read_enum(row, 1)?)),
    ).optional()?.ok_or_else(|| CoreError::not_found(format!("Library {library_id}")))?;
    if actual != lib_type {
        return Err(CoreError::invalid_input("Binding type differs from library type"));
    }
    Ok(state)
}

fn validate_activation(state: LifecycleState, allowed: bool) -> Result<()> {
    if state != LifecycleState::Ready {
        return Err(CoreError::invalid_input("Library must be ready before activation"));
    }
    if !allowed {
        return Err(CoreError::new("FORBIDDEN_PLATFORM", "Platform is disallowed for this library"));
    }
    Ok(())
}

fn deactivate_siblings(
    conn: &Connection, platform_id: &str, lib_type: LibraryType, library_id: &str, now: i64,
) -> Result<()> {
    conn.execute(
        "UPDATE library_bindings SET is_active = 0, updated_at = ?4
         WHERE platform_id = ?1 AND lib_type = ?2 AND library_id <> ?3 AND is_active = 1",
        params![platform_id, lib_type.as_str(), library_id, now],
    )?;
    Ok(())
}

fn query_bindings(conn: &Connection, library_id: &str) -> Result<Vec<LibraryBindingInfo>> {
    query_all(
        conn,
        &format!("SELECT {BINDING_COLUMNS} FROM library_bindings WHERE library_id = ?1 ORDER BY platform_id"),
        [library_id],
        read_binding,
    )
}

fn read_library(row: &Row<'_>) -> rusqlite::Result<LibraryInfo> {
    let lib_type = read_enum(row, 2)?;
    let mut scoring = serde_json::to_value(ScoringConfig::default_for(lib_type)).expect("finite scoring defaults");
    let overrides: BTreeMap<String, Value> = read_json(row, 6)?;
    scoring.as_object_mut().expect("scoring object").extend(overrides);
    let scoring = serde_json::from_value(scoring).map_err(|err| {
        rusqlite::Error::FromSqlConversionFailure(6, Type::Text, Box::new(err))
    })?;
    Ok(LibraryInfo {
        id: row.get(0)?, name: row.get(1)?, lib_type, description: row.get(3)?,
        lifecycle_state: read_enum(row, 4)?, db_rel_path: row.get(5)?, scoring,
        created_at: row.get(7)?, updated_at: row.get(8)?, record_count: 0, cluster_count: 0,
        bindings: Vec::new(),
    })
}

fn read_binding(row: &Row<'_>) -> rusqlite::Result<LibraryBindingInfo> {
    Ok(LibraryBindingInfo {
        id: row.get(0)?, library_id: row.get(1)?, lib_type: read_enum(row, 2)?,
        platform_id: row.get(3)?, is_allowed: row.get(4)?, is_active: row.get(5)?,
        perm_mask: PermMask(row.get::<_, i64>(6)?.max(0) as u64), updated_at: row.get(7)?,
    })
}

fn read_auth_key(row: &Row<'_>) -> rusqlite::Result<AuthKeyInfo> {
    Ok(AuthKeyInfo {
        key_id: row.get(0)?, label: row.get(1)?, key_mode: read_enum(row, 2)?,
        public_key_b64: row.get(3)?, allowed_platforms: read_json(row, 4)?,
        max_perm_mask: PermMask(row.get::<_, i64>(5)?.max(0) as u64), allow_lan: row.get(6)?, created_at: row.get(7)?,
        expires_at: row.get(8)?, revoked_at: row.get(9)?,
    })
}


#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct LibraryStats {
    pub total_memories: usize,
    pub active_memories: usize,
    pub archived_memories: usize,
    pub cluster_count: usize,
    pub edge_count: usize,
    pub term_count: usize,
    pub avg_doc_len: f64,
    pub total_recalls: u64,
    pub total_hits: u64,
    pub embed_space: String,
    pub cluster_at: usize,
    pub seq: u64,
}

#[derive(Debug, Clone)]
pub struct SnapshotRow {
    pub record: MemoryRecord,
    pub vec: Option<Row512>,
}

pub struct NewMemoryParams<'a> {
    pub external_key: Option<&'a str>,
    pub content: &'a str,
    pub subject: &'a str,
    pub fact_key: &'a str,
    pub scope: &'a str,
    pub entities: &'a [String],
    pub tags: &'a [String],
    pub created_by_platform: &'a str,
    pub created_by_key_id: &'a str,
    pub weight: f64,
    pub effective_at: i64,
    pub verified_at: i64,
    pub now: i64,
    pub content_hash: &'a str,
    pub cluster_id: Option<u32>,
    pub embed_space: &'a str,
    pub vec: Option<&'a Row512>,
    pub terms: &'a [String],
    pub supersedes_id: Option<i64>,
}

pub struct UpdateMemoryParams<'a> {
    pub id: i64,
    pub content: &'a str,
    pub subject: &'a str,
    pub fact_key: &'a str,
    pub scope: &'a str,
    pub entities: &'a [String],
    pub tags: &'a [String],
    pub weight: f64,
    pub effective_at: i64,
    pub verified_at: i64,
    pub now: i64,
    pub editor_platform: &'a str,
    pub editor_key_id: &'a str,
    pub change_type: RevisionChangeType,
    pub change_note: &'a str,
    pub content_hash: &'a str,
    pub cluster_id: Option<u32>,
    pub embed_space: &'a str,
    pub vec: Option<&'a Row512>,
    pub terms: &'a [String],
}

#[derive(Debug, Clone, Default)]
pub struct PaginatedFilter {
    pub page: usize,
    pub page_size: usize,
    pub search: Option<String>,
    pub status: Option<MemoryStatus>,
    pub tag: Option<String>,
    pub platform: Option<String>,
    pub sort_by: SortBy,
    pub sort_order: SortOrder,
}

pub struct LibraryDb {
    conn: Connection,
}

const MEMORY_COLUMNS: &str = "id, external_key, content, subject, fact_key, scope, entities_json, tags_json, \
    created_by_platform, created_by_key_id, updated_by_platform, updated_by_key_id, \
    status, supersedes_id, weight, recall_count, hit_count, decayed_recall, decayed_hit, \
    last_hit_at, effective_at, verified_at, created_at, updated_at, archived_at, \
    content_hash, cluster_id, embed_space";

fn read_memory(row: &Row<'_>) -> rusqlite::Result<MemoryRecord> {
    let recall_count: u64 = row.get::<_, i64>(15)?.max(0) as u64;
    let hit_count: u64 = row.get::<_, i64>(16)?.max(0) as u64;
    let effectiveness_pct = if recall_count > 0 {
        Some(((hit_count as f64 / recall_count as f64) * 1000.0).round() / 10.0)
    } else {
        None
    };
    let cluster_id_i64: Option<i64> = row.get(26)?;
    Ok(MemoryRecord {
        id: row.get(0)?,
        external_key: row.get(1)?,
        content: row.get(2)?,
        subject: row.get(3)?,
        fact_key: row.get(4)?,
        scope: row.get(5)?,
        entities: read_json(row, 6)?,
        tags: read_json(row, 7)?,
        created_by_platform: row.get(8)?,
        created_by_key_id: row.get(9)?,
        updated_by_platform: row.get(10)?,
        updated_by_key_id: row.get(11)?,
        status: read_enum(row, 12)?,
        supersedes_id: row.get(13)?,
        weight: row.get(14)?,
        recall_count,
        hit_count,
        decayed_recall: row.get(17)?,
        decayed_hit: row.get(18)?,
        effectiveness_pct,
        last_hit_at: row.get(19)?,
        effective_at: row.get(20)?,
        verified_at: row.get(21)?,
        created_at: row.get(22)?,
        updated_at: row.get(23)?,
        archived_at: row.get(24)?,
        content_hash: row.get(25)?,
        cluster_id: cluster_id_i64.map(|v| v as u32),
        embed_space: row.get(27)?,
    })
}

fn read_revision(row: &Row<'_>) -> rusqlite::Result<MemoryRevision> {
    Ok(MemoryRevision {
        rev_id: row.get(0)?,
        mem_id: row.get(1)?,
        rev_no: row.get::<_, i64>(2)?.max(0) as u64,
        prev_content: row.get(3)?,
        new_content: row.get(4)?,
        prev_meta: read_json(row, 5)?,
        new_meta: read_json(row, 6)?,
        editor_platform: row.get(7)?,
        editor_key_id: row.get(8)?,
        change_type: read_enum(row, 9)?,
        change_note: row.get(10)?,
        edited_at: row.get(11)?,
    })
}

fn rev_change_type_str(ct: RevisionChangeType) -> &'static str {
    match ct {
        RevisionChangeType::Edit => "edit",
        RevisionChangeType::Merge => "merge",
        RevisionChangeType::Supersede => "supersede",
        RevisionChangeType::GuiEdit => "gui_edit",
        RevisionChangeType::BatchUpdate => "batch_update",
    }
}

fn memory_status_str(st: MemoryStatus) -> &'static str {
    match st {
        MemoryStatus::Active => "active",
        MemoryStatus::Superseded => "superseded",
        MemoryStatus::Archived => "archived",
        MemoryStatus::Deleted => "deleted",
    }
}

fn clear_terms_tx(tx: &Connection, mem_id: i64) -> Result<()> {
    let old_term_ids = query_all(
        tx,
        "SELECT term_id FROM postings WHERE mem_id = ?1",
        [mem_id],
        |r| r.get::<_, i64>(0),
    )?;
    tx.execute("DELETE FROM postings WHERE mem_id = ?1", [mem_id])?;
    tx.execute("DELETE FROM docstats WHERE mem_id = ?1", [mem_id])?;
    if !old_term_ids.is_empty() {
        let mut dec = tx.prepare_cached("UPDATE terms SET df = MAX(0, df - 1) WHERE term_id = ?1")?;
        for tid in old_term_ids {
            dec.execute([tid])?;
        }
    }
    Ok(())
}

fn write_terms_tx(tx: &Connection, mem_id: i64, terms: &[String]) -> Result<()> {
    let mut tf_map: BTreeMap<&str, i64> = BTreeMap::new();
    for t in terms {
        if !t.is_empty() {
            *tf_map.entry(t.as_str()).or_insert(0) += 1;
        }
    }
    tx.execute(
        "INSERT INTO docstats (mem_id, doc_len) VALUES (?1, ?2)
         ON CONFLICT(mem_id) DO UPDATE SET doc_len = excluded.doc_len",
        params![mem_id, terms.len() as i64],
    )?;
    let mut upsert_term = tx.prepare_cached(
        "INSERT INTO terms (term, df) VALUES (?1, 1)
         ON CONFLICT(term) DO UPDATE SET df = df + 1
         RETURNING term_id",
    )?;
    let mut insert_posting = tx.prepare_cached(
        "INSERT INTO postings (term_id, mem_id, tf) VALUES (?1, ?2, ?3)
         ON CONFLICT(term_id, mem_id) DO UPDATE SET tf = excluded.tf",
    )?;
    for (term, tf) in tf_map {
        let term_id: i64 = upsert_term.query_row([term], |r| r.get(0))?;
        insert_posting.execute(params![term_id, mem_id, tf])?;
    }
    Ok(())
}

fn bump_seq_tx(tx: &Connection) -> Result<u64> {
    let cur: u64 = tx
        .query_row("SELECT v FROM meta WHERE k = 'seq'", [], |r| r.get::<_, String>(0))
        .optional()?
        .and_then(|s| s.parse::<u64>().ok())
        .unwrap_or(0);
    let next = cur + 1;
    tx.execute(
        "INSERT INTO meta (k, v) VALUES ('seq', ?1) ON CONFLICT(k) DO UPDATE SET v = excluded.v",
        [next.to_string()],
    )?;
    Ok(next)
}

fn meta_snapshot_json(rec: &MemoryRecord) -> Value {
    json!({
        "subject": rec.subject,
        "fact_key": rec.fact_key,
        "scope": rec.scope,
        "entities": rec.entities,
        "tags": rec.tags,
        "weight": rec.weight,
        "effective_at": rec.effective_at,
        "verified_at": rec.verified_at,
    })
}

impl LibraryDb {
    pub fn open(path: &Path) -> Result<Self> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let conn = open_wal_db(path)?;
        conn.execute_batch(LIBRARY_SCHEMA)?;
        Ok(Self { conn })
    }

    pub(super) fn write_transaction<T>(&self, run: impl FnOnce(&Connection) -> Result<T>) -> Result<T> {
        if self.conn.is_autocommit() {
            let tx = immediate(&self.conn)?;
            let value = run(&tx)?;
            tx.commit()?;
            return Ok(value);
        }

        // Individual operations can fail inside a batch without leaving partial writes.
        self.conn.execute_batch("SAVEPOINT library_write")?;
        let result = run(&self.conn);
        if result.is_err() {
            self.conn.execute_batch("ROLLBACK TO library_write")?;
        }
        self.conn.execute_batch("RELEASE library_write")?;
        result
    }

    pub(super) fn set_foreign_keys(&self, enabled: bool) -> Result<()> {
        self.conn.pragma_update(None, "foreign_keys", enabled)?;
        Ok(())
    }

    pub(super) fn store_embedding(&self, id: i64, space: &str, vector: &Row512) -> Result<()> {
        self.conn.execute(
            "UPDATE memories SET embed_space = ?2, vec = ?3 WHERE id = ?1",
            params![id, space, vector.to_le_bytes().as_slice()],
        )?;
        Ok(())
    }

    pub fn get_meta(&self, key: &str) -> Result<Option<String>> {
        Ok(self
            .conn
            .query_row("SELECT v FROM meta WHERE k = ?1", [key], |r| r.get(0))
            .optional()?)
    }

    pub fn set_meta(&self, key: &str, value: &str) -> Result<()> {
        self.conn.execute(
            "INSERT INTO meta (k, v) VALUES (?1, ?2) ON CONFLICT(k) DO UPDATE SET v = excluded.v",
            params![key, value],
        )?;
        Ok(())
    }

    pub fn next_seq(&self) -> Result<u64> {
        let tx = immediate(&self.conn)?;
        let next = bump_seq_tx(&tx)?;
        tx.commit()?;
        Ok(next)
    }

    pub fn insert_memory(&self, p: &NewMemoryParams<'_>) -> Result<MemoryRecord> {
        let entities_json = serde_json::to_string(p.entities)?;
        let tags_json = serde_json::to_string(p.tags)?;
        let vec_bytes = p.vec.map(|v| v.to_le_bytes().to_vec());
        self.write_transaction(|tx| {
        let id: i64 = tx.query_row(
            "INSERT INTO memories (
                external_key, content, subject, fact_key, scope, entities_json, tags_json,
                created_by_platform, created_by_key_id, updated_by_platform, updated_by_key_id,
                status, supersedes_id, weight, effective_at, verified_at, created_at, updated_at,
                archived_at, content_hash, cluster_id, embed_space, vec
             ) VALUES (
                ?1, ?2, ?3, ?4, ?5, ?6, ?7,
                ?8, ?9, ?8, ?9,
                'active', ?10, ?11, ?12, ?13, ?14, ?14,
                NULL, ?15, ?16, ?17, ?18
             ) RETURNING id",
            params![
                p.external_key,
                p.content,
                p.subject,
                p.fact_key,
                p.scope,
                entities_json,
                tags_json,
                p.created_by_platform,
                p.created_by_key_id,
                p.supersedes_id,
                p.weight.clamp(0.0, 2.0),
                p.effective_at,
                p.verified_at,
                p.now,
                p.content_hash,
                p.cluster_id.map(|c| c as i64),
                p.embed_space,
                vec_bytes,
            ],
            |r| r.get(0),
        )?;
        write_terms_tx(tx, id, p.terms)?;
        bump_seq_tx(tx)?;
        let rec = tx.query_row(
            &format!("SELECT {MEMORY_COLUMNS} FROM memories WHERE id = ?1"),
            [id],
            read_memory,
        )?;
        Ok(rec)
        })
    }

    pub fn update_memory_with_revision(
        &self,
        p: &UpdateMemoryParams<'_>,
    ) -> Result<(MemoryRecord, MemoryRevision)> {
        self.write_transaction(|tx| {
        let prev: MemoryRecord = tx
            .query_row(
                &format!("SELECT {MEMORY_COLUMNS} FROM memories WHERE id = ?1"),
                [p.id],
                read_memory,
            )
            .optional()?
            .ok_or_else(|| CoreError::not_found(format!("Memory {}", p.id)))?;

        let prev_meta = meta_snapshot_json(&prev);
        let new_meta = json!({
            "subject": p.subject,
            "fact_key": p.fact_key,
            "scope": p.scope,
            "entities": p.entities,
            "tags": p.tags,
            "weight": p.weight.clamp(0.0, 2.0),
            "effective_at": p.effective_at,
            "verified_at": p.verified_at,
        });
        let next_rev_no: i64 = tx.query_row(
            "SELECT COALESCE(MAX(rev_no), 0) + 1 FROM memory_revisions WHERE mem_id = ?1",
            [p.id],
            |r| r.get(0),
        )?;

        let rev_id: i64 = tx.query_row(
            "INSERT INTO memory_revisions (
                mem_id, rev_no, prev_content, new_content, prev_meta_json, new_meta_json,
                editor_platform, editor_key_id, change_type, change_note, edited_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11) RETURNING rev_id",
            params![
                p.id,
                next_rev_no,
                prev.content,
                p.content,
                serde_json::to_string(&prev_meta)?,
                serde_json::to_string(&new_meta)?,
                p.editor_platform,
                p.editor_key_id,
                rev_change_type_str(p.change_type),
                p.change_note,
                p.now,
            ],
            |r| r.get(0),
        )?;

        let entities_json = serde_json::to_string(p.entities)?;
        let tags_json = serde_json::to_string(p.tags)?;
        let vec_bytes = p.vec.map(|v| v.to_le_bytes().to_vec());

        tx.execute(
            "UPDATE memories SET
                content = ?2, subject = ?3, fact_key = ?4, scope = ?5,
                entities_json = ?6, tags_json = ?7, weight = ?8,
                effective_at = ?9, verified_at = ?10, updated_at = ?11,
                updated_by_platform = ?12, updated_by_key_id = ?13,
                content_hash = ?14, cluster_id = ?15, embed_space = ?16, vec = ?17
             WHERE id = ?1",
            params![
                p.id,
                p.content,
                p.subject,
                p.fact_key,
                p.scope,
                entities_json,
                tags_json,
                p.weight.clamp(0.0, 2.0),
                p.effective_at,
                p.verified_at,
                p.now,
                p.editor_platform,
                p.editor_key_id,
                p.content_hash,
                p.cluster_id.map(|c| c as i64),
                p.embed_space,
                vec_bytes,
            ],
        )?;

        clear_terms_tx(tx, p.id)?;
        write_terms_tx(tx, p.id, p.terms)?;
        bump_seq_tx(tx)?;

        let updated = tx.query_row(
            &format!("SELECT {MEMORY_COLUMNS} FROM memories WHERE id = ?1"),
            [p.id],
            read_memory,
        )?;
        let revision = tx.query_row(
            "SELECT rev_id, mem_id, rev_no, prev_content, new_content, prev_meta_json, new_meta_json,
                    editor_platform, editor_key_id, change_type, change_note, edited_at
             FROM memory_revisions WHERE rev_id = ?1",
            [rev_id],
            read_revision,
        )?;
        Ok((updated, revision))
        })
    }

    pub fn supersede_memory_tx(
        &self,
        old_id: i64,
        new_p: &NewMemoryParams<'_>,
        editor_platform: &str,
        editor_key_id: &str,
        note: &str,
    ) -> Result<(MemoryRecord, MemoryRevision)> {
        self.write_transaction(|tx| {
        let old: MemoryRecord = tx
            .query_row(
                &format!("SELECT {MEMORY_COLUMNS} FROM memories WHERE id = ?1"),
                [old_id],
                read_memory,
            )
            .optional()?
            .ok_or_else(|| CoreError::not_found(format!("Memory {old_id}")))?;

        // Archive old record first so active unique hash index won't collide
        tx.execute(
            "UPDATE memories SET status = 'superseded', archived_at = ?2, updated_at = ?2,
                updated_by_platform = ?3, updated_by_key_id = ?4,
                external_key = CASE WHEN external_key = ?5 THEN NULL ELSE external_key END
             WHERE id = ?1",
            params![old_id, new_p.now, editor_platform, editor_key_id, new_p.external_key],
        )?;
        clear_terms_tx(tx, old_id)?;

        let entities_json = serde_json::to_string(new_p.entities)?;
        let tags_json = serde_json::to_string(new_p.tags)?;
        let vec_bytes = new_p.vec.map(|v| v.to_le_bytes().to_vec());
        let new_id: i64 = tx.query_row(
            "INSERT INTO memories (
                external_key, content, subject, fact_key, scope, entities_json, tags_json,
                created_by_platform, created_by_key_id, updated_by_platform, updated_by_key_id,
                status, supersedes_id, weight, effective_at, verified_at, created_at, updated_at,
                archived_at, content_hash, cluster_id, embed_space, vec
             ) VALUES (
                ?1, ?2, ?3, ?4, ?5, ?6, ?7,
                ?8, ?9, ?8, ?9,
                'active', ?10, ?11, ?12, ?13, ?14, ?14,
                NULL, ?15, ?16, ?17, ?18
             ) RETURNING id",
            params![
                new_p.external_key,
                new_p.content,
                new_p.subject,
                new_p.fact_key,
                new_p.scope,
                entities_json,
                tags_json,
                new_p.created_by_platform,
                new_p.created_by_key_id,
                Some(old_id),
                new_p.weight.clamp(0.0, 2.0),
                new_p.effective_at,
                new_p.verified_at,
                new_p.now,
                new_p.content_hash,
                new_p.cluster_id.map(|c| c as i64),
                new_p.embed_space,
                vec_bytes,
            ],
            |r| r.get(0),
        )?;
        write_terms_tx(tx, new_id, new_p.terms)?;

        let prev_meta = meta_snapshot_json(&old);
        let new_meta = json!({
            "subject": new_p.subject,
            "fact_key": new_p.fact_key,
            "scope": new_p.scope,
            "entities": new_p.entities,
            "tags": new_p.tags,
            "weight": new_p.weight.clamp(0.0, 2.0),
            "supersedes_id": old_id,
        });
        let rev_id: i64 = tx.query_row(
            "INSERT INTO memory_revisions (
                mem_id, rev_no, prev_content, new_content, prev_meta_json, new_meta_json,
                editor_platform, editor_key_id, change_type, change_note, edited_at
             ) VALUES (?1, 1, ?2, ?3, ?4, ?5, ?6, ?7, 'supersede', ?8, ?9) RETURNING rev_id",
            params![
                new_id,
                old.content,
                new_p.content,
                serde_json::to_string(&prev_meta)?,
                serde_json::to_string(&new_meta)?,
                editor_platform,
                editor_key_id,
                note,
                new_p.now,
            ],
            |r| r.get(0),
        )?;
        bump_seq_tx(tx)?;

        let inserted = tx.query_row(
            &format!("SELECT {MEMORY_COLUMNS} FROM memories WHERE id = ?1"),
            [new_id],
            read_memory,
        )?;
        let revision = tx.query_row(
            "SELECT rev_id, mem_id, rev_no, prev_content, new_content, prev_meta_json, new_meta_json,
                    editor_platform, editor_key_id, change_type, change_note, edited_at
             FROM memory_revisions WHERE rev_id = ?1",
            [rev_id],
            read_revision,
        )?;
        Ok((inserted, revision))
        })
    }

    pub fn touch_verified_at(&self, id: i64, verified_at: i64) -> Result<()> {
        self.conn.execute(
            "UPDATE memories SET verified_at = MAX(verified_at, ?2) WHERE id = ?1",
            params![id, verified_at],
        )?;
        Ok(())
    }

    pub fn soft_delete_memory(&self, id: i64, now: i64) -> Result<()> {
        self.write_transaction(|tx| {
        let changed = tx.execute(
            "UPDATE memories SET status = 'deleted', archived_at = ?2, updated_at = ?2 WHERE id = ?1",
            params![id, now],
        )?;
        require_changed(changed, "Memory", id)?;
        clear_terms_tx(tx, id)?;
        bump_seq_tx(tx)?;
        Ok(())
        })
    }

    pub fn hard_delete_memory(&self, id: i64) -> Result<()> {
        self.write_transaction(|tx| {
        clear_terms_tx(tx, id)?;
        let changed = tx.execute("DELETE FROM memories WHERE id = ?1", [id])?;
        require_changed(changed, "Memory", id)?;
        bump_seq_tx(tx)?;
        Ok(())
        })
    }

    pub fn get_memory(&self, id: i64) -> Result<Option<MemoryRecord>> {
        Ok(self
            .conn
            .query_row(
                &format!("SELECT {MEMORY_COLUMNS} FROM memories WHERE id = ?1"),
                [id],
                read_memory,
            )
            .optional()?)
    }

    pub fn find_active_by_hash(&self, hash: &str) -> Result<Option<MemoryRecord>> {
        Ok(self
            .conn
            .query_row(
                &format!(
                    "SELECT {MEMORY_COLUMNS} FROM memories WHERE content_hash = ?1 AND archived_at IS NULL AND status = 'active' LIMIT 1"
                ),
                [hash],
                read_memory,
            )
            .optional()?)
    }

    pub fn find_active_by_external_key(&self, external_key: &str) -> Result<Option<MemoryRecord>> {
        Ok(self
            .conn
            .query_row(
                &format!(
                    "SELECT {MEMORY_COLUMNS} FROM memories WHERE external_key = ?1 AND archived_at IS NULL AND status = 'active' LIMIT 1"
                ),
                [external_key],
                read_memory,
            )
            .optional()?)
    }

    pub fn find_active_by_fact_key(&self, fact_key: &str) -> Result<Vec<MemoryRecord>> {
        if fact_key.trim().is_empty() {
            return Ok(Vec::new());
        }
        query_all(
            &self.conn,
            &format!(
                "SELECT {MEMORY_COLUMNS} FROM memories WHERE fact_key = ?1 AND archived_at IS NULL AND status = 'active' ORDER BY id DESC"
            ),
            [fact_key],
            read_memory,
        )
    }

    pub fn list_memories_paginated(&self, f: &PaginatedFilter) -> Result<(Vec<MemoryRecord>, usize)> {
        self.list_memories_paginated_with_known_total(f, None)
    }

    pub fn list_memories_paginated_with_known_total(
        &self,
        f: &PaginatedFilter,
        known_total: Option<usize>,
    ) -> Result<(Vec<MemoryRecord>, usize)> {
        let page = f.page.max(1);
        let page_size = f.page_size.clamp(1, 200);
        let offset = (page - 1) * page_size;

        let mut conds: Vec<String> = Vec::new();
        let mut vals: Vec<rusqlite::types::Value> = Vec::new();

        if let Some(st) = f.status {
            conds.push("status = ?".to_string());
            vals.push(rusqlite::types::Value::Text(memory_status_str(st).to_string()));
        } else {
            conds.push("status <> 'deleted'".to_string());
        }

        if let Some(ref q) = f.search {
            let trimmed = q.trim();
            if !trimmed.is_empty() {
                let pat = format!("%{trimmed}%");
                conds.push("(content LIKE ? OR subject LIKE ? OR fact_key LIKE ? OR tags_json LIKE ?)".to_string());
                vals.push(rusqlite::types::Value::Text(pat.clone()));
                vals.push(rusqlite::types::Value::Text(pat.clone()));
                vals.push(rusqlite::types::Value::Text(pat.clone()));
                vals.push(rusqlite::types::Value::Text(pat));
            }
        }
        if let Some(ref tag) = f.tag {
            let trimmed = tag.trim();
            if !trimmed.is_empty() {
                conds.push("tags_json LIKE ?".to_string());
                vals.push(rusqlite::types::Value::Text(format!("%\"{trimmed}\"%")));
            }
        }
        if let Some(ref plat) = f.platform {
            let trimmed = plat.trim();
            if !trimmed.is_empty() {
                conds.push("(created_by_platform = ? OR updated_by_platform = ?)".to_string());
                vals.push(rusqlite::types::Value::Text(trimmed.to_string()));
                vals.push(rusqlite::types::Value::Text(trimmed.to_string()));
            }
        }

        let where_sql = if conds.is_empty() {
            String::new()
        } else {
            format!("WHERE {}", conds.join(" AND "))
        };

        let dir = match f.sort_order {
            SortOrder::Asc => "ASC",
            SortOrder::Desc => "DESC",
        };
        let order_col = match f.sort_by {
            SortBy::Score | SortBy::UpdatedAt => "updated_at",
            SortBy::CreatedAt => "created_at",
            SortBy::VerifiedAt => "verified_at",
            SortBy::EffectiveAt => "effective_at",
            SortBy::HitCount => "hit_count",
            SortBy::HitRate => "((CAST(hit_count AS REAL) + 1.0) / (CAST(recall_count AS REAL) + 4.0))",
        };

        let total = if let Some(t) = known_total {
            t
        } else {
            let count_sql = format!("SELECT COUNT(*) FROM memories {where_sql}");
            let cnt: i64 = self.conn.query_row(
                &count_sql,
                rusqlite::params_from_iter(vals.iter()),
                |r| r.get(0),
            )?;
            cnt.max(0) as usize
        };

        let mut list_vals = vals;
        list_vals.push(rusqlite::types::Value::Integer(page_size as i64));
        list_vals.push(rusqlite::types::Value::Integer(offset as i64));
        let list_sql = format!(
            "SELECT {MEMORY_COLUMNS} FROM memories {where_sql} ORDER BY {order_col} {dir}, id DESC LIMIT ? OFFSET ?"
        );
        let mut stmt = self.conn.prepare_cached(&list_sql)?;
        let rows = stmt
            .query_map(rusqlite::params_from_iter(list_vals.iter()), read_memory)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok((rows, total))
    }

    pub fn list_revisions(&self, mem_id: i64) -> Result<Vec<MemoryRevision>> {
        query_all(
            &self.conn,
            "SELECT rev_id, mem_id, rev_no, prev_content, new_content, prev_meta_json, new_meta_json,
                    editor_platform, editor_key_id, change_type, change_note, edited_at
             FROM memory_revisions WHERE mem_id = ?1 ORDER BY rev_no DESC, rev_id DESC",
            [mem_id],
            read_revision,
        )
    }

    pub fn delete_revision(&self, rev_id: i64) -> Result<()> {
        let changed = self
            .conn
            .execute("DELETE FROM memory_revisions WHERE rev_id = ?1", [rev_id])?;
        require_changed(changed, "Revision", rev_id)
    }

    pub fn clear_revisions(&self, mem_id: i64) -> Result<usize> {
        Ok(self
            .conn
            .execute("DELETE FROM memory_revisions WHERE mem_id = ?1", [mem_id])?)
    }

    pub fn get_edges_for_mem(&self, mem_id: i64) -> Result<Vec<(i64, EdgeType, f32)>> {
        query_all(
            &self.conn,
            "SELECT dst, edge_type, sim FROM edges WHERE src = ?1 ORDER BY sim DESC",
            [mem_id],
            |r| Ok((r.get(0)?, read_enum(r, 1)?, r.get(2)?)),
        )
    }

    pub fn record_recalls(&self, ids: &[i64], now: i64) -> Result<()> {
        if ids.is_empty() {
            return Ok(());
        }
        let tx = immediate(&self.conn)?;
        {
            let mut sel = tx.prepare_cached(
                "SELECT decayed_recall, decayed_hit, last_hit_at, updated_at FROM memories WHERE id = ?1",
            )?;
            let mut upd = tx.prepare_cached(
                "UPDATE memories SET recall_count = recall_count + 1, decayed_recall = ?2, decayed_hit = ?3, last_hit_at = ?4 WHERE id = ?1",
            )?;
            let half_life_sec = 30.0 * 86400.0;
            let mut seen = BTreeSet::new();
            for &id in ids {
                if !seen.insert(id) {
                    continue;
                }
                if let Some((dr, dh, last_at, upd_at)) = sel
                    .query_row([id], |r| {
                        Ok((
                            r.get::<_, f64>(0)?,
                            r.get::<_, f64>(1)?,
                            r.get::<_, Option<i64>>(2)?,
                            r.get::<_, i64>(3)?,
                        ))
                    })
                    .optional()?
                {
                    let dt = (now - last_at.unwrap_or(upd_at)).max(0) as f64;
                    let decay = (0.5_f64).powf(dt / half_life_sec);
                    let next_dr = dr * decay + 1.0;
                    let next_dh = (dh * decay).min(next_dr);
                    upd.execute(params![id, next_dr, next_dh, now])?;
                }
            }
        }
        tx.commit()?;
        Ok(())
    }

    pub fn record_hits(&self, ids: &[i64], now: i64) -> Result<()> {
        if ids.is_empty() {
            return Ok(());
        }
        let tx = immediate(&self.conn)?;
        {
            let mut sel = tx.prepare_cached(
                "SELECT recall_count, hit_count, decayed_recall, decayed_hit, last_hit_at, updated_at FROM memories WHERE id = ?1",
            )?;
            let mut upd = tx.prepare_cached(
                "UPDATE memories SET recall_count = ?2, hit_count = ?3, decayed_recall = ?4, decayed_hit = ?5, last_hit_at = ?6 WHERE id = ?1",
            )?;
            let half_life_sec = 30.0 * 86400.0;
            let mut seen = BTreeSet::new();
            for &id in ids {
                if !seen.insert(id) {
                    continue;
                }
                if let Some((rc, hc, dr, dh, last_at, upd_at)) = sel
                    .query_row([id], |r| {
                        Ok((
                            r.get::<_, i64>(0)?.max(0) as u64,
                            r.get::<_, i64>(1)?.max(0) as u64,
                            r.get::<_, f64>(2)?,
                            r.get::<_, f64>(3)?,
                            r.get::<_, Option<i64>>(4)?,
                            r.get::<_, i64>(5)?,
                        ))
                    })
                    .optional()?
                {
                    let dt = (now - last_at.unwrap_or(upd_at)).max(0) as f64;
                    let decay = (0.5_f64).powf(dt / half_life_sec);
                    let next_hc = hc + 1;
                    let next_rc = rc.max(next_hc);
                    let next_dh = dh * decay + 1.0;
                    let next_dr = (dr * decay).max(next_dh);
                    upd.execute(params![id, next_rc as i64, next_hc as i64, next_dr, next_dh, now])?;
                }
            }
        }
        tx.commit()?;
        Ok(())
    }

    pub fn load_all_for_snapshot(&self, include_archived: bool) -> Result<Vec<SnapshotRow>> {
        let sql = if include_archived {
            format!("SELECT {MEMORY_COLUMNS}, vec FROM memories WHERE status <> 'deleted' ORDER BY id ASC")
        } else {
            format!("SELECT {MEMORY_COLUMNS}, vec FROM memories WHERE archived_at IS NULL AND status = 'active' ORDER BY id ASC")
        };
        query_all(&self.conn, &sql, [], |row| {
            let record = read_memory(row)?;
            let blob: Option<Vec<u8>> = row.get(28)?;
            let vec = blob.and_then(|b| Row512::from_le_bytes(&b));
            Ok(SnapshotRow { record, vec })
        })
    }

    pub fn load_clusters(&self) -> Result<Vec<(u32, Row512, u32, String)>> {
        query_all(
            &self.conn,
            "SELECT id, centroid, size, label FROM clusters ORDER BY id ASC",
            [],
            |row| {
                let id: i64 = row.get(0)?;
                let blob: Vec<u8> = row.get(1)?;
                let centroid = Row512::from_le_bytes(&blob).ok_or_else(|| {
                    rusqlite::Error::FromSqlConversionFailure(
                        1,
                        Type::Blob,
                        Box::new(std::io::Error::new(
                            std::io::ErrorKind::InvalidData,
                            "invalid centroid blob",
                        )),
                    )
                })?;
                let size: i64 = row.get(2)?;
                let label: String = row.get(3)?;
                Ok((id as u32, centroid, size.max(0) as u32, label))
            },
        )
    }

    pub fn load_all_edges(&self) -> Result<Vec<(i64, i64, EdgeType, f32)>> {
        query_all(
            &self.conn,
            "SELECT src, dst, edge_type, sim FROM edges ORDER BY src ASC, sim DESC",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, read_enum(r, 2)?, r.get(3)?)),
        )
    }

    pub fn replace_clusters_and_edges(
        &self,
        centers: &[(u32, Row512, u32, String)],
        mem_clusters: &[(i64, u32)],
        edges: &[(i64, i64, &str, f32)],
        now: i64,
    ) -> Result<()> {
        self.write_transaction(|tx| {
        tx.execute("DELETE FROM clusters", [])?;
        tx.execute("DELETE FROM edges WHERE edge_type = 'semantic'", [])?;
        {
            let mut ins_c = tx.prepare_cached(
                "INSERT INTO clusters (id, centroid, size, label, updated_at) VALUES (?1, ?2, ?3, ?4, ?5)",
            )?;
            for (cid, center, size, label) in centers {
                ins_c.execute(params![
                    *cid as i64,
                    center.to_le_bytes().as_slice(),
                    *size as i64,
                    label,
                    now
                ])?;
            }
        }
        {
            let mut upd_m = tx.prepare_cached("UPDATE memories SET cluster_id = ?2 WHERE id = ?1")?;
            for &(mid, cid) in mem_clusters {
                upd_m.execute(params![mid, cid as i64])?;
            }
        }
        // Drop secondary index before bulk edge insert and rebuild once after (atomic within WAL tx).
        if edges.len() >= 1000 {
            tx.execute("DROP INDEX IF EXISTS idx_edges_dst", [])?;
        }
        {
            let mut ins_e = tx.prepare(
                "INSERT OR IGNORE INTO edges (src, dst, edge_type, sim) VALUES (?1, ?2, ?3, ?4)",
            )?;
            for &(src, dst, etype, sim) in edges {
                ins_e.execute(params![src, dst, etype, sim])?;
            }
        }
        if edges.len() >= 1000 {
            tx.execute("CREATE INDEX IF NOT EXISTS idx_edges_dst ON edges(dst)", [])?;
        }
        tx.execute(
            "INSERT INTO meta (k, v) VALUES ('cluster_at', ?1) ON CONFLICT(k) DO UPDATE SET v = excluded.v",
            [mem_clusters.len().to_string()],
        )?;
        tx.execute(
            "INSERT INTO meta (k, v) VALUES ('k', ?1) ON CONFLICT(k) DO UPDATE SET v = excluded.v",
            [centers.len().to_string()],
        )?;
        let seq = bump_seq_tx(tx)?;
        tx.execute(
            "INSERT INTO meta (k, v) VALUES ('cluster_seq', ?1) ON CONFLICT(k) DO UPDATE SET v = excluded.v",
            [seq.to_string()],
        )?;
        Ok(())
        })
    }

    pub fn update_cluster_centroid(
        &self,
        cluster_id: u32,
        centroid: &Row512,
        size: u32,
        now: i64,
    ) -> Result<()> {
        self.conn.execute(
            "UPDATE clusters SET centroid = ?2, size = ?3, updated_at = ?4 WHERE id = ?1",
            params![cluster_id as i64, centroid.to_le_bytes().as_slice(), size as i64, now],
        )?;
        Ok(())
    }

    pub fn upsert_edges(&self, edges: &[(i64, i64, &str, f32)]) -> Result<()> {
        if edges.is_empty() {
            return Ok(());
        }
        let tx = immediate(&self.conn)?;
        {
            let mut ins = tx.prepare_cached(
                "INSERT INTO edges (src, dst, edge_type, sim) VALUES (?1, ?2, ?3, ?4)
                 ON CONFLICT(src, dst, edge_type) DO UPDATE SET sim = excluded.sim",
            )?;
            for &(src, dst, etype, sim) in edges {
                ins.execute(params![src, dst, etype, sim])?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    pub fn check_batch_op(
        &self,
        client_op_id: &str,
        caller_id: &str,
    ) -> Result<Option<(String, String)>> {
        Ok(self
            .conn
            .query_row(
                "SELECT payload_hash, result_json FROM batch_ops WHERE client_op_id = ?1 AND caller_id = ?2",
                params![client_op_id, caller_id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?)
    }

    pub fn record_batch_op(
        &self,
        client_op_id: &str,
        caller_id: &str,
        payload_hash: &str,
        result_json: &str,
        now: i64,
    ) -> Result<()> {
        self.conn.execute(
            "INSERT INTO batch_ops (client_op_id, caller_id, payload_hash, result_json, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![client_op_id, caller_id, payload_hash, result_json, now],
        )?;
        Ok(())
    }

    pub fn pull_memories_cursor(
        &self,
        after_id: i64,
        limit: usize,
        include_archived: bool,
    ) -> Result<Vec<MemoryRecord>> {
        let lim = limit.clamp(1, 2000) as i64;
        let sql = if include_archived {
            format!(
                "SELECT {MEMORY_COLUMNS} FROM memories WHERE id > ?1 AND status <> 'deleted' ORDER BY id ASC LIMIT ?2"
            )
        } else {
            format!(
                "SELECT {MEMORY_COLUMNS} FROM memories WHERE id > ?1 AND archived_at IS NULL AND status = 'active' ORDER BY id ASC LIMIT ?2"
            )
        };
        query_all(&self.conn, &sql, params![after_id, lim], read_memory)
    }

    pub fn library_stats(&self) -> Result<LibraryStats> {
        let total_memories: i64 = self
            .conn
            .query_row("SELECT COUNT(*) FROM memories WHERE status <> 'deleted'", [], |r| r.get(0))?;
        let active_memories: i64 = self.conn.query_row(
            "SELECT COUNT(*) FROM memories WHERE archived_at IS NULL AND status = 'active'",
            [],
            |r| r.get(0),
        )?;
        let archived_memories: i64 = self.conn.query_row(
            "SELECT COUNT(*) FROM memories WHERE status IN ('archived', 'superseded')",
            [],
            |r| r.get(0),
        )?;
        let cluster_count: i64 = self
            .conn
            .query_row("SELECT COUNT(*) FROM clusters", [], |r| r.get(0))?;
        let edge_count: i64 = self
            .conn
            .query_row("SELECT COUNT(*) FROM edges", [], |r| r.get(0))?;
        let term_count: i64 = self
            .conn
            .query_row("SELECT COUNT(*) FROM terms WHERE df > 0", [], |r| r.get(0))?;
        let avg_doc_len: f64 = self
            .conn
            .query_row("SELECT COALESCE(AVG(doc_len), 0.0) FROM docstats", [], |r| r.get(0))?;
        let (total_recalls, total_hits): (i64, i64) = self.conn.query_row(
            "SELECT COALESCE(SUM(recall_count), 0), COALESCE(SUM(hit_count), 0) FROM memories WHERE status <> 'deleted'",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        let embed_space = self.get_meta("embed_space")?.unwrap_or_default();
        let cluster_at = self
            .get_meta("cluster_at")?
            .and_then(|s| s.parse::<usize>().ok())
            .unwrap_or(0);
        let seq = self
            .get_meta("seq")?
            .and_then(|s| s.parse::<u64>().ok())
            .unwrap_or(0);
        Ok(LibraryStats {
            total_memories: total_memories.max(0) as usize,
            active_memories: active_memories.max(0) as usize,
            archived_memories: archived_memories.max(0) as usize,
            cluster_count: cluster_count.max(0) as usize,
            edge_count: edge_count.max(0) as usize,
            term_count: term_count.max(0) as usize,
            avg_doc_len,
            total_recalls: total_recalls.max(0) as u64,
            total_hits: total_hits.max(0) as u64,
            embed_space,
            cluster_at,
            seq,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rag::simd::EMBED_DIM;
    use tempfile::TempDir;

    #[test]
    fn registry_enforces_single_active_library_per_platform_and_type() {
        let tmp = TempDir::new().unwrap();
        let roots = DiscoveryRoots::for_tests(tmp.path(), tmp.path().join("data"));
        let reg = RegistryDb::open(&roots).unwrap();
        let lib_a = reg.create_library_begin("tips_a", "Tips A", LibraryType::Tips, "", 100).unwrap();
        let lib_b = reg.create_library_begin("tips_b", "Tips B", LibraryType::Tips, "", 101).unwrap();
        let lib_n = reg.create_library_begin("notes_a", "Notes A", LibraryType::Notes, "", 102).unwrap();
        reg.mark_library_ready(&lib_a.id, 103).unwrap();
        reg.mark_library_ready(&lib_b.id, 104).unwrap();
        reg.mark_library_ready(&lib_n.id, 105).unwrap();

        reg.upsert_binding(&LibraryBindingInfo {
            id: 0,
            library_id: lib_a.id.clone(),
            lib_type: LibraryType::Tips,
            platform_id: "antigravity".into(),
            is_allowed: true,
            is_active: true,
            perm_mask: PermMask(crate::rag::types::PRESET_FULL_AGENT),
            updated_at: 106,
        }).unwrap();
        reg.upsert_binding(&LibraryBindingInfo {
            id: 0,
            library_id: lib_n.id.clone(),
            lib_type: LibraryType::Notes,
            platform_id: "antigravity".into(),
            is_allowed: true,
            is_active: true,
            perm_mask: PermMask(crate::rag::types::PRESET_FULL_AGENT),
            updated_at: 107,
        }).unwrap();
        assert_eq!(reg.get_active_library_for("antigravity", LibraryType::Tips).unwrap().unwrap().id, "tips_a");
        assert_eq!(reg.get_active_library_for("antigravity", LibraryType::Notes).unwrap().unwrap().id, "notes_a");

        // Activating tips_b must atomically deactivate tips_a while keeping notes_a active
        reg.upsert_binding(&LibraryBindingInfo {
            id: 0,
            library_id: lib_b.id.clone(),
            lib_type: LibraryType::Tips,
            platform_id: "antigravity".into(),
            is_allowed: true,
            is_active: false,
            perm_mask: PermMask(crate::rag::types::PRESET_READONLY),
            updated_at: 108,
        }).unwrap();
        reg.set_platform_active_library("antigravity", LibraryType::Tips, &lib_b.id, true).unwrap();
        assert_eq!(reg.get_active_library_for("antigravity", LibraryType::Tips).unwrap().unwrap().id, "tips_b");
        assert_eq!(reg.get_active_library_for("antigravity", LibraryType::Notes).unwrap().unwrap().id, "notes_a");
        assert!(!reg.get_binding(&lib_a.id, "antigravity").unwrap().unwrap().is_active);
    }

    #[test]
    fn library_db_revisions_supersede_pagination_and_effectiveness() {
        let tmp = TempDir::new().unwrap();
        let db = LibraryDb::open(&tmp.path().join("tips.sqlite")).unwrap();
        let v = Row512([1.0 / (EMBED_DIM as f32).sqrt(); EMBED_DIM]);
        let terms = vec!["ssh".to_string(), "192.168.0.126".to_string()];
        let m1 = db
            .insert_memory(&NewMemoryParams {
                external_key: Some("k1"),
                content: "旧路径 /srv/a",
                subject: "mrapple",
                fact_key: "infra:deploy:dir",
                scope: "env:lan",
                entities: &["192.168.0.126".to_string()],
                tags: &["ssh".to_string()],
                created_by_platform: "antigravity",
                created_by_key_id: "key1",
                weight: 1.0,
                effective_at: 1000,
                verified_at: 1000,
                now: 1000,
                content_hash: "hash_1",
                cluster_id: Some(0),
                embed_space: "test:512",
                vec: Some(&v),
                terms: &terms,
                supersedes_id: None,
            })
            .unwrap();

        let (updated, rev1) = db
            .update_memory_with_revision(&UpdateMemoryParams {
                id: m1.id,
                content: "更新路径 /srv/a2",
                subject: "mrapple",
                fact_key: "infra:deploy:dir",
                scope: "env:lan",
                entities: &["192.168.0.126".to_string()],
                tags: &["ssh".to_string()],
                weight: 1.2,
                effective_at: 1000,
                verified_at: 1100,
                now: 1100,
                editor_platform: "gui_user",
                editor_key_id: "",
                change_type: RevisionChangeType::GuiEdit,
                change_note: "人工校对",
                content_hash: "hash_2",
                cluster_id: Some(0),
                embed_space: "test:512",
                vec: Some(&v),
                terms: &terms,
            })
            .unwrap();
        assert_eq!(updated.updated_by_platform, "gui_user");
        assert_eq!(rev1.rev_no, 1);
        assert_eq!(db.list_revisions(m1.id).unwrap().len(), 1);
        db.delete_revision(rev1.rev_id).unwrap();
        assert_eq!(db.list_revisions(m1.id).unwrap().len(), 0);

        let (m2, _) = db
            .supersede_memory_tx(
                m1.id,
                &NewMemoryParams {
                    external_key: None,
                    content: "新路径 /opt/b",
                    subject: "mrapple",
                    fact_key: "infra:deploy:dir",
                    scope: "env:lan",
                    entities: &["192.168.0.126".to_string()],
                    tags: &["ssh".to_string()],
                    created_by_platform: "codex",
                    created_by_key_id: "key2",
                    weight: 1.0,
                    effective_at: 1200,
                    verified_at: 1200,
                    now: 1200,
                    content_hash: "hash_3",
                    cluster_id: Some(0),
                    embed_space: "test:512",
                    vec: Some(&v),
                    terms: &terms,
                    supersedes_id: Some(m1.id),
                },
                "codex",
                "key2",
                "目录迁徙",
            )
            .unwrap();
        assert_eq!(m2.supersedes_id, Some(m1.id));
        assert_eq!(db.get_memory(m1.id).unwrap().unwrap().status, MemoryStatus::Superseded);

        db.record_recalls(&[m2.id], 1300).unwrap();
        db.record_recalls(&[m2.id], 1301).unwrap();
        db.record_hits(&[m2.id], 1302).unwrap();
        let after_fb = db.get_memory(m2.id).unwrap().unwrap();
        assert_eq!(after_fb.recall_count, 2);
        assert_eq!(after_fb.hit_count, 1);
        assert_eq!(after_fb.effectiveness_pct, Some(50.0));

        let (page_items, total) = db
            .list_memories_paginated(&PaginatedFilter {
                page: 1,
                page_size: 10,
                status: Some(MemoryStatus::Active),
                ..Default::default()
            })
            .unwrap();
        assert_eq!(total, 1);
        assert_eq!(page_items[0].id, m2.id);

        db.record_batch_op("op1", "antigravity", "phash", "{\"ok\":true}", 1400).unwrap();
        assert_eq!(
            db.check_batch_op("op1", "antigravity").unwrap(),
            Some(("phash".to_string(), "{\"ok\":true}".to_string()))
        );
    }
}

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LibraryType {
    Tips,
    Notes,
}

impl LibraryType {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Tips => "tips",
            Self::Notes => "notes",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LifecycleState {
    Creating,
    Ready,
    Deleting,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MemoryStatus {
    #[default]
    Active,
    Superseded,
    Archived,
    Deleted,
}

pub const PERM_READ: u64 = 1 << 0;
pub const PERM_HARD_QUERY: u64 = 1 << 1;
pub const PERM_CREATE: u64 = 1 << 2;
pub const PERM_UPDATE: u64 = 1 << 3;
pub const PERM_DELETE: u64 = 1 << 4;
pub const PERM_BATCH_WRITE: u64 = 1 << 5;
pub const PERM_EXPORT: u64 = 1 << 6;
pub const PERM_ADMIN: u64 = 1 << 7;

pub const PRESET_READONLY: u64 = PERM_READ | PERM_HARD_QUERY;
pub const PRESET_APPEND_ONLY: u64 = PRESET_READONLY | PERM_CREATE;
pub const PRESET_MAINTAINER_NO_BATCH: u64 = PRESET_APPEND_ONLY | PERM_UPDATE | PERM_DELETE;
pub const PRESET_FULL_AGENT: u64 = PRESET_MAINTAINER_NO_BATCH | PERM_BATCH_WRITE | PERM_EXPORT;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct PermMask(pub u64);

impl PermMask {
    pub const fn bits(self) -> u64 {
        self.0
    }

    pub const fn contains(self, required: u64) -> bool {
        self.0 & required == required
    }

    pub const fn intersection(self, other: Self) -> Self {
        Self(self.0 & other.0)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct ScoringConfig {
    pub w_rerank: f64,
    pub w_dense: f64,
    pub w_bm25: f64,
    pub w_recency: f64,
    pub w_feedback: f64,
    pub w_manual: f64,
    pub rrf_dense: f64,
    pub rrf_bm25: f64,
    pub half_life_days: f64,
    pub long_term_half_life_days: f64,
    pub min_score_floor: f64,
    pub min_score_ratio: f64,
    pub mmr_lambda: f64,
    pub dedupe_threshold: f64,
    pub exact_key_floor: f64,
}

impl ScoringConfig {
    pub const fn default_for(lib_type: LibraryType) -> Self {
        match lib_type {
            LibraryType::Tips => Self {
                w_rerank: 0.32, w_dense: 0.19, w_bm25: 0.38, w_recency: 0.05,
                w_feedback: 0.03, w_manual: 0.03, rrf_dense: 0.45, rrf_bm25: 0.55,
                half_life_days: 180.0, long_term_half_life_days: 365.0,
                min_score_floor: 0.42, min_score_ratio: 0.78, mmr_lambda: 0.78,
                dedupe_threshold: 0.94, exact_key_floor: 0.80,
            },
            LibraryType::Notes => Self {
                w_rerank: 0.38, w_dense: 0.31, w_bm25: 0.15, w_recency: 0.10,
                w_feedback: 0.03, w_manual: 0.03, rrf_dense: 0.70, rrf_bm25: 0.30,
                half_life_days: 90.0, long_term_half_life_days: 365.0,
                min_score_floor: 0.46, min_score_ratio: 0.82, mmr_lambda: 0.65,
                dedupe_threshold: 0.92, exact_key_floor: 0.0,
            },
        }
    }
}

/// In-memory record corresponding to the SQLite memory row. Timestamps are Unix seconds.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MemoryRecord {
    pub id: i64,
    pub external_key: Option<String>,
    pub content: String,
    pub subject: String,
    pub fact_key: String,
    pub scope: String,
    pub entities: Vec<String>,
    pub tags: Vec<String>,
    pub created_by_platform: String,
    pub created_by_key_id: String,
    pub updated_by_platform: String,
    pub updated_by_key_id: String,
    pub status: MemoryStatus,
    pub supersedes_id: Option<i64>,
    pub weight: f64,
    pub recall_count: u64,
    pub hit_count: u64,
    pub decayed_recall: f64,
    pub decayed_hit: f64,
    pub effectiveness_pct: Option<f64>,
    pub last_hit_at: Option<i64>,
    pub effective_at: i64,
    pub verified_at: i64,
    pub created_at: i64,
    pub updated_at: i64,
    pub archived_at: Option<i64>,
    pub content_hash: String,
    pub cluster_id: Option<u32>,
    pub embed_space: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MemoryRevision {
    pub rev_id: i64,
    pub mem_id: i64,
    pub rev_no: u64,
    pub prev_content: String,
    pub new_content: String,
    pub prev_meta: serde_json::Value,
    pub new_meta: serde_json::Value,
    pub editor_platform: String,
    pub editor_key_id: String,
    pub change_type: RevisionChangeType,
    pub change_note: String,
    pub edited_at: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RevisionChangeType {
    Edit,
    Merge,
    Supersede,
    GuiEdit,
    BatchUpdate,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AgentMemoryView {
    pub id: i64,
    pub content: String,
    pub subject: String,
    pub fact_key: String,
    pub scope: String,
    pub entities: Vec<String>,
    pub tags: Vec<String>,
    pub status: MemoryStatus,
    pub supersedes_id: Option<i64>,
    pub effective_at: i64,
    pub verified_at: i64,
}

impl From<&MemoryRecord> for AgentMemoryView {
    fn from(record: &MemoryRecord) -> Self {
        Self {
            id: record.id,
            content: record.content.clone(),
            subject: record.subject.clone(),
            fact_key: record.fact_key.clone(),
            scope: record.scope.clone(),
            entities: record.entities.clone(),
            tags: record.tags.clone(),
            status: record.status,
            supersedes_id: record.supersedes_id,
            effective_at: record.effective_at,
            verified_at: record.verified_at,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GuiMemorySummary {
    pub id: i64,
    pub summary: String,
    pub subject: String,
    pub fact_key: String,
    pub tags: Vec<String>,
    pub status: MemoryStatus,
    pub created_at: i64,
    pub updated_at: i64,
    pub created_by_platform: String,
    pub recall_count: u64,
    pub hit_count: u64,
    pub effectiveness_pct: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GuiMemoryDetail {
    #[serde(flatten)]
    pub memory: MemoryRecord,
    pub revisions: Vec<MemoryRevision>,
    pub neighbors: Vec<GuiMemoryNeighbor>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GuiMemoryNeighbor {
    pub id: i64,
    pub summary: String,
    pub edge_type: EdgeType,
    pub weight: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EdgeType {
    Semantic,
    SameEntity,
    NextStep,
    SameContext,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum QueryMode {
    #[default]
    Hybrid,
    HardMatch,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RerankMode {
    #[default]
    Auto,
    On,
    Off,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SortBy {
    #[default]
    Score,
    CreatedAt,
    UpdatedAt,
    VerifiedAt,
    EffectiveAt,
    HitCount,
    HitRate,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SortOrder {
    #[default]
    Desc,
    Asc,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HardMatchType {
    Exact,
    #[default]
    Contains,
    Prefix,
    Regex,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HardMatchField {
    Content,
    Subject,
    FactKey,
    Entities,
    Tags,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct HardMatchSpec {
    pub match_type: HardMatchType,
    pub case_sensitive: bool,
    pub fields: Vec<HardMatchField>,
}

impl Default for HardMatchSpec {
    fn default() -> Self {
        use HardMatchField::*;
        Self {
            match_type: HardMatchType::Contains,
            case_sensitive: false,
            fields: vec![Content, Subject, FactKey, Entities, Tags],
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TimeField {
    CreatedAt,
    UpdatedAt,
    VerifiedAt,
    EffectiveAt,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TimeRange {
    pub field: TimeField,
    pub from: Option<DateTime<Utc>>,
    pub to: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct QueryFilters {
    pub scope: Option<String>,
    pub tags_any: Vec<String>,
    pub tags_all: Vec<String>,
    pub entities_any: Vec<String>,
    pub subject: Option<String>,
    pub fact_key_prefix: Option<String>,
    pub include_archived: bool,
    pub at_time: Option<DateTime<Utc>>,
    pub time_range: Option<TimeRange>,
    pub min_weight: Option<f64>,
}

const fn yes() -> bool { true }
const fn default_top_k() -> usize { 5 }
const fn default_pull_limit() -> usize { 500 }

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RagQueryRequest {
    pub lib_type: Option<LibraryType>,
    pub library_id: Option<String>,
    pub query: String,
    #[serde(default)]
    pub mode: QueryMode,
    #[serde(default = "default_top_k")]
    pub top_k: usize,
    #[serde(default = "yes")]
    pub include_associations: bool,
    #[serde(default)]
    pub rerank: RerankMode,
    #[serde(default)]
    pub sort_by: SortBy,
    #[serde(default)]
    pub sort_order: SortOrder,
    pub hard_match: Option<HardMatchSpec>,
    #[serde(default)]
    pub filters: QueryFilters,
    #[serde(default = "yes")]
    pub compact: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ScoreBreakdown {
    pub rerank: Option<f64>,
    pub dense: f64,
    pub bm25: f64,
    pub recency: f64,
    pub feedback: f64,
    pub weight: f64,
    pub exact_key_floor_applied: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct QueryHitItem {
    #[serde(flatten)]
    pub memory: AgentMemoryView,
    pub score: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub breakdown: Option<ScoreBreakdown>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hit_rate: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AssociationHitItem {
    #[serde(flatten)]
    pub memory: AgentMemoryView,
    pub source_id: i64,
    pub edge_type: EdgeType,
    pub similarity: f32,
    pub score: f64,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct QueryTimingMeta {
    pub total_ms: f64,
    pub retrieval_ms: f64,
    pub embedding_ms: f64,
    pub embedding_cache_hit: bool,
    pub rerank_ms: f64,
    pub rerank_skipped: bool,
    pub probed_clusters: Vec<u32>,
    pub scanned_rows: usize,
    pub threshold: Option<f64>,
    pub filtered_count: usize,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RagQueryResponse {
    pub library_id: String,
    pub lib_type: LibraryType,
    pub hits: Vec<QueryHitItem>,
    pub associations: Vec<AssociationHitItem>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub timing: Option<QueryTimingMeta>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConflictAction {
    #[default]
    Auto,
    Skip,
    Merge,
    Supersede,
    InsertNew,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AddMemoryRequest {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lib_type: Option<LibraryType>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub library_id: Option<String>,
    pub content: String,
    pub external_key: Option<String>,
    #[serde(default)]
    pub subject: String,
    #[serde(default)]
    pub fact_key: String,
    #[serde(default = "global_scope")]
    pub scope: String,
    #[serde(default)]
    pub entities: Vec<String>,
    #[serde(default)]
    pub tags: Vec<String>,
    pub effective_at: Option<DateTime<Utc>>,
    pub verified_at: Option<DateTime<Utc>>,
    #[serde(default = "normal_weight")]
    pub weight: f64,
    #[serde(default)]
    pub on_conflict: ConflictAction,
}

fn global_scope() -> String { String::from("global") }
const fn normal_weight() -> f64 { 1.0 }

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct UpdateMemoryRequest {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lib_type: Option<LibraryType>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub library_id: Option<String>,
    pub content: Option<String>,
    pub subject: Option<String>,
    pub fact_key: Option<String>,
    pub scope: Option<String>,
    pub entities: Option<Vec<String>>,
    pub tags: Option<Vec<String>>,
    pub effective_at: Option<DateTime<Utc>>,
    pub verified_at: Option<DateTime<Utc>>,
    pub weight: Option<f64>,
    pub change_note: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct BatchCursor {
    pub id: i64,
    pub updated_at: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BatchPullRequest {
    pub lib_type: Option<LibraryType>,
    pub library_id: Option<String>,
    pub cursor: Option<BatchCursor>,
    #[serde(default = "default_pull_limit")]
    pub limit: usize,
    #[serde(default)]
    pub include_archived: bool,
    #[serde(default)]
    pub include_vectors: bool,
    pub snapshot_version: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BatchPullItem {
    #[serde(flatten)]
    pub memory: AgentMemoryView,
    pub external_key: Option<String>,
    pub updated_at: i64,
    pub weight: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub vector: Option<Vec<f32>>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BatchPullResponse {
    pub library_id: String,
    pub items: Vec<BatchPullItem>,
    pub next_cursor: Option<BatchCursor>,
    pub snapshot_version: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BatchMutateRequest {
    pub lib_type: Option<LibraryType>,
    pub library_id: Option<String>,
    pub client_op_id: String,
    #[serde(default = "yes")]
    pub atomic: bool,
    #[serde(default)]
    pub dry_run: bool,
    pub ops: Vec<BatchMutateOp>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum BatchMutateOp {
    Upsert(AddMemoryRequest),
    Update {
        id: i64,
        #[serde(flatten)]
        changes: UpdateMemoryRequest,
    },
    Delete {
        id: i64,
        #[serde(default)]
        hard: bool,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BatchMutateItem {
    pub index: usize,
    pub id: Option<i64>,
    pub applied: bool,
    pub action: Option<ConflictAction>,
    pub error_code: Option<String>,
    pub message: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BatchMutateResponse {
    pub library_id: String,
    pub client_op_id: String,
    pub committed: bool,
    pub dry_run: bool,
    pub results: Vec<BatchMutateItem>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct IngestNodeItem {
    #[serde(alias = "lib", skip_serializing_if = "Option::is_none")]
    pub lib_type: Option<LibraryType>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub library_id: Option<String>,
    pub content: String,
    #[serde(default)]
    pub external_key: Option<String>,
    #[serde(default)]
    pub subject: String,
    #[serde(default)]
    pub fact_key: String,
    #[serde(default = "global_scope")]
    pub scope: String,
    #[serde(default)]
    pub entities: Vec<String>,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub effective_at: Option<DateTime<Utc>>,
    #[serde(default)]
    pub verified_at: Option<DateTime<Utc>>,
    #[serde(default = "normal_weight")]
    pub weight: f64,
    #[serde(default)]
    pub on_conflict: ConflictAction,
}

impl From<IngestNodeItem> for AddMemoryRequest {
    fn from(item: IngestNodeItem) -> Self {
        Self {
            lib_type: item.lib_type,
            library_id: item.library_id,
            content: item.content,
            external_key: item.external_key,
            subject: item.subject,
            fact_key: item.fact_key,
            scope: item.scope,
            entities: item.entities,
            tags: item.tags,
            effective_at: item.effective_at,
            verified_at: item.verified_at,
            weight: item.weight,
            on_conflict: item.on_conflict,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BatchIngestRequest {
    #[serde(alias = "lib", skip_serializing_if = "Option::is_none")]
    pub default_lib_type: Option<LibraryType>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub default_library_id: Option<String>,
    #[serde(default)]
    pub items: Vec<IngestNodeItem>,
    /// Defaults to false (async fire-and-ack). Set true only when caller wants to block until indexed.
    #[serde(default)]
    pub sync: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum IngestJobState {
    Queued,
    Processing,
    Completed,
    Failed,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct IngestJobStatus {
    pub job_id: String,
    pub state: IngestJobState,
    pub queued_count: usize,
    pub inserted: usize,
    pub skipped: usize,
    pub superseded: usize,
    pub merged: usize,
    pub failed: usize,
    pub ids: Vec<i64>,
    pub by_library: std::collections::BTreeMap<String, usize>,
    pub created_at: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub finished_at: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub duration_ms: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ClusterVisPoint {
    pub id: i64,
    pub cluster_id: u32,
    pub x: f32,
    pub y: f32,
    pub summary: String,
    pub recall_count: u64,
    pub hit_count: u64,
    pub effectiveness_pct: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ClusterVisCenter {
    pub cluster_id: u32,
    pub label: String,
    pub size: u64,
    pub x: f32,
    pub y: f32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ClusterVisResponse {
    pub library_id: String,
    pub points: Vec<ClusterVisPoint>,
    pub centers: Vec<ClusterVisCenter>,
    pub total_points: u64,
    pub query_projection: Option<[f32; 2]>,
    pub probed_clusters: Vec<u32>,
    pub hit_ids: Vec<i64>,
    pub association_edges: Vec<(i64, i64)>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LibraryInfo {
    pub id: String,
    pub name: String,
    pub lib_type: LibraryType,
    pub description: String,
    pub lifecycle_state: LifecycleState,
    pub db_rel_path: String,
    pub scoring: ScoringConfig,
    pub created_at: i64,
    pub updated_at: i64,
    pub record_count: u64,
    pub cluster_count: u32,
    pub bindings: Vec<LibraryBindingInfo>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LibraryBindingInfo {
    pub id: i64,
    pub library_id: String,
    pub lib_type: LibraryType,
    pub platform_id: String,
    pub is_allowed: bool,
    pub is_active: bool,
    pub perm_mask: PermMask,
    pub updated_at: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum KeyMode {
    PerPlatform,
    Shared,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AuthKeyInfo {
    pub key_id: String,
    pub label: String,
    pub key_mode: KeyMode,
    pub public_key_b64: String,
    pub allowed_platforms: Vec<String>,
    pub max_perm_mask: PermMask,
    pub allow_lan: bool,
    pub created_at: i64,
    pub expires_at: Option<i64>,
    pub revoked_at: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AuditLogItem {
    pub id: i64,
    pub ts: i64,
    pub key_id: Option<String>,
    pub claimed_platform: String,
    pub remote_ip: String,
    pub library_id: Option<String>,
    pub action: String,
    pub status_code: u16,
    pub error_code: Option<String>,
    pub latency_ms: u64,
    pub detail: Option<serde_json::Value>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ModelRole {
    Embedding,
    Reranker,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelAssetStatus {
    pub role: ModelRole,
    pub model_id: String,
    pub local_dir: Option<String>,
    pub ready: bool,
    pub fingerprint: Option<String>,
    pub error: Option<String>,
    pub download: Option<DownloadProgress>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DownloadProgress {
    pub downloaded_bytes: u64,
    pub total_bytes: Option<u64>,
    pub current_file: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn minimal_query_uses_wire_defaults() {
        let request: RagQueryRequest = serde_json::from_value(json!({
            "lib_type": "tips", "query": "path"
        })).unwrap();
        assert_eq!(request.lib_type, Some(LibraryType::Tips));
        assert_eq!(request.mode, QueryMode::Hybrid);
        assert_eq!(request.top_k, 5);
        assert!(request.include_associations && request.compact);
    }

    #[test]
    fn batch_ops_accept_flat_wire_fields() {
        let request: BatchMutateRequest = serde_json::from_value(json!({
            "lib_type": "tips", "client_op_id": "test",
            "ops": [
                {"op": "upsert", "content": "value", "on_conflict": "supersede"},
                {"op": "update", "id": 42, "verified_at": "2026-12-09T09:00:00Z"},
                {"op": "delete", "id": 19}
            ]
        })).unwrap();
        assert!(request.atomic && !request.dry_run);
        assert!(matches!(&request.ops[0], BatchMutateOp::Upsert(add)
            if add.on_conflict == ConflictAction::Supersede && add.scope == "global"));
        assert!(matches!(&request.ops[1], BatchMutateOp::Update { id: 42, changes }
            if changes.verified_at.is_some()));
        assert!(matches!(request.ops[2], BatchMutateOp::Delete { id: 19, hard: false }));
    }

    #[test]
    fn permission_presets_exclude_admin_and_intersect() {
        let mask = PermMask(PRESET_FULL_AGENT);
        assert_eq!(mask.bits(), 127);
        assert!(!mask.contains(PERM_ADMIN));
        assert_eq!(mask.intersection(PermMask(PRESET_APPEND_ONLY)).bits(), 7);
        assert_eq!(serde_json::to_value(mask).unwrap(), json!(127));
    }
}

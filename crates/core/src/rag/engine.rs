use std::cmp::{Ordering, Reverse};
use std::collections::{BinaryHeap, HashMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering as AtomicOrdering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use arc_swap::ArcSwap;
use chrono::Utc;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::error::{CoreError, Result};

use super::db::{LibraryDb, NewMemoryParams, SnapshotRow, UpdateMemoryParams};
use super::kmeans::{
    build_one_hop_edges, build_related_clusters, online_assign_and_update, spherical_kmeans_fit,
    stepped_k,
};
use super::onnx::OnnxRagModels;
use super::simd::{EMBED_DIM, Row512, dot512, gemv_1x4, project_pca_2d};
use super::tokenizer::{
    QueryToken, canonical_content_hash, condense_for_rerank, has_negation_or_shift,
    tokenize_for_index, tokenize_query,
};
use super::types::*;

pub use super::db::{LibraryStats, PaginatedFilter};

const ZERO_ROW: Row512 = Row512([0.0; EMBED_DIM]);
const POSTING_BLOCK: usize = 64;
const RETRIEVAL_LIMIT: usize = 80;
const RERANK_LIMIT: usize = 14;
const DELTA_LIMIT: usize = 128;
const RECALL_FLUSH_THRESHOLD: usize = 64;
const RELATED_LIMIT: usize = 6;
const EDGE_LIMIT: usize = 5;

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|error| error.into_inner())
}

#[derive(Clone, Debug)]
pub struct BlockMaxBlock {
    pub max_doc_idx: u32,
    pub block_max_score: f32,
}

#[derive(Clone, Debug)]
pub struct BlockMaxPosting {
    pub postings: Vec<(u32, u32)>,
    pub df: u32,
    pub idf: f64,
    pub blocks: Vec<BlockMaxBlock>,
}

#[derive(Clone, Debug, Default)]
pub struct BlockMaxIndex {
    pub terms: HashMap<String, BlockMaxPosting>,
    avg_doc_len: f32,
}

fn bm25_tf(tf: u32, doc_len: u32, avg: f32) -> f64 {
    let tf = f64::from(tf);
    let norm = 0.25 + 0.75 * f64::from(doc_len) / f64::from(avg.max(f32::MIN_POSITIVE));
    (tf * 2.5) / (tf + 1.5 * norm)
}

#[derive(Clone, Copy, Debug)]
struct Ranked {
    index: usize,
    score: f64,
}

impl Ord for Ranked {
    fn cmp(&self, other: &Self) -> Ordering {
        self.score.total_cmp(&other.score).then_with(|| other.index.cmp(&self.index))
    }
}

impl PartialOrd for Ranked {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl PartialEq for Ranked {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other) == Ordering::Equal
    }
}

impl Eq for Ranked {}

fn push_top(heap: &mut BinaryHeap<Reverse<Ranked>>, k: usize, item: Ranked) {
    if heap.len() < k {
        heap.push(Reverse(item));
    } else if let Some(mut worst) = heap.peek_mut() {
        if item > worst.0 {
            *worst = Reverse(item);
        }
    }
}

fn sorted_top(heap: BinaryHeap<Reverse<Ranked>>) -> Vec<(usize, f64)> {
    heap.into_sorted_vec().into_iter().map(|Reverse(item)| (item.index, item.score)).collect()
}

struct PostingCursor<'a> {
    term: &'a BlockMaxPosting,
    weight: f64,
    pos: usize,
}

impl PostingCursor<'_> {
    fn finished(&self) -> bool {
        self.pos == self.term.postings.len()
    }

    fn seek(&mut self, doc: u32) {
        self.pos += self.term.postings[self.pos..].partition_point(|&(id, _)| id < doc);
    }
}

type DocumentTerms = Arc<[(String, u32)]>;

impl BlockMaxIndex {
    pub fn build(documents: &[Vec<String>]) -> (Self, Vec<u32>, f32) {
        let terms: Vec<_> = documents.iter().map(|words| term_counts(words.iter().cloned())).collect();
        Self::from_counts(&terms)
    }

    fn from_counts(documents: &[DocumentTerms]) -> (Self, Vec<u32>, f32) {
        let mut terms = HashMap::<String, BlockMaxPosting>::new();
        let mut doc_lens = Vec::with_capacity(documents.len());
        for (doc, counts) in documents.iter().enumerate() {
            doc_lens.push(counts.iter().map(|(_, tf)| tf).sum());
            for (term, tf) in counts.iter() {
                if let Some(list) = terms.get_mut(term) {
                    list.postings.push((doc as u32, *tf));
                } else {
                    terms.insert(term.clone(), BlockMaxPosting {
                        postings: vec![(doc as u32, *tf)], df: 0, idf: 0.0, blocks: Vec::new(),
                    });
                }
            }
        }
        let avg = (doc_lens.iter().map(|&n| u64::from(n)).sum::<u64>() as f64
            / doc_lens.len().max(1) as f64) as f32;
        for term in terms.values_mut() {
            term.df = term.postings.len() as u32;
            let df = f64::from(term.df);
            term.idf = ((documents.len() as f64 - df + 0.5) / (df + 0.5) + 1.0).ln();
            term.blocks = term.postings.chunks(POSTING_BLOCK).map(|block| {
                let max = block.iter().map(|&(doc, tf)| {
                    term.idf * bm25_tf(tf, doc_lens[doc as usize], avg)
                }).fold(0.0_f64, f64::max);
                BlockMaxBlock {
                    max_doc_idx: block.last().unwrap().0,
                    block_max_score: (max as f32).next_up(),
                }
            }).collect();
        }
        (Self { terms, avg_doc_len: avg }, doc_lens, avg)
    }

    pub fn search_bm25(
        &self, tokens: &[QueryToken], doc_lens: &[u32], avg_doc_len: f32, top_k: usize,
    ) -> Vec<(usize, f64)> {
        self.search_filtered(tokens, doc_lens, avg_doc_len, top_k, |_| true)
    }

    fn search_filtered(
        &self, tokens: &[QueryToken], doc_lens: &[u32], avg_doc_len: f32, top_k: usize,
        eligible: impl Fn(usize) -> bool,
    ) -> Vec<(usize, f64)> {
        if top_k == 0 {
            return Vec::new();
        }
        let mut cursors: Vec<_> = tokens.iter().filter_map(|token| {
            (token.weight.is_finite() && token.weight > 0.0).then_some(())?;
            Some(PostingCursor {
                term: self.terms.get(&token.term)?, weight: f64::from(token.weight), pos: 0,
            })
        }).collect();
        let mut top = BinaryHeap::new();
        while let Some(doc) = cursors.iter().map(|c| c.term.postings[c.pos].0).min() {
            if top.len() == top_k && avg_doc_len == self.avg_doc_len {
                // All term bounds hold through the earliest current block end.
                let (end, upper) = cursors.iter().fold((u32::MAX, 0.0), |(end, upper), c| {
                    let block = &c.term.blocks[c.pos / POSTING_BLOCK];
                    (end.min(block.max_doc_idx), upper + c.weight * f64::from(block.block_max_score))
                });
                if top.peek().is_some_and(|item: &Reverse<Ranked>| upper < item.0.score) {
                    if end == u32::MAX {
                        break;
                    }
                    for cursor in &mut cursors {
                        cursor.seek(end + 1);
                    }
                    cursors.retain(|c| !c.finished());
                    continue;
                }
            }
            let idx = doc as usize;
            let len = doc_lens.get(idx).copied().filter(|_| eligible(idx));
            let mut score = 0.0;
            for cursor in &mut cursors {
                let (current, tf) = cursor.term.postings[cursor.pos];
                if current == doc {
                    if let Some(len) = len {
                        score += cursor.weight * cursor.term.idf * bm25_tf(tf, len, avg_doc_len);
                    }
                    cursor.pos += 1;
                }
            }
            if len.is_some() {
                push_top(&mut top, top_k, Ranked { index: idx, score });
            }
            cursors.retain(|c| !c.finished());
        }
        sorted_top(top)
    }
}

fn term_counts(terms: impl IntoIterator<Item = String>) -> DocumentTerms {
    let mut frequencies = HashMap::<_, u32>::new();
    for term in terms {
        *frequencies.entry(term).or_default() += 1;
    }
    frequencies.into_iter().collect::<Vec<_>>().into()
}

#[derive(Clone)]
pub struct LibrarySnapshot {
    pub library_id: String,
    pub lib_type: LibraryType,
    pub scoring: ScoringConfig,
    pub snapshot_version: u64,
    pub embed_space: String,
    base: Arc<BaseSnapshot>,
    delta: Arc<DeltaLayer>,
    pub tombstones: usize,
    pub delta_since_cluster: usize,
}

#[derive(Clone)]
pub struct BaseSnapshot {
    pub rows: Vec<MemoryRecord>,
    pub vecs: Box<[Row512]>,
    pub id_to_idx: HashMap<i64, usize>,
    pub centers: Vec<Row512>,
    pub cluster_sizes: Vec<u32>,
    pub cluster_labels: Vec<String>,
    pub cluster_offsets: Vec<usize>,
    pub related: Vec<Vec<u32>>,
    pub related_rev: Vec<Vec<u32>>,
    pub edges: HashMap<i64, Vec<(i64, EdgeType, f32)>>,
    pub bm25: BlockMaxIndex,
    pub doc_lens: Vec<u32>,
    pub avg_doc_len: f32,
    cluster_ids: Vec<u32>,
}

// Keep the existing public snapshot field access through the shared base.
impl std::ops::Deref for LibrarySnapshot {
    type Target = BaseSnapshot;

    fn deref(&self) -> &Self::Target {
        &self.base
    }
}

impl std::ops::DerefMut for LibrarySnapshot {
    fn deref_mut(&mut self) -> &mut Self::Target {
        Arc::make_mut(&mut self.base)
    }
}

#[derive(Clone)]
struct DeltaEntry {
    record: MemoryRecord,
    vec: Row512,
    term_tf: HashMap<String, u32>,
    doc_len: u32,
}

impl DeltaEntry {
    fn new(record: MemoryRecord, vec: Row512, terms: Vec<String>) -> Self {
        let doc_len = terms.len() as u32;
        let mut term_tf = HashMap::new();
        for term in terms {
            *term_tf.entry(term).or_default() += 1;
        }
        Self { record, vec, term_tf, doc_len }
    }
}

#[derive(Clone, Default)]
struct DeltaLayer {
    // Verified-only publications share all document entries and their vectors.
    entries: Arc<Vec<DeltaEntry>>,
    id_to_delta: HashMap<i64, usize>,
    masked_base_ids: HashSet<i64>,
    verified_overrides: HashMap<i64, i64>,
    cluster_centroids: Option<Arc<(Vec<Row512>, Vec<u32>)>>,
}

impl DeltaLayer {
    fn remove(&mut self, base: &BaseSnapshot, id: i64) {
        self.verified_overrides.remove(&id);
        if base.id_to_idx.contains_key(&id) {
            self.masked_base_ids.insert(id);
        }
        if let Some(index) = self.id_to_delta.remove(&id) {
            let entries = Arc::make_mut(&mut self.entries);
            entries.swap_remove(index);
            if let Some(moved) = entries.get(index) {
                self.id_to_delta.insert(moved.record.id, index);
            }
        }
    }

    fn upsert(&mut self, base: &BaseSnapshot, entry: DeltaEntry) {
        let id = entry.record.id;
        self.remove(base, id);
        if entry.record.status == MemoryStatus::Active && entry.record.archived_at.is_none() {
            let entries = Arc::make_mut(&mut self.entries);
            self.id_to_delta.insert(id, entries.len());
            entries.push(entry);
        }
    }

    fn base_visible(&self, id: i64) -> bool {
        self.masked_base_ids.is_empty() || !self.masked_base_ids.contains(&id)
    }

    fn verified_at(&self, row: &MemoryRecord) -> i64 {
        self.verified_overrides.get(&row.id).copied().unwrap_or(row.verified_at)
    }

    fn centers<'a>(&'a self, base: &'a BaseSnapshot) -> &'a [Row512] {
        self.cluster_centroids.as_ref().map_or(&base.centers, |c| &c.0)
    }
}

impl LibrarySnapshot {
    fn active_count(&self) -> usize {
        self.base.rows.len() - self.delta.masked_base_ids.len() + self.delta.entries.len()
    }

    fn indexed_rows(&self) -> impl Iterator<Item = (usize, &MemoryRecord)> {
        self.base.rows.iter().enumerate()
            .filter(|(_, row)| self.delta.base_visible(row.id))
            .chain(self.delta.entries.iter().enumerate()
                .map(|(i, entry)| (self.base.rows.len() + i, &entry.record)))
    }

    fn index_of(&self, id: i64) -> Option<usize> {
        self.delta.id_to_delta.get(&id).map(|&i| self.base.rows.len() + i)
            .or_else(|| self.delta.base_visible(id).then(|| self.base.id_to_idx.get(&id).copied()).flatten())
    }

    fn row(&self, index: usize) -> &MemoryRecord {
        if index < self.base.rows.len() {
            &self.base.rows[index]
        } else {
            &self.delta.entries[index - self.base.rows.len()].record
        }
    }

    fn vector(&self, index: usize) -> &Row512 {
        if index < self.base.rows.len() {
            &self.base.vecs[index]
        } else {
            &self.delta.entries[index - self.base.rows.len()].vec
        }
    }

    fn agent_view(&self, row: &MemoryRecord) -> AgentMemoryView {
        AgentMemoryView { verified_at: self.delta.verified_at(row), ..AgentMemoryView::from(row) }
    }
}

#[derive(Clone)]
pub struct QueryVisOverlay {
    pub query_vec: Row512,
    pub probed_clusters: Vec<u32>,
    pub hit_ids: Vec<i64>,
    pub association_edges: Vec<(i64, i64)>,
}

#[derive(Clone)]
pub struct LibraryRuntime {
    library_id: String,
    lib_type: LibraryType,
    models: OnnxRagModels,
    snapshot: Arc<ArcSwap<LibrarySnapshot>>,
    write_db: Arc<Mutex<LibraryDb>>,
    read_db: Arc<Mutex<LibraryDb>>,
    pending_recalls: Arc<Mutex<Vec<Vec<i64>>>>,
    flushing_recalls: Arc<AtomicBool>,
    rebuilding: Arc<AtomicBool>,
    last_query_overlay: Arc<Mutex<Option<QueryVisOverlay>>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AddMemoryResult {
    pub memory: AgentMemoryView,
    pub action: ConflictAction,
    pub superseded_id: Option<i64>,
}

fn indexed_terms(row: &MemoryRecord, lib_type: LibraryType) -> Vec<String> {
    tokenize_for_index(&row.content, lib_type, &row.entities, &row.tags, &row.fact_key, &row.subject)
}

fn db_seq(db: &LibraryDb) -> Result<u64> {
    Ok(db.get_meta("seq")?.and_then(|value| value.parse().ok()).unwrap_or(0))
}

fn now() -> i64 {
    Utc::now().timestamp()
}

fn ms(start: Instant) -> f64 {
    start.elapsed().as_secs_f64() * 1000.0
}
fn matches_filters(row: &MemoryRecord, filters: &QueryFilters, delta: &DeltaLayer) -> bool {
    (!matches!(row.status, MemoryStatus::Deleted)
        && (filters.include_archived || row.status == MemoryStatus::Active))
        && filters.scope.as_ref().is_none_or(|scope| row.scope == *scope)
        && filters.subject.as_ref().is_none_or(|subject| row.subject == *subject)
        && filters.fact_key_prefix.as_ref().is_none_or(|prefix| row.fact_key.starts_with(prefix))
        && (filters.tags_any.is_empty() || filters.tags_any.iter().any(|tag| row.tags.contains(tag)))
        && filters.tags_all.iter().all(|tag| row.tags.contains(tag))
        && (filters.entities_any.is_empty()
            || filters.entities_any.iter().any(|entity| row.entities.contains(entity)))
        && filters.min_weight.is_none_or(|weight| row.weight >= weight)
        && filters.at_time.as_ref().is_none_or(|at| {
            row.effective_at <= at.timestamp()
                && row.archived_at.is_none_or(|end| end > at.timestamp())
        })
        && filters.time_range.as_ref().is_none_or(|range| {
            let timestamp = match range.field {
                TimeField::CreatedAt => row.created_at,
                TimeField::UpdatedAt => row.updated_at,
                TimeField::VerifiedAt => delta.verified_at(row),
                TimeField::EffectiveAt => row.effective_at,
            };
            range.from.as_ref().is_none_or(|from| timestamp >= from.timestamp())
                && range.to.as_ref().is_none_or(|to| timestamp <= to.timestamp())
        })
}

fn hit_rate(row: &MemoryRecord) -> f64 {
    (row.decayed_hit + 1.0) / (row.decayed_recall + 2.0)
}

fn compare_hits(
    a: &MemoryRecord, a_score: f64, b: &MemoryRecord, b_score: f64, req: &RagQueryRequest, delta: &DeltaLayer,
) -> Ordering {
    let order = match req.sort_by {
        SortBy::Score => a_score.total_cmp(&b_score),
        SortBy::CreatedAt => a.created_at.cmp(&b.created_at),
        SortBy::UpdatedAt => a.updated_at.cmp(&b.updated_at),
        SortBy::VerifiedAt => delta.verified_at(a).cmp(&delta.verified_at(b)),
        SortBy::EffectiveAt => a.effective_at.cmp(&b.effective_at),
        SortBy::HitCount => a.hit_count.cmp(&b.hit_count),
        SortBy::HitRate => hit_rate(a).total_cmp(&hit_rate(b)),
    };
    match req.sort_order {
        SortOrder::Asc => order,
        SortOrder::Desc => order.reverse(),
    }.then_with(|| b.id.cmp(&a.id))
}

fn query_hit(
    row: &MemoryRecord, score: f64, breakdown: Option<ScoreBreakdown>, req: &RagQueryRequest, delta: &DeltaLayer,
) -> QueryHitItem {
    QueryHitItem {
        memory: AgentMemoryView { verified_at: delta.verified_at(row), ..AgentMemoryView::from(row) },
        score,
        breakdown,
        hit_rate: (!req.compact && req.sort_by == SortBy::HitRate).then(|| hit_rate(row)),
    }
}

fn contains_ascii_ci(haystack: &[u8], needle: &[u8]) -> bool {
    let Some(&first) = needle.first() else { return true };
    if needle.len() > haystack.len() {
        return false;
    }
    let lower = first.to_ascii_lowercase();
    let upper = first.to_ascii_uppercase();
    haystack[..=haystack.len() - needle.len()].iter().enumerate().any(|(i, &byte)| {
        (byte == lower || byte == upper)
            && haystack[i + 1..i + needle.len()].eq_ignore_ascii_case(&needle[1..])
    })
}

fn has_cased_letters(text: &str) -> bool {
    text.chars().any(|c| c.is_alphabetic() && (c.is_uppercase() || c.is_lowercase()))
}

fn hard_match<T: std::borrow::Borrow<MemoryRecord>>(
    rows: impl IntoIterator<Item = T>,
    req: &RagQueryRequest,
    include_breakdown: bool,
    timing: &mut QueryTimingMeta,
    delta: &DeltaLayer,
) -> Result<Vec<QueryHitItem>> {
    let start = Instant::now();
    let default_spec = HardMatchSpec::default();
    let spec = req.hard_match.as_ref().unwrap_or(&default_spec);
    let regex = if spec.match_type == HardMatchType::Regex {
        if req.query.len() > 256 {
            return Err(CoreError::invalid_input("Regex pattern exceeds 256 bytes"));
        }
        Some(regex::RegexBuilder::new(&req.query)
            .case_insensitive(!spec.case_sensitive)
            .size_limit(1 << 20)
            .dfa_size_limit(1 << 20)
            .build()?)
    } else {
        None
    };
    let deadline = Instant::now() + Duration::from_millis(300);
    let check_timeout = || {
        if regex.is_some() && Instant::now() >= deadline {
            return Err(CoreError::new("REGEX_TIMEOUT", "Regex scan exceeded 300 ms"));
        }
        Ok(())
    };
    let literal = spec.case_sensitive || !has_cased_letters(&req.query);
    let ascii_ci = !literal && req.query.is_ascii();
    let folded = (!literal && !ascii_ci && regex.is_none()).then(|| req.query.to_lowercase());
    let matches = |field: &str| {
        if let Some(regex) = &regex {
            return regex.is_match(field);
        }
        if ascii_ci {
            let needle = req.query.as_bytes();
            let text = field.as_bytes();
            return match spec.match_type {
                HardMatchType::Exact => text.eq_ignore_ascii_case(needle),
                HardMatchType::Contains => contains_ascii_ci(text, needle),
                HardMatchType::Prefix => text.get(..needle.len()).is_some_and(|prefix| prefix.eq_ignore_ascii_case(needle)),
                HardMatchType::Regex => unreachable!(),
            };
        }
        let lower;
        let (text, needle) = if let Some(needle) = &folded {
            lower = field.to_lowercase();
            (lower.as_str(), needle.as_str())
        } else {
            (field, req.query.as_str())
        };
        match spec.match_type {
            HardMatchType::Exact => text == needle,
            HardMatchType::Contains => text.contains(needle),
            HardMatchType::Prefix => text.starts_with(needle),
            HardMatchType::Regex => unreachable!(),
        }
    };
    let mut hits = Vec::new();
    for row in rows {
        check_timeout()?;
        timing.scanned_rows += 1;
        let record = row.borrow();
        if !matches_filters(record, &req.filters, delta) {
            continue;
        }
        let mut matched = false;
        for field in &spec.fields {
            use HardMatchField::*;
            let values = match field {
                Content => std::slice::from_ref(&record.content),
                Subject => std::slice::from_ref(&record.subject),
                FactKey => std::slice::from_ref(&record.fact_key),
                Entities => &record.entities,
                Tags => &record.tags,
            };
            for value in values {
                check_timeout()?;
                if matches(value) {
                    matched = true;
                    break;
                }
            }
            if matched {
                break;
            }
        }
        if matched {
            hits.push(row);
        }
    }
    check_timeout()?;
    let compare = |a: &T, b: &T| compare_hits(a.borrow(), 1.0, b.borrow(), 1.0, req, delta);
    if hits.len() > req.top_k {
        hits.select_nth_unstable_by(req.top_k, compare);
        hits.truncate(req.top_k);
    }
    hits.sort_unstable_by(compare);
    timing.retrieval_ms = ms(start);
    Ok(hits.iter().take(req.top_k)
        .map(|row| query_hit(row.borrow(), 1.0, include_breakdown.then(ScoreBreakdown::default), req, delta))
        .collect())
}

fn dense_search(
    snap: &LibrarySnapshot, query: &Row512, req: &RagQueryRequest, timing: &mut QueryTimingMeta,
) -> Vec<(usize, f64)> {
    let centers = snap.delta.centers(&snap.base);
    let k = centers.len();
    let mut ranges = Vec::new();
    if k > 1 && snap.rows.len() >= 64 {
        let mut similarities = vec![0.0; k];
        gemv_1x4(query, centers, &mut similarities);
        let mut clusters: Vec<_> = (0..k).collect();
        clusters.sort_unstable_by(|&a, &b| similarities[b].total_cmp(&similarities[a]).then(a.cmp(&b)));
        let n_probe = ((k as f64 * 0.25).round() as usize).clamp(4, 16).min(k);
        for &cluster in &clusters[..n_probe] {
            timing.probed_clusters.push(snap.cluster_ids[cluster]);
            ranges.push(snap.cluster_offsets[cluster]..snap.cluster_offsets[cluster + 1]);
        }
        ranges.push(snap.cluster_offsets[k]..snap.rows.len());
    } else {
        ranges.push(0..snap.rows.len());
    }
    let mut top = BinaryHeap::new();
    let mut similarities = Vec::new();
    for range in ranges {
        timing.scanned_rows += range.len();
        similarities.resize(range.len(), 0.0);
        gemv_1x4(query, &snap.vecs[range.clone()], &mut similarities);
        for (index, &score) in range.zip(&similarities) {
            if snap.delta.base_visible(snap.rows[index].id)
                && matches_filters(&snap.rows[index], &req.filters, &snap.delta)
            {
                push_top(&mut top, RETRIEVAL_LIMIT, Ranked { index, score: f64::from(score) });
            }
        }
    }
    timing.scanned_rows += snap.delta.entries.len();
    for (i, entry) in snap.delta.entries.iter().enumerate() {
        if matches_filters(&entry.record, &req.filters, &snap.delta) {
            push_top(&mut top, RETRIEVAL_LIMIT, Ranked {
                index: snap.rows.len() + i,
                score: f64::from(dot512(query, &entry.vec)),
            });
        }
    }
    sorted_top(top)
}

#[derive(Default)]
struct Candidate {
    index: usize,
    rrf: f64,
    score: f64,
    breakdown: ScoreBreakdown,
    redundancy: f64,
}

fn score_candidate(
    snap: &LibrarySnapshot,
    candidate: &mut Candidate,
    rerank: Option<f64>,
    timestamp: i64,
) {
    let scoring = snap.scoring;
    let row = snap.row(candidate.index);
    let date = match snap.lib_type {
        LibraryType::Tips => snap.delta.verified_at(row),
        LibraryType::Notes => row.effective_at,
    };
    let half_life = if row.weight >= 1.5 || row.tags.iter().any(|tag| matches!(tag.as_str(), "core" | "long_term")) {
        scoring.long_term_half_life_days
    } else {
        scoring.half_life_days
    };
    let age_days = timestamp.saturating_sub(date).max(0) as f64 / 86400.0;
    let parts = &mut candidate.breakdown;
    parts.rerank = rerank;
    parts.dense = parts.dense.clamp(0.0, 1.0);
    parts.bm25 /= parts.bm25 + 2.0;
    parts.recency = 0.5_f64.powf(age_days / half_life.max(f64::MIN_POSITIVE));
    parts.feedback = hit_rate(row);
    parts.weight = (row.weight / 2.0).clamp(0.0, 1.0);
    let weights = [scoring.w_dense, scoring.w_bm25, scoring.w_recency, scoring.w_feedback, scoring.w_manual];
    let dimensions = [parts.dense, parts.bm25, parts.recency, parts.feedback, parts.weight];
    let weighted: f64 = weights.iter().zip(dimensions).map(|(weight, value)| weight * value).sum();
    candidate.score = match rerank {
        Some(rr) => {
            let raw = weighted + scoring.w_rerank * rr;
            if !parts.exact_key_floor_applied && rr < 0.05 {
                raw * (rr / 0.05).sqrt().clamp(0.05, 1.0)
            } else {
                raw
            }
        }
        None => {
            let sum: f64 = weights.iter().sum();
            if sum > 0.0 { weighted / sum } else { dimensions.iter().sum::<f64>() / 5.0 }
        }
    };
    if parts.exact_key_floor_applied {
        candidate.score = candidate.score.max(scoring.exact_key_floor);
    }
}

fn matches_target_key(row: &MemoryRecord, keys: &[String]) -> bool {
    [&row.content, &row.fact_key].into_iter().chain(&row.entities).any(|field| {
        keys.iter().any(|key| {
            if key.is_ascii() {
                contains_ascii_ci(field.as_bytes(), key.as_bytes())
            } else {
                field.contains(key) || field.to_lowercase().contains(&key.to_lowercase())
            }
        })
    })
}

fn mmr_select(
    mut candidates: Vec<Candidate>, snap: &LibrarySnapshot, top_k: usize, lambda: f64,
) -> Vec<Candidate> {
    let mut selected = Vec::with_capacity(top_k.min(candidates.len()));
    while !candidates.is_empty() && selected.len() < top_k {
        let best = if selected.is_empty() {
            0
        } else {
            let mmr = |c: &Candidate| lambda * c.score - (1.0 - lambda) * c.redundancy;
            (0..candidates.len()).max_by(|&a, &b| {
                mmr(&candidates[a]).total_cmp(&mmr(&candidates[b])).then_with(|| b.cmp(&a))
            }).unwrap()
        };
        let picked = candidates.remove(best);
        for candidate in &mut candidates {
            let similarity = dot512(snap.vector(picked.index), snap.vector(candidate.index));
            candidate.redundancy = candidate.redundancy.max(f64::from(similarity));
        }
        selected.push(picked);
    }
    selected
}

fn find_associations(
    snap: &LibrarySnapshot, hits: &[QueryHitItem], filters: &QueryFilters,
) -> Vec<AssociationHitItem> {
    let hit_ids: HashSet<_> = hits.iter().map(|hit| hit.memory.id).collect();
    let mut associations = Vec::new();
    for hit in hits {
        let source_id = hit.memory.id;
        for &(id, edge_type, similarity) in snap.edges.get(&source_id).into_iter().flatten() {
            if hit_ids.contains(&id) {
                continue;
            }
            if let Some(index) = snap.index_of(id) {
                let row = snap.row(index);
                if matches_filters(row, filters, &snap.delta) {
                    associations.push(AssociationHitItem {
                        memory: snap.agent_view(row),
                        source_id,
                        edge_type,
                        similarity,
                        score: 0.5 * hit.score + 0.5 * f64::from(similarity),
                    });
                }
            }
        }
    }
    associations.sort_by(|a, b| b.score.total_cmp(&a.score).then(a.memory.id.cmp(&b.memory.id)));
    let mut seen = HashSet::new();
    associations.into_iter().filter(|item| seen.insert(item.memory.id)).take(EDGE_LIMIT).collect()
}

fn build_base_snapshot(
    db: &LibraryDb,
    library_id: &str,
    lib_type: LibraryType,
    scoring: ScoringConfig,
    models: &OnnxRagModels,
    include_archived: bool,
) -> Result<LibrarySnapshot> {
    let embed_space = models.embed_space();
    let snapshot_version = db_seq(db)?;
    let mut source = db.load_all_for_snapshot(include_archived)?;
    let same_space = db.get_meta("embed_space")?.is_none_or(|space| space == embed_space);
    let clusters = if same_space { db.load_clusters()? } else { Vec::new() };
    let cluster_ids: Vec<_> = clusters.iter().map(|entry| entry.0).collect();
    let mut centers = Vec::with_capacity(clusters.len());
    let mut cluster_labels = Vec::with_capacity(clusters.len());
    for (_, center, _, label) in clusters {
        centers.push(center);
        cluster_labels.push(label);
    }
    let partition = |entry: &SnapshotRow| {
        if entry.record.embed_space.is_empty() || entry.record.embed_space == embed_space {
            entry.record.cluster_id.and_then(|id| cluster_ids.binary_search(&id).ok())
        } else {
            None
        }.unwrap_or(cluster_ids.len())
    };
    source.sort_by_key(|entry| (partition(entry), entry.record.id));
    let mut cluster_sizes = vec![0; centers.len()];
    let mut rows = Vec::with_capacity(source.len());
    let mut vecs = Vec::with_capacity(source.len());
    for entry in source {
        if let Some(size) = cluster_sizes.get_mut(partition(&entry)) {
            *size += 1;
        }
        vecs.push(snapshot_vector(&entry, &embed_space, models));
        rows.push(entry.record);
    }
    let mut cluster_offsets = vec![0];
    for &size in &cluster_sizes {
        cluster_offsets.push(cluster_offsets.last().unwrap() + size as usize);
    }
    let (related, related_rev) = build_related_clusters(&centers, RELATED_LIMIT);
    let id_to_idx: HashMap<_, _> = rows.iter().enumerate().map(|(i, row)| (row.id, i)).collect();
    let mut edges = HashMap::<_, Vec<_>>::new();
    for (src, dst, kind, sim) in db.load_all_edges()? {
        if id_to_idx.contains_key(&src) && id_to_idx.contains_key(&dst)
            && (same_space || kind != EdgeType::Semantic)
        {
            edges.entry(src).or_default().push((dst, kind, sim));
            edges.entry(dst).or_default().push((src, kind, sim));
        }
    }
    let tokenize = |rows: &[MemoryRecord]| -> Vec<_> {
        rows.iter().map(|row| term_counts(indexed_terms(row, lib_type))).collect()
    };
    let workers = std::thread::available_parallelism().map_or(1, |n| n.get().min(8));
    let documents = if rows.len() >= 512 && workers > 1 {
        std::thread::scope(|scope| {
            let tasks: Vec<_> = rows.chunks(rows.len().div_ceil(workers))
                .map(|chunk| scope.spawn(|| tokenize(chunk))).collect();
            tasks.into_iter().flat_map(|task| task.join().unwrap()).collect()
        })
    } else {
        tokenize(&rows)
    };
    let (bm25, doc_lens, avg_doc_len) = BlockMaxIndex::from_counts(&documents);
    let cluster_at = db.get_meta("cluster_at")?.and_then(|value| value.parse::<usize>().ok()).unwrap_or(0);
    let delta_since_cluster = db.get_meta("cluster_seq")?
        .and_then(|value| value.parse::<u64>().ok())
        .map_or(rows.len().abs_diff(cluster_at), |seq| snapshot_version.saturating_sub(seq) as usize);
    Ok(LibrarySnapshot {
        library_id: library_id.to_owned(), lib_type, scoring, snapshot_version, embed_space,
        tombstones: cluster_at.saturating_sub(rows.len()),
        base: Arc::new(BaseSnapshot {
            rows, vecs: vecs.into_boxed_slice(), id_to_idx, centers, cluster_ids,
            cluster_sizes, cluster_labels, cluster_offsets, related, related_rev, edges, bm25,
            doc_lens, avg_doc_len,
        }),
        delta: Arc::default(),
        delta_since_cluster,
    })
}

fn snapshot_vector(entry: &SnapshotRow, embed_space: &str, models: &OnnxRagModels) -> Row512 {
    entry.vec.filter(|_| entry.record.embed_space.is_empty() || entry.record.embed_space == embed_space)
        .unwrap_or_else(|| models.embed_passage(&entry.record.content))
}

impl LibraryRuntime {
    pub fn open(info: &LibraryInfo, db_path: PathBuf, models: OnnxRagModels) -> Result<Self> {
        let write_db = LibraryDb::open(&db_path)?;
        let read_db = LibraryDb::open(&db_path)?;
        let snapshot = build_base_snapshot(&write_db, &info.id, info.lib_type, info.scoring, &models, false)?;
        Ok(Self {
            library_id: info.id.clone(),
            lib_type: info.lib_type,
            models,
            snapshot: Arc::new(ArcSwap::from_pointee(snapshot)),
            write_db: Arc::new(Mutex::new(write_db)),
            read_db: Arc::new(Mutex::new(read_db)),
            pending_recalls: Arc::new(Mutex::new(Vec::new())),
            flushing_recalls: Arc::new(AtomicBool::new(false)),
            rebuilding: Arc::new(AtomicBool::new(false)),
            last_query_overlay: Arc::new(Mutex::new(None)),
        })
    }

    pub fn update_scoring(&self, scoring: ScoringConfig) {
        let _guard = lock(&self.write_db);
        let mut snapshot = (*self.snapshot.load_full()).clone();
        snapshot.scoring = scoring;
        self.snapshot.store(Arc::new(snapshot));
    }

    pub fn reload_snapshot(&self) -> Result<()> {
        self.flush_pending_recalls();
        let db = lock(&self.write_db);
        self.refresh(&db)
    }

    fn read_snapshot(&self, db: &LibraryDb, include_archived: bool) -> Result<LibrarySnapshot> {
        build_base_snapshot(
            db,
            &self.library_id,
            self.lib_type,
            self.snapshot.load().scoring,
            &self.models,
            include_archived,
        )
    }

    fn refresh(&self, db: &LibraryDb) -> Result<()> {
        self.snapshot.store(Arc::new(self.read_snapshot(db, false)?));
        Ok(())
    }

    fn publish_delta_or_compact(
        &self,
        db: &LibraryDb,
        base_snap: &LibrarySnapshot,
        next_delta: DeltaLayer,
        tombstones_add: usize,
        delta_cluster_add: usize,
        force_compact: bool,
    ) -> Result<()> {
        if force_compact
            || next_delta.entries.len() >= DELTA_LIMIT
            || next_delta.masked_base_ids.len() >= DELTA_LIMIT
        {
            return self.refresh(db);
        }
        let mut published = base_snap.clone();
        published.snapshot_version = db_seq(db)?;
        published.delta = Arc::new(next_delta);
        published.tombstones = published.tombstones.saturating_add(tombstones_add);
        published.delta_since_cluster = published.delta_since_cluster.saturating_add(delta_cluster_add);
        self.snapshot.store(Arc::new(published));
        Ok(())
    }

    fn enqueue_recalls(&self, hit_ids: Vec<i64>) {
        if hit_ids.is_empty() {
            return;
        }
        let queued_total = {
            let mut pending = lock(&self.pending_recalls);
            pending.push(hit_ids);
            pending.iter().map(Vec::len).sum::<usize>()
        };
        if queued_total >= RECALL_FLUSH_THRESHOLD
            && !self.flushing_recalls.swap(true, AtomicOrdering::AcqRel)
        {
            let cloned = self.clone();
            std::thread::spawn(move || {
                cloned.flush_pending_recalls();
                cloned.flushing_recalls.store(false, AtomicOrdering::Release);
            });
        }
    }

    pub fn flush_pending_recalls(&self) {
        let db = lock(&self.write_db);
        let batches = {
            let mut pending = lock(&self.pending_recalls);
            if pending.is_empty() {
                return;
            }
            std::mem::take(&mut *pending)
        };
        let ts = now();
        if db.write_transaction(|_| {
            for ids in &batches {
                db.record_recalls(ids, ts)?;
            }
            Ok(())
        }).is_err() {
            lock(&self.pending_recalls).extend(batches);
        }
    }

    pub fn query(&self, req: &RagQueryRequest, record_telemetry: bool, include_breakdown: bool) -> Result<RagQueryResponse> {
        let started = Instant::now();
        let mut timing = QueryTimingMeta { rerank_skipped: true, ..Default::default() };
        let snap = if req.mode == QueryMode::Hybrid && req.filters.include_archived {
            let db = lock(&self.read_db);
            Arc::new(self.read_snapshot(&db, true)?)
        } else {
            self.snapshot.load_full()
        };
        let (hits, query_vec) = match req.mode {
            QueryMode::HardMatch => {
                let hits = if req.filters.include_archived {
                    let rows = lock(&self.read_db).load_all_for_snapshot(true)?;
                    let empty_delta = DeltaLayer::default();
                    hard_match(rows.into_iter().map(|row| row.record), req, include_breakdown, &mut timing, &empty_delta)?
                } else {
                    hard_match(
                        snap.indexed_rows().map(|(_, row)| row),
                        req,
                        include_breakdown,
                        &mut timing,
                        &snap.delta,
                    )?
                };
                (hits, ZERO_ROW)
            }
            QueryMode::Hybrid => self.hybrid_query(&snap, req, include_breakdown, &mut timing),
        };
        let associations = if req.include_associations {
            find_associations(&snap, &hits, &req.filters)
        } else {
            Vec::new()
        };
        let hit_ids: Vec<_> = hits.iter().map(|hit| hit.memory.id).collect();
        if record_telemetry && !hit_ids.is_empty() {
            self.enqueue_recalls(hit_ids.clone());
        }
        *lock(&self.last_query_overlay) = Some(QueryVisOverlay {
            query_vec,
            probed_clusters: timing.probed_clusters.clone(),
            hit_ids,
            association_edges: associations.iter().map(|item| (item.source_id, item.memory.id)).collect(),
        });
        timing.total_ms = ms(started);
        Ok(RagQueryResponse {
            library_id: self.library_id.clone(),
            lib_type: self.lib_type,
            hits,
            associations,
            timing: Some(timing),
        })
    }

    fn hybrid_query(
        &self, snap: &LibrarySnapshot, req: &RagQueryRequest,
        include_breakdown: bool, timing: &mut QueryTimingMeta,
    ) -> (Vec<QueryHitItem>, Row512) {
        let (q_vec, cache_hit, embed_ms) = self.models.embed_query(&req.query);
        timing.embedding_cache_hit = cache_hit;
        timing.embedding_ms = embed_ms;
        let started = Instant::now();
        let dense = dense_search(snap, &q_vec, req, timing);
        let q_tokens = tokenize_query(&req.query, snap.lib_type);
        let mut bm25 = snap.bm25.search_filtered(
            &q_tokens.tokens,
            &snap.doc_lens,
            snap.avg_doc_len,
            RETRIEVAL_LIMIT,
            |idx| snap.delta.base_visible(snap.rows[idx].id) && matches_filters(&snap.rows[idx], &req.filters, &snap.delta),
        );
        if !snap.delta.entries.is_empty() && !q_tokens.tokens.is_empty() {
            let total_docs = (snap.active_count()).max(1) as f64;
            let avg_len = if snap.avg_doc_len > 0.0 {
                snap.avg_doc_len
            } else {
                let sum: u64 = snap.delta.entries.iter().map(|e| u64::from(e.doc_len)).sum();
                (sum as f64 / snap.delta.entries.len().max(1) as f64) as f32
            };
            let mut delta_hits = Vec::new();
            for (i, entry) in snap.delta.entries.iter().enumerate() {
                if !matches_filters(&entry.record, &req.filters, &snap.delta) {
                    continue;
                }
                let mut score = 0.0;
                for token in &q_tokens.tokens {
                    if !token.weight.is_finite() || token.weight <= 0.0 {
                        continue;
                    }
                    if let Some(&tf) = entry.term_tf.get(&token.term) {
                        let idf = snap.bm25.terms.get(&token.term).map_or_else(
                            || ((total_docs - 1.0 + 0.5) / 1.5 + 1.0).ln(),
                            |p| p.idf,
                        );
                        score += f64::from(token.weight) * idf * bm25_tf(tf, entry.doc_len, avg_len);
                    }
                }
                if score > 0.0 {
                    delta_hits.push((snap.rows.len() + i, score));
                }
            }
            if !delta_hits.is_empty() {
                bm25.extend(delta_hits);
                bm25.sort_unstable_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(&b.0)));
                bm25.truncate(RETRIEVAL_LIMIT);
            }
        }
        let mut by_index = HashMap::<usize, Candidate>::new();
        for (rank, &(index, score)) in dense.iter().enumerate() {
            by_index.insert(index, Candidate {
                index,
                rrf: snap.scoring.rrf_dense / (40.0 + (rank + 1) as f64),
                breakdown: ScoreBreakdown { dense: score, ..Default::default() },
                ..Default::default()
            });
        }
        for (rank, (index, score)) in bm25.into_iter().enumerate() {
            let candidate = by_index.entry(index).or_insert_with(|| Candidate {
                index,
                breakdown: ScoreBreakdown { dense: f64::from(dot512(&q_vec, snap.vector(index))), ..Default::default() },
                ..Default::default()
            });
            candidate.rrf += snap.scoring.rrf_bm25 / (40.0 + (rank + 1) as f64);
            candidate.breakdown.bm25 = score;
        }
        let mut candidates: Vec<_> = by_index.into_values().collect();
        candidates.sort_unstable_by(|a, b| b.rrf.total_cmp(&a.rrf).then(a.index.cmp(&b.index)));
        candidates.truncate(RERANK_LIMIT);
        timing.retrieval_ms = ms(started);

        let keys = &q_tokens.target_keys;
        let mut exact_key_count = 0usize;
        if !keys.is_empty() {
            for candidate in &mut candidates {
                if matches_target_key(snap.row(candidate.index), keys) {
                    candidate.breakdown.exact_key_floor_applied = true;
                    exact_key_count += 1;
                }
            }
        }

        let dense_confident = dense.first().is_some_and(|&(_, first)| {
            first >= 0.88 && first - dense.get(1).map_or(0.0, |&(_, score)| score) >= 0.12
        });
        let tips_unique_exact = snap.lib_type == LibraryType::Tips && !keys.is_empty() && exact_key_count == 1;
        let should_rerank = match req.rerank {
            RerankMode::Off => false,
            RerankMode::On => !candidates.is_empty(),
            RerankMode::Auto => {
                self.models.is_rerank_onnx_ready()
                    && candidates.len() > 1
                    && !dense_confident
                    && !tips_unique_exact
            }
        };
        let rerank = if should_rerank {
            let docs: Vec<_> = candidates.iter().map(|candidate| {
                let row = snap.row(candidate.index);
                condense_for_rerank(&row.content, &req.query, snap.lib_type, &row.subject, 180)
            }).collect();
            let refs: Vec<_> = docs.iter().map(String::as_str).collect();
            self.models.rerank(&req.query, &refs).map(|(scores, elapsed)| {
                timing.rerank_skipped = false;
                timing.rerank_ms = elapsed;
                scores
            })
        } else {
            None
        };
        let timestamp = now();
        for (idx, candidate) in candidates.iter_mut().enumerate() {
            let rerank_score = rerank.as_ref().and_then(|scores| scores.get(idx)).copied();
            score_candidate(snap, candidate, rerank_score, timestamp);
        }
        candidates.sort_by(|a, b| b.score.total_cmp(&a.score));
        if let Some(top) = candidates.first() {
            let tau = snap.scoring.min_score_floor.max(top.score * snap.scoring.min_score_ratio);
            timing.threshold = Some(tau);
            let before = candidates.len();
            let fallback = top.score >= 0.25;
            let mut rank = 0;
            candidates.retain(|candidate| {
                rank += 1;
                candidate.score >= tau || candidate.breakdown.exact_key_floor_applied || (rank == 1 && fallback)
            });
            timing.filtered_count = before - candidates.len();
        }
        let mut selected = mmr_select(candidates, snap, req.top_k, snap.scoring.mmr_lambda);
        if req.sort_by != SortBy::Score {
            selected.sort_by(|a, b| compare_hits(snap.row(a.index), a.score, snap.row(b.index), b.score, req, &snap.delta));
        }
        let hits = selected.into_iter().map(|candidate| query_hit(
            snap.row(candidate.index),
            candidate.score,
            include_breakdown.then_some(candidate.breakdown),
            req,
            &snap.delta,
        )).collect();
        (hits, q_vec)
    }

    pub fn add_memory(&self, req: &AddMemoryRequest, platform: &str, key_id: &str) -> Result<AddMemoryResult> {
        let db = lock(&self.write_db);
        let snap = self.snapshot.load_full();
        let mut next_delta = (*snap.delta).clone();
        let result = db.write_transaction(|_| {
            self.add_memory_with_delta(&db, req, platform, key_id, &snap, &mut next_delta)
        })?;
        let (tombstones_add, cluster_add) = match result.action {
            ConflictAction::Skip => (0, 0),
            ConflictAction::Supersede => (1, 1),
            ConflictAction::Merge | ConflictAction::InsertNew | ConflictAction::Auto => (0, 1),
        };
        let force_compact = result.action != ConflictAction::Skip
            && (next_delta.entries.len() >= DELTA_LIMIT || next_delta.masked_base_ids.len() >= DELTA_LIMIT);
        self.publish_delta_or_compact(&db, &snap, next_delta, tombstones_add, cluster_add, force_compact)?;
        drop(db);
        if result.action != ConflictAction::Skip {
            self.maybe_spawn_rebuild();
        }
        Ok(result)
    }

    fn add_memory_with_delta(
        &self,
        db: &LibraryDb,
        req: &AddMemoryRequest,
        platform: &str,
        key_id: &str,
        snap: &LibrarySnapshot,
        delta: &mut DeltaLayer,
    ) -> Result<AddMemoryResult> {
        validate_memory_content(&req.content)?;
        let ts = now();
        let verified_at = req.verified_at.as_ref().map_or(ts, |date| date.timestamp());
        let hash = canonical_content_hash(&self.library_id, &req.scope, &req.subject, &req.content);
        let vector = self.models.embed_passage(&req.content);
        let embed_space = self.models.embed_space();
        let terms = tokenize_for_index(
            &req.content, self.lib_type, &req.entities, &req.tags, &req.fact_key, &req.subject,
        );
        let mut params = NewMemoryParams {
            external_key: req.external_key.as_deref(),
            content: &req.content,
            subject: &req.subject,
            fact_key: &req.fact_key,
            scope: &req.scope,
            entities: &req.entities,
            tags: &req.tags,
            created_by_platform: platform,
            created_by_key_id: key_id,
            weight: req.weight,
            effective_at: req.effective_at.as_ref().map_or(ts, |date| date.timestamp()),
            verified_at,
            now: ts,
            content_hash: &hash,
            cluster_id: None,
            embed_space: &embed_space,
            vec: Some(&vector),
            terms: &terms,
            supersedes_id: None,
        };
        let mut action = req.on_conflict;
        let mut existing = None;
        if action != ConflictAction::InsertNew {
            existing = db.find_active_by_hash(&hash)?;
            if existing.is_none() {
                if let Some(key) = req.external_key.as_deref() {
                    existing = db.find_active_by_external_key(key)?;
                }
            }
            if existing.is_none()
                && !req.fact_key.trim().is_empty()
                && (matches!(action, ConflictAction::Auto | ConflictAction::Supersede)
                    || has_negation_or_shift(&req.content))
            {
                existing = db.find_active_by_fact_key(&req.fact_key)?.into_iter()
                    .find(|row| row.content != req.content);
                if existing.is_some() {
                    action = ConflictAction::Supersede;
                }
            }
            if existing.is_none() {
                let threshold = snap.scoring.dedupe_threshold as f32;
                let mut best: Option<(&MemoryRecord, f32)> = None;
                for (row, other) in snap.base.rows.iter().zip(&snap.base.vecs[..]) {
                    if row.status == MemoryStatus::Active && delta.base_visible(row.id) {
                        let sim = dot512(&vector, other);
                        if sim >= threshold
                            && best.is_none_or(|(b_row, b_sim)| {
                                sim > b_sim || (sim == b_sim && row.id < b_row.id)
                            })
                        {
                            best = Some((row, sim));
                        }
                    }
                }
                for entry in delta.entries.iter() {
                    if entry.record.status == MemoryStatus::Active {
                        let sim = dot512(&vector, &entry.vec);
                        if sim >= threshold
                            && best.is_none_or(|(b_row, b_sim)| {
                                sim > b_sim || (sim == b_sim && entry.record.id < b_row.id)
                            })
                        {
                            best = Some((&entry.record, sim));
                        }
                    }
                }
                existing = best.map(|(row, _)| row.clone());
                if existing.is_some()
                    && matches!(action, ConflictAction::Auto | ConflictAction::Supersede)
                    && has_negation_or_shift(&req.content)
                {
                    action = ConflictAction::Supersede;
                }
            }
        }

        let (record, action, superseded_id) = if let Some(mut existing) = existing {
            match action {
                ConflictAction::Auto | ConflictAction::Skip => {
                    db.touch_verified_at(existing.id, verified_at)?;
                    delta.verified_overrides.insert(existing.id, verified_at);
                    existing.verified_at = verified_at;
                    (existing, ConflictAction::Skip, None)
                }
                ConflictAction::Merge => {
                    let edits = UpdateMemoryRequest {
                        tags: Some(merge_memory_labels(&existing.tags, &req.tags)),
                        entities: Some(merge_memory_labels(&existing.entities, &req.entities)),
                        verified_at: chrono::DateTime::from_timestamp(verified_at, 0),
                        change_note: Some("merge duplicate".into()),
                        ..Default::default()
                    };
                    let (record, upd_vec, upd_terms) = self.apply_memory_update(
                        db, &existing, &edits, platform, key_id, RevisionChangeType::Merge,
                    )?;
                    delta.upsert(&snap.base, DeltaEntry::new(record.clone(), upd_vec, upd_terms));
                    (record, ConflictAction::Merge, None)
                }
                ConflictAction::Supersede => {
                    params.supersedes_id = Some(existing.id);
                    let (record, _) = db.supersede_memory_tx(existing.id, &params, platform, key_id, "supersede")?;
                    delta.remove(&snap.base, existing.id);
                    delta.upsert(&snap.base, DeltaEntry::new(record.clone(), vector, terms));
                    (record, ConflictAction::Supersede, Some(existing.id))
                }
                ConflictAction::InsertNew => unreachable!("insert_new bypasses deduplication"),
            }
        } else {
            if !delta.centers(&snap.base).is_empty() {
                let mut pair = match delta.cluster_centroids.as_ref() {
                    Some(existing_pair) => (**existing_pair).clone(),
                    None => (snap.base.centers.clone(), snap.base.cluster_sizes.clone()),
                };
                let cid = online_assign_and_update(&vector, &mut pair.0, &mut pair.1);
                db.update_cluster_centroid(cid, &pair.0[cid as usize], pair.1[cid as usize], ts)?;
                delta.cluster_centroids = Some(Arc::new(pair));
                params.cluster_id = Some(cid);
            }
            let record = db.insert_memory(&params)?;
            delta.upsert(&snap.base, DeltaEntry::new(record.clone(), vector, terms));
            (record, ConflictAction::InsertNew, None)
        };
        Ok(AddMemoryResult { memory: AgentMemoryView::from(&record), action, superseded_id })
    }

    pub fn update_memory(
        &self, id: i64, req: &UpdateMemoryRequest, editor_platform: &str, editor_key_id: &str,
        change_type: RevisionChangeType,
    ) -> Result<MemoryRecord> {
        let db = lock(&self.write_db);
        let existing = db.get_memory(id)?.ok_or_else(|| missing_memory(id))?;
        let (record, vector, terms) = self.apply_memory_update(&db, &existing, req, editor_platform, editor_key_id, change_type)?;
        let snap = self.snapshot.load_full();
        let mut next_delta = (*snap.delta).clone();
        next_delta.upsert(&snap.base, DeltaEntry::new(record.clone(), vector, terms));
        self.publish_delta_or_compact(&db, &snap, next_delta, 0, 1, false)?;
        Ok(record)
    }

    fn apply_memory_update(
        &self, db: &LibraryDb, existing: &MemoryRecord, req: &UpdateMemoryRequest,
        editor_platform: &str, editor_key_id: &str, change_type: RevisionChangeType,
    ) -> Result<(MemoryRecord, Row512, Vec<String>)> {
        if let Some(content) = req.content.as_deref() {
            validate_memory_content(content)?;
        }
        let content = req.content.as_deref().unwrap_or(&existing.content);
        let subject = req.subject.as_deref().unwrap_or(&existing.subject);
        let fact_key = req.fact_key.as_deref().unwrap_or(&existing.fact_key);
        let scope = req.scope.as_deref().unwrap_or(&existing.scope);
        let entities = req.entities.as_deref().unwrap_or(&existing.entities);
        let tags = req.tags.as_deref().unwrap_or(&existing.tags);
        let hash = canonical_content_hash(&self.library_id, scope, subject, content);
        let vector = self.models.embed_passage(content);
        let embed_space = self.models.embed_space();
        let terms = tokenize_for_index(content, self.lib_type, entities, tags, fact_key, subject);
        let (record, _) = db.update_memory_with_revision(&UpdateMemoryParams {
            id: existing.id,
            content,
            subject,
            fact_key,
            scope,
            entities,
            tags,
            weight: req.weight.unwrap_or(existing.weight),
            effective_at: req.effective_at.as_ref().map_or(existing.effective_at, |date| date.timestamp()),
            verified_at: req.verified_at.as_ref().map_or(existing.verified_at, |date| date.timestamp()),
            now: now(),
            editor_platform,
            editor_key_id,
            change_type,
            change_note: req.change_note.as_deref().unwrap_or_default(),
            content_hash: &hash,
            cluster_id: existing.cluster_id,
            embed_space: &embed_space,
            vec: Some(&vector),
            terms: &terms,
        })?;
        Ok((record, vector, terms))
    }

    pub fn delete_memory(&self, id: i64, hard: bool) -> Result<()> {
        let db = lock(&self.write_db);
        delete_memory_from_db(&db, id, hard)?;
        let snap = self.snapshot.load_full();
        let mut next_delta = (*snap.delta).clone();
        next_delta.remove(&snap.base, id);
        self.publish_delta_or_compact(&db, &snap, next_delta, 1, 1, false)?;
        drop(db);
        self.maybe_spawn_rebuild();
        Ok(())
    }

    pub fn record_feedback(&self, hit_ids: &[i64]) -> Result<usize> {
        if hit_ids.is_empty() {
            return Ok(0);
        }
        self.flush_pending_recalls();
        let mut unique_ids = hit_ids.to_vec();
        unique_ids.sort_unstable();
        unique_ids.dedup();
        let db = lock(&self.write_db);
        db.record_hits(&unique_ids, now())?;
        let snap = self.snapshot.load_full();
        let mut next_delta = (*snap.delta).clone();
        for &id in &unique_ids {
            if let Some(updated_rec) = db.get_memory(id)? {
                let vec = snap
                    .index_of(id)
                    .map(|idx| *snap.vector(idx))
                    .unwrap_or_else(|| self.models.embed_passage(&updated_rec.content));
                let terms = indexed_terms(&updated_rec, self.lib_type);
                next_delta.upsert(&snap.base, DeltaEntry::new(updated_rec, vec, terms));
            }
        }
        self.publish_delta_or_compact(&db, &snap, next_delta, 0, 0, false)?;
        Ok(unique_ids.len())
    }

    pub fn get_memory(&self, id: i64) -> Result<Option<MemoryRecord>> {
        self.flush_pending_recalls();
        lock(&self.read_db).get_memory(id)
    }

    pub fn list_memories_agent(
        &self, page: usize, page_size: usize, include_archived: bool, sort_by: SortBy, sort_order: SortOrder,
    ) -> Result<(Vec<AgentMemoryView>, usize)> {
        self.flush_pending_recalls();
        let filter = PaginatedFilter {
            page,
            page_size,
            status: (!include_archived).then_some(MemoryStatus::Active),
            sort_by,
            sort_order,
            ..Default::default()
        };
        let known_total = (!include_archived).then(|| self.snapshot.load().active_count());
        let (rows, total) = lock(&self.read_db).list_memories_paginated_with_known_total(&filter, known_total)?;
        Ok((rows.iter().map(AgentMemoryView::from).collect(), total))
    }

    pub fn batch_pull(&self, req: &BatchPullRequest) -> Result<BatchPullResponse> {
        let db = lock(&self.read_db);
        let snap = self.snapshot.load();
        let after_id = req.cursor.map_or(0, |cursor| cursor.id);
        let limit = req.limit.clamp(1, 2000);
        let mut rows = db.pull_memories_cursor(after_id, limit.saturating_add(1), req.include_archived)?;
        let has_more = if rows.len() == 2000 && limit == 2000 {
            let last_id = rows.last().map_or(after_id, |row| row.id);
            !db.pull_memories_cursor(last_id, 1, req.include_archived)?.is_empty()
        } else {
            rows.len() > limit
        };
        rows.truncate(limit);
        let next_cursor = rows.last().filter(|_| has_more).map(|row| BatchCursor {
            id: row.id,
            updated_at: row.updated_at,
        });
        let items = rows.into_iter().map(|row| {
            let vector = req.include_vectors.then(|| {
                snap.index_of(row.id)
                    .map(|index| *snap.vector(index))
                    .unwrap_or_else(|| self.models.embed_passage(&row.content))
                    .0
                    .to_vec()
            });
            BatchPullItem {
                memory: AgentMemoryView::from(&row),
                external_key: row.external_key,
                updated_at: row.updated_at,
                weight: row.weight,
                vector,
            }
        }).collect();
        Ok(BatchPullResponse {
            library_id: self.library_id.clone(),
            items,
            next_cursor,
            snapshot_version: snap.snapshot_version,
        })
    }

    pub fn batch_mutate(&self, req: &BatchMutateRequest, platform: &str, key_id: &str) -> Result<BatchMutateResponse> {
        let db = lock(&self.write_db);
        let payload_hash = hex::encode(Sha256::digest(serde_json::to_vec(&req.ops)?));
        if let Some((old_hash, result_json)) = db.check_batch_op(&req.client_op_id, platform)? {
            if old_hash != payload_hash {
                return Err(CoreError::new("IDEMPOTENCY_CONFLICT", "client_op_id reused with different payload"));
            }
            if !req.dry_run {
                return Ok(serde_json::from_str(&result_json)?);
            }
        }
        let mut response = BatchMutateResponse {
            library_id: self.library_id.clone(),
            client_op_id: req.client_op_id.clone(),
            committed: false,
            dry_run: req.dry_run,
            results: Vec::with_capacity(req.ops.len()),
        };
        for (index, op) in req.ops.iter().enumerate() {
            let (id, validation) = match op {
                BatchMutateOp::Upsert(add) => (None, validate_memory_content(&add.content)),
                BatchMutateOp::Update { id, changes } => {
                    let validation = if db.get_memory(*id)?.is_none() {
                        Err(missing_memory(*id))
                    } else {
                        changes.content.as_deref().map_or(Ok(()), validate_memory_content)
                    };
                    (Some(*id), validation)
                }
                BatchMutateOp::Delete { id, .. } => {
                    let validation = db.get_memory(*id)?.map(|_| ()).ok_or_else(|| missing_memory(*id));
                    (Some(*id), validation)
                }
            };
            let mut result = BatchMutateItem {
                index, id, applied: false, action: None, error_code: None, message: None,
            };
            if let Err(error) = validation {
                set_batch_error(&mut result, error);
            }
            response.results.push(result);
        }
        if req.dry_run || (req.atomic && response.results.iter().any(|item| item.error_code.is_some())) {
            return Ok(response);
        }

        let snap = self.snapshot.load_full();
        let mut staging_delta = (*snap.delta).clone();
        let mut tombstones_add = 0usize;
        let mut cluster_add = 0usize;
        let mut rolled_back = false;
        let transaction = db.write_transaction(|_| {
            for (op, result) in req.ops.iter().zip(&mut response.results) {
                if result.error_code.is_some() {
                    continue;
                }
                let exec_op = |delta_ref: &mut DeltaLayer| -> Result<(i64, Option<ConflictAction>, usize, usize)> {
                    match op {
                        BatchMutateOp::Upsert(add) => {
                            let added = self.add_memory_with_delta(&db, add, platform, key_id, &snap, delta_ref)?;
                            let (t_add, c_add) = match added.action {
                                ConflictAction::Skip => (0, 0),
                                ConflictAction::Supersede => (1, 1),
                                _ => (0, 1),
                            };
                            Ok((added.memory.id, Some(added.action), t_add, c_add))
                        }
                        BatchMutateOp::Update { id, changes } => {
                            let existing = db.get_memory(*id)?.ok_or_else(|| missing_memory(*id))?;
                            let (record, vector, terms) = self.apply_memory_update(
                                &db, &existing, changes, platform, key_id, RevisionChangeType::BatchUpdate,
                            )?;
                            delta_ref.upsert(&snap.base, DeltaEntry::new(record, vector, terms));
                            Ok((*id, None, 0, 1))
                        }
                        BatchMutateOp::Delete { id, hard } => {
                            delete_memory_from_db(&db, *id, *hard)?;
                            delta_ref.remove(&snap.base, *id);
                            Ok((*id, None, 1, 1))
                        }
                    }
                };
                let outcome = if req.atomic {
                    exec_op(&mut staging_delta)
                } else {
                    let mut op_delta = staging_delta.clone();
                    let res = db.write_transaction(|_| exec_op(&mut op_delta));
                    if res.is_ok() {
                        staging_delta = op_delta;
                    }
                    res
                };
                match outcome {
                    Ok((id, action, t_add, c_add)) => {
                        result.id = Some(id);
                        result.action = action;
                        result.applied = true;
                        tombstones_add = tombstones_add.saturating_add(t_add);
                        cluster_add = cluster_add.saturating_add(c_add);
                    }
                    Err(error) if req.atomic => {
                        set_batch_error(result, error.clone());
                        rolled_back = true;
                        return Err(error);
                    }
                    Err(error) => set_batch_error(result, error),
                }
            }
            response.committed = true;
            db.record_batch_op(
                &req.client_op_id, platform, &payload_hash, &serde_json::to_string(&response)?, now(),
            )
        });
        if rolled_back {
            for (op, item) in req.ops.iter().zip(&mut response.results) {
                item.applied = false;
                item.action = None;
                if matches!(op, BatchMutateOp::Upsert(_)) {
                    item.id = None;
                }
            }
            return Ok(response);
        }
        transaction?;
        self.publish_delta_or_compact(&db, &snap, staging_delta, tombstones_add, cluster_add, false)?;
        drop(db);
        self.maybe_spawn_rebuild();
        Ok(response)
    }

    pub fn rebuild_index_sync(&self) -> Result<LibraryStats> {
        self.flush_pending_recalls();
        let db = lock(&self.write_db);
        let rows = db.load_all_for_snapshot(false)?;
        let embed_space = self.models.embed_space();
        let vecs: Vec<_> = rows.iter().map(|row| snapshot_vector(row, &embed_space, &self.models)).collect();
        let km = spherical_kmeans_fit(&vecs, stepped_k(rows.len()), 42);
        let ids: Vec<_> = rows.iter().map(|row| row.record.id).collect();
        let scopes: Vec<_> = rows.iter().map(|row| row.record.scope.clone()).collect();
        let mut tags = vec![HashMap::<&str, usize>::new(); km.centers.len()];
        let mut subjects = tags.clone();
        for (entry, &cid) in rows.iter().zip(&km.labels) {
            for tag in entry.record.tags.iter().filter(|tag| !tag.trim().is_empty()) {
                *tags[cid as usize].entry(tag).or_default() += 1;
            }
            if !entry.record.subject.trim().is_empty() {
                *subjects[cid as usize].entry(&entry.record.subject).or_default() += 1;
            }
        }
        let centers: Vec<_> = km.centers.iter().zip(&km.counts).enumerate().map(|(cid, (&center, &size))| {
            let label = tags[cid].iter().chain(subjects[cid].iter().filter(|_| tags[cid].is_empty()))
                .max_by(|a, b| a.1.cmp(b.1).then_with(|| b.0.cmp(a.0)))
                .map_or_else(|| format!("Cluster #{cid}"), |(&label, _)| label.chars().take(60).collect());
            (cid as u32, center, size, label)
        }).collect();
        let mem_clusters: Vec<_> = ids.iter().copied().zip(km.labels.iter().copied()).collect();
        let edges: Vec<_> = build_one_hop_edges(&vecs, &ids, &scopes, &km.labels, &km.related, &km.related_rev, 10)
            .into_iter().filter(|&(_, _, sim)| sim >= 0.35)
            .map(|(src, dst, sim)| (src, dst, "semantic", sim)).collect();
        let _ = db.set_foreign_keys(false);
        let write_res = db.write_transaction(|_| {
            for (entry, vector) in rows.iter().zip(&vecs) {
                if entry.vec.is_none() || entry.record.embed_space != embed_space {
                    db.store_embedding(entry.record.id, &embed_space, vector)?;
                }
            }
            db.replace_clusters_and_edges(&centers, &mem_clusters, &edges, now())?;
            db.set_meta("embed_space", &embed_space)
        });
        let _ = db.set_foreign_keys(true);
        write_res?;
        self.refresh(&db)?;
        db.library_stats()
    }

    fn maybe_spawn_rebuild(&self) {
        let snap = self.snapshot.load();
        let n = snap.active_count();
        if n >= 64 && (snap.delta_since_cluster >= 50.max(n / 20)
            || stepped_k(n) != snap.delta.centers(&snap.base).len()
            || snap.tombstones.saturating_mul(10) > n.max(10))
            && !self.rebuilding.swap(true, AtomicOrdering::AcqRel)
        {
            let cloned = self.clone();
            std::thread::spawn(move || {
                let _ = cloned.rebuild_index_sync();
                cloned.rebuilding.store(false, AtomicOrdering::Release);
            });
        }
    }

    pub fn list_nodes_paginated_gui(&self, filter: &PaginatedFilter) -> Result<(Vec<GuiMemorySummary>, usize)> {
        self.flush_pending_recalls();
        let is_unfiltered_active = filter.status == Some(MemoryStatus::Active)
            && filter.search.as_deref().is_none_or(|s| s.trim().is_empty())
            && filter.tag.as_deref().is_none_or(|s| s.trim().is_empty())
            && filter.platform.as_deref().is_none_or(|s| s.trim().is_empty());
        let known_total = is_unfiltered_active.then(|| self.snapshot.load().active_count());
        let (rows, total) = lock(&self.read_db).list_memories_paginated_with_known_total(filter, known_total)?;
        let nodes = rows.into_iter().map(|row| GuiMemorySummary {
            id: row.id,
            summary: memory_summary(&row.content),
            effectiveness_pct: effectiveness_pct(&row),
            subject: row.subject,
            fact_key: row.fact_key,
            tags: row.tags,
            status: row.status,
            created_at: row.created_at,
            updated_at: row.updated_at,
            created_by_platform: row.created_by_platform,
            recall_count: row.recall_count,
            hit_count: row.hit_count,
        }).collect();
        Ok((nodes, total))
    }

    pub fn get_node_detail_gui(&self, id: i64) -> Result<Option<GuiMemoryDetail>> {
        self.flush_pending_recalls();
        let db = lock(&self.read_db);
        let Some(memory) = db.get_memory(id)? else {
            return Ok(None);
        };
        let revisions = db.list_revisions(id)?;
        let mut neighbors = Vec::new();
        for (target, edge_type, weight) in db.get_edges_for_mem(id)? {
            if let Some(row) = db.get_memory(target)? {
                neighbors.push(GuiMemoryNeighbor {
                    id: target, summary: memory_summary(&row.content), edge_type, weight,
                });
            }
        }
        Ok(Some(GuiMemoryDetail { memory, revisions, neighbors }))
    }

    pub fn delete_revision_gui(&self, rev_id: i64) -> Result<()> {
        lock(&self.write_db).delete_revision(rev_id)
    }

    pub fn clear_revisions_gui(&self, mem_id: i64) -> Result<usize> {
        lock(&self.write_db).clear_revisions(mem_id)
    }

    pub fn cluster_visualization(&self, max_points: usize, include_last_query: bool) -> Result<ClusterVisResponse> {
        let snap = self.snapshot.load();
        let overlay = include_last_query.then(|| lock(&self.last_query_overlay).clone()).flatten();
        let hit_ids = overlay.as_ref().map_or_else(Vec::new, |query| query.hit_ids.clone());
        let mut selected = Vec::new();
        let mut seen = HashSet::new();
        for id in &hit_ids {
            if let Some(index) = snap.index_of(*id) {
                if seen.insert(index) {
                    selected.push(index);
                }
            }
        }
        let mut groups = std::collections::BTreeMap::new();
        for (index, row) in snap.indexed_rows() {
            if !seen.contains(&index) {
                groups.entry(row.cluster_id).or_insert_with(std::collections::VecDeque::new).push_back(index);
            }
        }
        let mut groups: Vec<_> = groups.into_values().collect();
        let limit = max_points.clamp(50, 1200).max(selected.len());
        while selected.len() < limit && !groups.is_empty() {
            let remaining = limit - selected.len();
            selected.extend(groups.iter_mut().take(remaining).filter_map(|group| group.pop_front()));
            groups.retain(|group| !group.is_empty());
        }
        let active_centers = snap.delta.centers(&snap.base);
        let mut vectors: Vec<_> = selected.iter().map(|&index| *snap.vector(index)).collect();
        vectors.extend_from_slice(active_centers);
        if let Some(query) = &overlay {
            vectors.push(query.query_vec);
        }
        let coordinates = project_pca_2d(&vectors);
        let points = selected.iter().zip(&coordinates).map(|(&index, &[x, y])| {
            let row = snap.row(index);
            ClusterVisPoint {
                id: row.id,
                cluster_id: row.cluster_id.unwrap_or_default(),
                x, y,
                summary: memory_summary(&row.content),
                recall_count: row.recall_count,
                hit_count: row.hit_count,
                effectiveness_pct: effectiveness_pct(row),
            }
        }).collect();
        let center_sizes = snap.delta.cluster_centroids.as_ref().map_or(&snap.cluster_sizes, |c| &c.1);
        let centers = coordinates[selected.len()..selected.len() + active_centers.len()].iter()
            .enumerate().map(|(cid, &[x, y])| ClusterVisCenter {
                cluster_id: cid as u32,
                label: snap.cluster_labels.get(cid).cloned().unwrap_or_else(|| format!("Cluster #{cid}")),
                size: u64::from(center_sizes.get(cid).copied().unwrap_or(0)),
                x, y,
            }).collect();
        let query_projection = overlay.as_ref().and_then(|_| coordinates.last().copied());
        let (probed_clusters, association_edges) = overlay.map_or_else(
            || (Vec::new(), Vec::new()), |query| (query.probed_clusters, query.association_edges),
        );
        Ok(ClusterVisResponse {
            library_id: self.library_id.clone(),
            points,
            centers,
            total_points: snap.active_count() as u64,
            query_projection,
            probed_clusters,
            hit_ids,
            association_edges,
        })
    }

    pub fn stats(&self) -> Result<LibraryStats> {
        self.flush_pending_recalls();
        lock(&self.read_db).library_stats()
    }
}

fn validate_memory_content(content: &str) -> Result<()> {
    if content.trim().is_empty() || content.len() > 32768 {
        return Err(CoreError::invalid_input("content must be non-empty and at most 32768 bytes"));
    }
    Ok(())
}

fn missing_memory(id: i64) -> CoreError {
    CoreError::not_found(format!("Memory {id} not found"))
}

fn merge_memory_labels(existing: &[String], incoming: &[String]) -> Vec<String> {
    let mut seen = HashSet::new();
    existing.iter().chain(incoming).filter(|label| seen.insert(label.as_str())).cloned().collect()
}

fn delete_memory_from_db(db: &LibraryDb, id: i64, hard: bool) -> Result<()> {
    if hard {
        db.hard_delete_memory(id)
    } else {
        db.soft_delete_memory(id, now())
    }
}

fn set_batch_error(item: &mut BatchMutateItem, error: CoreError) {
    item.error_code = Some(error.code.to_owned());
    item.message = Some(error.message);
}

fn memory_summary(content: &str) -> String {
    content.chars().take(140).collect()
}

fn effectiveness_pct(row: &MemoryRecord) -> Option<f64> {
    (row.recall_count > 0).then(|| 100.0 * row.hit_count as f64 / row.recall_count as f64)
}


#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    fn make_runtime(lib_type: LibraryType) -> (TempDir, LibraryRuntime) {
        let tmp = TempDir::new().unwrap();
        let db_path = tmp.path().join(format!("{}.sqlite", lib_type.as_str()));
        let info = LibraryInfo {
            id: format!("lib_{}", lib_type.as_str()),
            name: format!("Test {}", lib_type.as_str()),
            lib_type,
            description: String::new(),
            lifecycle_state: LifecycleState::Ready,
            db_rel_path: String::new(),
            scoring: ScoringConfig::default_for(lib_type),
            created_at: 1000,
            updated_at: 1000,
            record_count: 0,
            cluster_count: 0,
            bindings: Vec::new(),
        };
        let models = OnnxRagModels::new(Vec::new());
        let rt = LibraryRuntime::open(&info, db_path, models).unwrap();
        (tmp, rt)
    }

    fn base_add(content: &str) -> AddMemoryRequest {
        AddMemoryRequest {
            lib_type: None,
            library_id: None,
            content: content.to_string(),
            external_key: None,
            subject: String::new(),
            fact_key: String::new(),
            scope: "global".to_string(),
            entities: Vec::new(),
            tags: Vec::new(),
            effective_at: None,
            verified_at: None,
            weight: 1.0,
            on_conflict: ConflictAction::Auto,
        }
    }

    fn base_query(q: &str) -> RagQueryRequest {
        RagQueryRequest {
            lib_type: None,
            library_id: None,
            query: q.to_string(),
            mode: QueryMode::Hybrid,
            top_k: 5,
            include_associations: true,
            rerank: RerankMode::Auto,
            sort_by: SortBy::Score,
            sort_order: SortOrder::Desc,
            hard_match: None,
            filters: QueryFilters::default(),
            compact: true,
        }
    }

    #[test]
    fn tips_exact_key_floor_protects_path_and_ip_queries() {
        let (_tmp, rt) = make_runtime(LibraryType::Tips);
        let mut r1 = base_add("局域网 Ubuntu 服务器 mrapple 位于 192.168.0.126，模型目录在 /opt/minimax/models。");
        r1.subject = "mrapple".into();
        r1.fact_key = "infra:ssh:mrapple".into();
        r1.entities = vec!["192.168.0.126".into(), "/opt/minimax/models".into()];
        r1.tags = vec!["ssh".into(), "ubuntu".into()];
        rt.add_memory(&r1, "antigravity", "k1").unwrap();

        rt.add_memory(&base_add("另一个无关的 Python 虚拟环境记录"), "antigravity", "k1").unwrap();

        let res = rt.query(&base_query("连接 192.168.0.126 的模型目录 /opt/minimax/models"), true, true).unwrap();
        assert!(!res.hits.is_empty());
        assert_eq!(res.hits[0].memory.fact_key, "infra:ssh:mrapple");
        assert!(res.hits[0].score >= 0.80, "score was {}", res.hits[0].score);
        assert!(res.hits[0].breakdown.as_ref().unwrap().exact_key_floor_applied);
    }

    #[test]
    fn notes_recency_and_negation_supersede_archives_old_fact() {
        let (_tmp, rt) = make_runtime(LibraryType::Notes);
        let mut old = base_add("用户偏好暗色低饱和度主题。");
        old.subject = "user".into();
        old.fact_key = "pref:ui:theme".into();
        let a1 = rt.add_memory(&old, "antigravity", "k1").unwrap();

        let mut newer = base_add("用户已改为偏好浅色液态玻璃折射主题，不再强求低饱和度。");
        newer.subject = "user".into();
        newer.fact_key = "pref:ui:theme".into();
        let a2 = rt.add_memory(&newer, "codex", "k2").unwrap();

        assert_eq!(a2.action, ConflictAction::Supersede);
        assert_eq!(a2.superseded_id, Some(a1.memory.id));
        assert_eq!(rt.get_memory(a1.memory.id).unwrap().unwrap().status, MemoryStatus::Superseded);

        let res = rt.query(&base_query("主题偏好"), false, false).unwrap();
        assert!(res.hits.iter().all(|h| h.memory.id != a1.memory.id));
        assert!(res.hits.iter().any(|h| h.memory.id == a2.memory.id));
    }

    #[test]
    fn hard_match_exact_regex_and_custom_sort_orders() {
        let (_tmp, rt) = make_runtime(LibraryType::Tips);
        let m1 = rt.add_memory(&base_add("host 192.168.0.126 port 22"), "antigravity", "k1").unwrap();
        let m2 = rt.add_memory(&base_add("host 192.168.0.146 port 2222"), "antigravity", "k1").unwrap();
        rt.record_feedback(&[m2.memory.id]).unwrap();

        let mut q = base_query(r"192\.168\.0\.\d+");
        q.mode = QueryMode::HardMatch;
        q.hard_match = Some(HardMatchSpec {
            match_type: HardMatchType::Regex,
            case_sensitive: false,
            fields: vec![HardMatchField::Content],
        });
        q.sort_by = SortBy::HitRate;
        q.sort_order = SortOrder::Desc;
        let res = rt.query(&q, false, false).unwrap();
        assert_eq!(res.hits.len(), 2);
        assert_eq!(res.hits[0].memory.id, m2.memory.id);
        assert_eq!(res.hits[1].memory.id, m1.memory.id);

        let mut q_exact = base_query("host 192.168.0.126 port 22");
        q_exact.mode = QueryMode::HardMatch;
        q_exact.hard_match = Some(HardMatchSpec {
            match_type: HardMatchType::Exact,
            case_sensitive: true,
            fields: vec![HardMatchField::Content],
        });
        let exact_res = rt.query(&q_exact, false, false).unwrap();
        assert_eq!(exact_res.hits.len(), 1);
        assert_eq!(exact_res.hits[0].memory.id, m1.memory.id);
    }

    #[test]
    fn batch_mutate_dry_run_and_idempotency_and_pull() {
        let (_tmp, rt) = make_runtime(LibraryType::Tips);
        let ops = vec![
            BatchMutateOp::Upsert(base_add("SSH 密钥位于环境变量")),
            BatchMutateOp::Upsert(base_add("构建命令为 build.ps1")),
        ];
        let dry = rt
            .batch_mutate(
                &BatchMutateRequest {
                    lib_type: Some(LibraryType::Tips),
                    library_id: None,
                    client_op_id: "op-1".into(),
                    atomic: true,
                    dry_run: true,
                    ops: ops.clone(),
                },
                "antigravity",
                "k1",
            )
            .unwrap();
        assert!(!dry.committed);
        assert!(dry.dry_run);
        assert_eq!(rt.stats().unwrap().active_memories, 0);

        let req = BatchMutateRequest {
            lib_type: Some(LibraryType::Tips),
            library_id: None,
            client_op_id: "op-1".into(),
            atomic: true,
            dry_run: false,
            ops,
        };
        let committed = rt.batch_mutate(&req, "antigravity", "k1").unwrap();
        assert!(committed.committed);
        assert_eq!(rt.stats().unwrap().active_memories, 2);

        // Idempotent replay returns same result without duplicating
        let replay = rt.batch_mutate(&req, "antigravity", "k1").unwrap();
        assert_eq!(replay, committed);
        assert_eq!(rt.stats().unwrap().active_memories, 2);

        // Same client_op_id with different payload must fail with IDEMPOTENCY_CONFLICT
        let err = rt
            .batch_mutate(
                &BatchMutateRequest {
                    lib_type: Some(LibraryType::Tips),
                    library_id: None,
                    client_op_id: "op-1".into(),
                    atomic: true,
                    dry_run: false,
                    ops: vec![BatchMutateOp::Upsert(base_add("不同载荷"))],
                },
                "antigravity",
                "k1",
            )
            .unwrap_err();
        assert_eq!(err.code, "IDEMPOTENCY_CONFLICT");

        // Cursor pull retrieves all items in pages of 1
        let p1 = rt
            .batch_pull(&BatchPullRequest {
                lib_type: Some(LibraryType::Tips),
                library_id: None,
                cursor: None,
                limit: 1,
                include_archived: false,
                include_vectors: false,
                snapshot_version: None,
            })
            .unwrap();
        assert_eq!(p1.items.len(), 1);
        assert!(p1.next_cursor.is_some());
        let p2 = rt
            .batch_pull(&BatchPullRequest {
                lib_type: Some(LibraryType::Tips),
                library_id: None,
                cursor: p1.next_cursor,
                limit: 5,
                include_archived: false,
                include_vectors: false,
                snapshot_version: None,
            })
            .unwrap();
        assert_eq!(p2.items.len(), 1);
        assert!(p2.next_cursor.is_none());
    }

    #[test]
    fn gui_node_detail_revisions_and_cluster_pca_vis() {
        let (_tmp, rt) = make_runtime(LibraryType::Notes);
        let a1 = rt.add_memory(&base_add("用户喜欢使用 Rust 构建桌面应用核心。"), "antigravity", "k1").unwrap();
        let _a2 = rt.add_memory(&base_add("用户偏好 QML 液态玻璃质感。"), "codex", "k2").unwrap();
        rt.update_memory(
            a1.memory.id,
            &UpdateMemoryRequest {
                content: Some("用户喜欢使用 Rust + Qt6 QML 构建桌面应用。".into()),
                change_note: Some("人工修正".into()),
                ..Default::default()
            },
            "gui_user",
            "",
            RevisionChangeType::GuiEdit,
        )
        .unwrap();

        let detail = rt.get_node_detail_gui(a1.memory.id).unwrap().unwrap();
        assert_eq!(detail.revisions.len(), 1);
        assert_eq!(detail.revisions[0].change_type, RevisionChangeType::GuiEdit);
        rt.delete_revision_gui(detail.revisions[0].rev_id).unwrap();
        assert!(rt.get_node_detail_gui(a1.memory.id).unwrap().unwrap().revisions.is_empty());

        rt.rebuild_index_sync().unwrap();
        let _ = rt.query(&base_query("Rust 桌面应用"), true, true).unwrap();
        let vis = rt.cluster_visualization(200, true).unwrap();
        assert_eq!(vis.points.len(), 2);
        assert!(vis.points.iter().all(|p| p.x.is_finite() && p.y.is_finite()));
        assert!(vis.query_projection.is_some());
    }

    #[test]
    fn agent_query_view_never_exposes_stats_or_revisions() {
        let (_tmp, rt) = make_runtime(LibraryType::Tips);
        let a1 = rt.add_memory(&base_add("编译脚本位于 C:\\Users\\demo\\SynapseDock\\build.ps1"), "antigravity", "k1").unwrap();
        rt.record_feedback(&[a1.memory.id]).unwrap();
        let res = rt.query(&base_query("build.ps1"), true, false).unwrap();
        let serialized = serde_json::to_string(&res).unwrap();
        assert!(!serialized.contains("recall_count"));
        assert!(!serialized.contains("hit_count"));
        assert!(!serialized.contains("effectiveness_pct"));
        assert!(!serialized.contains("revisions"));
    }
}

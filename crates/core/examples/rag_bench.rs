use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::thread;
use std::time::Instant;

use agent_manage_core::config::DiscoveryRoots;
use agent_manage_core::rag::auth::sign_request;
use agent_manage_core::rag::db::{LibraryDb, PaginatedFilter, open_wal_db};
use agent_manage_core::rag::engine::LibraryRuntime;
use agent_manage_core::rag::manager::RagManager;
use agent_manage_core::rag::onnx::OnnxRagModels;
use agent_manage_core::rag::server::start_embedded_daemon;
use agent_manage_core::rag::simd::{EMBED_DIM, Row512};
use agent_manage_core::rag::tokenizer::{canonical_content_hash, lexical_hash_embed_512};
use agent_manage_core::rag::types::*;
use chrono::Utc;
use rusqlite::params;
use tempfile::TempDir;
use uuid::Uuid;

struct XorShift64(u64);
impl XorShift64 {
    fn new(seed: u64) -> Self {
        Self(if seed == 0 { 0x9e37_79b9_7f4a_7c15 } else { seed })
    }
    fn next_u64(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }
    fn next_f32(&mut self) -> f32 {
        ((self.next_u64() >> 40) as f32) / ((1_u32 << 24) as f32) * 2.0 - 1.0
    }
}

fn percentile(sorted: &[f64], p: f64) -> f64 {
    if sorted.is_empty() {
        return 0.0;
    }
    let idx = ((sorted.len() - 1) as f64 * p).round() as usize;
    sorted[idx.min(sorted.len() - 1)]
}

fn summarize_ms(mut samples: Vec<f64>) -> (f64, f64, f64, f64) {
    samples.sort_by(|a, b| a.total_cmp(b));
    (
        percentile(&samples, 0.50),
        percentile(&samples, 0.95),
        percentile(&samples, 0.99),
        samples.last().copied().unwrap_or(0.0),
    )
}

fn make_clustered_vectors(n: usize, topics: usize, seed: u64) -> Vec<Row512> {
    let mut rng = XorShift64::new(seed);
    let mut centers = Vec::with_capacity(topics);
    for _ in 0..topics {
        let mut v = Row512([0.0; EMBED_DIM]);
        for x in &mut v.0 {
            *x = rng.next_f32();
        }
        v.l2_normalize_in_place();
        centers.push(v);
    }
    let mut out = Vec::with_capacity(n);
    for i in 0..n {
        let c = &centers[i % topics];
        let mut v = Row512([0.0; EMBED_DIM]);
        for d in 0..EMBED_DIM {
            v.0[d] = c.0[d] * 0.82 + rng.next_f32() * 0.18;
        }
        v.l2_normalize_in_place();
        out.push(v);
    }
    out
}

const TOPICS: [&str; 12] = [
    "ssh", "gpu", "rust", "qt6", "docker", "sqlite", "onnx", "nginx", "redis", "python", "git",
    "ci",
];
const SCOPES: [&str; 4] = ["env:lan", "workspace", "local", "global"];
const PLATFORMS: [&str; 3] = ["antigravity", "codex", "dsh"];

fn seed_synthetic_library(
    db_path: &Path,
    lib_id: &str,
    n: usize,
    embed_space: &str,
    use_lexical_vecs: bool,
) -> (f64, u64) {
    let started = Instant::now();
    // Ensure schema exists
    let _ = LibraryDb::open(db_path).expect("open LibraryDb schema");
    let conn = open_wal_db(db_path).expect("open wal conn");
    let clustered = if use_lexical_vecs {
        Vec::new()
    } else {
        make_clustered_vectors(n, 32, 20261209)
    };
    let now = Utc::now().timestamp();

    conn.execute_batch("BEGIN IMMEDIATE;").unwrap();
    {
        let mut stmt = conn
            .prepare(
                "INSERT INTO memories (
                    external_key, content, subject, fact_key, scope, entities_json, tags_json,
                    created_by_platform, created_by_key_id, updated_by_platform, updated_by_key_id,
                    status, supersedes_id, weight, recall_count, hit_count, decayed_recall, decayed_hit,
                    last_hit_at, effective_at, verified_at, created_at, updated_at, archived_at,
                    content_hash, cluster_id, embed_space, vec
                 ) VALUES (
                    ?1, ?2, ?3, ?4, ?5, ?6, ?7,
                    ?8, 'bench_k', ?8, 'bench_k',
                    'active', NULL, ?9, ?10, ?11, ?12, ?13,
                    ?14, ?15, ?15, ?15, ?15, NULL,
                    ?16, NULL, ?17, ?18
                 )",
            )
            .unwrap();

        for i in 0..n {
            let topic = TOPICS[i % TOPICS.len()];
            let scope = SCOPES[i % SCOPES.len()];
            let plat = PLATFORMS[i % PLATFORMS.len()];
            let subnet = (i / 250) % 250 + 1;
            let host_octet = (i % 250) + 1;
            let ip = format!("192.168.{subnet}.{host_octet}");
            let path = format!("/srv/{topic}/node_{i}/config.toml");
            let subject = format!("srv_{topic}_{}", i % 64);
            let fact_key = format!("infra:{topic}:node_{i}");
            let content = format!(
                "节点 #{i} ({subject}) 部署在 {ip}，服务 {topic} 配置文件位于 {path}，监听端口 {}，用于自动化运维与跨会话知识检索验证。",
                8000 + (i % 2000)
            );
            let entities = serde_json::to_string(&vec![ip.clone(), path.clone()]).unwrap();
            let tags = serde_json::to_string(&vec![topic.to_string(), format!("tier_{}", i % 5)]).unwrap();
            let hash = canonical_content_hash(lib_id, scope, &subject, &content);
            let vec = if use_lexical_vecs {
                lexical_hash_embed_512(&content)
            } else {
                clustered[i]
            };
            let ts = now - ((i % 180) as i64) * 86400;
            let recalls = (i % 20) as i64;
            let hits = (recalls * 2) / 3;
            let weight = if i % 10 == 0 { 1.5 } else { 1.0 };

            stmt.execute(params![
                format!("ext_{i}"),
                content,
                subject,
                fact_key,
                scope,
                entities,
                tags,
                plat,
                weight,
                recalls,
                hits,
                recalls as f64,
                hits as f64,
                if recalls > 0 { Some(ts) } else { None::<i64> },
                ts,
                hash,
                embed_space,
                vec.to_le_bytes().as_slice(),
            ])
            .unwrap();
        }
    }
    conn.execute(
        "INSERT INTO meta (k, v) VALUES ('embed_space', ?1) ON CONFLICT(k) DO UPDATE SET v = excluded.v",
        [embed_space],
    )
    .unwrap();
    conn.execute_batch("COMMIT;").unwrap();

    let elapsed_ms = started.elapsed().as_secs_f64() * 1000.0;
    let db_bytes = fs::metadata(db_path).map(|m| m.len()).unwrap_or(0);
    (elapsed_ms, db_bytes)
}

fn base_query(q: &str, mode: QueryMode, rerank: RerankMode) -> RagQueryRequest {
    RagQueryRequest {
        lib_type: Some(LibraryType::Tips),
        library_id: None,
        query: q.to_string(),
        mode,
        top_k: 5,
        include_associations: true,
        rerank,
        sort_by: SortBy::Score,
        sort_order: SortOrder::Desc,
        hard_match: (mode == QueryMode::HardMatch).then(|| HardMatchSpec {
            match_type: HardMatchType::Contains,
            case_sensitive: false,
            fields: vec![HardMatchField::Content, HardMatchField::Entities, HardMatchField::FactKey],
        }),
        filters: QueryFilters::default(),
        compact: true,
    }
}

fn bench_scale(n: usize) {
    println!("\n==================== SUITE 1: SCALE N = {n} (Pure Core / Lexical-512d) ====================");
    let tmp = TempDir::new().unwrap();
    let db_path = tmp.path().join(format!("tips_{n}.sqlite"));
    let lib_id = format!("tips_{n}");

    let (seed_ms, db_bytes) = seed_synthetic_library(&db_path, &lib_id, n, "lexical-fnv1a:512", true);
    let info = LibraryInfo {
        id: lib_id.clone(),
        name: format!("Bench {n}"),
        lib_type: LibraryType::Tips,
        description: String::new(),
        lifecycle_state: LifecycleState::Ready,
        db_rel_path: String::new(),
        scoring: ScoringConfig::default_for(LibraryType::Tips),
        created_at: 0,
        updated_at: 0,
        record_count: n as u64,
        cluster_count: 0,
        bindings: Vec::new(),
    };
    let models = OnnxRagModels::new(Vec::new());

    let t_open = Instant::now();
    let rt = Arc::new(LibraryRuntime::open(&info, db_path.clone(), models).unwrap());
    let open_ms = t_open.elapsed().as_secs_f64() * 1000.0;

    let t_rebuild = Instant::now();
    let stats = rt.rebuild_index_sync().unwrap();
    let rebuild_ms = t_rebuild.elapsed().as_secs_f64() * 1000.0;
    let db_bytes_after = fs::metadata(&db_path).map(|m| m.len()).unwrap_or(db_bytes);

    let t_reopen = Instant::now();
    let rt_warm = Arc::new(LibraryRuntime::open(&info, db_path.clone(), OnnxRagModels::new(Vec::new())).unwrap());
    let reopen_ms = t_reopen.elapsed().as_secs_f64() * 1000.0;

    println!(
        "Seed SQLite: {:.1} ms ({:.0} rows/s) | DB Size: {:.2} MB (after KMeans+edges: {:.2} MB)",
        seed_ms,
        n as f64 / (seed_ms / 1000.0),
        db_bytes as f64 / (1024.0 * 1024.0),
        db_bytes_after as f64 / (1024.0 * 1024.0),
    );
    println!(
        "KMeans + 1-hop Rebuild ({}): {:.1} ms | clusters={} | edges={}",
        if n <= 20_000 { "Exact AVX2 KMeans++" } else { "MiniBatch-KMeans" },
        rebuild_ms,
        stats.cluster_count,
        stats.edge_count
    );
    println!("Snapshot Load (before/after rebuild): {:.1} ms / {:.1} ms", open_ms, reopen_ms);

    // Hybrid Query benchmark (200 distinct exact-IP/path queries)
    let mut hybrid_lat = Vec::with_capacity(200);
    let mut exact_hits = 0usize;
    let mut avg_scanned = 0usize;
    let t_h = Instant::now();
    for q_idx in 0..200 {
        let target = (q_idx * (n / 200).max(1)) % n;
        let topic = TOPICS[target % TOPICS.len()];
        let subnet = (target / 250) % 250 + 1;
        let host_octet = (target % 250) + 1;
        let q_str = format!("服务 {topic} 节点 192.168.{subnet}.{host_octet} 配置文件");
        let q = base_query(&q_str, QueryMode::Hybrid, RerankMode::Off);
        let t0 = Instant::now();
        let res = rt_warm.query(&q, false, false).unwrap();
        hybrid_lat.push(t0.elapsed().as_secs_f64() * 1000.0);
        if let Some(t) = &res.timing {
            avg_scanned += t.scanned_rows;
        }
        if res.hits.first().is_some_and(|h| h.memory.fact_key == format!("infra:{topic}:node_{target}")) {
            exact_hits += 1;
        }
    }
    let h_total_s = t_h.elapsed().as_secs_f64();
    let (p50, p95, p99, max) = summarize_ms(hybrid_lat);
    println!(
        "Hybrid Query (1T, 200q): P50={:.2}ms | P95={:.2}ms | P99={:.2}ms | Max={:.2}ms | QPS={:.1} | avg_scanned={} ({:.1}%) | Top-1 ExactRecall={}/200 ({:.1}%)",
        p50,
        p95,
        p99,
        max,
        200.0 / h_total_s,
        avg_scanned / 200,
        (avg_scanned as f64 / 200.0) / n as f64 * 100.0,
        exact_hits,
        exact_hits as f64 / 2.0
    );

    // 8-Thread Concurrent RCU Hybrid Reads (8 * 150 = 1,200 queries)
    let threads = 8usize;
    let per_thread = 150usize;
    let t_conc = Instant::now();
    let mut handles = Vec::new();
    for tid in 0..threads {
        let rt_c = rt_warm.clone();
        handles.push(thread::spawn(move || {
            let mut lats = Vec::with_capacity(per_thread);
            for j in 0..per_thread {
                let target = ((tid * per_thread + j) * 13) % n;
                let topic = TOPICS[target % TOPICS.len()];
                let subnet = (target / 250) % 250 + 1;
                let host_octet = (target % 250) + 1;
                let q = base_query(
                    &format!("{topic} 192.168.{subnet}.{host_octet}"),
                    QueryMode::Hybrid,
                    RerankMode::Off,
                );
                let t0 = Instant::now();
                let _ = rt_c.query(&q, false, false).unwrap();
                lats.push(t0.elapsed().as_secs_f64() * 1000.0);
            }
            lats
        }));
    }
    let mut conc_lats = Vec::with_capacity(threads * per_thread);
    for h in handles {
        conc_lats.extend(h.join().unwrap());
    }
    let conc_s = t_conc.elapsed().as_secs_f64();
    let (cp50, cp95, cp99, _) = summarize_ms(conc_lats);
    println!(
        "Hybrid Query (8T RCU, {}q): QPS={:.1} | P50={:.2}ms | P95={:.2}ms | P99={:.2}ms",
        threads * per_thread,
        (threads * per_thread) as f64 / conc_s,
        cp50,
        cp95,
        cp99
    );

    // HardMatch Contains (50q) & HardMatch Regex (30q)
    let mut hm_c_lats = Vec::new();
    for i in 0..50 {
        let target = (i * 17) % n;
        let subnet = (target / 250) % 250 + 1;
        let host_octet = (target % 250) + 1;
        let q = base_query(&format!("192.168.{subnet}.{host_octet}"), QueryMode::HardMatch, RerankMode::Off);
        let t0 = Instant::now();
        let _ = rt_warm.query(&q, false, false).unwrap();
        hm_c_lats.push(t0.elapsed().as_secs_f64() * 1000.0);
    }
    let (hcp50, hcp95, _, _) = summarize_ms(hm_c_lats);

    let mut hm_r_lats = Vec::new();
    for i in 0..30 {
        let subnet = (i % 10) + 1;
        let mut q = base_query(&format!(r"192\.168\.{subnet}\.[0-9]+"), QueryMode::HardMatch, RerankMode::Off);
        q.hard_match = Some(HardMatchSpec {
            match_type: HardMatchType::Regex,
            case_sensitive: false,
            fields: vec![HardMatchField::Content],
        });
        let t0 = Instant::now();
        let _ = rt_warm.query(&q, false, false).unwrap();
        hm_r_lats.push(t0.elapsed().as_secs_f64() * 1000.0);
    }
    let (hrp50, hrp95, _, _) = summarize_ms(hm_r_lats);
    println!(
        "HardMatch Contains: P50={:.2}ms P95={:.2}ms | HardMatch Regex: P50={:.2}ms P95={:.2}ms",
        hcp50, hcp95, hrp50, hrp95
    );

    // GUI Paginated List (50 calls) & 2D PCA Cluster Vis (15 calls)
    let mut page_lats = Vec::new();
    for p in 1..=50 {
        let t0 = Instant::now();
        let _ = rt_warm
            .list_nodes_paginated_gui(&PaginatedFilter {
                page: p,
                page_size: 50,
                status: Some(MemoryStatus::Active),
                sort_by: SortBy::UpdatedAt,
                sort_order: SortOrder::Desc,
                ..Default::default()
            })
            .unwrap();
        page_lats.push(t0.elapsed().as_secs_f64() * 1000.0);
    }
    let (pp50, pp95, _, _) = summarize_ms(page_lats);

    let mut pca_lats = Vec::new();
    for _ in 0..15 {
        let t0 = Instant::now();
        let vis = rt_warm.cluster_visualization(600, true).unwrap();
        assert!(!vis.points.is_empty());
        pca_lats.push(t0.elapsed().as_secs_f64() * 1000.0);
    }
    let (vp50, vp95, _, _) = summarize_ms(pca_lats);
    println!(
        "GUI Paginated (50/page): P50={:.2}ms P95={:.2}ms | 2D PCA Cluster Vis (600 pts): P50={:.2}ms P95={:.2}ms",
        pp50, pp95, vp50, vp95
    );
}

fn bench_writes_and_batch() {
    println!("\n==================== SUITE 2: WRITE / DEDUPE / SUPERSEDE / BATCH ====================");
    let tmp = TempDir::new().unwrap();
    let db_path = tmp.path().join("write_bench.sqlite");
    let _ = seed_synthetic_library(&db_path, "tips_w", 1_000, "lexical-fnv1a:512", true);
    let info = LibraryInfo {
        id: "tips_w".into(),
        name: "Write Bench".into(),
        lib_type: LibraryType::Tips,
        description: String::new(),
        lifecycle_state: LifecycleState::Ready,
        db_rel_path: String::new(),
        scoring: ScoringConfig::default_for(LibraryType::Tips),
        created_at: 0,
        updated_at: 0,
        record_count: 1000,
        cluster_count: 0,
        bindings: Vec::new(),
    };
    let rt = LibraryRuntime::open(&info, db_path, OnnxRagModels::new(Vec::new())).unwrap();
    rt.rebuild_index_sync().unwrap();

    // 30 single new writes
    let mut add_lats = Vec::new();
    for i in 0..30 {
        let req = AddMemoryRequest {
            lib_type: Some(LibraryType::Tips),
            library_id: None,
            content: format!("压测新增事实 #{i}: 服务端口位于 10.0.1.{i}:9090，部署目录 /opt/app_{i}"),
            external_key: None,
            subject: format!("app_{i}"),
            fact_key: format!("bench:write:{i}"),
            scope: "workspace".into(),
            entities: vec![format!("10.0.1.{i}")],
            tags: vec!["bench".into()],
            effective_at: None,
            verified_at: None,
            weight: 1.0,
            on_conflict: ConflictAction::Auto,
        };
        let t0 = Instant::now();
        let res = rt.add_memory(&req, "antigravity", "k1").unwrap();
        add_lats.push(t0.elapsed().as_secs_f64() * 1000.0);
        assert_eq!(res.action, ConflictAction::InsertNew);
    }
    let (ap50, ap95, _, _) = summarize_ms(add_lats);

    // 30 exact-hash dedupe skips
    let mut skip_lats = Vec::new();
    for i in 0..30 {
        let req = AddMemoryRequest {
            lib_type: Some(LibraryType::Tips),
            library_id: None,
            content: format!("压测新增事实 #{i}: 服务端口位于 10.0.1.{i}:9090，部署目录 /opt/app_{i}"),
            external_key: None,
            subject: format!("app_{i}"),
            fact_key: format!("bench:write:{i}"),
            scope: "workspace".into(),
            entities: vec![format!("10.0.1.{i}")],
            tags: vec!["bench".into()],
            effective_at: None,
            verified_at: None,
            weight: 1.0,
            on_conflict: ConflictAction::Auto,
        };
        let t0 = Instant::now();
        let res = rt.add_memory(&req, "antigravity", "k1").unwrap();
        skip_lats.push(t0.elapsed().as_secs_f64() * 1000.0);
        assert_eq!(res.action, ConflictAction::Skip);
    }
    let (sp50, sp95, _, _) = summarize_ms(skip_lats);

    // 30 fact_key supersedes
    let mut sup_lats = Vec::new();
    for i in 0..30 {
        let req = AddMemoryRequest {
            lib_type: Some(LibraryType::Tips),
            library_id: None,
            content: format!("压测迁移后事实 #{i}: 已迁移至 10.0.2.{i}:9191，旧路径不再使用 /srv/v2/app_{i}"),
            external_key: None,
            subject: format!("app_{i}"),
            fact_key: format!("bench:write:{i}"),
            scope: "workspace".into(),
            entities: vec![format!("10.0.2.{i}")],
            tags: vec!["bench".into()],
            effective_at: None,
            verified_at: None,
            weight: 1.0,
            on_conflict: ConflictAction::Auto,
        };
        let t0 = Instant::now();
        let res = rt.add_memory(&req, "codex", "k2").unwrap();
        sup_lats.push(t0.elapsed().as_secs_f64() * 1000.0);
        assert_eq!(res.action, ConflictAction::Supersede);
    }
    let (upp50, upp95, _, _) = summarize_ms(sup_lats);

    // Atomic batch_mutate of 200 ops
    let ops: Vec<BatchMutateOp> = (0..200)
        .map(|i| {
            BatchMutateOp::Upsert(AddMemoryRequest {
                lib_type: Some(LibraryType::Tips),
                library_id: None,
                content: format!("批量导入节点 #{i}: 数据盘挂载于 /mnt/data_{i}，配额 500GB"),
                external_key: Some(format!("batch_k_{i}")),
                subject: format!("disk_{i}"),
                fact_key: format!("bench:batch:{i}"),
                scope: "env:lan".into(),
                entities: vec![format!("/mnt/data_{i}")],
                tags: vec!["storage".into()],
                effective_at: None,
                verified_at: None,
                weight: 1.0,
                on_conflict: ConflictAction::InsertNew,
            })
        })
        .collect();
    let t_bm = Instant::now();
    let bm = rt
        .batch_mutate(
            &BatchMutateRequest {
                lib_type: Some(LibraryType::Tips),
                library_id: None,
                client_op_id: "bench_batch_200".into(),
                atomic: true,
                dry_run: false,
                ops,
            },
            "antigravity",
            "k1",
        )
        .unwrap();
    let bm_ms = t_bm.elapsed().as_secs_f64() * 1000.0;
    assert!(bm.committed);

    // Full cursor batch_pull of all ~1,230 active records
    let t_pull = Instant::now();
    let mut cursor = None;
    let mut pulled = 0usize;
    loop {
        let p = rt
            .batch_pull(&BatchPullRequest {
                lib_type: Some(LibraryType::Tips),
                library_id: None,
                cursor,
                limit: 500,
                include_archived: false,
                include_vectors: false,
                snapshot_version: None,
            })
            .unwrap();
        pulled += p.items.len();
        if p.next_cursor.is_none() {
            break;
        }
        cursor = p.next_cursor;
    }
    let pull_ms = t_pull.elapsed().as_secs_f64() * 1000.0;

    println!("Single add_memory (at 1k base): P50={:.2}ms | P95={:.2}ms", ap50, ap95);
    println!("Single dedupe Skip (at 1k base): P50={:.2}ms | P95={:.2}ms", sp50, sp95);
    println!("Single fact_key Supersede (at 1k base): P50={:.2}ms | P95={:.2}ms", upp50, upp95);
    println!("Atomic batch_mutate (200 ops): {:.1} ms ({:.1} ops/s)", bm_ms, 200.0 / (bm_ms / 1000.0));
    println!("Cursor batch_pull ({pulled} rows): {:.1} ms ({:.0} rows/s)", pull_ms, pulled as f64 / (pull_ms / 1000.0));
}

fn bench_real_dual_onnx() {
    println!("\n==================== SUITE 3: REAL DUAL-ONNX NEURAL BENCHMARK (N = 10,000) ====================");
    let home = std::env::var_os("USERPROFILE").map(PathBuf::from).unwrap();
    let embed_dir = home.join(".agent_manage/rag/models/bge-small-zh-v1.5");
    let rerank_dir = home.join(".agent_manage/rag/models/bge-reranker-base");
    let ort_dir = home.join("MediaASR/media_asr/vendor/onnxruntime");

    if !embed_dir.is_dir() || !rerank_dir.is_dir() {
        println!("Skipped: local ONNX models not found under ~/.agent_manage/rag/models");
        return;
    }

    let models = OnnxRagModels::new(vec![ort_dir]);
    let t_load = Instant::now();
    models.reload_models(Some(embed_dir), Some(rerank_dir));
    let load_ms = t_load.elapsed().as_secs_f64() * 1000.0;
    let info = models.runtime_info();
    println!(
        "ONNX Init: {:.1} ms | ort_loaded={} | embed_ready={} ({}) | rerank_ready={}",
        load_ms, info.ort_loaded, info.embed_ready, info.embed_space, info.rerank_ready
    );
    if !info.embed_ready {
        println!("Embedding ONNX failed to load; skipping neural suite.");
        return;
    }

    // 1. Real Passage Embedding (50 passages)
    let passages: Vec<String> = (0..50)
        .map(|i| format!("局域网 Ubuntu 服务器 node_{i} 位于 192.168.0.{}，使用 Docker 部署 Rust 与 Qt6 微服务，日志目录在 /var/log/agent_{i}。", (i % 200) + 10))
        .collect();
    let t_pass = Instant::now();
    for p in &passages {
        let _ = models.embed_passage(p);
    }
    let pass_ms = t_pass.elapsed().as_secs_f64() * 1000.0;
    println!(
        "bge-small-zh-v1.5 Passage Embed (50 docs): avg={:.2} ms/doc | throughput={:.1} docs/s",
        pass_ms / 50.0,
        50.0 / (pass_ms / 1000.0)
    );

    // 2. Real Query Embedding: Cold (30 unique) vs Warm LRU (100 hits)
    let mut cold_q = Vec::new();
    for i in 0..30 {
        let (_, hit, ms) = models.embed_query(&format!("查找局域网主机 node_{i} 的 SSH 密钥与部署目录位置"));
        assert!(!hit);
        cold_q.push(ms);
    }
    let (qp50, qp95, _, _) = summarize_ms(cold_q);
    let mut warm_q = Vec::new();
    for i in 0..100 {
        let (_, hit, ms) = models.embed_query(&format!("查找局域网主机 node_{} 的 SSH 密钥与部署目录位置", i % 30));
        assert!(hit);
        warm_q.push(ms);
    }
    let (wp50, wp95, _, _) = summarize_ms(warm_q);
    println!(
        "bge-small-zh-v1.5 Query Embed: Cold P50={:.2}ms P95={:.2}ms | LRU Hit P50={:.4}ms P95={:.4}ms",
        qp50, qp95, wp50, wp95
    );

    // 3. Real Reranker (bge-reranker-base) batch sizes 10 / 20 / 30
    if info.rerank_ready {
        // Warmup lazy session
        let _ = models.rerank("测试预热查询", &["测试预热文档一条"]);
        for batch_n in [10usize, 20, 30] {
            let docs: Vec<&str> = passages.iter().take(batch_n).map(String::as_str).collect();
            let mut rlats = Vec::new();
            for r in 0..5 {
                let q = format!("局域网服务器 node_{r} 的日志目录在哪里");
                let (scores, ms) = models.rerank(&q, &docs).expect("rerank ok");
                assert_eq!(scores.len(), batch_n);
                rlats.push(ms);
            }
            let (rp50, rp95, _, _) = summarize_ms(rlats);
            println!("bge-reranker-base Rerank (top-{batch_n} candidates, 5 runs): P50={:.1}ms | P95={:.1}ms", rp50, rp95);
        }
    }

    // 4. End-to-End Hybrid Query on N=10,000 with Real Dual-ONNX
    let tmp = TempDir::new().unwrap();
    let db_path = tmp.path().join("onnx_10k.sqlite");
    let _ = seed_synthetic_library(&db_path, "onnx_10k", 10_000, "bge-small-zh-v1.5:512", false);
    let lib_info = LibraryInfo {
        id: "onnx_10k".into(),
        name: "ONNX 10k".into(),
        lib_type: LibraryType::Tips,
        description: String::new(),
        lifecycle_state: LifecycleState::Ready,
        db_rel_path: String::new(),
        scoring: ScoringConfig::default_for(LibraryType::Tips),
        created_at: 0,
        updated_at: 0,
        record_count: 10_000,
        cluster_count: 0,
        bindings: Vec::new(),
    };
    let rt = LibraryRuntime::open(&lib_info, db_path, models).unwrap();
    rt.rebuild_index_sync().unwrap();

    for (label, rmode) in [
        ("Rerank=OFF (Real Embed + IVF + BM25)", RerankMode::Off),
        ("Rerank=AUTO (Adaptive Early-Skip)", RerankMode::Auto),
        ("Rerank=ON (Full Dual-ONNX Embed+Rerank)", RerankMode::On),
    ] {
        let runs = if rmode == RerankMode::Off { 20 } else { 5 };
        let mut totals = Vec::new();
        let mut embeds = Vec::new();
        let mut retrievals = Vec::new();
        let mut reranks = Vec::new();
        let mut skipped = 0usize;
        for i in 0..runs {
            let q = base_query(
                &format!("查找服务 ssh 节点 192.168.1.{} 的配置文件路径", (i * 7) % 200 + 1),
                QueryMode::Hybrid,
                rmode,
            );
            let res = rt.query(&q, false, true).unwrap();
            let t = res.timing.unwrap();
            totals.push(t.total_ms);
            embeds.push(t.embedding_ms);
            retrievals.push(t.retrieval_ms);
            reranks.push(t.rerank_ms);
            if t.rerank_skipped {
                skipped += 1;
            }
        }
        let (tp50, tp95, _, _) = summarize_ms(totals);
        let (ep50, _, _, _) = summarize_ms(embeds);
        let (rp50, _, _, _) = summarize_ms(retrievals);
        let (rrp50, _, _, _) = summarize_ms(reranks);
        println!(
            "E2E 10k [{label}]: Total P50={:.2}ms P95={:.2}ms | embed={:.2}ms | retrieval={:.2}ms | rerank={:.2}ms (skipped {}/{})",
            tp50, tp95, ep50, rp50, rrp50, skipped, runs
        );
    }
}

fn bench_http_am1_concurrency() {
    println!("\n==================== SUITE 4: HYPER HTTP + Ed25519 AM1 CONCURRENCY (N = 10,000) ====================");
    let tmp = TempDir::new().unwrap();
    let roots = DiscoveryRoots::for_tests(tmp.path(), tmp.path().join("data"));
    let mgr = Arc::new(RagManager::new(roots.clone()).unwrap());
    let mut s = mgr.get_settings().unwrap();
    s.local_port = 0;
    mgr.update_settings(s).unwrap();

    let lib = mgr
        .create_library("HTTP 10k", LibraryType::Tips, "HTTP Stress", None, Some("antigravity"))
        .unwrap();
    let db_path = roots.rag_dir().join(&lib.db_rel_path);
    let _ = seed_synthetic_library(&db_path, &lib.id, 10_000, "lexical-fnv1a:512", true);
    let rt = mgr.get_runtime(&lib.id).unwrap();
    rt.reload_snapshot().unwrap();
    rt.rebuild_index_sync().unwrap();

    // Raise rate limit headroom by issuing 4 distinct keys (one per client thread)
    let mut handle = start_embedded_daemon(mgr.clone()).unwrap();
    let ep = handle.status.local_endpoint.clone().unwrap();

    let threads = 4usize;
    let reqs_per_thread = 60usize; // 240 total signed HTTP calls (under 120 cap/key)
    let mut keys = Vec::new();
    for t in 0..threads {
        let k = mgr
            .create_key(
                &format!("bench_k_{t}"),
                KeyMode::PerPlatform,
                vec!["antigravity".into()],
                PermMask(PRESET_FULL_AGENT),
                false,
                None,
            )
            .unwrap();
        keys.push((k.key_info.key_id, k.private_key_pkcs8_b64));
    }

    let t_all = Instant::now();
    let mut joins = Vec::new();
    for (tid, (key_id, pkcs8)) in keys.into_iter().enumerate() {
        let ep_c = ep.clone();
        joins.push(thread::spawn(move || {
            let agent = ureq::Agent::new_with_config(
                ureq::Agent::config_builder()
                    .http_status_as_error(false)
                    .build(),
            );
            let mut lats = Vec::with_capacity(reqs_per_thread);
            let mut ok_cnt = 0usize;
            for j in 0..reqs_per_thread {
                let body = serde_json::to_vec(&base_query(
                    &format!("服务 ssh 192.168.1.{}", (tid * 50 + j) % 200 + 1),
                    QueryMode::Hybrid,
                    RerankMode::Off,
                ))
                .unwrap();
                let ts = Utc::now().timestamp();
                let nonce = Uuid::new_v4().simple().to_string();
                let signed = sign_request(
                    &key_id,
                    &pkcs8,
                    "POST",
                    "/v1/rag/query",
                    "antigravity",
                    ts,
                    &nonce,
                    &body,
                )
                .unwrap();
                let t0 = Instant::now();
                let resp = agent
                    .post(&format!("{ep_c}/v1/rag/query"))
                    .header("Content-Type", "application/json")
                    .header("Authorization", &signed.authorization)
                    .header("X-AM-Platform", &signed.platform)
                    .header("X-AM-Timestamp", &signed.timestamp)
                    .header("X-AM-Nonce", &signed.nonce)
                    .send(body.as_slice())
                    .unwrap();
                let status = resp.status().as_u16();
                let _ = resp.into_body().read_to_string();
                lats.push(t0.elapsed().as_secs_f64() * 1000.0);
                if status == 200 {
                    ok_cnt += 1;
                }
            }
            (lats, ok_cnt)
        }));
    }

    let mut all_lats = Vec::new();
    let mut total_ok = 0usize;
    for j in joins {
        let (l, ok) = j.join().unwrap();
        all_lats.extend(l);
        total_ok += ok;
    }
    let total_s = t_all.elapsed().as_secs_f64();
    let (p50, p95, p99, max) = summarize_ms(all_lats);
    let total_reqs = threads * reqs_per_thread;
    println!(
        "HTTP+Ed25519+Nonce+Audit ({threads}T, {total_reqs} reqs): OK={total_ok}/{total_reqs} | QPS={:.1} | P50={:.2}ms | P95={:.2}ms | P99={:.2}ms | Max={:.2}ms",
        total_reqs as f64 / total_s,
        p50,
        p95,
        p99,
        max
    );

    handle.shutdown();
}

fn main() {
    let cores = thread::available_parallelism().map_or(1, |n| n.get());
    #[cfg(target_arch = "x86_64")]
    let avx2_fma = is_x86_feature_detected!("avx2") && is_x86_feature_detected!("fma");
    #[cfg(not(target_arch = "x86_64"))]
    let avx2_fma = false;

    println!("================================================================================");
    println!("  Agent Manage RAG Stress Benchmark (Release Build)");
    println!("  Logical CPU Threads: {cores} | AVX2+FMA Hardware Acceleration: {avx2_fma}");
    println!("================================================================================");

    bench_scale(1_000);
    bench_scale(10_000);
    bench_scale(50_000);
    bench_writes_and_batch();
    bench_real_dual_onnx();
    bench_http_am1_concurrency();

    println!("\n================================================================================");
    println!("  Benchmark Complete.");
    println!("================================================================================");
}

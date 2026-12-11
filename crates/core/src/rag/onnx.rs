use std::collections::{HashMap, VecDeque};
use std::env;
use std::fs;
use std::io::{Cursor, Read};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, OnceLock, TryLockError};
use std::time::{Duration, Instant};

use arc_swap::ArcSwap;
use ort::session::{Session, SessionOutputs};
use ort::value::Tensor;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};

use super::simd::{EMBED_DIM, Row512};
use super::tokenizer::lexical_hash_embed_512;

pub const QUERY_PREFIX: &str = "为这个句子生成表示以用于检索相关文章：";
const EMBED_SPACE: &str = "bge-small-zh-v1.5:512";
const LEXICAL_SPACE: &str = "lexical-fnv1a:512";
const CACHE_LIMIT: usize = 1024;
const RERANK_MAX_LEN: usize = 256;
const RUNTIME_DLL: &str = "onnxruntime.dll";
const TOKENIZER_CACHE_MAGIC: &[u8; 8] = b"AMTK0001";
static ORT_INITIALIZED: OnceLock<bool> = OnceLock::new();

#[cfg(windows)]
struct LoadedDllGuard(*mut std::os::raw::c_void);

#[cfg(windows)]
impl Drop for LoadedDllGuard {
    fn drop(&mut self) {
        unsafe extern "system" {
            fn FreeLibrary(h_lib_module: *mut std::os::raw::c_void) -> i32;
        }
        if !self.0.is_null() {
            unsafe {
                FreeLibrary(self.0);
            }
        }
    }
}

#[cfg(not(windows))]
struct LoadedDllGuard;

#[cfg(windows)]
fn probe_ort_dylib_compatible(path: &Path) -> std::result::Result<(String, LoadedDllGuard), String> {
    use std::ffi::{CStr, OsStr};
    use std::os::raw::{c_char, c_void};
    use std::os::windows::ffi::OsStrExt;

    unsafe extern "system" {
        fn LoadLibraryW(lp_lib_file_name: *const u16) -> *mut c_void;
        fn GetProcAddress(h_module: *mut c_void, lp_proc_name: *const c_char) -> *const c_void;
    }

    let wide: Vec<u16> = OsStr::new(path)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    let handle = unsafe { LoadLibraryW(wide.as_ptr()) };
    if handle.is_null() {
        return Err(format!(
            "LoadLibraryW failed (os_err={})",
            std::io::Error::last_os_error()
        ));
    }
    let guard = LoadedDllGuard(handle);

    let proc = unsafe { GetProcAddress(handle, c"OrtGetApiBase".as_ptr()) };
    if proc.is_null() {
        return Err("missing OrtGetApiBase export".to_string());
    }
    let get_base: unsafe extern "system" fn() -> *const ort::sys::OrtApiBase =
        unsafe { std::mem::transmute(proc) };
    let base = unsafe { get_base() };
    if base.is_null() {
        return Err("OrtGetApiBase returned null".to_string());
    }
    let ver = unsafe {
        let ptr = ((*base).GetVersionString)();
        if ptr.is_null() {
            "unknown".to_string()
        } else {
            CStr::from_ptr(ptr).to_string_lossy().into_owned()
        }
    };
    let required = ort::sys::ORT_API_VERSION;
    let api = unsafe { ((*base).GetApi)(required) };
    if api.is_null() {
        return Err(format!(
            "ORT version {ver} is older than required API v{required}"
        ));
    }
    Ok((ver, guard))
}

#[cfg(not(windows))]
fn probe_ort_dylib_compatible(_path: &Path) -> std::result::Result<(String, LoadedDllGuard), String> {
    Ok(("native".to_string(), LoadedDllGuard))
}

fn clean_path_for_ort(path: PathBuf) -> PathBuf {
    let s = path.to_string_lossy();
    if let Some(stripped) = s.strip_prefix(r"\\?\") {
        PathBuf::from(stripped)
    } else {
        path
    }
}

pub fn ensure_ort_initialized(extra_dirs: &[PathBuf]) -> bool {
    *ORT_INITIALIZED.get_or_init(|| {
        let started = Instant::now();
        let (_, adv) = crate::settings::current_settings();
        let setting_path = (!adv.ort_dylib_path.trim().is_empty())
            .then(|| PathBuf::from(adv.ort_dylib_path.trim()))
            .map(|path| if path.is_dir() { path.join(RUNTIME_DLL) } else { path });
        let explicit = env::var_os("ORT_DYLIB_PATH").map(PathBuf::from).map(|path| {
            if path.is_dir() {
                path.join(RUNTIME_DLL)
            } else {
                path
            }
        });
        let exe_dir = env::current_exe().ok().and_then(|path| path.parent().map(Path::to_path_buf));
        let system_dir = env::var_os("SystemRoot").map(|dir| PathBuf::from(dir).join("System32"));
        let search_path = env::var_os("PATH").unwrap_or_default();

        let mut seen = std::collections::HashSet::new();
        let mut inspected = 0usize;
        let candidates = setting_path
            .into_iter()
            .chain(explicit)
            .chain(
                extra_dirs
                    .iter()
                    .cloned()
                    .chain(exe_dir)
                    .chain(env::split_paths(&search_path))
                    .chain(system_dir)
                    .map(|dir| dir.join(RUNTIME_DLL)),
            );

        for raw_path in candidates {
            if !raw_path.is_file() {
                continue;
            }
            let path = fs::canonicalize(&raw_path)
                .ok()
                .map(clean_path_for_ort)
                .unwrap_or(raw_path);
            if !seen.insert(path.to_string_lossy().to_ascii_lowercase()) {
                continue;
            }
            inspected += 1;
            match probe_ort_dylib_compatible(&path) {
                Ok((ver, _pinned_dll)) => {
                    let ok = std::panic::catch_unwind(|| {
                        let Ok(builder) = ort::init_from(&path) else {
                            return false;
                        };
                        builder.commit();
                        true
                    })
                    .unwrap_or(false);
                    if ok {
                        crate::settings::log_verbose(
                            "ONNX_SPAN",
                            &format!(
                                "ort_init={:.1}ms inspected={} dll={} ver={}",
                                elapsed_ms(started),
                                inspected,
                                path.display(),
                                ver
                            ),
                        );
                        return true;
                    }
                }
                Err(reason) => {
                    crate::settings::log_verbose(
                        "ONNX",
                        &format!("Skipped onnxruntime.dll candidate {}: {}", path.display(), reason),
                    );
                }
            }
        }
        crate::settings::log_error(
            "ONNX",
            &format!(
                "No compatible onnxruntime.dll found (requires ORT API >= {}); inspected {} candidate(s); running in lexical fallback mode. Set ort_dylib_path in setting.yml to override.",
                ort::sys::ORT_API_VERSION,
                inspected
            ),
        );
        false
    })
}

pub fn detect_onnx_file(dir: &Path) -> Option<PathBuf> {
    if !dir.join("config.json").is_file() || !dir.join("tokenizer.json").is_file() {
        return None;
    }
    let nested = dir.join("onnx");
    for name in ["model_quantized.onnx", "model_int8.onnx"] {
        let path = nested.join(name);
        if path.is_file() {
            return Some(path);
        }
    }
    for folder in [&nested, dir] {
        let candidate = fs::read_dir(folder).ok().into_iter().flatten()
            .filter_map(Result::ok)
            .map(|entry| entry.path())
            .filter(|path| path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("onnx"))
                && path.is_file())
            .min();
        if candidate.is_some() {
            return candidate;
        }
    }
    None
}

type Encoding = (Vec<i64>, Vec<i64>, Vec<i64>);

enum TokenModel {
    WordPiece {
        continuation: String,
        max_chars: usize,
    },
    Unigram {
        scores: HashMap<String, (i64, f64)>,
        max_bytes: usize,
        unknown_score: f64,
    },
    Bpe {
        ranks: HashMap<(String, String), usize>,
        byte_level: bool,
        byte_fallback: bool,
    },
}

pub struct HfTokenizer {
    model: TokenModel,
    vocab: HashMap<String, i64>,
    cls: i64,
    sep: i64,
    pad: i64,
    unk: i64,
    roberta: bool,
    lowercase: bool,
    strip_accents: bool,
    split_chinese: bool,
    metaspace: Option<char>,
    prefix_space: bool,
}

fn component<'a>(value: &'a Value, kind: &str) -> Option<&'a Value> {
    if value["type"].as_str() == Some(kind) {
        return Some(value);
    }
    ["normalizers", "pretokenizers"].into_iter()
        .filter_map(|key| value[key].as_array())
        .flatten()
        .find_map(|child| component(child, kind))
}

impl HfTokenizer {
    pub fn from_file(path: &Path) -> Option<Self> {
        let started = Instant::now();
        let raw = fs::read(path).ok()?;
        let read_ms = elapsed_ms(started);
        let digest: [u8; 32] = Sha256::digest(&raw).into();
        let cache_path = path.with_extension("am_cache.bin");
        if let Ok(cache_bytes) = fs::read(&cache_path) {
            if let Some(tok) = Self::from_binary_cache(&cache_bytes, &digest) {
                crate::settings::log_verbose(
                    "ONNX_SPAN",
                    &format!(
                        "tokenizer={} cache_hit=true read={:.1}ms total={:.1}ms",
                        path.display(),
                        read_ms,
                        elapsed_ms(started)
                    ),
                );
                return Some(tok);
            }
        }
        let parsed = Self::from_json(&serde_json::from_slice(&raw).ok()?)?;
        let _ = parsed.write_binary_cache(&cache_path, &digest);
        crate::settings::log_verbose(
            "ONNX_SPAN",
            &format!(
                "tokenizer={} cache_hit=false read={:.1}ms total={:.1}ms",
                path.display(),
                read_ms,
                elapsed_ms(started)
            ),
        );
        Some(parsed)
    }

    fn write_binary_cache(&self, cache_path: &Path, digest: &[u8; 32]) -> std::io::Result<()> {
        let mut buf = Vec::with_capacity(self.vocab.len() * 24 + 256);
        buf.extend_from_slice(TOKENIZER_CACHE_MAGIC);
        buf.extend_from_slice(digest);
        buf.extend_from_slice(&self.cls.to_le_bytes());
        buf.extend_from_slice(&self.sep.to_le_bytes());
        buf.extend_from_slice(&self.pad.to_le_bytes());
        buf.extend_from_slice(&self.unk.to_le_bytes());
        let flags: u8 = (self.roberta as u8)
            | ((self.lowercase as u8) << 1)
            | ((self.strip_accents as u8) << 2)
            | ((self.split_chinese as u8) << 3)
            | ((self.prefix_space as u8) << 4)
            | ((self.metaspace.is_some() as u8) << 5);
        buf.push(flags);
        buf.extend_from_slice(&(self.metaspace.unwrap_or('\0') as u32).to_le_bytes());

        buf.extend_from_slice(&(self.vocab.len() as u32).to_le_bytes());
        for (tok, &id) in &self.vocab {
            let b = tok.as_bytes();
            buf.extend_from_slice(&(b.len() as u32).to_le_bytes());
            buf.extend_from_slice(b);
            buf.extend_from_slice(&id.to_le_bytes());
        }

        match &self.model {
            TokenModel::WordPiece { continuation, max_chars } => {
                buf.push(0);
                let b = continuation.as_bytes();
                buf.extend_from_slice(&(b.len() as u32).to_le_bytes());
                buf.extend_from_slice(b);
                buf.extend_from_slice(&(*max_chars as u64).to_le_bytes());
            }
            TokenModel::Unigram { scores, max_bytes, unknown_score } => {
                buf.push(1);
                buf.extend_from_slice(&(*max_bytes as u64).to_le_bytes());
                buf.extend_from_slice(&unknown_score.to_le_bytes());
                buf.extend_from_slice(&(scores.len() as u32).to_le_bytes());
                for (tok, &(id, score)) in scores {
                    let b = tok.as_bytes();
                    buf.extend_from_slice(&(b.len() as u32).to_le_bytes());
                    buf.extend_from_slice(b);
                    buf.extend_from_slice(&id.to_le_bytes());
                    buf.extend_from_slice(&score.to_le_bytes());
                }
            }
            TokenModel::Bpe { ranks, byte_level, byte_fallback } => {
                buf.push(2);
                buf.push((*byte_level as u8) | ((*byte_fallback as u8) << 1));
                buf.extend_from_slice(&(ranks.len() as u32).to_le_bytes());
                for ((a, b), &rank) in ranks {
                    let ab = a.as_bytes();
                    let bb = b.as_bytes();
                    buf.extend_from_slice(&(ab.len() as u32).to_le_bytes());
                    buf.extend_from_slice(ab);
                    buf.extend_from_slice(&(bb.len() as u32).to_le_bytes());
                    buf.extend_from_slice(bb);
                    buf.extend_from_slice(&(rank as u64).to_le_bytes());
                }
            }
        }

        let tmp = cache_path.with_extension(format!("{}.tmp", uuid::Uuid::new_v4().simple()));
        fs::write(&tmp, &buf)?;
        if fs::rename(&tmp, cache_path).is_err() {
            let _ = fs::remove_file(cache_path);
            let _ = fs::rename(&tmp, cache_path);
        }
        Ok(())
    }

    fn from_binary_cache(bytes: &[u8], expected_digest: &[u8; 32]) -> Option<Self> {
        let mut cur = Cursor::new(bytes);
        let read_u8 = |c: &mut Cursor<&[u8]>| -> Option<u8> {
            let mut b = [0u8; 1];
            c.read_exact(&mut b).ok()?;
            Some(b[0])
        };
        let read_u32 = |c: &mut Cursor<&[u8]>| -> Option<u32> {
            let mut b = [0u8; 4];
            c.read_exact(&mut b).ok()?;
            Some(u32::from_le_bytes(b))
        };
        let read_u64 = |c: &mut Cursor<&[u8]>| -> Option<u64> {
            let mut b = [0u8; 8];
            c.read_exact(&mut b).ok()?;
            Some(u64::from_le_bytes(b))
        };
        let read_i64 = |c: &mut Cursor<&[u8]>| -> Option<i64> {
            let mut b = [0u8; 8];
            c.read_exact(&mut b).ok()?;
            Some(i64::from_le_bytes(b))
        };
        let read_f64 = |c: &mut Cursor<&[u8]>| -> Option<f64> {
            let mut b = [0u8; 8];
            c.read_exact(&mut b).ok()?;
            Some(f64::from_le_bytes(b))
        };
        let read_str = |c: &mut Cursor<&[u8]>| -> Option<String> {
            let len = read_u32(c)? as usize;
            let pos = c.position() as usize;
            let slice = bytes.get(pos..pos.checked_add(len)?)?;
            c.set_position((pos + len) as u64);
            std::str::from_utf8(slice).ok().map(str::to_owned)
        };

        let mut magic = [0u8; 8];
        cur.read_exact(&mut magic).ok()?;
        if &magic != TOKENIZER_CACHE_MAGIC {
            return None;
        }
        let mut digest = [0u8; 32];
        cur.read_exact(&mut digest).ok()?;
        if &digest != expected_digest {
            return None;
        }

        let cls = read_i64(&mut cur)?;
        let sep = read_i64(&mut cur)?;
        let pad = read_i64(&mut cur)?;
        let unk = read_i64(&mut cur)?;
        let flags = read_u8(&mut cur)?;
        let meta_code = read_u32(&mut cur)?;
        let metaspace = if (flags & (1 << 5)) != 0 {
            char::from_u32(meta_code)
        } else {
            None
        };

        let vocab_len = read_u32(&mut cur)? as usize;
        let mut vocab = HashMap::with_capacity(vocab_len);
        for _ in 0..vocab_len {
            let tok = read_str(&mut cur)?;
            let id = read_i64(&mut cur)?;
            vocab.insert(tok, id);
        }

        let model = match read_u8(&mut cur)? {
            0 => TokenModel::WordPiece {
                continuation: read_str(&mut cur)?,
                max_chars: read_u64(&mut cur)? as usize,
            },
            1 => {
                let max_bytes = read_u64(&mut cur)? as usize;
                let unknown_score = read_f64(&mut cur)?;
                let count = read_u32(&mut cur)? as usize;
                let mut scores = HashMap::with_capacity(count);
                for _ in 0..count {
                    let tok = read_str(&mut cur)?;
                    let id = read_i64(&mut cur)?;
                    let score = read_f64(&mut cur)?;
                    scores.insert(tok, (id, score));
                }
                TokenModel::Unigram { scores, max_bytes, unknown_score }
            }
            2 => {
                let bpe_flags = read_u8(&mut cur)?;
                let count = read_u32(&mut cur)? as usize;
                let mut ranks = HashMap::with_capacity(count);
                for _ in 0..count {
                    let a = read_str(&mut cur)?;
                    let b = read_str(&mut cur)?;
                    let rank = read_u64(&mut cur)? as usize;
                    ranks.insert((a, b), rank);
                }
                TokenModel::Bpe {
                    ranks,
                    byte_level: (bpe_flags & 1) != 0,
                    byte_fallback: (bpe_flags & 2) != 0,
                }
            }
            _ => return None,
        };

        if cur.position() as usize != bytes.len() {
            return None;
        }
        Some(Self {
            model,
            vocab,
            cls,
            sep,
            pad,
            unk,
            roberta: (flags & 1) != 0,
            lowercase: (flags & (1 << 1)) != 0,
            strip_accents: (flags & (1 << 2)) != 0,
            split_chinese: (flags & (1 << 3)) != 0,
            metaspace,
            prefix_space: (flags & (1 << 4)) != 0,
        })
    }

    fn from_json(json: &Value) -> Option<Self> {
        let config = &json["model"];
        let mut vocab = HashMap::new();
        let mut scores = HashMap::new();
        if let Some(entries) = config["vocab"].as_object() {
            for (token, id) in entries {
                vocab.insert(token.clone(), id.as_i64()?);
            }
        } else {
            for (id, entry) in config["vocab"].as_array()?.iter().enumerate() {
                let token = entry[0].as_str()?.to_owned();
                vocab.insert(token.clone(), id as i64);
                if !token.is_empty() {
                    scores.insert(token, (id as i64, entry[1].as_f64()?));
                }
            }
        }

        let pre_tokenizer = &json["pre_tokenizer"];
        let metaspace = component(pre_tokenizer, "Metaspace");
        let byte_level = component(pre_tokenizer, "ByteLevel");
        let model = match config["type"].as_str()? {
            "WordPiece" => TokenModel::WordPiece {
                continuation: config["continuing_subword_prefix"].as_str().unwrap_or("##").into(),
                max_chars: config["max_input_chars_per_word"].as_u64().unwrap_or(100) as usize,
            },
            "Unigram" => TokenModel::Unigram {
                max_bytes: scores.keys().map(String::len).max()?,
                unknown_score: scores.values().map(|&(_, score)| score).fold(f64::INFINITY, f64::min) - 10.0,
                scores,
            },
            "BPE" => {
                let mut ranks = HashMap::new();
                for (rank, pair) in config["merges"].as_array()?.iter().enumerate() {
                    let (left, right) = if let Some(pair) = pair.as_str() {
                        pair.split_once(' ')?
                    } else {
                        (pair[0].as_str()?, pair[1].as_str()?)
                    };
                    ranks.insert((left.into(), right.into()), rank);
                }
                TokenModel::Bpe {
                    ranks,
                    byte_level: byte_level.is_some(),
                    byte_fallback: config["byte_fallback"].as_bool().unwrap_or(false),
                }
            }
            _ => return None,
        };

        for added in json["added_tokens"].as_array().into_iter().flatten() {
            if let (Some(token), Some(id)) = (added["content"].as_str(), added["id"].as_i64()) {
                vocab.insert(token.into(), id);
            }
        }
        let roberta = !vocab.contains_key("[CLS]") && vocab.contains_key("<s>");
        let (cls, sep, pad, unk) = if roberta {
            ("<s>", "</s>", "<pad>", "<unk>")
        } else {
            ("[CLS]", "[SEP]", "[PAD]", "[UNK]")
        };
        let normalizer = &json["normalizer"];
        let bert = component(normalizer, "BertNormalizer");
        let lowercase = component(normalizer, "Lowercase").is_some()
            || bert.and_then(|value| value["lowercase"].as_bool())
                .unwrap_or(normalizer.is_null() && matches!(&model, TokenModel::WordPiece { .. }));
        let strip_accents = component(normalizer, "StripAccents").is_some()
            || bert.is_some_and(|value| value["strip_accents"].as_bool().unwrap_or(lowercase));
        let split_chinese = bert.and_then(|value| value["handle_chinese_chars"].as_bool()).unwrap_or(true);
        let replacement = metaspace.and_then(|value| value["replacement"].as_str())
            .and_then(|value| value.chars().next()).or_else(|| {
                matches!(&model, TokenModel::Unigram { .. }).then_some('▁')
            });
        let prefix_space = match (metaspace, byte_level) {
            (Some(value), _) => value["prepend_scheme"].as_str() != Some("never")
                && value["add_prefix_space"].as_bool().unwrap_or(true),
            (_, Some(value)) => value["add_prefix_space"].as_bool().unwrap_or(false),
            _ => replacement.is_some(),
        };
        Some(Self {
            cls: *vocab.get(cls)?,
            sep: *vocab.get(sep)?,
            pad: *vocab.get(pad)?,
            unk: vocab.get(config["unk_token"].as_str().unwrap_or(unk)).copied()
                .or_else(|| vocab.get(unk).copied()).or_else(|| config["unk_id"].as_i64())?,
            model,
            vocab,
            roberta,
            lowercase,
            strip_accents,
            split_chinese,
            metaspace: replacement,
            prefix_space,
        })
    }

    fn tokenize(&self, text: &str, limit: usize) -> Vec<i64> {
        let normalized = if self.lowercase { text.to_lowercase() } else { text.to_owned() };
        let normalized = if self.strip_accents {
            normalized.chars().filter_map(strip_bert_accent).collect()
        } else {
            normalized
        };
        let mut ids = Vec::new();
        match &self.model {
            TokenModel::WordPiece { continuation, max_chars } => {
                for word in bert_words(&normalized, self.split_chinese) {
                    self.wordpiece(&word, continuation, *max_chars, &mut ids);
                    if ids.len() >= limit {
                        break;
                    }
                }
            }
            TokenModel::Unigram { scores, max_bytes, unknown_score } => {
                for piece in self.metaspace_pieces(&normalized) {
                    self.unigram(&piece, scores, *max_bytes, *unknown_score, &mut ids);
                    if ids.len() >= limit {
                        break;
                    }
                }
            }
            TokenModel::Bpe { ranks, byte_level, byte_fallback } => {
                let pieces = if *byte_level {
                    byte_level_pieces(&normalized, self.prefix_space)
                } else if self.metaspace.is_some() {
                    self.metaspace_pieces(&normalized)
                } else {
                    normalized.split_whitespace().map(str::to_owned).collect()
                };
                for piece in pieces {
                    self.bpe(&piece, ranks, *byte_fallback, &mut ids);
                    if ids.len() >= limit {
                        break;
                    }
                }
            }
        }
        ids.truncate(limit);
        ids
    }

    fn metaspace_pieces(&self, text: &str) -> Vec<String> {
        let marker = self.metaspace.unwrap_or('▁');
        text.split_whitespace().enumerate().map(|(index, word)| {
            if index == 0 && !self.prefix_space && !text.starts_with(char::is_whitespace) {
                word.to_owned()
            } else {
                format!("{marker}{word}")
            }
        }).collect()
    }

    fn wordpiece(&self, word: &str, continuation: &str, max_chars: usize, ids: &mut Vec<i64>) {
        let mut boundaries: Vec<_> = word.char_indices().map(|(offset, _)| offset).collect();
        if boundaries.len() > max_chars {
            ids.push(self.unk);
            return;
        }
        boundaries.push(word.len());
        let start_len = ids.len();
        let mut start = 0;
        while start + 1 < boundaries.len() {
            let token = (start + 1..boundaries.len()).rev().find_map(|end| {
                let piece = &word[boundaries[start]..boundaries[end]];
                let id = if start == 0 {
                    self.vocab.get(piece)
                } else {
                    self.vocab.get(&format!("{continuation}{piece}"))
                };
                id.map(|&id| (end, id))
            });
            let Some((end, id)) = token else {
                ids.truncate(start_len);
                ids.push(self.unk);
                return;
            };
            ids.push(id);
            start = end;
        }
    }

    fn unigram(
        &self, piece: &str, scores: &HashMap<String, (i64, f64)>, max_bytes: usize,
        unknown_score: f64, ids: &mut Vec<i64>,
    ) {
        let mut boundaries: Vec<_> = piece.char_indices().map(|(offset, _)| offset).collect();
        boundaries.push(piece.len());
        let mut best = vec![(f64::NEG_INFINITY, 0, None); boundaries.len()];
        best[0].0 = 0.0;
        for start in 0..boundaries.len() - 1 {
            let previous = best[start].0;
            let mut has_character = false;
            for end in start + 1..boundaries.len() {
                let token = &piece[boundaries[start]..boundaries[end]];
                if token.len() > max_bytes {
                    break;
                }
                if let Some(&(id, score)) = scores.get(token) {
                    has_character |= end == start + 1;
                    if previous + score > best[end].0 {
                        best[end] = (previous + score, start, Some(id));
                    }
                }
            }
            if !has_character && previous + unknown_score > best[start + 1].0 {
                best[start + 1] = (previous + unknown_score, start, None);
            }
        }
        let mut end = boundaries.len() - 1;
        let offset = ids.len();
        let mut previous_unknown = false;
        while end > 0 {
            let (_, start, id) = best[end];
            if id.is_some() || !previous_unknown {
                ids.push(id.unwrap_or(self.unk));
            }
            previous_unknown = id.is_none();
            end = start;
        }
        ids[offset..].reverse();
    }

    fn bpe(
        &self, piece: &str, ranks: &HashMap<(String, String), usize>,
        byte_fallback: bool, ids: &mut Vec<i64>,
    ) {
        let mut symbols: Vec<_> = piece.chars().map(|ch| ch.to_string()).collect();
        while let Some((index, _)) = symbols.windows(2).enumerate().filter_map(|(index, pair)| {
            ranks.get(&(pair[0].clone(), pair[1].clone())).map(|rank| (index, rank))
        }).min_by_key(|&(index, rank)| (*rank, index)) {
            let right = symbols.remove(index + 1);
            symbols[index].push_str(&right);
        }
        for symbol in symbols {
            if let Some(&id) = self.vocab.get(&symbol) {
                ids.push(id);
            } else if byte_fallback {
                let bytes: Option<Vec<_>> = symbol.bytes().map(|byte| {
                    self.vocab.get(&format!("<0x{byte:02X}>")).copied()
                }).collect();
                ids.extend(bytes.unwrap_or_else(|| vec![self.unk]));
            } else {
                ids.push(self.unk);
            }
        }
    }

    pub fn encode_single(&self, text: &str, max_len: usize) -> Encoding {
        self.encode(self.tokenize(text, max_len.saturating_sub(2)), None, max_len)
    }

    pub fn encode_pair(&self, query: &str, doc: &str, max_len: usize) -> Encoding {
        let query_tokens = self.tokenize_query_for_pair(query, max_len);
        self.encode_pair_with_query_tokens(&query_tokens, doc, max_len)
    }

    pub fn tokenize_query_for_pair(&self, query: &str, max_len: usize) -> Vec<i64> {
        let capacity = max_len.saturating_sub(if self.roberta { 4 } else { 3 });
        self.tokenize(query, capacity)
    }

    pub fn encode_pair_with_query_tokens(
        &self,
        query_tokens: &[i64],
        doc: &str,
        max_len: usize,
    ) -> Encoding {
        let capacity = max_len.saturating_sub(if self.roberta { 4 } else { 3 });
        self.encode(query_tokens.to_vec(), Some(self.tokenize(doc, capacity)), max_len)
    }

    fn encode(&self, mut first: Vec<i64>, mut second: Option<Vec<i64>>, max_len: usize) -> Encoding {
        let special = match (&second, self.roberta) {
            (None, _) => 2,
            (Some(_), false) => 3,
            (Some(_), true) => 4,
        };
        if let Some(second) = &mut second {
            while first.len() + second.len() > max_len.saturating_sub(special) {
                if first.len() > second.len() {
                    first.pop();
                } else {
                    second.pop();
                }
            }
        }
        let mut ids = vec![self.cls];
        ids.extend(first);
        ids.push(self.sep);
        let first_len = ids.len();
        if let Some(second) = second {
            if self.roberta {
                ids.push(self.sep);
            }
            ids.extend(second);
            ids.push(self.sep);
        }
        ids.truncate(max_len);
        let mut types = vec![0; ids.len()];
        if !self.roberta && first_len < types.len() {
            types[first_len..].fill(1);
        }
        let mask = vec![1; ids.len()];
        (ids, mask, types)
    }
}

fn bert_words(text: &str, split_chinese: bool) -> Vec<String> {
    static PUNCTUATION: OnceLock<regex::Regex> = OnceLock::new();
    let punctuation = PUNCTUATION.get_or_init(|| regex::Regex::new(r"^\p{P}$").expect("valid punctuation regex"));
    let mut words = Vec::new();
    let mut word = String::new();
    for ch in text.chars() {
        let chinese = matches!(ch as u32, 0x3400..=0x4DBF | 0x4E00..=0x9FFF
            | 0xF900..=0xFAFF | 0x20000..=0x2A6DF | 0x2A700..=0x2B73F
            | 0x2B740..=0x2B81F | 0x2B820..=0x2CEAF | 0x2F800..=0x2FA1F);
        let standalone = (split_chinese && chinese) || ch.is_ascii_punctuation()
            || punctuation.is_match(ch.encode_utf8(&mut [0; 4]));
        if ch.is_whitespace() || standalone {
            if !word.is_empty() {
                words.push(std::mem::take(&mut word));
            }
            if standalone {
                words.push(ch.to_string());
            }
        } else if !ch.is_control() && ch != '\u{FFFD}' && ch != '\u{FEFF}' {
            word.push(ch);
        }
    }
    if !word.is_empty() {
        words.push(word);
    }
    words
}

fn strip_bert_accent(ch: char) -> Option<char> {
    // Covers common precomposed Latin letters and decomposed combining accents.
    Some(match ch {
        '\u{0300}'..='\u{036F}' => return None,
        'à' | 'á' | 'â' | 'ã' | 'ä' | 'å' | 'ā' | 'ă' | 'ą' | 'ǎ' => 'a',
        'ç' | 'ć' | 'č' => 'c',
        'è' | 'é' | 'ê' | 'ë' | 'ē' | 'ė' | 'ę' | 'ě' => 'e',
        'ì' | 'í' | 'î' | 'ï' | 'ī' | 'ǐ' => 'i',
        'ñ' | 'ń' | 'ň' => 'n',
        'ò' | 'ó' | 'ô' | 'õ' | 'ö' | 'ō' | 'ǒ' => 'o',
        'ù' | 'ú' | 'û' | 'ü' | 'ū' | 'ǔ' => 'u',
        'ý' | 'ÿ' => 'y',
        'ś' | 'š' => 's',
        'ź' | 'ż' | 'ž' => 'z',
        _ => ch,
    })
}

fn byte_level_pieces(text: &str, prefix_space: bool) -> Vec<String> {
    static PATTERN: OnceLock<regex::Regex> = OnceLock::new();
    let pattern = PATTERN.get_or_init(|| {
        regex::Regex::new(r"'s|'t|'re|'ve|'m|'ll|'d| ?\p{L}+| ?\p{N}+| ?[^\s\p{L}\p{N}]+|\s+")
            .expect("valid byte-level regex")
    });
    let prefixed;
    let text = if prefix_space && !text.starts_with(' ') {
        prefixed = format!(" {text}");
        &prefixed
    } else {
        text
    };
    let mut pieces = Vec::new();
    let mut start = 0;
    while start < text.len() {
        let Some(found) = pattern.find_at(text, start) else {
            break;
        };
        let mut end = found.end();
        // Preserve the last ASCII space for the next token in a whitespace run.
        if end < text.len() && found.as_str().len() > 1 && found.as_str().ends_with(' ')
            && found.as_str().chars().all(char::is_whitespace)
        {
            end -= 1;
        }
        pieces.push(text[start..end].bytes().map(byte_level_char).collect());
        start = end;
    }
    pieces
}

fn byte_level_char(byte: u8) -> char {
    let code = match byte {
        0..=32 => 256 + u32::from(byte),
        127..=160 => 256 + 33 + u32::from(byte - 127),
        173 => 256 + 67,
        _ => u32::from(byte),
    };
    char::from_u32(code).expect("byte-level alphabet is valid Unicode")
}


#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ModelLoadState {
    Unavailable,
    Available,
    Loading,
    Loaded,
    Failed,
}

impl ModelLoadState {
    fn is_configured(self) -> bool {
        matches!(self, Self::Available | Self::Loading | Self::Loaded)
    }
}

#[derive(Debug, Clone)]
pub struct ModelRuntimeInfo {
    pub embed_ready: bool,
    pub embed_space: String,
    pub embed_dir: Option<PathBuf>,
    pub rerank_ready: bool,
    pub rerank_dir: Option<PathBuf>,
    pub ort_loaded: bool,
    pub embed_state: ModelLoadState,
    pub rerank_state: ModelLoadState,
    pub generation: u64,
}

impl ModelRuntimeInfo {
    fn update_readiness(&mut self) {
        self.embed_ready = self.embed_state == ModelLoadState::Loaded;
        self.embed_space = if self.embed_state.is_configured() { EMBED_SPACE } else { LEXICAL_SPACE }.into();
        self.rerank_ready = self.rerank_state.is_configured() && ORT_INITIALIZED.get() != Some(&false);
    }
}

#[derive(Clone)]
pub struct OnnxRagModels {
    snapshot: Arc<ArcSwap<ModelRuntimeInfo>>,
    embed_lock: Arc<(Mutex<EmbedSlot>, Condvar)>,
    rerank_lock: Arc<(Mutex<RerankSlot>, Condvar)>,
}

struct EmbedSlot {
    generation: u64,
    extra_ort_dirs: Vec<PathBuf>,
    dir: Option<PathBuf>,
    onnx_path: Option<PathBuf>,
    tokenizer_path: Option<PathBuf>,
    state: ModelLoadState,
    ort_loaded: bool,
    loaded: Option<(ModelSession, HfTokenizer)>,
    query_cache: VecDeque<((&'static str, String), Row512)>,
}

struct RerankSlot {
    generation: u64,
    extra_ort_dirs: Vec<PathBuf>,
    dir: Option<PathBuf>,
    onnx_path: Option<PathBuf>,
    tokenizer_path: Option<PathBuf>,
    state: ModelLoadState,
    loaded: Option<(ModelSession, HfTokenizer)>,
    last_used: Option<Instant>,
}

struct ModelSession {
    session: Session,
    has_token_types: bool,
}

impl ModelSession {
    fn load(path: &Path) -> Option<Self> {
        let started = Instant::now();
        let (_, adv) = crate::settings::current_settings();
        let threads = if adv.onnx_intra_threads > 0 {
            adv.onnx_intra_threads
        } else {
            (std::thread::available_parallelism().map_or(1, |n| n.get()) / 2).clamp(1, 8)
        };
        let loaded = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let builder = Session::builder().map_err(|e| e.to_string())?;
            let mut builder = builder
                .with_intra_threads(threads).map_err(|e| e.to_string())?
                .with_inter_threads(1).map_err(|e| e.to_string())?;
            builder.commit_from_file(path).map_err(|e| e.to_string())
        }));
        let session = match loaded {
            Ok(Ok(s)) => s,
            Ok(Err(e)) => {
                crate::settings::log_error("ONNX", &format!("Failed to load session {}: {e}", path.display()));
                return None;
            }
            Err(_) => {
                crate::settings::log_error("ONNX", &format!("Panic while loading session {}", path.display()));
                return None;
            }
        };
        let has_token_types = session.inputs().iter().any(|input| input.name() == "token_type_ids");
        crate::settings::log_verbose(
            "ONNX_SPAN",
            &format!(
                "session_load={:.1}ms threads={} model={}",
                elapsed_ms(started),
                threads,
                path.display()
            ),
        );
        Some(Self { session, has_token_types })
    }

    fn run(&mut self, shape: [usize; 2], (ids, mask, types): Encoding) -> Option<SessionOutputs<'_>> {
        use ort::session::SessionInputValue;

        let mut inputs = vec![
            ("input_ids", SessionInputValue::from(Tensor::from_array((shape, ids)).ok()?)),
            ("attention_mask", SessionInputValue::from(Tensor::from_array((shape, mask)).ok()?)),
        ];
        if self.has_token_types {
            inputs.push((
                "token_type_ids",
                SessionInputValue::from(Tensor::from_array((shape, types)).ok()?),
            ));
        }
        self.session.run(inputs).ok()
    }
}

fn configured_paths(dir: Option<&Path>) -> (Option<PathBuf>, Option<PathBuf>, ModelLoadState) {
    match dir.and_then(detect_onnx_file) {
        Some(path) => (
            Some(path),
            dir.map(|dir| dir.join("tokenizer.json")),
            ModelLoadState::Available,
        ),
        None => (None, None, ModelLoadState::Unavailable),
    }
}

fn load_model(
    extra_ort_dirs: &[PathBuf],
    onnx_path: Option<&Path>,
    tokenizer_path: Option<&Path>,
) -> Option<(ModelSession, HfTokenizer)> {
    if !ensure_ort_initialized(extra_ort_dirs) {
        return None;
    }
    let tokenizer = HfTokenizer::from_file(tokenizer_path?)?;
    Some((ModelSession::load(onnx_path?)?, tokenizer))
}

fn lock_slot<T>(slot: &Mutex<T>) -> MutexGuard<'_, T> {
    slot.lock().unwrap_or_else(|error| error.into_inner())
}

impl OnnxRagModels {
    pub fn new(extra_ort_dirs: Vec<PathBuf>) -> Self {
        Self {
            snapshot: Arc::new(ArcSwap::from_pointee(ModelRuntimeInfo {
                embed_ready: false,
                embed_space: LEXICAL_SPACE.into(),
                embed_dir: None,
                rerank_ready: false,
                rerank_dir: None,
                ort_loaded: false,
                embed_state: ModelLoadState::Unavailable,
                rerank_state: ModelLoadState::Unavailable,
                generation: 0,
            })),
            embed_lock: Arc::new((Mutex::new(EmbedSlot {
                generation: 0,
                extra_ort_dirs: extra_ort_dirs.clone(),
                dir: None,
                onnx_path: None,
                tokenizer_path: None,
                state: ModelLoadState::Unavailable,
                ort_loaded: false,
                loaded: None,
                query_cache: VecDeque::new(),
            }), Condvar::new())),
            rerank_lock: Arc::new((Mutex::new(RerankSlot {
                generation: 0,
                extra_ort_dirs,
                dir: None,
                onnx_path: None,
                tokenizer_path: None,
                state: ModelLoadState::Unavailable,
                loaded: None,
                last_used: None,
            }), Condvar::new())),
        }
    }

    pub fn configure_models(&self, embed_dir: Option<PathBuf>, rerank_dir: Option<PathBuf>) {
        let embed_paths = configured_paths(embed_dir.as_deref());
        let rerank_paths = configured_paths(rerank_dir.as_deref());
        let (mut embed, mut rerank) = loop {
            let embed = lock_slot(&self.embed_lock.0);
            match self.rerank_lock.0.try_lock() {
                Ok(rerank) => break (embed, rerank),
                Err(TryLockError::Poisoned(error)) => break (embed, error.into_inner()),
                Err(TryLockError::WouldBlock) => {
                    // Keep embedding available while waiting for active reranking.
                    drop(embed);
                    drop(lock_slot(&self.rerank_lock.0));
                }
            }
        };

        let generation = embed.generation + 1;
        embed.generation = generation;
        embed.dir = embed_dir;
        (embed.onnx_path, embed.tokenizer_path, embed.state) = embed_paths;
        embed.query_cache.clear();
        let old_embed = embed.loaded.take();

        rerank.generation = generation;
        rerank.dir = rerank_dir;
        (rerank.onnx_path, rerank.tokenizer_path, rerank.state) = rerank_paths;
        rerank.last_used = None;
        let old_rerank = rerank.loaded.take();

        self.publish(|info| {
            info.generation = generation;
            info.embed_dir = embed.dir.clone();
            info.embed_state = embed.state;
            info.rerank_dir = rerank.dir.clone();
            info.rerank_state = rerank.state;
        });
        drop(embed);
        drop(rerank);
        self.embed_lock.1.notify_all();
        self.rerank_lock.1.notify_all();
        drop((old_embed, old_rerank));
    }

    fn publish(&self, update: impl Fn(&mut ModelRuntimeInfo)) {
        self.snapshot.rcu(|current| {
            let mut info = (**current).clone();
            update(&mut info);
            info.ort_loaded |= ORT_INITIALIZED.get() == Some(&true);
            info.update_readiness();
            info
        });
    }

    pub fn reload_models(&self, embed_dir: Option<PathBuf>, rerank_dir: Option<PathBuf>) {
        self.configure_models(embed_dir, rerank_dir);
        self.prewarm_embed();
    }

    pub fn runtime_info(&self) -> ModelRuntimeInfo {
        (**self.snapshot.load()).clone()
    }

    pub fn embed_space(&self) -> String {
        self.snapshot.load().embed_space.clone()
    }

    pub fn is_embed_onnx_ready(&self) -> bool {
        self.snapshot.load().embed_ready
    }

    pub fn is_rerank_onnx_ready(&self) -> bool {
        self.snapshot.load().rerank_ready
    }

    pub fn ensure_embed_loaded(&self, timeout: Duration) -> std::result::Result<(), &'static str> {
        let (lock, cvar) = &*self.embed_lock;
        let mut slot = lock_slot(lock);
        match slot.state {
            ModelLoadState::Loading => {
                let (slot, _) = cvar
                    .wait_timeout_while(slot, timeout, |slot| slot.state == ModelLoadState::Loading)
                    .unwrap_or_else(|error| error.into_inner());
                return if slot.state == ModelLoadState::Loading { Err("MODEL_WARMING") } else { Ok(()) };
            }
            ModelLoadState::Available => {}
            _ => return Ok(()),
        }

        slot.state = ModelLoadState::Loading;
        self.publish(|info| info.embed_state = slot.state);
        let generation = slot.generation;
        let extra_dirs = slot.extra_ort_dirs.clone();
        let onnx_path = slot.onnx_path.clone();
        let tokenizer_path = slot.tokenizer_path.clone();
        drop(slot);

        let loaded = load_model(&extra_dirs, onnx_path.as_deref(), tokenizer_path.as_deref());

        let mut slot = lock_slot(lock);
        if slot.generation == generation {
            slot.ort_loaded = ORT_INITIALIZED.get() == Some(&true);
            slot.state = if loaded.is_some() { ModelLoadState::Loaded } else { ModelLoadState::Failed };
            slot.loaded = loaded;
            self.publish(|info| {
                info.embed_state = slot.state;
                info.ort_loaded |= slot.ort_loaded;
            });
            cvar.notify_all();
        } else {
            // ORT initialization is process-wide, even if these model files were replaced.
            self.publish(|_| {});
        }
        Ok(())
    }

    pub fn prewarm_embed(&self) {
        let _ = self.ensure_embed_loaded(Duration::from_secs(60));
    }

    fn lock_embed_for_inference(&self) -> MutexGuard<'_, EmbedSlot> {
        loop {
            // The embedding API returns vectors directly. Keep waiting if the
            // model is still loading so a fallback vector cannot enter the ONNX space.
            let _ = self.ensure_embed_loaded(Duration::from_secs(30));
            let slot = lock_slot(&self.embed_lock.0);
            if !matches!(slot.state, ModelLoadState::Available | ModelLoadState::Loading) {
                return slot;
            }
        }
    }

    pub fn embed_query(&self, query: &str) -> (Row512, bool, f64) {
        let started = Instant::now();
        let mut slot = self.lock_embed_for_inference();
        let space = if slot.state == ModelLoadState::Loaded { EMBED_SPACE } else { LEXICAL_SPACE };
        if let Some(index) = slot.query_cache.iter().position(|((cached_space, cached_query), _)| {
            *cached_space == space && cached_query == query
        }) {
            let entry = slot.query_cache.remove(index).expect("cache index is valid");
            let row = entry.1.clone();
            slot.query_cache.push_back(entry);
            return (row, true, elapsed_ms(started));
        }

        let row = slot.loaded.as_mut()
            .and_then(|model| embed_text(model, &format!("{QUERY_PREFIX}{query}")))
            .unwrap_or_else(|| lexical_hash_embed_512(query));
        if slot.query_cache.len() == CACHE_LIMIT {
            slot.query_cache.pop_front();
        }
        slot.query_cache.push_back(((space, query.to_owned()), row.clone()));
        (row, false, elapsed_ms(started))
    }

    pub fn embed_passage(&self, text: &str) -> Row512 {
        self.lock_embed_for_inference().loaded.as_mut()
            .and_then(|model| embed_text(model, text))
            .unwrap_or_else(|| lexical_hash_embed_512(text))
    }

    pub fn embed_passages_batch(&self, texts: &[&str]) -> Vec<Row512> {
        let mut slot = self.lock_embed_for_inference();
        texts.iter().map(|&text| {
            slot.loaded.as_mut()
                .and_then(|model| embed_text(model, text))
                .unwrap_or_else(|| lexical_hash_embed_512(text))
        }).collect()
    }

    fn ensure_rerank_loaded(&self) -> bool {
        let (lock, cvar) = &*self.rerank_lock;
        let mut slot = cvar
            .wait_while(lock_slot(lock), |slot| slot.state == ModelLoadState::Loading)
            .unwrap_or_else(|error| error.into_inner());
        match slot.state {
            ModelLoadState::Loaded => {
                slot.last_used = Some(Instant::now());
                return true;
            }
            ModelLoadState::Available => {}
            _ => return false,
        }

        slot.state = ModelLoadState::Loading;
        self.publish(|info| info.rerank_state = slot.state);
        let generation = slot.generation;
        let extra_dirs = slot.extra_ort_dirs.clone();
        let onnx_path = slot.onnx_path.clone();
        let tokenizer_path = slot.tokenizer_path.clone();
        drop(slot);

        let loaded = load_model(&extra_dirs, onnx_path.as_deref(), tokenizer_path.as_deref());

        let mut slot = lock_slot(lock);
        if slot.generation != generation {
            self.publish(|_| {});
            return false;
        }
        let ready = loaded.is_some();
        slot.state = if ready { ModelLoadState::Loaded } else { ModelLoadState::Failed };
        slot.loaded = loaded;
        slot.last_used = ready.then(Instant::now);
        self.publish(|info| info.rerank_state = slot.state);
        cvar.notify_all();
        ready
    }

    pub fn prewarm_reranker(&self) -> bool {
        self.ensure_rerank_loaded()
    }

    pub fn rerank(&self, query: &str, docs: &[&str]) -> Option<(Vec<f64>, f64)> {
        if docs.is_empty() {
            return Some((Vec::new(), 0.0));
        }
        let started = Instant::now();
        if !self.ensure_rerank_loaded() {
            return None;
        }
        let mut slot = lock_slot(&self.rerank_lock.0);
        let (session, tokenizer) = slot.loaded.as_mut()?;
        let result = rerank_docs(session, tokenizer, query, docs);
        slot.last_used = Some(Instant::now());
        Some((result?, elapsed_ms(started)))
    }

    pub fn release_idle_reranker(&self) -> bool {
        let (_, adv) = crate::settings::current_settings();
        let idle = Duration::from_secs(adv.reranker_idle_release_secs);
        let mut slot = match self.rerank_lock.0.try_lock() {
            Ok(slot) => slot,
            Err(TryLockError::Poisoned(error)) => error.into_inner(),
            Err(TryLockError::WouldBlock) => return false,
        };
        if slot.state != ModelLoadState::Loaded || !slot.last_used.is_some_and(|last| last.elapsed() >= idle) {
            return false;
        }
        let old = slot.loaded.take();
        slot.last_used = None;
        slot.state = ModelLoadState::Available;
        self.publish(|info| info.rerank_state = slot.state);
        drop(slot);
        drop(old);
        true
    }
}

fn elapsed_ms(started: Instant) -> f64 {
    started.elapsed().as_secs_f64() * 1_000.0
}

fn embed_text((session, tokenizer): &mut (ModelSession, HfTokenizer), text: &str) -> Option<Row512> {
    let encoding = tokenizer.encode_single(text, 512);
    let outputs = session.run([1, encoding.0.len()], encoding)?;
    if outputs.len() == 0 {
        return None;
    }
    let (shape, values) = outputs[0].try_extract_tensor::<f32>().ok()?;
    match &**shape {
        [1, seq, dim] if *seq > 0 && *dim >= EMBED_DIM as i64 => {}
        [1, dim] if *dim >= EMBED_DIM as i64 => {}
        _ => return None,
    }
    let mut row = Row512(values.get(..EMBED_DIM)?.try_into().ok()?);
    row.l2_normalize_in_place();
    Some(row)
}

fn pad_len_ceil8(raw_len: usize) -> usize {
    ((raw_len + 7) & !7).clamp(8, RERANK_MAX_LEN)
}

fn rerank_docs(
    session: &mut ModelSession,
    tokenizer: &HfTokenizer,
    query: &str,
    docs: &[&str],
) -> Option<Vec<f64>> {
    let started = Instant::now();
    // Pre-tokenize shared query ONCE outside the candidate loop.
    let query_tokens = tokenizer.tokenize_query_for_pair(query, RERANK_MAX_LEN);
    let mut encodings: Vec<(usize, Encoding)> = docs.iter().enumerate()
        .map(|(index, doc)| {
            (index, tokenizer.encode_pair_with_query_tokens(&query_tokens, doc, RERANK_MAX_LEN))
        })
        .collect();
    encodings.sort_unstable_by_key(|(_, encoding)| encoding.0.len());

    // Adaptive length-split micro-batching (max 8 per batch): avoid letting 1 long outlier doc
    // force 2-6 short docs to pay >2x wasted padding work.
    let mut batches: Vec<&[(usize, Encoding)]> = Vec::new();
    let mut start = 0usize;
    while start < encodings.len() {
        let mut end = start + 1;
        let mut cur_pad = pad_len_ceil8(encodings[start].1.0.len());
        while end < encodings.len() && (end - start) < 8 {
            let next_pad = pad_len_ceil8(encodings[end].1.0.len());
            if (end - start) >= 2 && next_pad >= 64 && next_pad > cur_pad.saturating_mul(2) {
                break;
            }
            cur_pad = cur_pad.max(next_pad);
            end += 1;
        }
        batches.push(&encodings[start..end]);
        start = end;
    }

    let mut scores = vec![0.0; docs.len()];
    let batch_count = batches.len();
    for batch in batches {
        let raw_max = batch.iter().map(|(_, encoding)| encoding.0.len()).max().unwrap_or(1);
        let pad_len = pad_len_ceil8(raw_max);
        let capacity = batch.len() * pad_len;
        let mut ids = Vec::with_capacity(capacity);
        let mut mask = Vec::with_capacity(capacity);
        let mut types = Vec::with_capacity(capacity);
        for (row, (_, (row_ids, row_mask, row_types))) in batch.iter().enumerate() {
            let end = (row + 1) * pad_len;
            ids.extend_from_slice(row_ids);
            ids.resize(end, tokenizer.pad);
            mask.extend_from_slice(row_mask);
            mask.resize(end, 0);
            types.extend_from_slice(row_types);
            types.resize(end, 0);
        }

        let outputs = session.run([batch.len(), pad_len], (ids, mask, types))?;
        if outputs.len() == 0 {
            return None;
        }
        let (shape, values) = outputs[0].try_extract_tensor::<f32>().ok()?;
        let rows = batch.len() as i64;
        let columns = match &**shape {
            [n] | [n, 1] if *n == rows => 1,
            [n, 2] if *n == rows => 2,
            _ => return None,
        };
        if values.len() != batch.len() * columns {
            return None;
        }
        for ((index, _), logits) in batch.iter().zip(values.chunks_exact(columns)) {
            let logit = if columns == 2 {
                f64::from(logits[1]) - f64::from(logits[0])
            } else {
                f64::from(logits[0])
            };
            scores[*index] = stable_sigmoid(logit);
        }
    }
    crate::settings::log_verbose(
        "ONNX_SPAN",
        &format!(
            "rerank_docs={:.1}ms docs={} batches={}",
            elapsed_ms(started),
            docs.len(),
            batch_count
        ),
    );
    Some(scores)
}

fn stable_sigmoid(x: f64) -> f64 {
    if x >= 0.0 {
        1.0 / (1.0 + (-x).exp())
    } else {
        let e = x.exp();
        e / (1.0 + e)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn p1a_runtime_info_is_lock_free_and_configure_does_not_load_models() {
        let models = OnnxRagModels::new(Vec::new());
        models.configure_models(None, None);
        let info = {
            let embed = lock_slot(&models.embed_lock.0);
            let rerank = lock_slot(&models.rerank_lock.0);
            let (tx, rx) = std::sync::mpsc::channel();
            let read_models = models.clone();
            let reader = std::thread::spawn(move || tx.send(read_models.runtime_info()));
            let info = rx.recv_timeout(Duration::from_secs(2));
            drop((embed, rerank));
            reader.join().unwrap().unwrap();
            info.expect("snapshot reader should complete while both model slots are locked")
        };
        assert_eq!(info.embed_state, ModelLoadState::Unavailable);
        assert_eq!(info.rerank_state, ModelLoadState::Unavailable);
        assert_eq!(info.embed_space, LEXICAL_SPACE);
        assert!(!info.embed_ready);
        assert!(!info.rerank_ready);

        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("config.json"), "{}").unwrap();
        fs::write(dir.path().join("tokenizer.json"), "invalid tokenizer").unwrap();
        fs::write(dir.path().join("model.onnx"), "invalid ONNX model").unwrap();
        let path = Some(dir.path().to_path_buf());
        models.configure_models(path.clone(), path);
        let configured = models.runtime_info();
        assert!(configured.generation > info.generation);
        assert_eq!(configured.embed_state, ModelLoadState::Available);
        assert_eq!(configured.rerank_state, ModelLoadState::Available);
        assert_eq!(configured.embed_space, EMBED_SPACE);
        assert!(!configured.embed_ready);
        assert!(lock_slot(&models.embed_lock.0).loaded.is_none());
        assert!(lock_slot(&models.rerank_lock.0).loaded.is_none());
    }

    #[test]
    fn fallback_embedding_uses_lexical_space_and_lru_cache() {
        let models = OnnxRagModels::new(Vec::new());
        assert_eq!(models.embed_space(), LEXICAL_SPACE);
        assert!(!models.is_embed_onnx_ready());
        let (row, hit, _) = models.embed_query("retained");
        assert_eq!(row.0, lexical_hash_embed_512("retained").0);
        assert!(!hit);
        for index in 1..CACHE_LIMIT {
            assert!(!models.embed_query(&format!("query {index}")).1);
        }

        assert!(models.embed_query("retained").1);
        assert!(!models.embed_query("new query").1);
        assert!(models.embed_query("retained").1);
        assert!(!models.embed_query("query 1").1);
    }

    #[test]
    fn stable_sigmoid_handles_extreme_logits() {
        assert_eq!(stable_sigmoid(-1_000.0), 0.0);
        assert_eq!(stable_sigmoid(0.0), 0.5);
        assert_eq!(stable_sigmoid(1_000.0), 1.0);
        assert!(stable_sigmoid(-10.0) > 0.0);
        assert!(stable_sigmoid(10.0) < 1.0);
    }

    #[test]
    fn hf_tokenizer_parses_minimal_wordpiece_json_and_encodes_pair() {
        let tokenizer = HfTokenizer::from_json(&serde_json::json!({
            "model": {
                "type": "WordPiece",
                "vocab": {
                    "[PAD]": 0, "[UNK]": 1, "[CLS]": 2, "[SEP]": 3,
                    "hello": 4, "world": 5, "##s": 6
                }
            }
        })).expect("valid WordPiece tokenizer");

        assert_eq!(
            tokenizer.encode_pair("HELLO", "worlds missing", 7),
            (vec![2, 4, 3, 5, 6, 1, 3], vec![1; 7], vec![0, 0, 0, 1, 1, 1, 1]),
        );
    }

    #[test]
    fn p2_encode_pair_pretokenized_matches_encode_pair() {
        let tokenizer = HfTokenizer::from_json(&serde_json::json!({
            "model": {
                "type": "Unigram",
                "unk_id": 0,
                "vocab": [
                    ["<unk>", 0.0], ["<s>", 0.0], ["</s>", 0.0], ["<pad>", 0.0],
                    ["\u{2581}群", -1.0], ["晖", -1.0], ["\u{2581}NAS", -1.0],
                    ["\u{2581}192", -1.0], [".168", -1.0], ["\u{2581}IP", -1.0]
                ]
            },
            "pre_tokenizer": { "type": "Metaspace", "replacement": "\u{2581}", "add_prefix_space": true }
        }))
        .expect("valid Unigram tokenizer");

        let q = "群晖 NAS IP";
        let q_toks = tokenizer.tokenize_query_for_pair(q, 16);
        for doc in ["群晖 NAS 192.168", "192.168 NAS 群晖 群晖 群晖 群晖 群晖"] {
            assert_eq!(
                tokenizer.encode_pair(q, doc, 16),
                tokenizer.encode_pair_with_query_tokens(&q_toks, doc, 16)
            );
        }
    }

    #[test]
    fn p2_tokenizer_binary_cache_roundtrip_matches_json_exactly() {
        let dir = tempfile::TempDir::new().unwrap();
        let tok_path = dir.path().join("tokenizer.json");
        let json_str = serde_json::json!({
            "model": {
                "type": "Unigram",
                "unk_id": 0,
                "vocab": [
                    ["<unk>", 0.0], ["<s>", 0.0], ["</s>", 0.0], ["<pad>", 0.0],
                    ["\u{2581}hello", -1.1], ["\u{2581}世界", -1.2], ["\u{2581}Rust", -1.3]
                ]
            },
            "pre_tokenizer": { "type": "Metaspace", "replacement": "\u{2581}", "add_prefix_space": true }
        })
        .to_string();
        fs::write(&tok_path, &json_str).unwrap();

        let from_json = HfTokenizer::from_file(&tok_path).unwrap();
        let cache_path = tok_path.with_extension("am_cache.bin");
        assert!(cache_path.is_file());

        // Second load hits binary cache and produces identical encodings
        let from_cache = HfTokenizer::from_file(&tok_path).unwrap();
        for (q, d) in [("hello 世界", "Rust hello 世界"), ("世界", "hello hello Rust Rust")] {
            assert_eq!(from_json.encode_single(q, 12), from_cache.encode_single(q, 12));
            assert_eq!(from_json.encode_pair(q, d, 10), from_cache.encode_pair(q, d, 10));
        }

        // Corrupt cache -> automatically falls back to JSON & repairs cache
        fs::write(&cache_path, b"CORRUPTED_BYTES").unwrap();
        let repaired = HfTokenizer::from_file(&tok_path).unwrap();
        assert_eq!(from_json.encode_single("hello 世界", 12), repaired.encode_single("hello 世界", 12));
    }
}

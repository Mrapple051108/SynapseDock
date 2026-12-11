use std::collections::{HashMap, HashSet};
use std::net::IpAddr;
use std::ops::Range;
use std::sync::OnceLock;

use regex::Regex;
use sha2::{Digest, Sha256};

use super::simd::{EMBED_DIM, Row512};
use super::types::LibraryType;

#[derive(Debug, Clone, PartialEq)]
pub struct QueryToken {
    pub term: String,
    pub weight: f32,
    pub is_structured: bool,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct QueryTokens {
    pub tokens: Vec<QueryToken>,
    pub target_keys: Vec<String>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum KeyKind {
    Path,
    File,
    Ip,
    Fact,
    Env,
    Flag,
}

struct Key<'a> {
    raw: &'a str,
    span: Range<usize>,
    kind: KeyKind,
}

impl Key<'_> {
    fn term(&self) -> String {
        match self.kind {
            KeyKind::Path if is_windows_path(self.raw) => self.raw.to_lowercase(),
            KeyKind::Path => match self.raw.split_once(':') {
                Some((host, path)) if !host.contains('/') => {
                    let path = if is_windows_path(path) {
                        path.to_lowercase()
                    } else {
                        path.to_owned()
                    };
                    format!("{}:{path}", host.to_ascii_lowercase())
                }
                _ => self.raw.to_owned(),
            },
            KeyKind::Env if self.raw.starts_with('%') => self.raw.to_ascii_lowercase(),
            KeyKind::File => self.raw.to_ascii_lowercase(),
            _ => self.raw.to_owned(),
        }
    }

    fn is_target(&self) -> bool {
        matches!(self.kind, KeyKind::Path | KeyKind::File | KeyKind::Ip | KeyKind::Fact)
    }
}

fn is_windows_path(path: &str) -> bool {
    match path.as_bytes() {
        [b'\\', b'\\', ..] => true,
        [drive, b':', b'/' | b'\\', ..] => drive.is_ascii_alphabetic(),
        _ => false,
    }
}

fn key_pattern() -> &'static Regex {
    static PATTERN: OnceLock<Regex> = OnceLock::new();
    PATTERN.get_or_init(|| {
        let windows = r"(?:[A-Za-z]:[/\\]|\\\\[^/\\\s`'\x22]+[/\\])";
        let posix = r"(?:~/|/)";
        let host = r"(?:[A-Za-z0-9_.-]+@)?[A-Za-z0-9_.-]+:";
        let path = format!(r"(?:{windows}|{host}(?:{windows}|{posix})|{posix})");
        let component = r"[\p{L}\p{M}\p{N}._~@+%$=/\\-]";
        Regex::new(&format!(
            r#"(?x)
            `(?P<backtick>{path}[^`\r\n]*)` |
            "(?P<double>{path}[^"\r\n]*)" |
            '(?P<single>{path}[^'\r\n]*)' |
            (?P<path>{path}{component}+{component}*) |
            (?P<root>[A-Za-z]:[/\\]) |
            (?P<flag>--[A-Za-z0-9][A-Za-z0-9_-]*) |
            (?P<env>\$\{{[A-Za-z_][A-Za-z0-9_]*\}}|\$[A-Za-z_][A-Za-z0-9_]*|%[A-Za-z_][A-Za-z0-9_]*%) |
            (?P<ipv4>[0-9]+(?:\.[0-9]+){{3}}(?:/[0-9]+)?) |
            (?P<bracketed>\[[0-9A-Fa-f:.]*:[0-9A-Fa-f:.]*\](?:/[0-9]+)?) |
            (?P<colon>[A-Za-z0-9_.-]*:[A-Za-z0-9_.:-]+(?:/[0-9]+)?) |
            (?P<file>[A-Za-z0-9][A-Za-z0-9_.-]*\.(?:rs|py|js|ts|tsx|jsx|cpp|hpp|c|h|qml|frag|vert|qsb|ps1|sh|bat|cmd|yml|yaml|toml|json|md|txt|sql|sqlite|db|dll|exe|so|dylib|onnx|ini|conf|cfg|env|xml|html|css|cmake))
            "#
        ))
        .expect("valid structured tokenizer pattern")
    })
}

fn is_ip(value: &str) -> bool {
    let (address, prefix) = value
        .split_once('/')
        .map_or((value, None), |(address, prefix)| (address, Some(prefix)));
    let address = address
        .strip_prefix('[')
        .and_then(|value| value.strip_suffix(']'))
        .unwrap_or(address);
    let Ok(address) = address.parse::<IpAddr>() else {
        return false;
    };
    let max_prefix = if address.is_ipv4() { 32 } else { 128 };
    prefix.is_none_or(|prefix| prefix.parse::<u8>().is_ok_and(|bits| bits <= max_prefix))
}

fn is_fact_key(value: &str) -> bool {
    let mut parts = value.split(':');
    parts.next().is_some_and(|namespace| {
        namespace.starts_with(|c: char| c.is_ascii_alphabetic())
    }) && parts.all(|part| !part.is_empty())
        && !value.contains('/')
}

fn is_word_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}

fn structured_keys(text: &str) -> impl Iterator<Item = Key<'_>> {
    key_pattern().captures_iter(text).filter_map(|parts| {
        let whole = parts.get(0)?;
        let before = text[..whole.start()].chars().next_back();
        let after = text[whole.end()..].chars().next();
        if let Some(path) = parts
            .name("backtick")
            .or_else(|| parts.name("double"))
            .or_else(|| parts.name("single"))
        {
            return Some(Key {
                raw: path.as_str(),
                span: whole.range(),
                kind: KeyKind::Path,
            });
        }
        if before.is_some_and(|c| is_word_char(c) || matches!(c, '/' | '\\' | ':' | '-'))
            || after.is_some_and(is_word_char)
        {
            return None;
        }

        let candidate = whole.as_str();
        let (raw, kind) = if parts.name("path").is_some() || parts.name("root").is_some() {
            (candidate.trim_end_matches('.'), KeyKind::Path)
        } else if parts.name("flag").is_some() {
            (candidate, KeyKind::Flag)
        } else if parts.name("env").is_some() {
            (candidate, KeyKind::Env)
        } else if parts.name("file").is_some() {
            (candidate, KeyKind::File)
        } else {
            let candidate = candidate.trim_end_matches('.');
            if (parts.name("ipv4").is_some()
                && (before == Some('.') || text[whole.end()..].starts_with(|c: char| c == '.')
                    && text[whole.end() + 1..].starts_with(|c: char| c.is_ascii_digit())))
                || after == Some('/')
            {
                return None;
            }
            if is_ip(candidate) {
                (candidate, KeyKind::Ip)
            } else if parts.name("colon").is_some() && is_fact_key(candidate) {
                (candidate, KeyKind::Fact)
            } else {
                return None;
            }
        };
        Some(Key {
            raw,
            span: whole.start()..whole.start() + raw.len(),
            kind,
        })
    })
}

fn lexical_runs(text: &str) -> impl Iterator<Item = (&str, bool)> {
    static PATTERN: OnceLock<Regex> = OnceLock::new();
    PATTERN
        .get_or_init(|| {
            Regex::new(r"(?P<cjk>[\p{Han}\p{Hiragana}\p{Katakana}\p{Hangul}]+)|[\p{Latin}\p{Nd}_]+")
                .expect("valid lexical tokenizer pattern")
        })
        .captures_iter(text)
        .map(|parts| (parts.get(0).unwrap().as_str(), parts.name("cjk").is_some()))
}

fn cjk_ngrams(run: &str, mut emit: impl FnMut(&str, bool)) {
    let mut previous = None;
    for (start, c) in run.char_indices() {
        let end = start + c.len_utf8();
        emit(&run[start..end], true);
        if let Some(previous) = previous {
            emit(&run[previous..end], false);
        }
        previous = Some(start);
    }
}

fn latin_stop(word: &str) -> bool {
    matches!(
        word,
        "a" | "an" | "and" | "are" | "as" | "at" | "be" | "by" | "for" | "from" | "in"
            | "is" | "it" | "of" | "on" | "or" | "that" | "the" | "this" | "to" | "was" | "with"
    )
}

fn latin_query_noise(word: &str) -> bool {
    matches!(
        word,
        "about" | "any" | "can" | "could" | "do" | "does" | "find" | "give" | "how" | "i"
            | "know" | "look" | "me" | "my" | "please" | "show" | "tell" | "there" | "want"
            | "what" | "when" | "where" | "which" | "who" | "why" | "would" | "you" | "your"
    )
}

fn cjk_stop(word: &str) -> bool {
    matches!(
        word,
        "的" | "了" | "吗" | "呢" | "啊" | "呀" | "吧" | "是" | "和" | "与" | "及" | "或" | "之"
            | "着" | "在" | "为" | "中" | "对" | "将" | "把" | "被" | "有" | "也" | "都" | "就"
            | "于" | "以" | "等" | "这" | "那" | "个" | "一" | "到" | "上" | "下"
    )
}

fn cjk_query_noise() -> &'static Regex {
    static PATTERN: OnceLock<Regex> = OnceLock::new();
    PATTERN.get_or_init(|| {
        Regex::new(concat!(
            "能不能帮我|可以帮我|能告诉我|请问一下|请帮我|帮我查找|帮我查一下|帮我找一下|",
            "帮我看看|我想知道|你知道|告诉我|请告诉我|有没有|如何|怎么|怎样|什么|哪个|哪些|",
            "在哪里|在哪儿|在哪|哪里|哪儿|能不能|可不可以|是否|请问|帮我|一下|谢谢|[吗呢啊呀吧]"
        ))
        .expect("valid query template pattern")
    })
}

fn emit_latin(word: &str, query: bool, emit: &mut impl FnMut(String, f32)) {
    let word = word.trim_matches('_');
    let lower = word.to_lowercase();
    if word.is_empty() || latin_stop(&lower) || (query && latin_query_noise(&lower)) {
        return;
    }

    let mut subwords = Vec::new();
    for segment in word.split('_').filter(|segment| !segment.is_empty()) {
        let mut start = 0;
        let mut previous: Option<char> = None;
        let mut chars = segment.char_indices().peekable();
        while let Some((offset, c)) = chars.next() {
            if c.is_uppercase()
                && previous.is_some_and(|p| {
                    p.is_lowercase()
                        || p.is_numeric()
                        || (p.is_uppercase() && chars.peek().is_some_and(|&(_, n)| n.is_lowercase()))
                })
            {
                subwords.push(&segment[start..offset]);
                start = offset;
            }
            previous = Some(c);
        }
        subwords.push(&segment[start..]);
    }
    if subwords.len() > 1 {
        if word != lower {
            emit(word.to_owned(), 1.0);
        }
        for part in subwords {
            let part = part.to_lowercase();
            if !(latin_stop(&part) || query && latin_query_noise(&part)) {
                emit(part, 1.0);
            }
        }
    }
    emit(lower, 1.0);
}

fn emit_lexical(text: &str, query: bool, mut emit: impl FnMut(String, f32)) {
    for (run, cjk) in lexical_runs(text) {
        if cjk {
            let mut emit_run = |run| {
                cjk_ngrams(run, |gram, single| {
                    if !single || !cjk_stop(gram) {
                        emit(gram.to_owned(), if single { 0.25 } else { 1.0 });
                    }
                });
            };
            if query {
                for piece in cjk_query_noise().split(run) {
                    emit_run(piece);
                }
            } else {
                emit_run(run);
            }
        } else {
            emit_latin(run, query, &mut emit);
        }
    }
}

fn emit_terms(
    text: &str,
    lib_type: LibraryType,
    query: bool,
    mut emit: impl FnMut(String, f32, bool),
    mut target: impl FnMut(String),
) {
    let mut end = 0;
    for key in structured_keys(text) {
        emit_lexical(&text[end..key.span.start], query, |term, weight| {
            emit(term, weight, false);
        });
        let term = key.term();
        if key.is_target() {
            target(term.clone());
        }
        if !query && lib_type == LibraryType::Tips && key.kind == KeyKind::Path {
            let path = term.split_once(':').map_or(term.as_str(), |(prefix, rest)| {
                if prefix.len() == 1 { term.as_str() } else { rest }
            });
            let mut segments = path.rsplit(['/', '\\']).filter(|part| !part.is_empty());
            if let Some(name) = segments.next() {
                emit(name.to_owned(), 1.0, false);
                if let Some((stem, extension)) = name.rsplit_once('.') {
                    if !stem.is_empty() && !extension.is_empty() {
                        emit(extension.to_owned(), 1.0, false);
                        emit(format!(".{extension}"), 1.0, false);
                    }
                }
            }
            for segment in segments {
                emit(segment.to_owned(), 1.0, false);
            }
        }
        if !query {
            emit_lexical(&term, false, |word, weight| emit(word, weight, false));
        }
        emit(term, 4.0, true);
        end = key.span.end;
    }
    emit_lexical(&text[end..], query, |term, weight| emit(term, weight, false));
}

pub fn tokenize_for_index(
    text: &str,
    lib_type: LibraryType,
    entities: &[String],
    tags: &[String],
    fact_key: &str,
    subject: &str,
) -> Vec<String> {
    let mut terms = Vec::new();
    for field in [text, fact_key, subject]
        .into_iter()
        .chain(entities.iter().map(String::as_str))
        .chain(tags.iter().map(String::as_str))
    {
        emit_terms(field, lib_type, false, |term, _, _| terms.push(term), |_| {});
    }
    terms
}

pub fn tokenize_query(query: &str, lib_type: LibraryType) -> QueryTokens {
    let mut result = QueryTokens::default();
    let mut positions: HashMap<String, usize> = HashMap::new();
    let mut seen_keys = HashSet::new();
    emit_terms(
        query,
        lib_type,
        true,
        |term, weight, is_structured| {
            if let Some(&position) = positions.get(&term) {
                let existing = &mut result.tokens[position];
                if weight > existing.weight {
                    existing.weight = weight;
                    existing.is_structured = is_structured;
                }
            } else {
                positions.insert(term.clone(), result.tokens.len());
                result.tokens.push(QueryToken { term, weight, is_structured });
            }
        },
        |term| {
            if seen_keys.insert(term.clone()) {
                result.target_keys.push(term);
            }
        },
    );
    result
}

pub fn extract_target_keys(query: &str) -> Vec<String> {
    let mut seen = HashSet::new();
    structured_keys(query)
        .filter(Key::is_target)
        .map(|key| key.term())
        .filter(|term| seen.insert(term.clone()))
        .collect()
}

fn note_cues() -> &'static Regex {
    static PATTERN: OnceLock<Regex> = OnceLock::new();
    PATTERN.get_or_init(|| {
        Regex::new(concat!(
            r"不再|不要|不想|不能|不喜欢|不爱|不吃|不喝|不用|不愿|不接受|不建议|没再|从不|别再|讨厌|拒绝|禁止|",
            r"改为|改用|改成|换成|换用|以前|过去|曾经|现在|如今|目前|后来|以后|从此|平时|白天|早上|中午|下午|晚上|夜间|周末|",
            r"出差|旅行时|工作时|下班后|睡前|饭后|仅限|只在|只有|如果|除非|除了|否则|条件|但是|不过|然而|即使|虽然|却|但|偏好|更喜欢|宁愿|",
            r"(?i:\b(?:not|never|no longer|avoid|dislike|hate|instead|rather|prefer(?:s|red)?|",
            r"unless|except|if|only when|only during|used to|previously|formerly|now|anymore|no more|",
            r"since|until|when|while|during|at night|in the evening|but|however|although|",
            r"(?:do|does|did|can|could|would|should|will|is|are|was|were|have|has|had)n['’]t)\b)|",
            r"(?-u:\b)[0-9]{4}[-/][0-9]{1,2}(?:[-/][0-9]{1,2})?|[0-9]{4}年"
        ))
        .expect("valid notes cue pattern")
    })
}

pub fn has_negation_or_shift(text: &str) -> bool {
    note_cues().is_match(text)
}

fn degree_cues() -> &'static Regex {
    static PATTERN: OnceLock<Regex> = OnceLock::new();
    PATTERN.get_or_init(|| {
        Regex::new(r"非常|特别|尤其|有点|稍微|尽量|偶尔|通常|总是|(?i:\b(?:very|especially|slightly|usually|rarely|always)\b)")
            .expect("valid notes degree pattern")
    })
}


fn split_clauses_preserving_spans(text: &str, protected: &[Range<usize>]) -> Vec<(usize, usize)> {
    let mut clauses = Vec::new();
    let mut start = 0usize;
    for (idx, ch) in text.char_indices() {
        let is_sep = matches!(ch, '。' | '！' | '？' | '；' | '\n' | '，' | '、' | ';' | '!' | '?' | ',');
        if !is_sep {
            continue;
        }
        let in_protected = protected.iter().any(|r| idx >= r.start && idx < r.end);
        if in_protected {
            continue;
        }
        let end = idx + ch.len_utf8();
        if end > start {
            clauses.push((start, end));
        }
        start = end;
    }
    if start < text.len() {
        clauses.push((start, text.len()));
    }
    clauses
}

fn truncate_chars_safe(text: &str, max_chars: usize, protected: &[Range<usize>]) -> String {
    if text.chars().count() <= max_chars {
        return text.to_string();
    }
    let mut cut_byte = text.len();
    for (i, (b, _)) in text.char_indices().enumerate() {
        if i == max_chars {
            cut_byte = b;
            break;
        }
    }
    // Never cut inside a protected structured span (path/IP/flag) if extending slightly keeps it intact
    for r in protected {
        if cut_byte > r.start && cut_byte < r.end {
            if r.end <= text.len() && text[..r.end].chars().count() <= max_chars + 48 {
                cut_byte = r.end;
            } else if r.start > 0 {
                cut_byte = r.start;
            }
            break;
        }
    }
    let trimmed = text[..cut_byte].trim_end();
    if trimmed.is_empty() {
        text.chars().take(max_chars).collect()
    } else if cut_byte < text.len() {
        format!("{trimmed}…")
    } else {
        trimmed.to_string()
    }
}

pub fn condense_for_rerank(
    content: &str,
    query: &str,
    lib_type: LibraryType,
    subject: &str,
    max_chars: usize,
) -> String {
    let trimmed = content.trim();
    if trimmed.is_empty() {
        return subject.trim().to_string();
    }
    let budget = max_chars.max(96);
    if trimmed.chars().count() <= 96 || trimmed.chars().count() <= budget {
        return trimmed.to_string();
    }

    let q_terms: HashSet<String> = tokenize_query(query, lib_type)
        .tokens
        .into_iter()
        .map(|t| t.term)
        .collect();
    let protected: Vec<Range<usize>> = structured_keys(trimmed).map(|k| k.span).collect();
    let clauses = split_clauses_preserving_spans(trimmed, &protected);

    let mut selected_indices: Vec<usize> = Vec::new();
    for (ci, &(cs, ce)) in clauses.iter().enumerate() {
        let slice = trimmed[cs..ce].trim();
        if slice.is_empty() {
            continue;
        }
        let c_terms = tokenize_for_index(slice, lib_type, &[], &[], "", "");
        let hits = c_terms.iter().filter(|t| q_terms.contains(*t)).count();
        let has_struct = protected.iter().any(|r| r.start < ce && r.end > cs);
        let keep = match lib_type {
            LibraryType::Tips => {
                ci == 0 || hits >= 1 || has_struct || slice.contains("->") || slice.contains("→")
            }
            LibraryType::Notes => {
                ci == 0
                    || hits >= 2
                    || (hits >= 1 && (has_negation_or_shift(slice) || degree_cues().is_match(slice)))
                    || has_negation_or_shift(slice)
            }
        };
        if keep {
            selected_indices.push(ci);
        }
    }

    let mut out = String::new();
    if !subject.trim().is_empty() && !trimmed.starts_with(subject.trim()) {
        out.push_str(subject.trim());
        out.push_str(": ");
    }

    for ci in selected_indices {
        let (cs, ce) = clauses[ci];
        let piece = trimmed[cs..ce].trim();
        if piece.is_empty() {
            continue;
        }
        if !out.is_empty() && out.chars().count() + piece.chars().count() > budget {
            if out.chars().count() < budget / 2 {
                let rem = budget.saturating_sub(out.chars().count());
                out.push_str(&truncate_chars_safe(piece, rem, &[]));
            }
            break;
        }
        out.push_str(piece);
    }

    let final_out = out.trim();
    if final_out.is_empty() {
        truncate_chars_safe(trimmed, budget, &protected)
    } else {
        final_out.to_string()
    }
}

pub fn canonical_content_hash(lib_id: &str, scope: &str, subject: &str, content: &str) -> String {
    let normalize_ws = |s: &str| -> String {
        s.split_whitespace().collect::<Vec<_>>().join(" ")
    };
    let mut hasher = Sha256::new();
    hasher.update(lib_id.trim().as_bytes());
    hasher.update(b"\x1f");
    hasher.update(scope.trim().as_bytes());
    hasher.update(b"\x1f");
    hasher.update(normalize_ws(subject).as_bytes());
    hasher.update(b"\x1f");
    hasher.update(normalize_ws(content).as_bytes());
    hex::encode(hasher.finalize())
}

#[inline]
fn fnv1a_32(bytes: &[u8]) -> u32 {
    let mut h: u32 = 2166136261;
    for &b in bytes {
        h ^= b as u32;
        h = h.wrapping_mul(16777619);
    }
    h
}

pub fn lexical_hash_embed_512(text: &str) -> Row512 {
    let mut vec = Row512([0.0; EMBED_DIM]);
    let lower = text.to_lowercase();
    let chars: Vec<char> = lower.chars().filter(|c| !c.is_whitespace()).collect();
    if chars.is_empty() {
        return vec;
    }

    // Unigrams + adjacent bigrams
    for i in 0..chars.len() {
        let mut buf = [0u8; 8];
        let s1 = chars[i].encode_utf8(&mut buf[..4]);
        let h1 = fnv1a_32(s1.as_bytes());
        let idx1 = (h1 as usize) % EMBED_DIM;
        let sign1 = if ((h1 >> 31) & 1) == 1 { -1.0 } else { 1.0 };
        vec.0[idx1] += sign1;

        if i + 1 < chars.len() {
            let mut bi = String::with_capacity(8);
            bi.push(chars[i]);
            bi.push(chars[i + 1]);
            let h2 = fnv1a_32(bi.as_bytes());
            let idx2 = (h2 as usize) % EMBED_DIM;
            let sign2 = if ((h2 >> 31) & 1) == 1 { -1.0 } else { 1.0 };
            vec.0[idx2] += sign2 * 1.25;
        }
    }

    // Also hash latin/identifier tokens for sharper exact-token signal
    for tok in tokenize_for_index(text, LibraryType::Tips, &[], &[], "", "") {
        let h = fnv1a_32(tok.as_bytes());
        let idx = (h as usize) % EMBED_DIM;
        let sign = if ((h >> 31) & 1) == 1 { -1.0 } else { 1.0 };
        vec.0[idx] += sign * 1.5;
    }

    vec.l2_normalize_in_place();
    vec
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rag::simd::dot512;

    #[test]
    fn tokenize_preserves_paths_ips_and_cjk_bigrams() {
        let text = r"主机 10.0.10.21 的项目路径 C:\Users\demo\SynapseDock 与 /opt/srv/AppConfig，支持 --dry-run 和 camelCase_name。";
        let terms = tokenize_for_index(text, LibraryType::Tips, &[], &[], "infra:ssh:node", "gpu-node");
        assert!(terms.iter().any(|t| t == "10.0.10.21"));
        assert!(terms.iter().any(|t| t == "/opt/srv/AppConfig"));
        assert!(terms.iter().any(|t| t.contains("c:\\users\\demo\\synapsedock")));
        assert!(terms.iter().any(|t| t == "--dry-run"));
        assert!(terms.iter().any(|t| t == "项目"));
        assert!(terms.iter().any(|t| t == "路径"));

        let qt = tokenize_query("192.168.0.126 /opt/srv/AppConfig 怎么连", LibraryType::Tips);
        assert!(qt.target_keys.iter().any(|k| k == "192.168.0.126"));
        assert!(qt.target_keys.iter().any(|k| k == "/opt/srv/AppConfig"));
        let ip_tok = qt.tokens.iter().find(|t| t.term == "192.168.0.126").unwrap();
        assert!((ip_tok.weight - 4.0).abs() < 1e-6);
    }

    #[test]
    fn negation_and_shift_detection_works() {
        assert!(has_negation_or_shift("用户以前喜欢美式咖啡，现在晚上改为喝无咖啡因茶"));
        assert!(has_negation_or_shift("Please avoid using Tailwind, prefer vanilla CSS instead."));
        assert!(!has_negation_or_shift("项目源码目录位于 workspace/crates/core"));
    }

    #[test]
    fn condense_preserves_paths_and_notes_shifts() {
        let tip = format!(
            "背景说明：{}核心路径是 /opt/srv/Agent_Manage/config.yaml，请使用 192.168.0.126 连接。{}",
            "这是一段很长的前置描述文本用来超过九十六个字符阈值以便触发缩句逻辑。".repeat(3),
            "尾部补充信息。".repeat(4)
        );
        let c_tip = condense_for_rerank(&tip, "192.168.0.126 路径", LibraryType::Tips, "ssh", 160);
        assert!(c_tip.contains("/opt/srv/Agent_Manage/config.yaml"));
        assert!(c_tip.contains("192.168.0.126"));

        let note = format!(
            "{}用户以前喜欢深色主题，但白天办公时改为使用浅色主题。{}",
            "日常记录背景说明。".repeat(8),
            "其他闲聊内容。".repeat(8)
        );
        let c_note = condense_for_rerank(&note, "主题偏好", LibraryType::Notes, "外观", 140);
        assert!(c_note.contains("改为"));
    }

    #[test]
    fn hash_and_lexical_embed_are_deterministic_and_normalized() {
        let h1 = canonical_content_hash("lib1", "global", "ssh", "path /Opt/A   foo");
        let h2 = canonical_content_hash("lib1", "global", "ssh", "path /Opt/A foo");
        let h3 = canonical_content_hash("lib1", "global", "ssh", "path /opt/a foo");
        assert_eq!(h1, h2);
        assert_ne!(h1, h3);

        let v1 = lexical_hash_embed_512("连接内网 192.168.0.126 SSH 主机");
        let v2 = lexical_hash_embed_512("连接内网 192.168.0.126 SSH 主机");
        let v3 = lexical_hash_embed_512("红烧肉做法冰糖炒糖色");
        assert!((dot512(&v1, &v2) - 1.0).abs() < 1e-4);
        assert!(dot512(&v1, &v3) < 0.5);
    }
}

use crate::config::{ActivePersonaState, AppConfig, DiscoveryRoots, InjectionMode, write_atomic};
use crate::error::{CoreError, Result};
use crate::persona::{PersonaCard, render_persona_markdown};
use crate::platform::{PlatformId, effective_prompt_path, ensure_write_supported};
use chrono::Local;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::fs;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Path, PathBuf};

const BEGIN_PREFIX: &str = "<!-- AGENT_MANAGE:PERSONA:BEGIN";
const END_MARKER: &str = "<!-- AGENT_MANAGE:PERSONA:END -->";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PromptSection {
    pub index: usize,
    pub level: usize,
    pub title: String,
    pub line_number: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AnchorOption {
    pub id: String,
    pub label: String,
    pub mode: InjectionMode,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BackupItem {
    pub id: String,
    pub kind: String,
    pub filename: String,
    pub path: String,
    pub created_at: String,
    pub reason: String,
    pub size_bytes: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeleteBackupsResult {
    pub deleted_ids: Vec<String>,
    pub missing_ids: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PromptDocumentInfo {
    pub platform: String,
    pub prompt_path: String,
    pub exists: bool,
    pub is_custom_path: bool,
    pub has_baseline: bool,
    pub active_persona: Option<ActivePersonaState>,
    pub injected_in_file: bool,
    pub sections: Vec<PromptSection>,
    pub anchors: Vec<AnchorOption>,
    pub preview_content: String,
    pub clean_lines: Vec<String>,
    pub current_insert_line: Option<usize>,
    pub current_persona_lines: Vec<String>,
    pub default_insert_line: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PersonaDiffPreview {
    pub persona_id: String,
    pub persona_name: String,
    pub anchor: String,
    pub insert_line: usize,
    pub before_lines: Vec<String>,
    pub before_highlight_start: Option<usize>,
    pub before_highlight_end: Option<usize>,
    pub before_marker_line: usize,
    pub after_lines: Vec<String>,
    pub after_highlight_start: usize,
    pub after_highlight_end: usize,
    pub after_marker_line: usize,
    pub changed: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct BackupMeta {
    pub reason: String,
    pub created_at: String,
    pub source_path: String,
}

pub fn get_prompt_info(
    roots: &DiscoveryRoots,
    config: &AppConfig,
    platform: PlatformId,
) -> Result<PromptDocumentInfo> {
    let path = effective_prompt_path(platform, roots, config);
    let is_custom_path = config
        .custom_prompt_paths
        .get(platform.as_str())
        .is_some_and(|s| !s.trim().is_empty());

    let exists = path.is_file();
    let raw = if exists {
        fs::read_to_string(&path)?
    } else {
        String::new()
    };

    let (clean_doc, persona_block, extracted_line) = extract_persona_block(&raw);
    let injected_in_file = persona_block.is_some();
    let sections = parse_markdown_headings(&clean_doc);
    let anchors = build_anchor_options(&sections);
    let clean_lines: Vec<String> = clean_doc.lines().map(|l| l.to_string()).collect();
    let current_persona_lines: Vec<String> = persona_block
        .map(|b| b.lines().map(|l| l.to_string()).collect())
        .unwrap_or_default();
    let active_persona = config.active_personas.get(platform.as_str()).cloned();
    let current_insert_line = if injected_in_file {
        active_persona
            .as_ref()
            .and_then(|ap| resolve_insert_line(&clean_doc, &ap.anchor).ok())
            .or(extracted_line)
    } else {
        None
    };

    Ok(PromptDocumentInfo {
        platform: platform.as_str().to_string(),
        prompt_path: path.to_string_lossy().to_string(),
        exists,
        is_custom_path,
        has_baseline: roots.baseline_file(platform).is_file(),
        active_persona,
        injected_in_file,
        sections,
        anchors,
        preview_content: raw,
        clean_lines,
        current_insert_line,
        current_persona_lines,
        default_insert_line: 0,
    })
}

pub fn set_custom_prompt_path(
    roots: &DiscoveryRoots,
    config: &mut AppConfig,
    platform: PlatformId,
    custom_path: Option<String>,
) -> Result<PromptDocumentInfo> {
    ensure_write_supported(platform)?;
    match custom_path {
        Some(p) if !p.trim().is_empty() => {
            let trimmed = p.trim().to_string();
            let path = PathBuf::from(&trimmed);
            if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
                if !ext.eq_ignore_ascii_case("md") && !ext.eq_ignore_ascii_case("markdown") {
                    return Err(CoreError::invalid_input(
                        "系统提示词目标文件必须是 Markdown (.md) 文件",
                    ));
                }
            }
            config
                .custom_prompt_paths
                .insert(platform.as_str().to_string(), trimmed);
        }
        _ => {
            config.custom_prompt_paths.remove(platform.as_str());
        }
    }
    config.save(roots)?;
    get_prompt_info(roots, config, platform)
}

pub fn ensure_baseline_backup(
    roots: &DiscoveryRoots,
    platform: PlatformId,
    prompt_path: &Path,
) -> Result<bool> {
    let baseline = roots.baseline_file(platform);
    if baseline.is_file() {
        return Ok(false);
    }
    if !prompt_path.is_file() {
        return Ok(false);
    }
    fs::create_dir_all(roots.backups_dir(platform))?;
    let content = fs::read(prompt_path)?;
    write_atomic(&baseline, &content)?;
    let meta = BackupMeta {
        reason: "original_baseline".to_string(),
        created_at: Local::now().to_rfc3339(),
        source_path: prompt_path.to_string_lossy().to_string(),
    };
    write_atomic(
        &roots.baseline_meta_file(platform),
        serde_json::to_string_pretty(&meta)?.as_bytes(),
    )?;
    Ok(true)
}

pub fn create_snapshot(
    roots: &DiscoveryRoots,
    config: &AppConfig,
    platform: PlatformId,
    reason: &str,
) -> Result<BackupItem> {
    let prompt_path = effective_prompt_path(platform, roots, config);
    if !prompt_path.is_file() {
        return Err(CoreError::not_found(format!(
            "系统提示词文件不存在，无法备份: {}",
            prompt_path.display()
        )));
    }
    ensure_baseline_backup(roots, platform, &prompt_path)?;

    let snapshots_dir = roots.snapshots_dir(platform);
    fs::create_dir_all(&snapshots_dir)?;

    let safe_reason: String = reason
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '_' || c == '-' {
                c
            } else {
                '_'
            }
        })
        .collect();
    let safe_reason = if safe_reason.is_empty() {
        "manual".to_string()
    } else {
        safe_reason
    };

    let stamp = Local::now().format("%Y%m%d_%H%M%S_%3f").to_string();
    let id = format!("{stamp}_{safe_reason}");
    let filename = format!("{id}.md");
    let snap_path = snapshots_dir.join(&filename);
    let content = fs::read(&prompt_path)?;
    write_atomic(&snap_path, &content)?;

    let meta = BackupMeta {
        reason: reason.to_string(),
        created_at: Local::now().to_rfc3339(),
        source_path: prompt_path.to_string_lossy().to_string(),
    };
    write_atomic(
        &snapshots_dir.join(format!("{id}.meta.json")),
        serde_json::to_string_pretty(&meta)?.as_bytes(),
    )?;

    Ok(BackupItem {
        id,
        kind: "snapshot".to_string(),
        filename,
        path: snap_path.to_string_lossy().to_string(),
        created_at: meta.created_at,
        reason: meta.reason,
        size_bytes: content.len() as u64,
    })
}

pub fn list_backups(roots: &DiscoveryRoots, platform: PlatformId) -> Result<Vec<BackupItem>> {
    let mut out = Vec::new();
    let baseline = roots.baseline_file(platform);
    if baseline.is_file() {
        let size_bytes = fs::metadata(&baseline)?.len();
        let meta = read_backup_meta(&roots.baseline_meta_file(platform));
        out.push(BackupItem {
            id: "baseline".to_string(),
            kind: "baseline".to_string(),
            filename: "baseline.md".to_string(),
            path: baseline.to_string_lossy().to_string(),
            created_at: meta
                .as_ref()
                .map(|m| m.created_at.clone())
                .unwrap_or_default(),
            reason: "原版基线备份 (首次自动留存)".to_string(),
            size_bytes,
        });
    }

    let snaps_dir = roots.snapshots_dir(platform);
    let mut snapshots = Vec::new();
    if snaps_dir.is_dir() {
        for entry in fs::read_dir(&snaps_dir)?.flatten() {
            let p = entry.path();
            if !p.is_file() {
                continue;
            }
            if p.extension().and_then(|e| e.to_str()) != Some("md") {
                continue;
            }
            let Some(stem) = p.file_stem().map(|s| s.to_string_lossy().to_string()) else {
                continue;
            };
            let size_bytes = fs::metadata(&p)?.len();
            let meta = read_backup_meta(&snaps_dir.join(format!("{stem}.meta.json")));
            snapshots.push(BackupItem {
                id: stem.clone(),
                kind: "snapshot".to_string(),
                filename: entry.file_name().to_string_lossy().to_string(),
                path: p.to_string_lossy().to_string(),
                created_at: meta
                    .as_ref()
                    .map(|m| m.created_at.clone())
                    .unwrap_or_default(),
                reason: meta
                    .as_ref()
                    .map(|m| m.reason.clone())
                    .unwrap_or_else(|| "快照备份".to_string()),
                size_bytes,
            });
        }
    }
    snapshots.sort_by(|a, b| b.id.cmp(&a.id));
    out.extend(snapshots);
    Ok(out)
}

pub fn delete_snapshots(
    roots: &DiscoveryRoots,
    platform: PlatformId,
    backup_ids: &[String],
) -> Result<DeleteBackupsResult> {
    if backup_ids.is_empty() {
        return Err(CoreError::invalid_input("请至少选择一个要删除的快照"));
    }

    let mut ids = Vec::new();
    let mut seen = HashSet::new();
    for id in backup_ids {
        let id = id.trim();
        if id.is_empty() || id.contains(['/', '\\', ':']) || id.contains("..") {
            return Err(CoreError::invalid_input(format!("无效的快照 ID: {id}")));
        }
        if id.eq_ignore_ascii_case("baseline") || id.eq_ignore_ascii_case("baseline.md") {
            return Err(CoreError::invalid_input("原版基线备份受保护，不允许删除"));
        }
        if seen.insert(id) {
            ids.push(id);
        }
    }

    let snaps_dir = roots.snapshots_dir(platform);
    let mut deleted_ids = Vec::new();
    let mut missing_ids = Vec::new();
    for id in ids {
        let snap_md = snaps_dir.join(format!("{id}.md"));
        if snap_md.is_file() {
            fs::remove_file(snap_md)?;
            let meta = snaps_dir.join(format!("{id}.meta.json"));
            if meta.is_file() {
                fs::remove_file(meta)?;
            }
            deleted_ids.push(id.to_string());
        } else {
            missing_ids.push(id.to_string());
        }
    }
    Ok(DeleteBackupsResult {
        deleted_ids,
        missing_ids,
    })
}

pub fn restore_backup(
    roots: &DiscoveryRoots,
    config: &mut AppConfig,
    platform: PlatformId,
    backup_id: &str,
) -> Result<PromptDocumentInfo> {
    ensure_write_supported(platform)?;
    let backup_path = if backup_id == "baseline" {
        roots.baseline_file(platform)
    } else {
        roots.snapshots_dir(platform).join(format!("{backup_id}.md"))
    };
    if !backup_path.is_file() {
        return Err(CoreError::not_found(format!(
            "未找到指定备份: {backup_id}"
        )));
    }

    let prompt_path = effective_prompt_path(platform, roots, config);
    if prompt_path.is_file() {
        let _ = create_snapshot(roots, config, platform, "before_restore");
    }

    let bytes = fs::read(&backup_path)?;
    write_atomic(&prompt_path, &bytes)?;

    let restored_text = String::from_utf8_lossy(&bytes);
    let (_, still_injected) = strip_persona_block(&restored_text);
    if !still_injected {
        config.active_personas.remove(platform.as_str());
        config.save(roots)?;
    }

    get_prompt_info(roots, config, platform)
}

fn format_persona_block(persona: &PersonaCard) -> String {
    // Stored persona IDs can include a slug derived from the management name.
    let mut hasher = DefaultHasher::new();
    persona.id.hash(&mut hasher);
    let marker_id = hasher.finish();
    let rendered_persona = render_persona_markdown(persona);
    let body = rendered_persona.trim();
    if body.is_empty() {
        format!("{BEGIN_PREFIX} id=\"{marker_id:016x}\" -->\n{END_MARKER}")
    } else {
        format!("{BEGIN_PREFIX} id=\"{marker_id:016x}\" -->\n{body}\n{END_MARKER}")
    }
}

pub fn inject_persona(
    roots: &DiscoveryRoots,
    config: &mut AppConfig,
    platform: PlatformId,
    persona: &PersonaCard,
    anchor: &str,
    mode: InjectionMode,
) -> Result<PromptDocumentInfo> {
    ensure_write_supported(platform)?;
    let prompt_path = effective_prompt_path(platform, roots, config);

    if prompt_path.is_file() {
        ensure_baseline_backup(roots, platform, &prompt_path)?;
        let _ = create_snapshot(roots, config, platform, "before_persona_apply");
    } else if let Some(parent) = prompt_path.parent() {
        fs::create_dir_all(parent)?;
    }

    let existing = if prompt_path.is_file() {
        fs::read_to_string(&prompt_path)?
    } else {
        String::new()
    };

    let (clean_doc, _) = strip_persona_block(&existing);
    let block = format_persona_block(persona);

    let effective_mode = if anchor == "replace_all" {
        InjectionMode::ReplaceAll
    } else {
        mode
    };

    let updated = match effective_mode {
        InjectionMode::ReplaceAll => format!("{block}\n"),
        InjectionMode::Anchor => insert_block_at_anchor(&clean_doc, &block, anchor)?,
    };

    write_atomic(&prompt_path, updated.as_bytes())?;

    config.active_personas.insert(
        platform.as_str().to_string(),
        ActivePersonaState {
            persona_id: persona.id.clone(),
            persona_name: persona.name.clone(),
            anchor: anchor.to_string(),
            mode: effective_mode,
            applied_at: Local::now().to_rfc3339(),
            target_prompt_path: prompt_path.to_string_lossy().to_string(),
        },
    );
    config.save(roots)?;

    get_prompt_info(roots, config, platform)
}

pub fn clear_injected_persona(
    roots: &DiscoveryRoots,
    config: &mut AppConfig,
    platform: PlatformId,
) -> Result<PromptDocumentInfo> {
    ensure_write_supported(platform)?;
    let prompt_path = effective_prompt_path(platform, roots, config);
    if !prompt_path.is_file() {
        config.active_personas.remove(platform.as_str());
        config.save(roots)?;
        return get_prompt_info(roots, config, platform);
    }

    let _ = create_snapshot(roots, config, platform, "before_persona_clear");
    let was_replace_all = config
        .active_personas
        .get(platform.as_str())
        .is_some_and(|s| s.mode == InjectionMode::ReplaceAll);

    if was_replace_all && roots.baseline_file(platform).is_file() {
        let baseline_bytes = fs::read(roots.baseline_file(platform))?;
        write_atomic(&prompt_path, &baseline_bytes)?;
    } else {
        let existing = fs::read_to_string(&prompt_path)?;
        let (clean_doc, _) = strip_persona_block(&existing);
        write_atomic(&prompt_path, clean_doc.as_bytes())?;
    }

    config.active_personas.remove(platform.as_str());
    config.save(roots)?;
    get_prompt_info(roots, config, platform)
}

pub fn parse_markdown_headings(markdown: &str) -> Vec<PromptSection> {
    let mut sections = Vec::new();
    let mut in_fence = false;
    let mut fence_marker = String::new();
    let normalized = markdown.replace("\r\n", "\n");

    for (idx, line) in normalized.lines().enumerate() {
        let trimmed = line.trim_start();
        if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
            let marker = &trimmed[..3];
            if !in_fence {
                in_fence = true;
                fence_marker = marker.to_string();
            } else if trimmed.starts_with(&fence_marker) {
                in_fence = false;
                fence_marker.clear();
            }
            continue;
        }
        if in_fence {
            continue;
        }

        let hash_count = trimmed.chars().take_while(|&c| c == '#').count();
        if (1..=3).contains(&hash_count) {
            let after_hashes = &trimmed[hash_count..];
            if after_hashes.starts_with(' ') || after_hashes.starts_with('\t') {
                let title = after_hashes.trim().trim_end_matches('#').trim().to_string();
                if !title.is_empty() {
                    sections.push(PromptSection {
                        index: sections.len() + 1,
                        level: hash_count,
                        title,
                        line_number: idx + 1,
                    });
                }
            }
        }
    }
    sections
}

fn build_anchor_options(sections: &[PromptSection]) -> Vec<AnchorOption> {
    let mut options = vec![AnchorOption {
        id: "top".to_string(),
        label: "顶部（第 0 号规则位置）".to_string(),
        mode: InjectionMode::Anchor,
    }];
    for sec in sections {
        let prefix = "#".repeat(sec.level);
        options.push(AnchorOption {
            id: format!("before:{}", sec.index),
            label: format!("在「{prefix} {}」之前 (第 {} 行)", sec.title, sec.line_number),
            mode: InjectionMode::Anchor,
        });
        options.push(AnchorOption {
            id: format!("after:{}", sec.index),
            label: format!("在「{prefix} {}」标题下方 (第 {} 行)", sec.title, sec.line_number),
            mode: InjectionMode::Anchor,
        });
    }
    options.push(AnchorOption {
        id: "bottom".to_string(),
        label: "文件末尾".to_string(),
        mode: InjectionMode::Anchor,
    });
    options.push(AnchorOption {
        id: "replace_all".to_string(),
        label: "整文件覆盖模式（会先自动备份原版）".to_string(),
        mode: InjectionMode::ReplaceAll,
    });
    options
}

pub fn extract_persona_block(content: &str) -> (String, Option<String>, Option<usize>) {
    let normalized = content.replace("\r\n", "\n");
    let Some(start) = normalized.find(BEGIN_PREFIX) else {
        return (normalized, None, None);
    };
    let Some(end_rel) = normalized[start..].find(END_MARKER) else {
        return (normalized, None, None);
    };
    let end = start + end_rel + END_MARKER.len();
    let persona_block = normalized[start..end].to_string();

    let before = normalized[..start].trim_end_matches('\n');
    let after = normalized[end..].trim_start_matches('\n');
    let insert_line = if before.is_empty() {
        0
    } else {
        before.lines().count()
    };

    let combined = match (before.is_empty(), after.is_empty()) {
        (true, true) => String::new(),
        (true, false) => format!("{after}\n"),
        (false, true) => format!("{before}\n"),
        (false, false) => format!("{before}\n\n{after}"),
    };
    (combined, Some(persona_block), Some(insert_line))
}

pub fn strip_persona_block(content: &str) -> (String, bool) {
    let (clean, block, _) = extract_persona_block(content);
    (clean, block.is_some())
}

pub fn preview_persona_diff(
    roots: &DiscoveryRoots,
    config: &AppConfig,
    platform: PlatformId,
    persona: &PersonaCard,
    anchor: &str,
    mode: InjectionMode,
) -> Result<PersonaDiffPreview> {
    let prompt_path = effective_prompt_path(platform, roots, config);
    let before_raw = if prompt_path.is_file() {
        fs::read_to_string(&prompt_path)?.replace("\r\n", "\n")
    } else {
        String::new()
    };

    let (clean_doc, _, _) = extract_persona_block(&before_raw);
    let block = format_persona_block(persona);

    let effective_mode = if anchor == "replace_all" {
        InjectionMode::ReplaceAll
    } else {
        mode
    };

    let (insert_line, after_raw) = match effective_mode {
        InjectionMode::ReplaceAll => (0, format!("{block}\n")),
        InjectionMode::Anchor => (
            resolve_insert_line(&clean_doc, anchor)?,
            insert_block_at_anchor(&clean_doc, &block, anchor)?,
        ),
    };

    let before_lines: Vec<String> = before_raw.lines().map(|l| l.to_string()).collect();
    let after_lines: Vec<String> = after_raw.lines().map(|l| l.to_string()).collect();

    let (before_highlight_start, before_highlight_end) = find_marker_line_span(&before_lines);
    let before_marker_line = before_highlight_start.unwrap_or(insert_line.min(before_lines.len()));

    let (after_hl_start_opt, after_hl_end_opt) = find_marker_line_span(&after_lines);
    let after_highlight_start = after_hl_start_opt.unwrap_or(0);
    let after_highlight_end = after_hl_end_opt.unwrap_or(after_lines.len());
    let after_marker_line = after_highlight_start;

    Ok(PersonaDiffPreview {
        persona_id: persona.id.clone(),
        persona_name: persona.name.clone(),
        anchor: anchor.to_string(),
        insert_line,
        before_lines,
        before_highlight_start,
        before_highlight_end,
        before_marker_line,
        after_lines,
        after_highlight_start,
        after_highlight_end,
        after_marker_line,
        changed: before_raw != after_raw,
    })
}

fn find_marker_line_span(lines: &[String]) -> (Option<usize>, Option<usize>) {
    let start = lines.iter().position(|l| l.contains(BEGIN_PREFIX));
    let Some(s) = start else {
        return (None, None);
    };
    let end = lines
        .iter()
        .enumerate()
        .skip(s)
        .find(|(_, l)| l.contains(END_MARKER))
        .map(|(i, _)| i + 1)
        .unwrap_or(lines.len());
    (Some(s), Some(end))
}

fn resolve_insert_line(clean_doc: &str, anchor: &str) -> Result<usize> {
    let normalized = clean_doc.replace("\r\n", "\n");
    let lines_len = normalized.lines().count();
    match anchor.trim() {
        "" | "top" | "replace_all" => Ok(0),
        "bottom" => Ok(lines_len),
        spec if spec.starts_with("line:") => {
            let num_str = spec.trim_start_matches("line:");
            let idx: usize = num_str
                .parse()
                .map_err(|_| CoreError::invalid_input(format!("无效行号锚点: {anchor}")))?;
            Ok(idx.min(lines_len))
        }
        spec if spec.starts_with("before:") || spec.starts_with("after:") => {
            let (kind, idx_str) = spec
                .split_once(':')
                .ok_or_else(|| CoreError::invalid_input(format!("无效锚点: {anchor}")))?;
            let target_idx: usize = idx_str
                .parse()
                .map_err(|_| CoreError::invalid_input(format!("无效锚点序号: {anchor}")))?;
            let sections = parse_markdown_headings(&normalized);
            let sec = sections
                .into_iter()
                .find(|s| s.index == target_idx)
                .ok_or_else(|| {
                    CoreError::not_found(format!("未找到序号为 {target_idx} 的标题段落"))
                })?;
            let line_idx = sec.line_number.saturating_sub(1).min(lines_len);
            Ok(if kind == "before" {
                line_idx
            } else {
                (line_idx + 1).min(lines_len)
            })
        }
        other => Err(CoreError::invalid_input(format!("不支持的注入锚点: {other}"))),
    }
}

fn insert_block_at_anchor(clean_doc: &str, block: &str, anchor: &str) -> Result<String> {
    let normalized = clean_doc.replace("\r\n", "\n");
    if normalized.trim().is_empty() {
        return Ok(format!("{block}\n"));
    }

    match anchor.trim() {
        "" | "top" => Ok(format!("{block}\n\n{}", normalized.trim_start_matches('\n'))),
        "bottom" => Ok(format!("{}\n\n{block}\n", normalized.trim_end_matches('\n'))),
        spec if spec.starts_with("line:") || spec.starts_with("before:") || spec.starts_with("after:") => {
            let insert_pos = resolve_insert_line(&normalized, spec)?;
            let mut lines: Vec<String> = normalized.lines().map(|l| l.to_string()).collect();

            let mut insertion = Vec::new();
            if insert_pos > 0 && !lines[insert_pos - 1].trim().is_empty() {
                insertion.push(String::new());
            }
            insertion.push(block.to_string());
            if insert_pos < lines.len() && !lines[insert_pos].trim().is_empty() {
                insertion.push(String::new());
            }

            lines.splice(insert_pos..insert_pos, insertion);
            let mut out = lines.join("\n");
            if !out.ends_with('\n') {
                out.push('\n');
            }
            Ok(out)
        }
        other => Err(CoreError::invalid_input(format!("不支持的注入锚点: {other}"))),
    }
}

fn read_backup_meta(path: &Path) -> Option<BackupMeta> {
    let text = fs::read_to_string(path).ok()?;
    serde_json::from_str(&text).ok()
}

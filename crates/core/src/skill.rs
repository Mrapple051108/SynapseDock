use crate::config::{AppConfig, DiscoveryRoots, SkillOriginRecord};
use crate::error::{CoreError, Result};
use crate::markdown::{MarkdownBlock, parse_markdown_blocks, render_markdown_html, split_frontmatter};
use crate::platform::{
    PlatformId, adapter_for, discover_platform, ensure_write_supported, shared_agents_skills_dir,
};
use crate::scanner::{RestrictionScanResult, scan_skill_content};
use crate::tokens::estimate_tokens;
use chrono::Local;
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use walkdir::WalkDir;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

pub const COMPANION_SKILL_NAME: &str = "agent-manage-cli";
pub const RAG_COMPANION_SKILL_NAME: &str = "rag-memory-kb";
pub const LEGACY_RAG_COMPANION_SKILL_NAME: &str = "agent-manage-rag";

pub fn is_companion_skill_name(name: &str) -> bool {
    matches!(
        name,
        COMPANION_SKILL_NAME | RAG_COMPANION_SKILL_NAME | LEGACY_RAG_COMPANION_SKILL_NAME
    )
}

fn canonical_companion_skill_name(name: &str) -> Option<&'static str> {
    match name {
        COMPANION_SKILL_NAME => Some(COMPANION_SKILL_NAME),
        RAG_COMPANION_SKILL_NAME | LEGACY_RAG_COMPANION_SKILL_NAME => {
            Some(RAG_COMPANION_SKILL_NAME)
        }
        _ => None,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SkillScope {
    User,
    Plugin,
    Builtin,
    CrossPlatform,
    Companion,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConflictPolicy {
    Ask,
    Cancel,
    Rename,
    BackupAndOverwrite,
}

impl Default for ConflictPolicy {
    fn default() -> Self {
        Self::Ask
    }
}

impl ConflictPolicy {
    pub fn parse(s: Option<&str>) -> Result<Self> {
        match s.unwrap_or("ask").trim().to_ascii_lowercase().as_str() {
            "" | "ask" => Ok(Self::Ask),
            "cancel" => Ok(Self::Cancel),
            "rename" => Ok(Self::Rename),
            "overwrite" | "backup_and_overwrite" => Ok(Self::BackupAndOverwrite),
            other => Err(CoreError::invalid_input(format!(
                "无效的冲突处理策略: {other} (可选: ask / cancel / rename / overwrite)"
            ))),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SkillItem {
    pub id: String,
    pub name: String,
    pub description: String,
    pub target_platform: String,
    pub source_platform: String,
    pub source_label: String,
    pub scope: SkillScope,
    pub enabled: bool,
    pub readonly: bool,
    pub is_companion: bool,
    pub path: String,
    pub skill_md_path: String,
    pub restriction: RestrictionScanResult,
    pub has_conflict_in_target: bool,
    pub token_count: usize,
    pub metadata_token_count: usize,
    #[serde(default)]
    pub companion_platforms: BTreeMap<String, bool>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SkillDetail {
    pub name: String,
    pub path: String,
    pub skill_md_path: String,
    pub raw_markdown: String,
    pub rendered_html: String,
    pub blocks: Vec<MarkdownBlock>,
    pub token_count: usize,
    pub frontmatter_fields: Vec<(String, String)>,
    pub restriction: RestrictionScanResult,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ImportSkillResult {
    pub skill_name: String,
    pub installed_path: String,
    pub restriction: RestrictionScanResult,
}

pub fn list_skills(
    roots: &DiscoveryRoots,
    config: &AppConfig,
    target_platform: PlatformId,
    include_other_platforms: bool,
    include_readonly: bool,
) -> Result<Vec<SkillItem>> {
    let mut items = Vec::new();
    let adapter = adapter_for(target_platform);
    let active_dir = adapter.user_skills_dir(roots);
    let disabled_dir = roots.vault_disabled_dir(target_platform);

    // 1. Pinned built-in companion skills (CLI + RAG, available on all platforms)
    items.push(build_companion_skill_item(
        roots,
        config,
        target_platform,
        COMPANION_SKILL_NAME,
    ));
    items.push(build_companion_skill_item(
        roots,
        config,
        target_platform,
        RAG_COMPANION_SKILL_NAME,
    ));

    // 2. Active user skills of target platform
    if active_dir.is_dir() {
        for (dir_name, dir_path, md_path) in scan_skill_subdirs(&active_dir) {
            if is_companion_skill_name(&dir_name) {
                continue;
            }
            let origin_key = AppConfig::skill_origin_key(target_platform, &dir_name);
            let (source_platform, source_label) =
                if let Some(origin) = config.skill_origins.get(&origin_key) {
                    (
                        origin.source_platform.clone(),
                        format!(
                            "已启用 · 源自 {}",
                            platform_label(&origin.source_platform)
                        ),
                    )
                } else {
                    (
                        target_platform.as_str().to_string(),
                        format!("{} 用户目录", target_platform.short_name()),
                    )
                };
            items.push(build_skill_item(
                target_platform,
                &dir_name,
                &dir_path,
                &md_path,
                &source_platform,
                &source_label,
                SkillScope::User,
                true,
                !adapter.write_supported(),
                false,
                config,
                &active_dir,
            ));
        }
    }

    // 3. Disabled skills in vault
    if disabled_dir.is_dir() {
        for (dir_name, dir_path, md_path) in scan_skill_subdirs(&disabled_dir) {
            if is_companion_skill_name(&dir_name) {
                continue;
            }
            items.push(build_skill_item(
                target_platform,
                &dir_name,
                &dir_path,
                &md_path,
                target_platform.as_str(),
                "收容库 (已停用)",
                SkillScope::User,
                false,
                !adapter.write_supported(),
                active_dir.join(&dir_name).exists(),
                config,
                &active_dir,
            ));
        }
    }

    // 4. Readonly plugin & builtin skills
    if include_readonly {
        for ro_root in adapter.readonly_skill_roots(roots) {
            let scope = if ro_root.scope_tag == "plugin" {
                SkillScope::Plugin
            } else {
                SkillScope::Builtin
            };
            for (dir_name, dir_path, md_path) in scan_skill_subdirs(&ro_root.path) {
                items.push(build_skill_item(
                    target_platform,
                    &dir_name,
                    &dir_path,
                    &md_path,
                    target_platform.as_str(),
                    &format!("{} (只读)", ro_root.label),
                    scope,
                    true,
                    true,
                    false,
                    config,
                    &active_dir,
                ));
            }
        }
    }

    // 5. Cross-platform skills (other agents + ~/.agents/skills)
    if include_other_platforms {
        for other in PlatformId::all() {
            if other == target_platform {
                continue;
            }
            let other_adapter = adapter_for(other);
            let other_dir = other_adapter.user_skills_dir(roots);
            for (dir_name, dir_path, md_path) in scan_skill_subdirs(&other_dir) {
                if is_companion_skill_name(&dir_name) {
                    continue;
                }
                items.push(build_skill_item(
                    target_platform,
                    &dir_name,
                    &dir_path,
                    &md_path,
                    other.as_str(),
                    &format!("来自 {} (跨平台)", other.short_name()),
                    SkillScope::CrossPlatform,
                    false,
                    !adapter.write_supported(),
                    active_dir.join(&dir_name).exists(),
                    config,
                    &active_dir,
                ));
            }
            for ro_root in other_adapter.readonly_skill_roots(roots) {
                for (dir_name, dir_path, md_path) in scan_skill_subdirs(&ro_root.path) {
                    if is_companion_skill_name(&dir_name) {
                        continue;
                    }
                    items.push(build_skill_item(
                        target_platform,
                        &dir_name,
                        &dir_path,
                        &md_path,
                        other.as_str(),
                        &format!("来自 {} · {}", other.short_name(), ro_root.label),
                        SkillScope::CrossPlatform,
                        false,
                        !adapter.write_supported(),
                        active_dir.join(&dir_name).exists(),
                        config,
                        &active_dir,
                    ));
                }
            }
        }

        let shared_dir = shared_agents_skills_dir(roots);
        for (dir_name, dir_path, md_path) in scan_skill_subdirs(&shared_dir) {
            if is_companion_skill_name(&dir_name) {
                continue;
            }
            items.push(build_skill_item(
                target_platform,
                &dir_name,
                &dir_path,
                &md_path,
                "shared_agents",
                "来自 ~/.agents 公共目录",
                SkillScope::CrossPlatform,
                false,
                !adapter.write_supported(),
                active_dir.join(&dir_name).exists(),
                config,
                &active_dir,
            ));
        }
    }

    Ok(items)
}

pub fn read_skill_detail(
    roots: &DiscoveryRoots,
    config: &AppConfig,
    skill_path: &Path,
    current_platform: PlatformId,
    source_platform: Option<&str>,
    theme: &str,
) -> Result<SkillDetail> {
    let md_path = resolve_skill_md_path(skill_path, roots)?;
    let path_lossy = skill_path.to_string_lossy();
    let raw_markdown = if md_path.exists() {
        fs::read_to_string(&md_path)?
    } else if path_lossy.contains(RAG_COMPANION_SKILL_NAME)
        || path_lossy.contains(LEGACY_RAG_COMPANION_SKILL_NAME)
    {
        generate_rag_companion_skill_markdown(roots)
    } else if path_lossy.contains(COMPANION_SKILL_NAME) {
        generate_companion_skill_markdown(roots)
    } else {
        return Err(CoreError::not_found(format!(
            "未找到 Skill 文档: {}",
            skill_path.display()
        )));
    };

    let fm = split_frontmatter(&raw_markdown);
    let name = fm
        .name
        .clone()
        .or_else(|| {
            md_path
                .parent()
                .and_then(|p| p.file_name())
                .map(|n| n.to_string_lossy().to_string())
        })
        .unwrap_or_else(|| "unknown-skill".to_string());

    let restriction = scan_skill_content(
        &raw_markdown,
        &config.restriction_rules,
        current_platform,
        source_platform,
    );
    let rendered_html = render_markdown_html(&raw_markdown, theme);
    let blocks = parse_markdown_blocks(&raw_markdown, theme);
    let token_count = estimate_tokens(&raw_markdown);

    Ok(SkillDetail {
        name,
        path: md_path
            .parent()
            .unwrap_or(skill_path)
            .to_string_lossy()
            .to_string(),
        skill_md_path: md_path.to_string_lossy().to_string(),
        raw_markdown,
        rendered_html,
        blocks,
        token_count,
        frontmatter_fields: fm.fields,
        restriction,
    })
}

pub fn set_skill_enabled(
    roots: &DiscoveryRoots,
    config: &mut AppConfig,
    target_platform: PlatformId,
    skill_name: &str,
    enable: bool,
    force_restricted: bool,
    conflict_policy: ConflictPolicy,
) -> Result<String> {
    if is_companion_skill_name(skill_name) {
        return toggle_companion_skill_named(roots, target_platform, skill_name, enable);
    }

    ensure_write_supported(target_platform)?;
    let adapter = adapter_for(target_platform);
    let active_dir = adapter.user_skills_dir(roots);
    let disabled_dir = roots.vault_disabled_dir(target_platform);
    fs::create_dir_all(&active_dir)?;
    fs::create_dir_all(&disabled_dir)?;

    let active_skill = active_dir.join(skill_name);
    let vault_skill = disabled_dir.join(skill_name);

    if enable {
        if active_skill.exists() && !vault_skill.exists() {
            return Ok(active_skill.to_string_lossy().to_string());
        }
        if !vault_skill.is_dir() {
            return Err(CoreError::not_found(format!(
                "在收容库中未找到已停用的 Skill: {skill_name}"
            )));
        }

        if let Some(md_path) = find_skill_md_in_dir(&vault_skill) {
            let content = fs::read_to_string(&md_path).unwrap_or_default();
            let scan = scan_skill_content(
                &content,
                &config.restriction_rules,
                target_platform,
                None,
            );
            if scan.is_restricted_for_current && !force_restricted {
                return Err(CoreError::platform_restriction(
                    scan.warning_summary.clone(),
                    json!({
                        "skill_name": skill_name,
                        "restriction": scan,
                    }),
                ));
            }
        }

        let final_name = resolve_target_name(
            roots,
            target_platform,
            &active_dir,
            skill_name,
            "restored",
            conflict_policy,
        )?;
        let dest = active_dir.join(&final_name);
        move_dir(&vault_skill, &dest)?;
        Ok(dest.to_string_lossy().to_string())
    } else {
        if vault_skill.exists() && !active_skill.exists() {
            return Ok(vault_skill.to_string_lossy().to_string());
        }
        if !active_skill.is_dir() {
            return Err(CoreError::not_found(format!(
                "在启用目录中未找到 Skill: {skill_name}"
            )));
        }
        if vault_skill.exists() {
            let backup_name = format!(
                "{}__old_{}",
                skill_name,
                Local::now().format("%Y%m%d_%H%M%S")
            );
            move_dir(&vault_skill, &disabled_dir.join(backup_name))?;
        }
        move_dir(&active_skill, &vault_skill)?;
        Ok(vault_skill.to_string_lossy().to_string())
    }
}

pub fn enable_external_skill(
    roots: &DiscoveryRoots,
    config: &mut AppConfig,
    target_platform: PlatformId,
    source_platform: &str,
    source_dir: &Path,
    force_restricted: bool,
    conflict_policy: ConflictPolicy,
) -> Result<String> {
    ensure_write_supported(target_platform)?;
    if !source_dir.is_dir() {
        return Err(CoreError::not_found(format!(
            "源 Skill 目录不存在: {}",
            source_dir.display()
        )));
    }
    let md_path = find_skill_md_in_dir(source_dir).ok_or_else(|| {
        CoreError::invalid_input(format!(
            "目录 {} 中未包含 SKILL.md",
            source_dir.display()
        ))
    })?;

    let content = fs::read_to_string(&md_path)?;
    let scan = scan_skill_content(
        &content,
        &config.restriction_rules,
        target_platform,
        Some(source_platform),
    );
    if scan.is_restricted_for_current && !force_restricted {
        return Err(CoreError::platform_restriction(
            scan.warning_summary.clone(),
            json!({
                "source_platform": source_platform,
                "source_path": source_dir.to_string_lossy(),
                "restriction": scan,
            }),
        ));
    }

    let skill_name = source_dir
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .filter(|n| !n.is_empty())
        .ok_or_else(|| CoreError::invalid_input("无法确定 Skill 名称"))?;

    let active_dir = adapter_for(target_platform).user_skills_dir(roots);
    fs::create_dir_all(&active_dir)?;
    let final_name = resolve_target_name(
        roots,
        target_platform,
        &active_dir,
        &skill_name,
        source_platform,
        conflict_policy,
    )?;

    let dest = active_dir.join(&final_name);
    copy_dir_all(source_dir, &dest)?;

    let origin_key = AppConfig::skill_origin_key(target_platform, &final_name);
    config.skill_origins.insert(
        origin_key,
        SkillOriginRecord {
            target_platform: target_platform.as_str().to_string(),
            skill_name: final_name,
            source_platform: source_platform.to_string(),
            source_path: source_dir.to_string_lossy().to_string(),
            copied_at: Local::now().to_rfc3339(),
        },
    );
    config.save(roots)?;

    Ok(dest.to_string_lossy().to_string())
}

pub fn import_skill(
    roots: &DiscoveryRoots,
    config: &mut AppConfig,
    target_platform: PlatformId,
    source_path: &Path,
    conflict_policy: ConflictPolicy,
) -> Result<ImportSkillResult> {
    ensure_write_supported(target_platform)?;
    if !source_path.exists() {
        return Err(CoreError::not_found(format!(
            "导入源路径不存在: {}",
            source_path.display()
        )));
    }

    let stage_root = roots
        .data_dir
        .join("tmp")
        .join(format!("import_{}", Local::now().format("%Y%m%d_%H%M%S_%3f")));
    fs::create_dir_all(&stage_root)?;

    let result = (|| -> Result<ImportSkillResult> {
        let (staged_skill_dir, raw_name) = if source_path.is_dir() {
            let name = source_path
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_else(|| "imported-skill".to_string());
            let target = stage_root.join(&name);
            copy_dir_all(source_path, &target)?;
            (target, name)
        } else if source_path
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.eq_ignore_ascii_case("zip"))
            .unwrap_or(false)
        {
            extract_zip_to_stage(source_path, &stage_root)?
        } else if source_path
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.eq_ignore_ascii_case("md"))
            .unwrap_or(false)
        {
            let content = fs::read_to_string(source_path)?;
            let fm = split_frontmatter(&content);
            let name = fm
                .name
                .or_else(|| {
                    source_path
                        .file_stem()
                        .map(|s| s.to_string_lossy().to_string())
                        .filter(|s| !s.eq_ignore_ascii_case("SKILL"))
                })
                .unwrap_or_else(|| "imported-skill".to_string());
            let sanitized = sanitize_folder_name(&name);
            let skill_dir = stage_root.join(&sanitized);
            fs::create_dir_all(&skill_dir)?;
            fs::copy(source_path, skill_dir.join("SKILL.md"))?;
            (skill_dir, sanitized)
        } else {
            return Err(CoreError::invalid_input(
                "仅支持导入 Skill 文件夹、.zip 压缩包或 .md 文档",
            ));
        };

        let md_path = find_skill_md_in_dir(&staged_skill_dir).ok_or_else(|| {
            CoreError::invalid_input("导入的包中未找到 SKILL.md 文件")
        })?;
        let md_content = fs::read_to_string(&md_path)?;
        let restriction = scan_skill_content(
            &md_content,
            &config.restriction_rules,
            target_platform,
            None,
        );

        let active_dir = adapter_for(target_platform).user_skills_dir(roots);
        fs::create_dir_all(&active_dir)?;
        let final_name = resolve_target_name(
            roots,
            target_platform,
            &active_dir,
            &raw_name,
            "imported",
            conflict_policy,
        )?;
        let dest = active_dir.join(&final_name);
        copy_dir_all(&staged_skill_dir, &dest)?;

        Ok(ImportSkillResult {
            skill_name: final_name,
            installed_path: dest.to_string_lossy().to_string(),
            restriction,
        })
    })();

    let _ = fs::remove_dir_all(&stage_root);
    result
}

pub fn export_skill(skill_dir: &Path, dest_path: &Path, as_zip: bool) -> Result<String> {
    if !skill_dir.is_dir() {
        return Err(CoreError::not_found(format!(
            "待导出的 Skill 目录不存在: {}",
            skill_dir.display()
        )));
    }
    let skill_name = skill_dir
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .filter(|n| !n.is_empty())
        .unwrap_or_else(|| "exported-skill".to_string());

    if as_zip {
        let zip_path = if dest_path.is_dir() {
            dest_path.join(format!("{skill_name}.zip"))
        } else {
            dest_path.to_path_buf()
        };
        if let Some(parent) = zip_path.parent() {
            fs::create_dir_all(parent)?;
        }
        let file = File::create(&zip_path)?;
        let mut zip = ZipWriter::new(file);
        let options = SimpleFileOptions::default()
            .compression_method(CompressionMethod::Deflated)
            .unix_permissions(0o755);

        let mut buffer = Vec::new();
        for entry in WalkDir::new(skill_dir).into_iter().filter_map(|e| e.ok()) {
            let path = entry.path();
            let rel = path
                .strip_prefix(skill_dir)
                .map_err(|e| CoreError::internal(e.to_string()))?;
            if rel.as_os_str().is_empty() {
                continue;
            }
            let rel_str = rel.to_string_lossy().replace('\\', "/");
            let archive_name = format!("{skill_name}/{rel_str}");
            if path.is_dir() {
                zip.add_directory(archive_name, options)?;
            } else {
                zip.start_file(archive_name, options)?;
                let mut f = File::open(path)?;
                buffer.clear();
                f.read_to_end(&mut buffer)?;
                zip.write_all(&buffer)?;
            }
        }
        zip.finish()?;
        Ok(zip_path.to_string_lossy().to_string())
    } else {
        let out_dir = if dest_path.is_dir() {
            dest_path.join(&skill_name)
        } else {
            dest_path.to_path_buf()
        };
        if out_dir.exists() {
            fs::remove_dir_all(&out_dir)?;
        }
        copy_dir_all(skill_dir, &out_dir)?;
        Ok(out_dir.to_string_lossy().to_string())
    }
}

pub fn toggle_companion_skill(
    roots: &DiscoveryRoots,
    platform: PlatformId,
    enable: bool,
) -> Result<String> {
    toggle_companion_skill_named(roots, platform, COMPANION_SKILL_NAME, enable)
}

pub fn toggle_companion_skill_named(
    roots: &DiscoveryRoots,
    platform: PlatformId,
    skill_name: &str,
    enable: bool,
) -> Result<String> {
    let Some(canonical_name) = canonical_companion_skill_name(skill_name) else {
        return Err(CoreError::invalid_input(format!(
            "未知内置配套 Skill: {skill_name} (支持: {COMPANION_SKILL_NAME}, {RAG_COMPANION_SKILL_NAME})"
        )));
    };
    let adapter = adapter_for(platform);
    let config_dir = adapter.config_dir(roots);
    let skills_dir = adapter.user_skills_dir(roots);
    let companion_dir = skills_dir.join(canonical_name);
    let legacy_rag_dir = (canonical_name == RAG_COMPANION_SKILL_NAME)
        .then(|| skills_dir.join(LEGACY_RAG_COMPANION_SKILL_NAME));

    if enable {
        if !config_dir.is_dir() {
            let info = discover_platform(platform, roots, &AppConfig::default());
            if !info.installed {
                return Err(CoreError::not_found(format!(
                    "平台 {} 尚未安装或未发现配置目录",
                    platform.display_name()
                )));
            }
        }
        if let Some(ref legacy) = legacy_rag_dir {
            if legacy.is_dir() {
                let _ = fs::remove_dir_all(legacy);
            }
        }
        fs::create_dir_all(&companion_dir)?;
        let md_path = companion_dir.join("SKILL.md");
        let content = generate_companion_skill_markdown_for(roots, canonical_name);
        fs::write(&md_path, content.as_bytes())?;
        Ok(companion_dir.to_string_lossy().to_string())
    } else {
        if companion_dir.is_dir() {
            fs::remove_dir_all(&companion_dir)?;
        }
        if let Some(ref legacy) = legacy_rag_dir {
            if legacy.is_dir() {
                let _ = fs::remove_dir_all(legacy);
            }
        }
        Ok(companion_dir.to_string_lossy().to_string())
    }
}

pub fn generate_companion_skill_markdown_for(roots: &DiscoveryRoots, skill_name: &str) -> String {
    if matches!(
        skill_name,
        RAG_COMPANION_SKILL_NAME | LEGACY_RAG_COMPANION_SKILL_NAME
    ) {
        generate_rag_companion_skill_markdown(roots)
    } else {
        generate_companion_skill_markdown(roots)
    }
}

pub fn generate_rag_companion_skill_markdown(roots: &DiscoveryRoots) -> String {
    let raw_exe = roots
        .exe_dir
        .as_ref()
        .map(|d| d.join("agent-manage.exe"))
        .filter(|p| p.is_file())
        .map(|p| p.to_string_lossy().to_string())
        .unwrap_or_else(|| "agent-manage".to_string());
    // PowerShell rejects bare quoted command paths without `&`; leave unquoted when there are no spaces.
    let cli_cmd = if raw_exe.contains(' ') {
        format!("& \"{raw_exe}\"")
    } else {
        raw_exe
    };

    format!(
        r#"---
name: rag-memory-kb
description: 本地 RAG 记忆库与知识库查询、批量异步写入及维护技能（Tips 事实线索库 + Notes 用户画像偏好库）：开工前快速检索历史路径、主机、踩坑与用户偏好；需要记录多条信息时用单次 `rag ingest` 批量异步投递（秒返不阻塞对话）。适用于 Antigravity、Codex 与 dsh。
---

# 本地 RAG 记忆库与知识库查询指南（Tips & Notes）

本 Skill 让智能体直接查询与维护本地双库 RAG 记忆系统（自动复用常驻引擎热内存与双 ONNX 语义检索/重排模型，亦支持局域网 HTTPS + Ed25519 签名访问），涵盖 **tips** 与 **notes** 两个知识库。

## 1. 两类库的严格分工

| 库类型 | 适用内容 | 严禁写入 |
| :--- | :--- | :--- |
| **`tips`（事实与环境线索）** | 本机/局域网设备 IP、SSH 密钥位置、项目目录结构、已验证的构建/部署命令、端口与依赖路径、踩坑解法 | 个人情绪、未经验证的主观猜测、一次性临时网络抖动或报错日志 |
| **`notes`（用户偏好与重要事件）** | 用户审美与工程偏好、沟通习惯、模型分工规则、重要项目背景、生活习惯、用户近期分享的个人动态与重要计划 | 琐碎系统日志、纯代码片段转储、一次性终端断连等无关噪音 |

> **写作原则**：每条记录保持 **1–3 句简练自然语言**（仅 `content` 必填）；强烈建议补充规范 `fact_key`（如 `infra:ssh:gpu-node`、`pref:ui:style`）与 `subject`/`scope`/`tags`，便于后台自动去重与 `supersede` 覆写旧结论。

## 2. 高效调用规范（省 Token · 零阻塞）

### Step 1：开工前先检索（避免盲目探索与重复提问）
```powershell
# 检索环境事实（如连接 SSH、定位目录、构建命令）
{cli_cmd} rag query "连接局域网 SSH 设备和密钥位置" --lib tips --platform antigravity --json

# 检索用户偏好与近期重要事项
{cli_cmd} rag query "用户偏好的 UI 风格和工作习惯" --lib notes --platform antigravity --json

# 精确硬匹配（exact / contains / prefix / regex）与自定义排序（score / created_at / updated_at / hit_rate）
{cli_cmd} rag query "10.0.10.21" --lib tips --mode hard_match --match-type contains --sort-by updated_at --sort-order desc --json
```

### Step 2：批量异步写入（首选！单次提交多条，投递即返回不阻塞）
当需要沉淀多条事实或偏好时，**务必合并为一次 `rag ingest` 结构化提交**（支持同批混合 `tips` 与 `notes`），**禁止循环逐条调用多次 `rag add`**：
- `rag ingest` 默认采用 **异步队列（fire-and-ack）**：服务端校验权限后毫秒级返回 `"status": "accepted"`，向量化、语义去重、`supersede` 归档与索引更新全部在后台异步执行。
- **收到 `"status": "accepted"` 后立刻结束记录并继续回复用户**，无需轮询等待，也无需额外执行 `rag query` 回查！

支持三种等价结构化 JSON 输入（通过管道 stdin、`--file` 或 `--items-json`）：
```powershell
# 推荐：一次通过 stdin 管道提交混合 tips + notes 列表（无需额外创建临时文件）
@'
[
  {{"lib":"tips","subject":"gpu-node","fact_key":"infra:ssh:gpu-node","scope":"env:lan","entities":["10.0.10.21"],"tags":["ssh","ubuntu","gpu"],"content":"局域网 Ubuntu GPU 主机 gpu-node 位于 10.0.10.21，配 V100 32GB，SSH 凭据由系统环境变量管理。"}},
  {{"lib":"notes","subject":"user","fact_key":"pref:ui:style","scope":"global","tags":["ui","preference"],"content":"用户偏好带折射感的液态玻璃视觉风格与流畅非线性交互动效。"}}
]
'@ | {cli_cmd} rag ingest --platform antigravity --json
```
（也支持 `{{"tips":[...],"notes":[...]}}` 分组对象或 `--file batch.json`；若仅写入单条也可加 `--async-mode`：`{cli_cmd} rag add --lib tips --async-mode --content "..." --platform antigravity --json`。）

### Step 3：命中后上报有效反馈（驱动混合打分自适应优化）
当检索返回的某条记录确实帮助解决了当前问题时，回传其 `id`：
```powershell
{cli_cmd} rag feedback --lib tips --ids 12,18 --platform antigravity --json
```

### Step 4：修改、删除与批量维护（需具备对应权限）
```powershell
# 修改或软删除记录
{cli_cmd} rag update --lib tips 12 --content "更新后的事实描述" --note "核实新路径" --platform antigravity --json
{cli_cmd} rag delete --lib tips 12 --platform antigravity --json

# 游标分批导出为 JSON（用于定期清理、去重或迁移）
{cli_cmd} rag pull --lib tips --limit 500 --out tips_dump.json --platform antigravity --json

# 批量增删改前务必先 --dry-run 预检，再携带唯一 --client-op-id 原子提交
{cli_cmd} rag mutate --lib tips --file patch.json --client-op-id "clean-20261210-01" --dry-run --platform antigravity --json
{cli_cmd} rag mutate --lib tips --file patch.json --client-op-id "clean-20261210-01" --platform antigravity --json
```

## 3. 权限与远端调用说明
- 若当前平台对该库仅配置了只读或仅新增权限，越权操作将返回 `FORBIDDEN_PERMISSION`；请尊重权限边界，不反复重试。
- 局域网远程访问可附加 `--endpoint https://<host>:17655 --key-file <path/to/amk_xxx.json>`，工具会自动完成 Ed25519 `AM1` 签名与防重放校验。
"#
    )
}

pub fn generate_companion_skill_markdown(roots: &DiscoveryRoots) -> String {
    let raw_exe = roots
        .exe_dir
        .as_ref()
        .map(|d| d.join("agent-manage.exe"))
        .filter(|p| p.is_file())
        .map(|p| p.to_string_lossy().to_string())
        .unwrap_or_else(|| "agent-manage".to_string());
    let cli_cmd = if raw_exe.contains(' ') {
        format!("& \"{raw_exe}\"")
    } else {
        raw_exe
    };

    format!(
        r#"---
name: agent-manage-cli
description: 与本地 Agent Manage 智能体管理工具交互：查看已安装平台、启停/导入/导出 Skill、按指定锚点注入人设卡以及备份/恢复系统提示词。适用于 Antigravity、Codex 与 dsh。
---

# Agent Manage CLI 交互指南

本 Skill 用于让任意智能体（Antigravity / Codex / dsh）安全地通过 `agent-manage` CLI 与 **Agent Manage** 协作，所有写操作均支持自动备份与结构化 `--json` 输出。

## 可执行文件位置

- 默认命令：`{cli_cmd}`（若已加入 `PATH`，可直接执行 `agent-manage`）
- 推荐在自动化调用时始终追加 `--json` 获取结构化结果。

## 常用交互命令

### 1. 平台发现
```powershell
{cli_cmd} platform list --json
{cli_cmd} platform info antigravity --json
```

### 2. Skill 管理
```powershell
# 列出当前平台及跨平台 Skill
{cli_cmd} skill list --platform antigravity --include-other --json

# 启用 / 停用本平台 Skill（停用会安全移入收容库）
{cli_cmd} skill enable --platform antigravity <skill_name> --json
{cli_cmd} skill disable --platform antigravity <skill_name> --json

# 启用其他平台（如 codex / dsh）的 Skill（不移动原目录，采用安全复制）
{cli_cmd} skill enable-external --platform antigravity --source-platform dsh --source-path "<path>" --on-conflict rename --json

# 在任意平台启用/停用本交互 Skill
{cli_cmd} skill companion --platform codex --enable --json
```

### 3. 系统提示词与备份
```powershell
# 查看系统提示词路径、已解析标题段落（可供选择注入位置）与当前注入状态
{cli_cmd} prompt info --platform antigravity --json
{cli_cmd} prompt sections --platform antigravity --json

# 手动备份与恢复
{cli_cmd} prompt backup --platform antigravity --reason "agent_checkpoint" --json
{cli_cmd} prompt backups --platform antigravity --json
{cli_cmd} prompt restore --platform antigravity <backup_id> --json
```

### 4. 人设卡管理与指定锚点注入
```powershell
# 查看所有人设卡（含参考示例卡）
{cli_cmd} persona list --json

# 新建或克隆人设卡（仅 name 与 summary 必填）
{cli_cmd} persona create --name "严谨审查员" --summary "专注代码审查与边界检查" --reply-rules "先给结论后给细节" --json
{cli_cmd} persona clone <persona_id> --json

# 注入到系统提示词指定位置（top=顶部第0号规则 / before:N / after:N / bottom）
{cli_cmd} persona apply --platform antigravity <persona_id> --anchor top --json
{cli_cmd} persona clear --platform antigravity --json
```
"#
    )
}

fn build_companion_skill_item(
    roots: &DiscoveryRoots,
    config: &AppConfig,
    target_platform: PlatformId,
    skill_name: &str,
) -> SkillItem {
    let mut companion_platforms = BTreeMap::new();
    for p in PlatformId::all() {
        let info = discover_platform(p, roots, config);
        if info.installed {
            let p_skills = adapter_for(p).user_skills_dir(roots);
            let has_cur = find_skill_md_in_dir(&p_skills.join(skill_name)).is_some();
            let has_legacy = skill_name == RAG_COMPANION_SKILL_NAME
                && find_skill_md_in_dir(&p_skills.join(LEGACY_RAG_COMPANION_SKILL_NAME)).is_some();
            companion_platforms.insert(p.as_str().to_string(), has_cur || has_legacy);
        }
    }

    let user_skills = adapter_for(target_platform).user_skills_dir(roots);
    let current_dir = user_skills.join(skill_name);
    let legacy_dir = (skill_name == RAG_COMPANION_SKILL_NAME)
        .then(|| user_skills.join(LEGACY_RAG_COMPANION_SKILL_NAME));
    let active_md = find_skill_md_in_dir(&current_dir).or_else(|| {
        legacy_dir
            .as_deref()
            .and_then(find_skill_md_in_dir)
    });
    let enabled = active_md.is_some();
    let md_path = active_md.unwrap_or_else(|| current_dir.join("SKILL.md"));
    let companion_md = if md_path.is_file() {
        fs::read_to_string(&md_path)
            .unwrap_or_else(|_| generate_companion_skill_markdown_for(roots, skill_name))
    } else {
        generate_companion_skill_markdown_for(roots, skill_name)
    };
    let desc = if skill_name == RAG_COMPANION_SKILL_NAME {
        "内置 RAG 记忆库与知识库查询 Skill：跨会话检索/写入 Tips 事实线索库与 Notes 用户画像库，支持 Antigravity / Codex / dsh 一键启停。"
    } else {
        "内置配套交互 Skill：支持一键安装到 Antigravity / Codex / dsh，方便智能体通过 CLI 直接协作。"
    };

    SkillItem {
        id: format!("companion:{skill_name}"),
        name: skill_name.to_string(),
        description: desc.to_string(),
        target_platform: target_platform.as_str().to_string(),
        source_platform: "builtin_companion".to_string(),
        source_label: "内置配套 · 全平台通用".to_string(),
        scope: SkillScope::Companion,
        enabled,
        readonly: false,
        is_companion: true,
        path: current_dir.to_string_lossy().to_string(),
        skill_md_path: md_path.to_string_lossy().to_string(),
        restriction: RestrictionScanResult::default(),
        has_conflict_in_target: false,
        token_count: estimate_tokens(&companion_md),
        metadata_token_count: estimate_tokens(&format!("{skill_name} {desc}")),
        companion_platforms,
    }
}

#[allow(clippy::too_many_arguments)]
fn build_skill_item(
    target_platform: PlatformId,
    dir_name: &str,
    dir_path: &Path,
    md_path: &Path,
    source_platform: &str,
    source_label: &str,
    scope: SkillScope,
    enabled: bool,
    readonly: bool,
    has_conflict_in_target: bool,
    config: &AppConfig,
    _active_dir: &Path,
) -> SkillItem {
    let content = fs::read_to_string(md_path).unwrap_or_default();
    let fm = split_frontmatter(&content);
    let display_name = fm.name.unwrap_or_else(|| dir_name.to_string());
    let description = fm
        .description
        .unwrap_or_else(|| extract_summary_line(&fm.body));

    let restriction = scan_skill_content(
        &content,
        &config.restriction_rules,
        target_platform,
        Some(source_platform),
    );
    let token_count = estimate_tokens(&content);
    let metadata_token_count = estimate_tokens(&format!("{display_name} {description}"));

    SkillItem {
        id: format!(
            "{}:{}:{}:{}",
            target_platform.as_str(),
            source_platform,
            if enabled { "on" } else { "off" },
            dir_name
        ),
        name: display_name,
        description,
        target_platform: target_platform.as_str().to_string(),
        source_platform: source_platform.to_string(),
        source_label: source_label.to_string(),
        scope,
        enabled,
        readonly,
        is_companion: false,
        path: dir_path.to_string_lossy().to_string(),
        skill_md_path: md_path.to_string_lossy().to_string(),
        restriction,
        has_conflict_in_target,
        token_count,
        metadata_token_count,
        companion_platforms: BTreeMap::new(),
    }
}

fn scan_skill_subdirs(dir: &Path) -> Vec<(String, PathBuf, PathBuf)> {
    let mut out = Vec::new();
    if !dir.is_dir() {
        return out;
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return out;
    };
    for entry in entries.flatten() {
        let p = entry.path();
        if !p.is_dir() {
            continue;
        }
        let name = entry.file_name().to_string_lossy().to_string();
        if name.starts_with('.') {
            continue;
        }
        if let Some(md) = find_skill_md_in_dir(&p) {
            out.push((name, p, md));
        }
    }
    out.sort_by(|a, b| a.0.to_lowercase().cmp(&b.0.to_lowercase()));
    out
}

fn find_skill_md_in_dir(dir: &Path) -> Option<PathBuf> {
    let upper = dir.join("SKILL.md");
    if upper.is_file() {
        return Some(upper);
    }
    let lower = dir.join("skill.md");
    if lower.is_file() {
        return Some(lower);
    }
    None
}

fn resolve_skill_md_path(path: &Path, roots: &DiscoveryRoots) -> Result<PathBuf> {
    if path.is_file() {
        return Ok(path.to_path_buf());
    }
    if path.is_dir() {
        if let Some(md) = find_skill_md_in_dir(path) {
            return Ok(md);
        }
    }
    let path_lossy = path.to_string_lossy();
    if path_lossy.contains(COMPANION_SKILL_NAME)
        || path_lossy.contains(RAG_COMPANION_SKILL_NAME)
        || path_lossy.contains(LEGACY_RAG_COMPANION_SKILL_NAME)
    {
        return Ok(path.join("SKILL.md"));
    }
    let _ = roots;
    Err(CoreError::not_found(format!(
        "未在路径下找到 SKILL.md: {}",
        path.display()
    )))
}

fn extract_summary_line(body: &str) -> String {
    for line in body.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') || trimmed.starts_with("```") {
            continue;
        }
        let cleaned = trimmed.trim_start_matches('-').trim_start_matches('*').trim();
        if !cleaned.is_empty() {
            return cleaned.chars().take(140).collect();
        }
    }
    "暂无描述".to_string()
}

fn resolve_target_name(
    roots: &DiscoveryRoots,
    target_platform: PlatformId,
    active_dir: &Path,
    base_name: &str,
    source_tag: &str,
    policy: ConflictPolicy,
) -> Result<String> {
    let target = active_dir.join(base_name);
    if !target.exists() {
        return Ok(base_name.to_string());
    }

    let suffix_base = format!("{base_name}__from_{source_tag}");
    match policy {
        ConflictPolicy::Ask => Err(CoreError::name_conflict(
            format!("目标目录中已存在同名 Skill「{base_name}」"),
            json!({
                "skill_name": base_name,
                "existing_path": target.to_string_lossy(),
                "suggested_rename": next_unique_dir_name(active_dir, &suffix_base),
            }),
        )),
        ConflictPolicy::Cancel => Err(CoreError::invalid_input("操作已取消")),
        ConflictPolicy::Rename => Ok(next_unique_dir_name(active_dir, &suffix_base)),
        ConflictPolicy::BackupAndOverwrite => {
            let backup_dir = roots.vault_disabled_dir(target_platform);
            fs::create_dir_all(&backup_dir)?;
            let backup_name = format!(
                "{}__overwritten_{}",
                base_name,
                Local::now().format("%Y%m%d_%H%M%S")
            );
            move_dir(&target, &backup_dir.join(backup_name))?;
            Ok(base_name.to_string())
        }
    }
}

fn next_unique_dir_name(parent: &Path, base: &str) -> String {
    if !parent.join(base).exists() {
        return base.to_string();
    }
    let mut idx = 2usize;
    loop {
        let candidate = format!("{base}_{idx}");
        if !parent.join(&candidate).exists() {
            return candidate;
        }
        idx += 1;
    }
}

fn extract_zip_to_stage(zip_path: &Path, stage_root: &Path) -> Result<(PathBuf, String)> {
    let file = File::open(zip_path)?;
    let mut archive = ZipArchive::new(file)?;
    let extract_root = stage_root.join("unzipped");
    fs::create_dir_all(&extract_root)?;

    for i in 0..archive.len() {
        let mut entry = archive.by_index(i)?;
        let Some(rel_path) = entry.enclosed_name().map(|p| p.to_path_buf()) else {
            return Err(CoreError::invalid_input("ZIP 包内包含不安全路径"));
        };
        let out_path = extract_root.join(rel_path);
        if entry.is_dir() {
            fs::create_dir_all(&out_path)?;
        } else {
            if let Some(parent) = out_path.parent() {
                fs::create_dir_all(parent)?;
            }
            let mut out_file = File::create(&out_path)?;
            std::io::copy(&mut entry, &mut out_file)?;
        }
    }

    // Case A: SKILL.md directly at zip root
    if find_skill_md_in_dir(&extract_root).is_some() {
        let stem = zip_path
            .file_stem()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_else(|| "imported-skill".to_string());
        return Ok((extract_root, sanitize_folder_name(&stem)));
    }

    // Case B: single subdirectory containing SKILL.md
    let subdirs: Vec<PathBuf> = fs::read_dir(&extract_root)?
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_dir() && !p.file_name().is_some_and(|n| n == "__MACOSX"))
        .collect();

    if subdirs.len() == 1 && find_skill_md_in_dir(&subdirs[0]).is_some() {
        let dir_name = subdirs[0]
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| "imported-skill".to_string());
        return Ok((subdirs[0].clone(), sanitize_folder_name(&dir_name)));
    }

    Err(CoreError::invalid_input(
        "ZIP 包结构无效：请在压缩包根目录或唯一一级子目录中包含 SKILL.md",
    ))
}

fn sanitize_folder_name(name: &str) -> String {
    let cleaned: String = name
        .trim()
        .chars()
        .map(|c| match c {
            '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' => '-',
            _ => c,
        })
        .collect();
    if cleaned.is_empty() {
        "skill".to_string()
    } else {
        cleaned
    }
}

pub fn copy_dir_all(src: &Path, dst: &Path) -> Result<()> {
    fs::create_dir_all(dst)?;
    for entry in fs::read_dir(src)? {
        let entry = entry?;
        let ty = entry.file_type()?;
        let target = dst.join(entry.file_name());
        if ty.is_dir() {
            copy_dir_all(&entry.path(), &target)?;
        } else {
            fs::copy(entry.path(), target)?;
        }
    }
    Ok(())
}

pub fn move_dir(src: &Path, dst: &Path) -> Result<()> {
    if let Some(parent) = dst.parent() {
        fs::create_dir_all(parent)?;
    }
    if fs::rename(src, dst).is_ok() {
        return Ok(());
    }
    copy_dir_all(src, dst)?;
    fs::remove_dir_all(src)?;
    Ok(())
}

fn platform_label(p: &str) -> &str {
    match p {
        "antigravity" => "反重力",
        "codex" => "Codex",
        "dsh" => "dsh",
        "shared_agents" => "~/.agents",
        _ => p,
    }
}

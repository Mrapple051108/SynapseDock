use crate::config::{DiscoveryRoots, write_atomic};
use crate::error::{CoreError, Result};
use crate::markdown::split_frontmatter;
use chrono::Local;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::fs;
use std::path::Path;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PersonaExtraSection {
    pub title: String,
    pub content: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PersonaCard {
    pub id: String,
    pub name: String,
    pub summary: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub role_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base_persona: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reply_rules: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tone_style: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub constraints: Option<String>,
    #[serde(default)]
    pub extra_sections: Vec<PersonaExtraSection>,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub accent_color: Option<String>,
    #[serde(default)]
    pub is_example: bool,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PersonaDraft {
    #[serde(default)]
    pub id: Option<String>,
    pub name: String,
    pub summary: String,
    #[serde(default)]
    pub role_name: Option<String>,
    #[serde(default)]
    pub base_persona: Option<String>,
    #[serde(default)]
    pub reply_rules: Option<String>,
    #[serde(default)]
    pub tone_style: Option<String>,
    #[serde(default)]
    pub constraints: Option<String>,
    #[serde(default)]
    pub extra_sections: Vec<PersonaExtraSection>,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub accent_color: Option<String>,
}

pub fn ensure_example_persona_if_empty(roots: &DiscoveryRoots) -> Result<()> {
    let dir = roots.personas_dir();
    fs::create_dir_all(&dir)?;
    let has_any = fs::read_dir(&dir)?
        .flatten()
        .any(|e| e.path().extension().and_then(|x| x.to_str()) == Some("json"));
    if !has_any {
        let example = build_reference_example_persona();
        save_persona_card(roots, &example)?;
    }
    Ok(())
}

pub fn create_reference_example_persona(roots: &DiscoveryRoots) -> Result<PersonaCard> {
    let existing = list_personas(roots)?;
    let mut card = build_reference_example_persona();
    let used_names: HashSet<String> = existing.iter().map(|p| p.name.clone()).collect();
    if used_names.contains(&card.name) {
        card.name = compute_cloned_name(&card.name, &used_names);
    }
    card.id = generate_persona_id(&card.name);
    save_persona_card(roots, &card)?;
    Ok(card)
}

pub fn build_reference_example_persona() -> PersonaCard {
    let now = Local::now().to_rfc3339();
    PersonaCard {
        id: "example_calm_architect".to_string(),
        name: "冷静架构师 · 示例人设".to_string(),
        summary: "参考示例人设卡：演示必填项（人设卡名称、简介，仅用于管理不注入）与选填项（含模型名字/称呼，将注入提示词），可一键复制修改。".to_string(),
        role_name: Some("墨衡".to_string()),
        base_persona: Some(
            "你是一位经验丰富、克制冷静的系统架构师与工程协作者。优先关注核心因果、边界条件、可维护性与真实工具输出，避免空泛寒暄与未经核实的主观猜测。".to_string(),
        ),
        reply_rules: Some(
            "- 先给明确结论与关键依据，再展开可执行步骤或代码细节\n- 涉及文件、符号、测试结果时必须基于本次会话实测输出\n- 遇到多方案取舍时，先给出推荐默认项并说明核心理由".to_string(),
        ),
        tone_style: Some(
            "冷静、简练、结构清晰、克制专业；中文为主，技术术语与路径保留原文。".to_string(),
        ),
        constraints: Some(
            "- 禁止编造未读取的文件路径或未执行的测试通过结论\n- 不在回复中堆砌冗余铺垫与重复客套".to_string(),
        ),
        extra_sections: vec![PersonaExtraSection {
            title: "默认输出模板".to_string(),
            content: "变更总结 -> 关键实现位置 -> 实测验证结果".to_string(),
        }],
        tags: vec!["示例".to_string(), "架构".to_string(), "工程".to_string()],
        accent_color: Some("#5B7B8C".to_string()),
        is_example: true,
        created_at: now.clone(),
        updated_at: now,
    }
}

pub fn list_personas(roots: &DiscoveryRoots) -> Result<Vec<PersonaCard>> {
    ensure_example_persona_if_empty(roots)?;
    let dir = roots.personas_dir();
    let mut cards = Vec::new();
    for entry in fs::read_dir(&dir)?.flatten() {
        let p = entry.path();
        if p.extension().and_then(|e| e.to_str()) != Some("json") {
            continue;
        }
        if let Ok(text) = fs::read_to_string(&p) {
            if let Ok(card) = serde_json::from_str::<PersonaCard>(&text) {
                cards.push(card);
            }
        }
    }
    cards.sort_by(|a, b| b.updated_at.cmp(&a.updated_at));
    Ok(cards)
}

pub fn get_persona(roots: &DiscoveryRoots, id: &str) -> Result<PersonaCard> {
    let path = roots.personas_dir().join(format!("{id}.json"));
    if !path.is_file() {
        return Err(CoreError::not_found(format!("未找到人设卡: {id}")));
    }
    let text = fs::read_to_string(&path)?;
    Ok(serde_json::from_str(&text)?)
}

pub fn upsert_persona(roots: &DiscoveryRoots, draft: PersonaDraft) -> Result<PersonaCard> {
    let card = build_card_from_draft(roots, draft, false)?;
    save_persona_card(roots, &card)?;
    Ok(card)
}

pub fn build_card_from_draft_preview(
    roots: &DiscoveryRoots,
    draft: PersonaDraft,
) -> Result<PersonaCard> {
    build_card_from_draft(roots, draft, true)
}

fn build_card_from_draft(
    roots: &DiscoveryRoots,
    draft: PersonaDraft,
    preview: bool,
) -> Result<PersonaCard> {
    let name = draft.name.trim().to_string();
    let summary = draft.summary.trim().to_string();
    if name.is_empty() {
        return Err(CoreError::invalid_input("人设名称不能为空（必填项）"));
    }
    if summary.is_empty() {
        return Err(CoreError::invalid_input("人设简介不能为空（必填项）"));
    }

    let now = Local::now().to_rfc3339();
    let existing = draft
        .id
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .and_then(|id| get_persona(roots, id).ok());

    let id = existing
        .as_ref()
        .map(|c| c.id.clone())
        .unwrap_or_else(|| {
            if preview {
                "preview".to_string()
            } else {
                generate_persona_id(&name)
            }
        });

    let extra_sections = draft
        .extra_sections
        .into_iter()
        .filter(|s| !s.title.trim().is_empty() && !s.content.trim().is_empty())
        .map(|s| PersonaExtraSection {
            title: s.title.trim().to_string(),
            content: s.content.trim().to_string(),
        })
        .collect();

    let tags = draft
        .tags
        .into_iter()
        .map(|t| t.trim().to_string())
        .filter(|t| !t.is_empty())
        .collect();

    Ok(PersonaCard {
        id,
        name,
        summary,
        role_name: normalize_optional(draft.role_name),
        base_persona: normalize_optional(draft.base_persona),
        reply_rules: normalize_optional(draft.reply_rules),
        tone_style: normalize_optional(draft.tone_style),
        constraints: normalize_optional(draft.constraints),
        extra_sections,
        tags,
        accent_color: normalize_optional(draft.accent_color),
        is_example: false,
        created_at: existing
            .as_ref()
            .map(|c| c.created_at.clone())
            .unwrap_or_else(|| now.clone()),
        updated_at: match existing {
            Some(card) if preview => card.updated_at,
            _ => now,
        },
    })
}

pub fn clone_persona(roots: &DiscoveryRoots, id: &str) -> Result<PersonaCard> {
    let source = get_persona(roots, id)?;
    let all = list_personas(roots)?;
    let used_names: HashSet<String> = all.iter().map(|c| c.name.clone()).collect();
    let new_name = compute_cloned_name(&source.name, &used_names);
    let now = Local::now().to_rfc3339();

    let cloned = PersonaCard {
        id: generate_persona_id(&new_name),
        name: new_name,
        summary: source.summary,
        role_name: source.role_name,
        base_persona: source.base_persona,
        reply_rules: source.reply_rules,
        tone_style: source.tone_style,
        constraints: source.constraints,
        extra_sections: source.extra_sections,
        tags: source.tags,
        accent_color: source.accent_color,
        is_example: false,
        created_at: now.clone(),
        updated_at: now,
    };

    save_persona_card(roots, &cloned)?;
    Ok(cloned)
}

pub fn delete_persona(roots: &DiscoveryRoots, id: &str) -> Result<()> {
    let path = roots.personas_dir().join(format!("{id}.json"));
    if !path.is_file() {
        return Err(CoreError::not_found(format!("未找到人设卡: {id}")));
    }
    fs::remove_file(path)?;
    Ok(())
}

pub fn export_persona(
    roots: &DiscoveryRoots,
    id: &str,
    dest_path: &Path,
    format: &str,
) -> Result<String> {
    let card = get_persona(roots, id)?;
    let is_md = format.eq_ignore_ascii_case("md")
        || dest_path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("md"));

    let out_file = if dest_path.is_dir() {
        let safe = sanitize_id_part(&card.name);
        if is_md {
            dest_path.join(format!("{safe}.persona.md"))
        } else {
            dest_path.join(format!("{safe}.persona.json"))
        }
    } else {
        dest_path.to_path_buf()
    };

    let content = if is_md {
        export_persona_markdown(&card)
    } else {
        serde_json::to_string_pretty(&card)?
    };
    write_atomic(&out_file, content.as_bytes())?;
    Ok(out_file.to_string_lossy().to_string())
}

pub fn import_persona(roots: &DiscoveryRoots, source_path: &Path) -> Result<PersonaCard> {
    if !source_path.is_file() {
        return Err(CoreError::not_found(format!(
            "导入的人设文件不存在: {}",
            source_path.display()
        )));
    }
    let raw = fs::read_to_string(source_path)?;
    let draft = if source_path
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("json"))
        || raw.trim_start().starts_with('{')
    {
        if let Ok(card) = serde_json::from_str::<PersonaCard>(&raw) {
            PersonaDraft {
                id: None,
                name: card.name,
                summary: card.summary,
                role_name: card.role_name,
                base_persona: card.base_persona,
                reply_rules: card.reply_rules,
                tone_style: card.tone_style,
                constraints: card.constraints,
                extra_sections: card.extra_sections,
                tags: card.tags,
                accent_color: card.accent_color,
            }
        } else {
            let mut d: PersonaDraft = serde_json::from_str(&raw)?;
            d.id = None;
            d
        }
    } else {
        parse_persona_markdown_to_draft(&raw)?
    };

    upsert_persona(roots, draft)
}

pub fn render_persona_markdown(card: &PersonaCard) -> String {
    let mut sections = Vec::new();
    if let Some(role_name) = card
        .role_name
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        sections.push(format!(
            "### 名字与称呼\n你的名字/称呼是「{role_name}」。当用户叫这个名字或称呼你时，请自然回应并保持以下人设。"
        ));
    }

    let standard_sections = [
        ("基本人设", &card.base_persona),
        ("回复规则", &card.reply_rules),
        ("语气与风格", &card.tone_style),
        ("边界与禁忌", &card.constraints),
    ];
    let extra_sections = card
        .extra_sections
        .iter()
        .map(|section| (section.title.as_str(), section.content.as_str()));
    for (title, content) in standard_sections
        .into_iter()
        .filter_map(|(title, content)| content.as_deref().map(|content| (title, content)))
        .chain(extra_sections)
    {
        let title = title.trim();
        let content = content.trim();
        if !title.is_empty() && !content.is_empty() {
            sections.push(format!("### {title}\n{content}"));
        }
    }

    if sections.is_empty() {
        String::new()
    } else {
        format!("{}\n", sections.join("\n\n"))
    }
}

pub fn compute_cloned_name(source_name: &str, existing_names: &HashSet<String>) -> String {
    let base = strip_numeric_suffix(source_name.trim());
    let mut k = 1usize;
    loop {
        let candidate = format!("{base} ({k})");
        if !existing_names.contains(&candidate) {
            return candidate;
        }
        k += 1;
    }
}

fn strip_numeric_suffix(name: &str) -> &str {
    if let Some(stripped) = name.strip_suffix(')') {
        if let Some(open_idx) = stripped.rfind(" (") {
            let digits = &stripped[open_idx + 2..];
            if !digits.is_empty() && digits.chars().all(|c| c.is_ascii_digit()) {
                return &name[..open_idx];
            }
        }
    }
    name
}

fn export_persona_markdown(card: &PersonaCard) -> String {
    let role_name_line = card
        .role_name
        .as_ref()
        .map(|rn| format!("role_name: \"{}\"\n", rn.replace('"', "'")))
        .unwrap_or_default();
    let tags_line = if card.tags.is_empty() {
        String::new()
    } else {
        format!("tags: {}\n", card.tags.join(", "))
    };
    let mut out = format!(
        "---\nname: \"{}\"\nsummary: \"{}\"\n{role_name_line}{tags_line}---\n\n",
        card.name.replace('"', "'"),
        card.summary.replace('"', "'")
    );
    if let Some(ref base) = card.base_persona {
        out.push_str(&format!("## 基本人设\n{}\n\n", base.trim()));
    }
    if let Some(ref rules) = card.reply_rules {
        out.push_str(&format!("## 回复规则\n{}\n\n", rules.trim()));
    }
    if let Some(ref tone) = card.tone_style {
        out.push_str(&format!("## 语气与风格\n{}\n\n", tone.trim()));
    }
    if let Some(ref constraints) = card.constraints {
        out.push_str(&format!("## 边界与禁忌\n{}\n\n", constraints.trim()));
    }
    for sec in &card.extra_sections {
        out.push_str(&format!("## {}\n{}\n\n", sec.title.trim(), sec.content.trim()));
    }
    out
}

fn parse_persona_markdown_to_draft(raw: &str) -> Result<PersonaDraft> {
    let fm = split_frontmatter(raw);
    let mut name = fm.name.unwrap_or_default();
    let mut summary = fm.description.unwrap_or_default();
    let mut role_name: Option<String> = None;
    let mut tags = Vec::new();
    for (k, v) in fm.fields {
        match k.to_ascii_lowercase().as_str() {
            "summary" if summary.is_empty() => summary = v,
            "role_name" => {
                let t = v.trim().to_string();
                if !t.is_empty() {
                    role_name = Some(t);
                }
            }
            "tags" => {
                tags = v
                    .split(',')
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty())
                    .collect();
            }
            _ => {}
        }
    }

    let mut base_persona = None;
    let mut reply_rules = None;
    let mut tone_style = None;
    let mut constraints = None;
    let mut extra_sections = Vec::new();

    let mut cur_title: Option<String> = None;
    let mut cur_buf = String::new();

    let flush = |title: Option<String>,
                 buf: &mut String,
                 role_name: &mut Option<String>,
                 base_persona: &mut Option<String>,
                 reply_rules: &mut Option<String>,
                 tone_style: &mut Option<String>,
                 constraints: &mut Option<String>,
                 extra_sections: &mut Vec<PersonaExtraSection>| {
        let Some(t) = title else {
            buf.clear();
            return;
        };
        let text = buf.trim().to_string();
        buf.clear();
        if text.is_empty() {
            return;
        }
        match t.trim() {
            "名字" | "名字与称呼" | "称呼" | "role_name" => *role_name = Some(text),
            "基本人设" | "base_persona" => *base_persona = Some(text),
            "回复规则" | "reply_rules" => *reply_rules = Some(text),
            "语气与风格" | "语气风格" | "tone_style" => *tone_style = Some(text),
            "边界与禁忌" | "禁忌约束" | "constraints" => *constraints = Some(text),
            other => extra_sections.push(PersonaExtraSection {
                title: other.to_string(),
                content: text,
            }),
        }
    };

    for line in fm.body.lines() {
        let trimmed = line.trim();
        if name.is_empty() && trimmed.starts_with("# ") {
            name = trimmed[2..].trim().to_string();
            continue;
        }
        if trimmed.starts_with("## ") {
            flush(
                cur_title.take(),
                &mut cur_buf,
                &mut role_name,
                &mut base_persona,
                &mut reply_rules,
                &mut tone_style,
                &mut constraints,
                &mut extra_sections,
            );
            cur_title = Some(trimmed[3..].trim().to_string());
        } else {
            if !cur_buf.is_empty() {
                cur_buf.push('\n');
            }
            cur_buf.push_str(line);
        }
    }
    flush(
        cur_title.take(),
        &mut cur_buf,
        &mut role_name,
        &mut base_persona,
        &mut reply_rules,
        &mut tone_style,
        &mut constraints,
        &mut extra_sections,
    );

    if name.trim().is_empty() || summary.trim().is_empty() {
        return Err(CoreError::parse(
            "Markdown 人设文件缺少必需的 frontmatter 字段: name 与 summary",
        ));
    }

    Ok(PersonaDraft {
        id: None,
        name,
        summary,
        role_name,
        base_persona,
        reply_rules,
        tone_style,
        constraints,
        extra_sections,
        tags,
        accent_color: None,
    })
}

fn save_persona_card(roots: &DiscoveryRoots, card: &PersonaCard) -> Result<()> {
    fs::create_dir_all(roots.personas_dir())?;
    let path = roots.personas_dir().join(format!("{}.json", card.id));
    let json = serde_json::to_string_pretty(card)?;
    write_atomic(&path, json.as_bytes())
}

fn normalize_optional(v: Option<String>) -> Option<String> {
    v.map(|s| s.trim().to_string()).filter(|s| !s.is_empty())
}

fn generate_persona_id(name: &str) -> String {
    let stamp = Local::now().format("%Y%m%d_%H%M%S_%3f");
    let slug = sanitize_id_part(name);
    if slug.is_empty() {
        format!("persona_{stamp}")
    } else {
        format!("{slug}_{stamp}")
    }
}

fn sanitize_id_part(s: &str) -> String {
    let ascii: String = s
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() {
                c.to_ascii_lowercase()
            } else if c == '_' || c == '-' {
                c
            } else {
                '_'
            }
        })
        .collect();
    let collapsed = ascii.trim_matches('_').to_string();
    collapsed.chars().take(28).collect()
}

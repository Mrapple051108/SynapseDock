use crate::config::{AppConfig, DiscoveryRoots};
use crate::error::Result;
use crate::platform::{PlatformId, effective_prompt_path};
use crate::prompt::extract_persona_block;
use crate::skill::list_skills;
use serde::{Deserialize, Serialize};
use std::fs;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModelContextPreset {
    pub id: String,
    pub name: String,
    pub max_tokens: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TokenSlice {
    pub id: String,
    pub label: String,
    pub tokens: usize,
    pub pct: f64,
    pub color_key: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SkillTokenItem {
    pub name: String,
    pub source_label: String,
    pub scope: String,
    pub token_count: usize,
    pub metadata_token_count: usize,
    pub share_of_skills_pct: f64,
    pub share_of_context_pct: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlatformTokenAnalytics {
    pub platform: String,
    pub max_context_tokens: usize,
    pub model_presets: Vec<ModelContextPreset>,
    pub system_prompt_total_tokens: usize,
    pub system_prompt_persona_tokens: usize,
    pub system_prompt_base_tokens: usize,
    pub system_prompt_persona_pct: f64,
    pub system_prompt_base_pct: f64,
    pub enabled_skills_count: usize,
    pub enabled_skills_total_tokens: usize,
    pub enabled_skills_metadata_tokens: usize,
    pub remaining_context_tokens: usize,
    pub context_slices: Vec<TokenSlice>,
    pub skill_breakdown: Vec<SkillTokenItem>,
}

pub fn estimate_tokens(text: &str) -> usize {
    if text.trim().is_empty() {
        return 0;
    }
    let mut weighted = 0.0_f64;
    for ch in text.chars() {
        let code = ch as u32;
        if (0x3000..=0x303F).contains(&code)
            || (0x3040..=0x30FF).contains(&code)
            || (0x4E00..=0x9FFF).contains(&code)
            || (0xAC00..=0xD7AF).contains(&code)
            || (0xFF00..=0xFFEF).contains(&code)
        {
            weighted += 0.75;
        } else if ch.is_ascii_alphanumeric() || ch.is_ascii_whitespace() {
            weighted += 0.25;
        } else {
            weighted += 0.50;
        }
    }
    (weighted.ceil() as usize).max(1)
}

pub fn model_presets_for_platform(platform: PlatformId) -> Vec<ModelContextPreset> {
    match platform {
        PlatformId::Antigravity => vec![
            ModelContextPreset {
                id: "gemini_1m".to_string(),
                name: "Gemini 4 (1M)".to_string(),
                max_tokens: 1_000_000,
            },
            ModelContextPreset {
                id: "std_200k".to_string(),
                name: "200K 标准窗口".to_string(),
                max_tokens: 200_000,
            },
            ModelContextPreset {
                id: "compact_128k".to_string(),
                name: "128K 紧凑窗口".to_string(),
                max_tokens: 128_000,
            },
        ],
        PlatformId::Codex => vec![
            ModelContextPreset {
                id: "gpt_272k".to_string(),
                name: "GPT-6.2 (272K)".to_string(),
                max_tokens: 272_000,
            },
            ModelContextPreset {
                id: "std_200k".to_string(),
                name: "200K 窗口".to_string(),
                max_tokens: 200_000,
            },
            ModelContextPreset {
                id: "compact_128k".to_string(),
                name: "128K 窗口".to_string(),
                max_tokens: 128_000,
            },
        ],
        PlatformId::Dsh => vec![
            ModelContextPreset {
                id: "ds_128k".to_string(),
                name: "DeepSeek-V4 (128K)".to_string(),
                max_tokens: 128_000,
            },
            ModelContextPreset {
                id: "ds_64k".to_string(),
                name: "64K 窗口".to_string(),
                max_tokens: 64_000,
            },
            ModelContextPreset {
                id: "std_200k".to_string(),
                name: "200K 窗口".to_string(),
                max_tokens: 200_000,
            },
        ],
    }
}

pub fn compute_platform_token_analytics(
    roots: &DiscoveryRoots,
    config: &AppConfig,
    platform: PlatformId,
    max_context_override: Option<usize>,
    include_readonly: bool,
) -> Result<PlatformTokenAnalytics> {
    let model_presets = model_presets_for_platform(platform);
    let max_context_tokens = max_context_override
        .filter(|&v| v > 0)
        .unwrap_or(model_presets[0].max_tokens);

    let prompt_path = effective_prompt_path(platform, roots, config);
    let raw_prompt = if prompt_path.is_file() {
        fs::read_to_string(&prompt_path)?
    } else {
        String::new()
    };

    let (base_doc, persona_opt, _) = extract_persona_block(&raw_prompt);
    let system_prompt_base_tokens = estimate_tokens(&base_doc);
    let system_prompt_persona_tokens = persona_opt.as_deref().map(estimate_tokens).unwrap_or(0);
    let system_prompt_total_tokens = system_prompt_base_tokens + system_prompt_persona_tokens;

    let (system_prompt_persona_pct, system_prompt_base_pct) = if system_prompt_total_tokens == 0 {
        (0.0, 0.0)
    } else {
        let p_pct = round2(
            system_prompt_persona_tokens as f64 / system_prompt_total_tokens as f64 * 100.0,
        );
        let b_pct = round2((100.0 - p_pct).max(0.0));
        (p_pct, b_pct)
    };

    let skills = list_skills(roots, config, platform, false, include_readonly)?;
    let enabled_skills: Vec<_> = skills.into_iter().filter(|s| s.enabled).collect();
    let enabled_skills_count = enabled_skills.len();
    let enabled_skills_total_tokens: usize = enabled_skills.iter().map(|s| s.token_count).sum();
    let enabled_skills_metadata_tokens: usize = enabled_skills
        .iter()
        .map(|s| s.metadata_token_count)
        .sum();

    let used_tokens = system_prompt_total_tokens + enabled_skills_total_tokens;
    let remaining_context_tokens = max_context_tokens.saturating_sub(used_tokens);
    let denom = max_context_tokens.max(used_tokens).max(1) as f64;

    let context_slices = vec![
        TokenSlice {
            id: "prompt_base".to_string(),
            label: "系统提示词 (非人设)".to_string(),
            tokens: system_prompt_base_tokens,
            pct: round2(system_prompt_base_tokens as f64 / denom * 100.0),
            color_key: "accent".to_string(),
        },
        TokenSlice {
            id: "prompt_persona".to_string(),
            label: "系统提示词 (人设)".to_string(),
            tokens: system_prompt_persona_tokens,
            pct: round2(system_prompt_persona_tokens as f64 / denom * 100.0),
            color_key: "violet".to_string(),
        },
        TokenSlice {
            id: "enabled_skills".to_string(),
            label: "已启用 Skill".to_string(),
            tokens: enabled_skills_total_tokens,
            pct: round2(enabled_skills_total_tokens as f64 / denom * 100.0),
            color_key: "cyan".to_string(),
        },
        TokenSlice {
            id: "remaining".to_string(),
            label: "剩余可用上下文".to_string(),
            tokens: remaining_context_tokens,
            pct: round2(remaining_context_tokens as f64 / denom * 100.0),
            color_key: "muted".to_string(),
        },
    ];

    let skills_denom = enabled_skills_total_tokens.max(1) as f64;
    let mut skill_breakdown: Vec<SkillTokenItem> = enabled_skills
        .into_iter()
        .map(|s| SkillTokenItem {
            name: s.name,
            source_label: s.source_label,
            scope: serde_json::to_value(s.scope)
                .ok()
                .and_then(|v| v.as_str().map(|x| x.to_string()))
                .unwrap_or_else(|| "user".to_string()),
            token_count: s.token_count,
            metadata_token_count: s.metadata_token_count,
            share_of_skills_pct: if enabled_skills_total_tokens > 0 {
                round2(s.token_count as f64 / skills_denom * 100.0)
            } else {
                0.0
            },
            share_of_context_pct: round2(s.token_count as f64 / denom * 100.0),
        })
        .collect();

    skill_breakdown.sort_by(|a, b| {
        b.token_count
            .cmp(&a.token_count)
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });

    Ok(PlatformTokenAnalytics {
        platform: platform.as_str().to_string(),
        max_context_tokens,
        model_presets,
        system_prompt_total_tokens,
        system_prompt_persona_tokens,
        system_prompt_base_tokens,
        system_prompt_persona_pct,
        system_prompt_base_pct,
        enabled_skills_count,
        enabled_skills_total_tokens,
        enabled_skills_metadata_tokens,
        remaining_context_tokens,
        context_slices,
        skill_breakdown,
    })
}

fn round2(val: f64) -> f64 {
    (val * 100.0).round() / 100.0
}

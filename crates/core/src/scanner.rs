use crate::platform::PlatformId;
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RestrictionRule {
    pub id: String,
    pub target_platform: String,
    pub name: String,
    pub pattern: String,
    pub description: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RestrictionMatch {
    pub target_platform: String,
    pub rule_id: String,
    pub rule_name: String,
    pub matched_text: String,
    pub line_number: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct RestrictionScanResult {
    pub detected_platforms: Vec<String>,
    pub matches: Vec<RestrictionMatch>,
    pub is_restricted_for_current: bool,
    pub warning_summary: String,
}

pub fn default_restriction_rules() -> Vec<RestrictionRule> {
    vec![
        // Antigravity strong platform signatures
        RestrictionRule {
            id: "agy_gemini_dir".into(),
            target_platform: "antigravity".into(),
            name: "Antigravity 配置路径 (.gemini/)".into(),
            pattern: r"(?i)\.gemini[/\\]".into(),
            description: "引用了反重力专属配置目录 .gemini/".into(),
        },
        RestrictionRule {
            id: "agy_builtin_path".into(),
            target_platform: "antigravity".into(),
            name: "Antigravity 内置路径".into(),
            pattern: r"(?i)antigravity[/\\](builtin|brain)".into(),
            description: "引用了反重力内置路径结构".into(),
        },
        RestrictionRule {
            id: "agy_tools".into(),
            target_platform: "antigravity".into(),
            name: "Antigravity 专属工具调用".into(),
            pattern: r"\b(invoke_subagent|update_focus|update_steps|exit_plan_mode|enter_plan_mode|ArtifactMetadata|browser_sandbox)\b".into(),
            description: "依赖反重力内部工具或工作流协议".into(),
        },
        RestrictionRule {
            id: "agy_prompt_file".into(),
            target_platform: "antigravity".into(),
            name: "GEMINI.md 引用".into(),
            pattern: r"\bGEMINI\.md\b".into(),
            description: "显式指向反重力 GEMINI.md 提示词文件".into(),
        },
        // Codex strong platform signatures
        RestrictionRule {
            id: "codex_dir".into(),
            target_platform: "codex".into(),
            name: "Codex 配置路径 (.codex/)".into(),
            pattern: r"(?i)\.codex[/\\]".into(),
            description: "引用了 Codex 专属配置目录 .codex/".into(),
        },
        RestrictionRule {
            id: "codex_env_tools".into(),
            target_platform: "codex".into(),
            name: "Codex 专属文件与工具".into(),
            pattern: r"\b(AGENTS\.md|CODEX_HOME|apply_patch|codex_hooks)\b".into(),
            description: "依赖 Codex 专属环境变量、提示词文件或补丁工具".into(),
        },
        // dsh strong platform signatures
        RestrictionRule {
            id: "dsh_dir".into(),
            target_platform: "dsh".into(),
            name: "dsh 配置路径 (.dsh/)".into(),
            pattern: r"(?i)\.dsh[/\\]".into(),
            description: "引用了 dsh 专属配置目录 .dsh/".into(),
            },
        RestrictionRule {
            id: "dsh_exclusive_files".into(),
            target_platform: "dsh".into(),
            name: "dsh 专属模块与提示词".into(),
            pattern: r"\b(prompt-inject\.md|dsh-market|dsh-ops|dsh-runtimes|dsh-napcat-keeper)\b".into(),
            description: "依赖 dsh 专属提示词文件或运行组件".into(),
        },
    ]
}

pub fn scan_skill_content(
    markdown: &str,
    rules: &[RestrictionRule],
    current_platform: PlatformId,
    source_platform: Option<&str>,
) -> RestrictionScanResult {
    let mut compiled = Vec::with_capacity(rules.len());
    for rule in rules {
        if let Ok(re) = Regex::new(&rule.pattern) {
            compiled.push((rule, re));
        }
    }

    let mut detected = BTreeSet::new();
    let mut matches = Vec::new();
    let mut seen_keys = BTreeSet::new();

    for (idx, line) in markdown.lines().enumerate() {
        let line_number = idx + 1;
        for (rule, re) in &compiled {
            if let Some(m) = re.find(line) {
                detected.insert(rule.target_platform.clone());
                let dedup_key = (rule.id.clone(), m.as_str().to_string());
                if seen_keys.insert(dedup_key) && matches.len() < 32 {
                    matches.push(RestrictionMatch {
                        target_platform: rule.target_platform.clone(),
                        rule_id: rule.id.clone(),
                        rule_name: rule.name.clone(),
                        matched_text: m.as_str().to_string(),
                        line_number,
                    });
                }
            }
        }
    }

    let detected_platforms: Vec<String> = detected.into_iter().collect();
    let current_str = current_platform.as_str();

    // Restricted for current platform if:
    // 1) Strong signatures were found and none of them include current_platform, OR
    // 2) The skill originates from another specific platform (codex/dsh/antigravity) and contains that origin platform's strong signatures while current_platform is not in detected_platforms.
    let has_strong_other = !detected_platforms.is_empty()
        && !detected_platforms.iter().any(|p| p == current_str);
    let source_restricted = source_platform
        .map(|sp| {
            sp != current_str
                && sp != "shared_agents"
                && sp != "builtin_companion"
                && detected_platforms.iter().any(|p| p == sp)
                && !detected_platforms.iter().any(|p| p == current_str)
        })
        .unwrap_or(false);

    let is_restricted_for_current = has_strong_other || source_restricted;

    let warning_summary = if is_restricted_for_current {
        let target_names: Vec<String> = detected_platforms
            .iter()
            .map(|p| {
                PlatformId::from_str_opt(p)
                    .map(|pid| pid.display_name().to_string())
                    .unwrap_or_else(|| p.clone())
            })
            .collect();
        format!(
            "检测到该 Skill 包含 {} 专属特征，可能不完全适用于当前平台（{}）。",
            target_names.join(" / "),
            current_platform.display_name()
        )
    } else if !detected_platforms.is_empty() {
        let names: Vec<String> = detected_platforms
            .iter()
            .map(|p| {
                PlatformId::from_str_opt(p)
                    .map(|pid| pid.display_name().to_string())
                    .unwrap_or_else(|| p.clone())
            })
            .collect();
        format!("检测到平台特征：{}", names.join(" / "))
    } else {
        String::new()
    };

    RestrictionScanResult {
        detected_platforms,
        matches,
        is_restricted_for_current,
        warning_summary,
    }
}

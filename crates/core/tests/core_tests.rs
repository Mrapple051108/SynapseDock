use agent_manage_core::AppEngine;
use agent_manage_core::config::{DiscoveryRoots, InjectionMode};
use agent_manage_core::ffi::{am_dispatch, am_free_string, dispatch_json_str};
use agent_manage_core::markdown::{parse_markdown_blocks, render_markdown_html, split_frontmatter};
use agent_manage_core::persona::{
    PersonaDraft, build_card_from_draft_preview, render_persona_markdown,
};
use agent_manage_core::platform::PlatformId;
use agent_manage_core::prompt::{extract_persona_block, parse_markdown_headings};
use agent_manage_core::quota::{QuotaSnapshotRecord, parse_dsh_usage, save_quota_snapshots};
use agent_manage_core::scanner::{default_restriction_rules, scan_skill_content};
use agent_manage_core::skill::{COMPANION_SKILL_NAME, ConflictPolicy};
use agent_manage_core::tokens::estimate_tokens;
use std::ffi::{CStr, CString};
use std::fs;
use std::path::Path;
use tempfile::TempDir;

fn setup_fake_env() -> (TempDir, DiscoveryRoots) {
    let tmp = TempDir::new().unwrap();
    let home = tmp.path().join("home");
    let data = tmp.path().join("data");

    // Antigravity
    let agy_skills = home.join(".gemini").join("config").join("skills");
    fs::create_dir_all(agy_skills.join("codex-subagent")).unwrap();
    fs::write(
        agy_skills.join("codex-subagent").join("SKILL.md"),
        "---\nname: codex-subagent\ndescription: Delegate backend work to codex CLI\n---\nUse `codex` CLI when implementing backend services.\n",
    )
    .unwrap();

    fs::create_dir_all(
        home.join(".gemini")
            .join("antigravity")
            .join("builtin")
            .join("skills")
            .join("plugin"),
    )
    .unwrap();
    fs::write(
        home.join(".gemini")
            .join("antigravity")
            .join("builtin")
            .join("skills")
            .join("plugin")
            .join("SKILL.md"),
        "---\nname: plugin\ndescription: builtin\n---\nBuiltin plugin guide.\n",
    )
    .unwrap();

    fs::write(
        home.join(".gemini").join("config").join("GEMINI.md"),
        "# Global Rules\n\n## 1. Execution\nKeep things crisp.\n\n```markdown\n# Not A Real Heading Inside Fence\n```\n\n## 2. Output\nBe concise.\n",
    )
    .unwrap();

    // Codex
    let codex_skills = home.join(".codex").join("skills");
    fs::create_dir_all(codex_skills.join("hatch-pet")).unwrap();
    fs::write(
        codex_skills.join("hatch-pet").join("SKILL.md"),
        "---\nname: hatch-pet\ndescription: Codex pet skill\n---\nReads ~/.codex/AGENTS.md and uses apply_patch.\n",
    )
    .unwrap();
    fs::write(home.join(".codex").join("AGENTS.md"), "# Codex Agents\n").unwrap();

    // dsh
    let dsh_skills = home.join(".dsh").join("skills");
    fs::create_dir_all(dsh_skills.join("minimax-image")).unwrap();
    fs::write(
        dsh_skills.join("minimax-image").join("SKILL.md"),
        "---\nname: minimax-image\ndescription: dsh image skill\n---\nGenerates images smoothly without platform lock.\n",
    )
    .unwrap();
    fs::create_dir_all(dsh_skills.join("dsh-only-tool")).unwrap();
    fs::write(
        dsh_skills.join("dsh-only-tool").join("SKILL.md"),
        "---\nname: dsh-only-tool\ndescription: dsh exclusive\n---\nModifies ~/.dsh/prompt-inject.md directly.\n",
    )
    .unwrap();
    fs::write(home.join(".dsh").join("prompt-inject.md"), "# DSH Prompt\n").unwrap();

    let roots = DiscoveryRoots::for_tests(home, data);
    (tmp, roots)
}

#[test]
fn test_platform_auto_discovery() {
    let (_tmp, roots) = setup_fake_env();
    let engine = AppEngine::from_roots(roots).unwrap();
    let platforms = engine.discover_platforms();
    assert_eq!(platforms.len(), 3);
    assert!(platforms.iter().all(|p| p.installed));
    let agy = platforms.iter().find(|p| p.id == "antigravity").unwrap();
    assert!(agy.write_supported);
    let codex = platforms.iter().find(|p| p.id == "codex").unwrap();
    assert!(codex.write_supported);
    let dsh = platforms.iter().find(|p| p.id == "dsh").unwrap();
    assert!(dsh.write_supported);
}

#[test]
fn test_regex_scanner_avoids_false_positives_and_catches_real_restrictions() {
    let rules = default_restriction_rules();

    // Antigravity's codex-subagent mentions "codex" in prose -> must NOT trigger codex restriction!
    let agy_codex_doc = "---\nname: codex-subagent\n---\nDelegate backend work to `codex` CLI.\n";
    let res1 = scan_skill_content(agy_codex_doc, &rules, PlatformId::Antigravity, Some("antigravity"));
    assert!(!res1.is_restricted_for_current);
    assert!(res1.detected_platforms.is_empty());

    // Skill using ~/.codex/ and apply_patch when current platform is Antigravity -> MUST trigger warning!
    let codex_only_doc = "---\nname: hatch-pet\n---\nInspect ~/.codex/config.toml and invoke apply_patch.\n";
    let res2 = scan_skill_content(codex_only_doc, &rules, PlatformId::Antigravity, Some("codex"));
    assert!(res2.is_restricted_for_current);
    assert!(res2.detected_platforms.contains(&"codex".to_string()));

    // Skill using ~/.dsh/prompt-inject.md -> MUST trigger dsh warning!
    let dsh_only_doc = "Edit .dsh/prompt-inject.md for dsh-market.\n";
    let res3 = scan_skill_content(dsh_only_doc, &rules, PlatformId::Antigravity, Some("dsh"));
    assert!(res3.is_restricted_for_current);
    assert!(res3.detected_platforms.contains(&"dsh".to_string()));
}

#[test]
fn test_skill_vault_enable_disable_cross_platform_import_export_and_companion() {
    let (tmp, roots) = setup_fake_env();
    let mut engine = AppEngine::from_roots(roots.clone()).unwrap();

    // Disable own skill -> moves to vault
    let disabled_path = engine
        .set_skill_enabled(
            PlatformId::Antigravity,
            "codex-subagent",
            false,
            false,
            ConflictPolicy::Ask,
        )
        .unwrap();
    assert!(Path::new(&disabled_path).is_dir());
    assert!(
        !roots
            .home_dir
            .join(".gemini/config/skills/codex-subagent")
            .exists()
    );

    // Re-enable own skill -> moves back
    let reenabled_path = engine
        .set_skill_enabled(
            PlatformId::Antigravity,
            "codex-subagent",
            true,
            false,
            ConflictPolicy::Ask,
        )
        .unwrap();
    assert!(Path::new(&reenabled_path).is_dir());

    // Cross-platform restricted skill requires force_restricted=true
    let dsh_restricted_dir = roots.home_dir.join(".dsh/skills/dsh-only-tool");
    let err = engine
        .enable_external_skill(
            PlatformId::Antigravity,
            "dsh",
            &dsh_restricted_dir,
            false,
            ConflictPolicy::Ask,
        )
        .unwrap_err();
    assert_eq!(err.code, "PLATFORM_RESTRICTION_WARNING");

    // Force enable copies without moving source
    let copied_path = engine
        .enable_external_skill(
            PlatformId::Antigravity,
            "dsh",
            &dsh_restricted_dir,
            true,
            ConflictPolicy::Ask,
        )
        .unwrap();
    assert!(Path::new(&copied_path).is_dir());
    assert!(dsh_restricted_dir.is_dir()); // Source untouched!

    // Conflict handling: enabling again with Ask -> NAME_CONFLICT, Rename -> __from_dsh
    let conflict_err = engine
        .enable_external_skill(
            PlatformId::Antigravity,
            "dsh",
            &dsh_restricted_dir,
            true,
            ConflictPolicy::Ask,
        )
        .unwrap_err();
    assert_eq!(conflict_err.code, "NAME_CONFLICT");

    let renamed_path = engine
        .enable_external_skill(
            PlatformId::Antigravity,
            "dsh",
            &dsh_restricted_dir,
            true,
            ConflictPolicy::Rename,
        )
        .unwrap();
    assert!(renamed_path.ends_with("dsh-only-tool__from_dsh"));

    // Export as zip and re-import with rename
    let export_zip = tmp.path().join("exported.zip");
    engine
        .export_skill(&Path::new(&copied_path).to_path_buf(), &export_zip, true)
        .unwrap();
    assert!(export_zip.is_file());
    let imported = engine
        .import_skill(PlatformId::Antigravity, &export_zip, ConflictPolicy::Rename)
        .unwrap();
    assert!(Path::new(&imported.installed_path).is_dir());

    // Built-in companion skill works across ALL platforms including Codex & dsh
    for p in [PlatformId::Antigravity, PlatformId::Codex, PlatformId::Dsh] {
        let p_dir = engine.toggle_companion_skill(p, true).unwrap();
        assert!(Path::new(&p_dir).join("SKILL.md").is_file());
    }
    let list = engine.list_skills(PlatformId::Antigravity, true, true).unwrap();
    let companion = list.iter().find(|s| s.name == COMPANION_SKILL_NAME).unwrap();
    assert_eq!(companion.companion_platforms.get("codex"), Some(&true));
    assert_eq!(companion.companion_platforms.get("dsh"), Some(&true));
}

#[test]
fn test_prompt_sections_backup_restore_and_persona_injection() {
    let (tmp, roots) = setup_fake_env();
    let mut engine = AppEngine::from_roots(roots.clone()).unwrap();

    let info = engine.get_prompt_info(PlatformId::Antigravity).unwrap();
    // Fenced heading "# Not A Real Heading Inside Fence" must be ignored!
    assert_eq!(info.sections.len(), 3);
    assert_eq!(info.sections[0].title, "Global Rules");
    assert_eq!(info.sections[1].title, "1. Execution");
    assert_eq!(info.sections[2].title, "2. Output");

    // Seeded example persona exists
    let personas = engine.list_personas().unwrap();
    assert_eq!(personas.len(), 1);
    assert!(personas[0].is_example);

    // Validation: empty name or summary rejected; optional fields can be omitted
    let invalid = engine.upsert_persona(PersonaDraft {
        id: None,
        name: "   ".into(),
        summary: "ok".into(),
        role_name: None,
        base_persona: None,
        reply_rules: None,
        tone_style: None,
        constraints: None,
        extra_sections: vec![],
        tags: vec![],
        accent_color: None,
    });
    assert!(invalid.is_err());

    let custom = engine
        .upsert_persona(PersonaDraft {
            id: None,
            name: "极简助手".into(),
            summary: "用于快速选卡的简介".into(),
            role_name: Some(" 星澜 ".into()),
            base_persona: None,
            reply_rules: None,
            tone_style: None,
            constraints: None,
            extra_sections: vec![],
            tags: vec![],
            accent_color: None,
        })
        .unwrap();

    let rendered = render_persona_markdown(&custom);
    assert_eq!(
        rendered,
        "### 名字与称呼\n你的名字/称呼是「星澜」。当用户叫这个名字或称呼你时，请自然回应并保持以下人设。\n"
    );
    assert!(!rendered.contains(&custom.name));
    assert!(!rendered.contains(&custom.summary));

    // Clone produces (1), then (2)
    let clone1 = engine.clone_persona(&custom.id).unwrap();
    assert_eq!(clone1.name, "极简助手 (1)");
    assert_eq!(clone1.role_name.as_deref(), Some("星澜"));
    let clone2 = engine.clone_persona(&clone1.id).unwrap();
    assert_eq!(clone2.name, "极简助手 (2)");

    for format in ["json", "md"] {
        let path = tmp.path().join(format!("persona.{format}"));
        engine.export_persona(&custom.id, &path, format).unwrap();
        let imported = engine.import_persona(&path).unwrap();
        assert_eq!(imported.role_name.as_deref(), Some("星澜"));
        assert_eq!(imported.name, custom.name);
        assert_eq!(imported.summary, custom.summary);
    }

    let section_path = tmp.path().join("persona-section.md");
    fs::write(
        &section_path,
        "---\nname: 节标题示例\nsummary: 导入说明\n---\n\n## 称呼\n小墨\n",
    )
    .unwrap();
    let imported = engine.import_persona(&section_path).unwrap();
    assert_eq!(imported.role_name.as_deref(), Some("小墨"));

    // Inject at Rule 0 (top)
    let after_top = engine
        .apply_persona(
            PlatformId::Antigravity,
            &custom.id,
            "top",
            InjectionMode::Anchor,
        )
        .unwrap();
    assert!(after_top.has_baseline);
    assert!(after_top.injected_in_file);
    assert!(after_top.preview_content.starts_with("<!-- AGENT_MANAGE:PERSONA:BEGIN"));
    assert!(after_top.preview_content.contains("# Global Rules"));
    assert!(
        after_top
            .preview_content
            .contains("### 名字与称呼\n你的名字/称呼是「星澜」")
    );
    assert!(!after_top.preview_content.contains(&custom.name));
    assert!(!after_top.preview_content.contains(&custom.summary));

    // Move injection before section 3 ("2. Output")
    let after_sec = engine
        .apply_persona(
            PlatformId::Antigravity,
            &clone1.id,
            "before:3",
            InjectionMode::Anchor,
        )
        .unwrap();
    let idx_persona = after_sec.preview_content.find("「星澜」").unwrap();
    let idx_output = after_sec.preview_content.find("## 2. Output").unwrap();
    assert!(idx_persona < idx_output);
    assert!(!after_sec.preview_content.contains("极简助手 (1)"));
    assert!(!after_sec.preview_content.contains(&clone1.summary));

    // Restore original baseline
    let restored = engine
        .restore_prompt_backup(PlatformId::Antigravity, "baseline")
        .unwrap();
    assert!(!restored.injected_in_file);
    assert!(restored.preview_content.starts_with("# Global Rules"));
}

#[test]
fn test_management_only_persona_replaces_legacy_block_and_clears() {
    let (_tmp, roots) = setup_fake_env();
    let mut engine = AppEngine::from_roots(roots).unwrap();
    let platform = PlatformId::Antigravity;
    let original = engine.get_prompt_info(platform).unwrap();
    let card = engine
        .upsert_persona(PersonaDraft {
            id: None,
            name: "management-only".into(),
            summary: "Management description".into(),
            role_name: None,
            base_persona: None,
            reply_rules: None,
            tone_style: None,
            constraints: None,
            extra_sections: vec![],
            tags: vec![],
            accent_color: None,
        })
        .unwrap();
    assert_eq!(render_persona_markdown(&card), "");
    assert!(card.id.starts_with(&card.name));

    let end_marker = "<!-- AGENT_MANAGE:PERSONA:END -->";
    let legacy_marker = format!(
        "<!-- AGENT_MANAGE:PERSONA:BEGIN id=\"{}\" name=\"{}\" -->",
        card.id, card.name
    );
    fs::write(
        &original.prompt_path,
        format!(
            "{legacy_marker}\n{}\n{end_marker}\n\n{}",
            card.summary, original.preview_content
        ),
    )
    .unwrap();

    let diff = engine
        .preview_persona_diff(platform, &card.id, "top", InjectionMode::Anchor)
        .unwrap();
    assert_eq!(diff.before_highlight_start, Some(0));
    assert_eq!(diff.before_highlight_end, Some(3));
    assert_eq!(diff.before_lines[0], legacy_marker);
    assert_eq!(diff.before_lines[2], end_marker);
    assert_eq!(diff.after_highlight_start, 0);
    assert_eq!(diff.after_highlight_end, 2);
    assert!(diff.after_lines[0].starts_with("<!-- AGENT_MANAGE:PERSONA:BEGIN id=\""));
    assert_eq!(diff.after_lines[1], end_marker);

    let applied = engine
        .apply_persona(platform, &card.id, "top", InjectionMode::Anchor)
        .unwrap();
    assert!(applied.injected_in_file);
    assert!(!applied.preview_content.contains(&card.name));
    assert!(!applied.preview_content.contains(&card.summary));
    assert!(!applied.preview_content.contains(" name=\""));
    assert!(
        applied
            .preview_content
            .lines()
            .eq(diff.after_lines.iter().map(String::as_str))
    );

    let identical = engine
        .preview_persona_diff(platform, &card.id, "top", InjectionMode::Anchor)
        .unwrap();
    assert_eq!(identical.before_highlight_start, Some(0));
    assert_eq!(identical.before_highlight_end, Some(2));
    assert_eq!(identical.after_highlight_start, 0);
    assert_eq!(identical.after_highlight_end, 2);

    let cleared = engine.clear_persona(platform).unwrap();
    assert!(!cleared.injected_in_file);
    assert!(cleared.active_persona.is_none());
    assert_eq!(
        cleared.preview_content.trim_end(),
        original.preview_content.trim_end()
    );
}

#[test]
fn test_parse_headings_ignores_fences() {
    let md = "# Title\n~~~\n# Fake\n~~~\n## Real Sub\n";
    let secs = parse_markdown_headings(md);
    assert_eq!(secs.len(), 2);
    assert_eq!(secs[0].title, "Title");
    assert_eq!(secs[1].title, "Real Sub");
}

#[test]
fn test_ffi_dispatch_roundtrip() {
    let (tmp, roots) = setup_fake_env();
    let out = dispatch_json_str(
        r#"{"action":"discover_platforms","payload":{}}"#,
        Some(roots.clone()),
    )
    .unwrap();
    assert_eq!(out.as_array().unwrap().len(), 3);

    let preview = dispatch_json_str(
        r#"{"action":"preview_persona_markdown","payload":{"name":"Management title","summary":"Management description","role_name":" 星澜 "}}"#,
        Some(roots),
    )
    .unwrap();
    let markdown = preview["markdown"].as_str().unwrap();
    assert!(markdown.starts_with("### 名字与称呼\n你的名字/称呼是「星澜」"));
    assert!(!markdown.contains("Management title"));
    assert!(!markdown.contains("Management description"));

    // Also test raw C ABI am_dispatch + am_free_string with invalid request
    let request = serde_json::json!({
        "action": "unknown_xyz",
        "data_dir": tmp.path().join("ffi-data"),
    });
    let c_req = CString::new(request.to_string()).unwrap();
    unsafe {
        let ptr = am_dispatch(c_req.as_ptr());
        assert!(!ptr.is_null());
        let resp_str = CStr::from_ptr(ptr).to_str().unwrap().to_string();
        am_free_string(ptr);
        assert!(resp_str.contains(r#""ok":false"#));
    }
}

#[test]
fn test_markdown_renderer_handles_multiline_frontmatter_nested_code_and_tables() {
    let md = "---   \r\nname: demo-skill\r\ndescription: >-\r\n  Line one\r\n  Line two\r\n---  \r\n# Heading\r\n- Item 1\r\n  ```bash\r\n  echo \"<script>alert(1)</script>\"\r\n  ```\r\n> Quote block\r\n\r\n| ColA | ColB |\r\n| --- | --- |\r\n| 1 | 2 |\r\n";
    let fm = split_frontmatter(md);
    assert_eq!(fm.name.as_deref(), Some("demo-skill"));
    assert_eq!(fm.description.as_deref(), Some("Line one Line two"));

    let html = render_markdown_html(md, "light");
    assert!(html.contains("<pre "));
    assert!(html.contains("&lt;script&gt;"));
    assert!(html.contains("<tbody><tr>"));
    assert!(html.contains("</tbody></table>"));
    // No nested table wrapper inside list item
    assert!(!html.contains("<li style=\"margin:3px 0;\"><table"));
}

#[test]
fn test_quota_dsh_parsing_and_snapshot_deduplication() {
    let (tmp, roots) = setup_fake_env();
    let dsh_usage = tmp.path().join("usage.json");
    fs::write(
        &dsh_usage,
        r#"{
            "date": "2026-12-07",
            "lastBalance": 54.28,
            "todayUsage": 1.25,
            "history": { "2026-12-06": 2.5, "2026-12-07": 1.25 },
            "accounting": {
                "active": "book1",
                "books": {
                    "book1": {
                        "currency": "CNY",
                        "days": {
                            "2026-12-06": { "lastUnits": 5553000000, "debitUnits": 250000000, "creditUnits": 0 },
                            "2026-12-07": { "lastUnits": 5428000000, "debitUnits": 125000000, "creditUnits": 0 }
                        }
                    }
                }
            },
            "events": [
                { "model": "deepseek-flash", "cost": 2.5, "tokens": 10000 },
                { "model": "deepseek-v4", "cost": 1.25, "tokens": 5000 }
            ]
        }"#,
    )
    .unwrap();

    let parsed = parse_dsh_usage(&dsh_usage);
    assert!(parsed.found);
    assert_eq!(parsed.balance, 54.28);
    assert_eq!(parsed.daily_spend.len(), 2);
    assert_eq!(parsed.daily_balance.len(), 2);
    assert_eq!(parsed.models[0].model, "deepseek-flash");
    assert_eq!(parsed.total_tokens, 15000);

    // Snapshot deduplication within 10 mins
    let rec = QuotaSnapshotRecord {
        ts: chrono::Local::now().to_rfc3339(),
        platform: "codex".into(),
        primary_pct: Some(5.0),
        secondary_pct: Some(12.0),
        balance: None,
        today_usage: None,
    };
    let h1 = save_quota_snapshots(&roots, std::slice::from_ref(&rec)).unwrap();
    assert_eq!(h1.len(), 1);
    let h2 = save_quota_snapshots(&roots, std::slice::from_ref(&rec)).unwrap();
    assert_eq!(h2.len(), 1);
}

#[test]
fn test_token_estimation_and_platform_token_analytics() {
    assert_eq!(estimate_tokens("   \n\t "), 0);
    let en = estimate_tokens("hello world rust");
    let zh = estimate_tokens("你好世界测试上下文");
    let code = estimate_tokens("fn main() { println!(\"ok\"); }");
    assert!(en >= 3);
    assert!(zh >= 5);
    assert!(code >= 5);

    let (_tmp, roots) = setup_fake_env();
    let mut engine = AppEngine::from_roots(roots).unwrap();
    let personas = engine.list_personas().unwrap();
    let p_id = personas[0].id.clone();

    engine
        .apply_persona(PlatformId::Antigravity, &p_id, "line:2", InjectionMode::Anchor)
        .unwrap();

    let stats = engine
        .get_platform_token_stats(PlatformId::Antigravity, Some(100_000), false)
        .unwrap();
    assert_eq!(stats.max_context_tokens, 100_000);
    assert!(stats.system_prompt_persona_tokens > 0);
    assert!(stats.system_prompt_base_tokens > 0);
    assert_eq!(
        stats.system_prompt_total_tokens,
        stats.system_prompt_persona_tokens + stats.system_prompt_base_tokens
    );
    assert_eq!(stats.enabled_skills_count, 1);
    assert!(stats.enabled_skills_total_tokens > 0);
    assert_eq!(stats.context_slices.len(), 4);
    assert_eq!(
        stats.system_prompt_total_tokens
            + stats.enabled_skills_total_tokens
            + stats.remaining_context_tokens,
        stats.max_context_tokens
    );
}

#[test]
fn test_markdown_block_chunking_and_line_diff_preview() {
    let mut long_code = String::from("---\nname: chunk-test\n---\n# Title\n```rust\n");
    for i in 1..=95 {
        long_code.push_str(&format!("let x_{i} = {i};\n"));
    }
    long_code.push_str("```\n\n| A | B |\n|---|---|\n| 1 | 2 |\n");

    let blocks = parse_markdown_blocks(&long_code, "light");
    assert_eq!(blocks[0].kind, "frontmatter");
    assert_eq!(blocks[1].kind, "heading");
    let code_blocks: Vec<_> = blocks.iter().filter(|b| b.kind == "code").collect();
    assert_eq!(code_blocks.len(), 3); // 45 + 45 + 5 lines
    assert_eq!(code_blocks[0].language, "rust");
    assert_eq!(code_blocks[1].language, "rust (续)");

    let (_tmp, roots) = setup_fake_env();
    let mut engine = AppEngine::from_roots(roots).unwrap();
    let personas = engine.list_personas().unwrap();
    let p_id = personas[0].id.clone();

    // Pure read-only diff preview should not mutate disk
    let diff = engine
        .preview_persona_diff(PlatformId::Antigravity, &p_id, "line:2", InjectionMode::Anchor)
        .unwrap();
    assert!(diff.changed);
    assert!(diff.before_highlight_start.is_none());
    assert!(diff.after_highlight_end > diff.after_highlight_start);
    let info_before = engine.get_prompt_info(PlatformId::Antigravity).unwrap();
    assert!(!info_before.injected_in_file);

    // Apply at line:2 and verify extract_persona_block + re-open diff highlights existing block in before pane
    let applied = engine
        .apply_persona(PlatformId::Antigravity, &p_id, "line:2", InjectionMode::Anchor)
        .unwrap();
    assert_eq!(applied.current_insert_line, Some(2));
    let (_, block_opt, line_opt) = extract_persona_block(&applied.preview_content);
    assert!(block_opt.is_some());
    assert!(line_opt.is_some());

    let diff2 = engine
        .preview_persona_diff(PlatformId::Antigravity, &p_id, "line:0", InjectionMode::Anchor)
        .unwrap();
    assert!(diff2.before_highlight_start.is_some());
    assert!(diff2.before_highlight_end.is_some());
    assert_eq!(diff2.after_marker_line, 0);
}

fn edited_persona_draft(id: Option<String>) -> PersonaDraft {
    serde_json::from_value(serde_json::json!({
        "id": id,
        "name": " Edited card ",
        "summary": " Edited summary ",
        "role_name": " 星澜 ",
        "base_persona": " Updated instructions. ",
        "tone_style": " ",
        "extra_sections": [
            { "title": " Details ", "content": " Keep this. " },
            { "title": " Empty ", "content": " " }
        ],
        "tags": [" engineering ", " "],
        "accent_color": " #123456 "
    }))
    .unwrap()
}

#[test]
fn test_preview_persona_draft_diff_is_read_only() {
    let (_tmp, roots) = setup_fake_env();
    let platform = PlatformId::Antigravity;
    let mut engine = AppEngine::from_roots(roots.clone()).unwrap();
    let card = engine.list_personas().unwrap().remove(0);
    let applied = engine
        .apply_persona(platform, &card.id, "top", InjectionMode::Anchor)
        .unwrap();
    let card_path = roots.personas_dir().join(format!("{}.json", card.id));
    let card_before = fs::read(&card_path).unwrap();
    let prompt_before = fs::read(&applied.prompt_path).unwrap();
    let config_before = fs::read(roots.config_file()).unwrap();
    let draft = edited_persona_draft(Some(card.id.clone()));

    for (field, message) in [
        ("name", "人设名称不能为空（必填项）"),
        ("summary", "人设简介不能为空（必填项）"),
    ] {
        let mut invalid = serde_json::to_value(&draft).unwrap();
        invalid[field] = serde_json::json!("   ");
        let err = engine
            .preview_persona_draft_diff(
                platform,
                serde_json::from_value(invalid).unwrap(),
                "top",
                InjectionMode::Anchor,
            )
            .unwrap_err();
        assert_eq!(err.message, message);
    }

    let preview_card = build_card_from_draft_preview(&roots, draft.clone()).unwrap();
    assert_eq!(preview_card.id, card.id);
    assert_eq!(preview_card.created_at, card.created_at);
    assert_eq!(preview_card.updated_at, card.updated_at);
    assert_eq!(preview_card.role_name.as_deref(), Some("星澜"));
    assert_eq!(preview_card.tone_style, None);
    assert_eq!(preview_card.extra_sections.len(), 1);
    assert_eq!(preview_card.extra_sections[0].title, "Details");
    assert_eq!(preview_card.tags, ["engineering"]);
    assert_eq!(preview_card.accent_color.as_deref(), Some("#123456"));

    let diff = engine
        .preview_persona_draft_diff(platform, draft, "line:2", InjectionMode::Anchor)
        .unwrap();
    assert!(diff.changed);
    assert_eq!(diff.persona_id, card.id);
    assert_eq!(diff.persona_name, "Edited card");
    assert_eq!(diff.before_highlight_start, Some(0));
    assert_eq!(diff.after_marker_line, 2);
    assert!(diff.before_lines.iter().any(|line| line.contains("墨衡")));
    assert!(
        diff.after_lines
            .iter()
            .any(|line| line == "Updated instructions.")
    );
    assert_eq!(fs::read(&card_path).unwrap(), card_before);
    assert_eq!(fs::read(&applied.prompt_path).unwrap(), prompt_before);
    assert_eq!(fs::read(roots.config_file()).unwrap(), config_before);
}

#[test]
fn test_save_and_reapply_persona_updates_card_and_moves_injection() {
    let (_tmp, roots) = setup_fake_env();
    let platform = PlatformId::Antigravity;
    let mut engine = AppEngine::from_roots(roots.clone()).unwrap();
    let card = engine.list_personas().unwrap().remove(0);
    engine
        .apply_persona(platform, &card.id, "top", InjectionMode::Anchor)
        .unwrap();
    let draft = edited_persona_draft(Some(card.id.clone()));

    let err = engine
        .save_and_reapply_persona(
            platform,
            draft.clone(),
            "line:invalid",
            InjectionMode::Anchor,
        )
        .unwrap_err();
    assert_eq!(err.code, "INVALID_INPUT");
    assert_eq!(engine.get_persona(&card.id).unwrap().name, card.name);

    let diff = engine
        .preview_persona_draft_diff(platform, draft.clone(), "line:2", InjectionMode::Anchor)
        .unwrap();
    let result = engine
        .save_and_reapply_persona(platform, draft, "line:2", InjectionMode::Anchor)
        .unwrap();
    assert_eq!(result.persona.id, card.id);
    assert_eq!(result.persona.created_at, card.created_at);
    assert_eq!(result.persona.name, "Edited card");
    assert_eq!(result.persona.summary, "Edited summary");
    let saved = AppEngine::from_roots(roots)
        .unwrap()
        .get_persona(&card.id)
        .unwrap();
    assert_eq!(saved.name, result.persona.name);
    assert_eq!(saved.base_persona.as_deref(), Some("Updated instructions."));

    assert_eq!(result.prompt_info.current_insert_line, Some(2));
    let active = result.prompt_info.active_persona.unwrap();
    assert_eq!(active.persona_id, card.id);
    assert_eq!(active.persona_name, "Edited card");
    assert_eq!(active.anchor, "line:2");
    assert_eq!(active.mode, InjectionMode::Anchor);
    let prompt_on_disk = fs::read_to_string(result.prompt_info.prompt_path).unwrap();
    assert_eq!(prompt_on_disk.lines().collect::<Vec<_>>(), diff.after_lines);
}

#[test]
fn test_delete_active_persona_restores_baseline_and_clears_other_platforms() {
    let (_tmp, roots) = setup_fake_env();
    let platform = PlatformId::Antigravity;
    let mut engine = AppEngine::from_roots(roots.clone()).unwrap();
    let card = engine.list_personas().unwrap().remove(0);
    let prompt_path = roots.home_dir.join(".gemini/config/GEMINI.md");
    let original = fs::read(&prompt_path).unwrap();
    let applied = engine
        .apply_persona(platform, &card.id, "top", InjectionMode::Anchor)
        .unwrap();
    let codex_prompt = roots.home_dir.join(".codex/AGENTS.md");
    let original_codex_prompt = fs::read(&codex_prompt).unwrap();
    let mut codex_state = applied.active_persona.unwrap();
    codex_state.target_prompt_path = codex_prompt.to_string_lossy().into_owned();
    engine
        .config
        .active_personas
        .insert("codex".into(), codex_state);
    engine.config.save(&roots).unwrap();
    let edited_prompt = format!("{}\nEdited since injection.\n", applied.preview_content);
    fs::write(&prompt_path, edited_prompt).unwrap();

    let result = engine.delete_persona(&card.id).unwrap();
    assert_eq!(result.deleted, card.id);
    assert_eq!(result.restored_platforms, ["antigravity"]);
    assert!(
        !roots
            .personas_dir()
            .join(format!("{}.json", card.id))
            .exists()
    );
    assert_eq!(fs::read(&prompt_path).unwrap(), original);
    assert_eq!(fs::read(roots.baseline_file(platform)).unwrap(), original);
    assert_eq!(fs::read(&codex_prompt).unwrap(), original_codex_prompt);
    assert!(
        engine
            .get_prompt_info(platform)
            .unwrap()
            .active_persona
            .is_none()
    );
    assert!(
        AppEngine::from_roots(roots)
            .unwrap()
            .config
            .active_personas
            .is_empty()
    );
}

#[test]
fn test_delete_active_persona_clears_injection_when_baseline_is_missing() {
    let (_tmp, roots) = setup_fake_env();
    let platform = PlatformId::Antigravity;
    let mut engine = AppEngine::from_roots(roots.clone()).unwrap();
    let card = engine.list_personas().unwrap().remove(0);
    let original = engine.get_prompt_info(platform).unwrap().preview_content;
    engine
        .apply_persona(platform, &card.id, "top", InjectionMode::Anchor)
        .unwrap();
    fs::remove_file(roots.baseline_file(platform)).unwrap();

    let result = engine.delete_persona(&card.id).unwrap();
    assert!(result.restored_platforms.is_empty());
    let info = engine.get_prompt_info(platform).unwrap();
    assert!(info.active_persona.is_none());
    assert!(!info.injected_in_file);
    assert_eq!(info.preview_content.trim_end(), original.trim_end());
}

#[test]
fn test_delete_prompt_backups_validates_entire_batch_and_protects_baseline() {
    let (_tmp, roots) = setup_fake_env();
    let platform = PlatformId::Antigravity;
    let engine = AppEngine::from_roots(roots.clone()).unwrap();
    let snaps_dir = roots.snapshots_dir(platform);
    let baseline = roots.baseline_file(platform);
    let baseline_meta = roots.baseline_meta_file(platform);
    fs::write(&baseline, "original prompt").unwrap();
    fs::write(&baseline_meta, "original metadata").unwrap();
    for id in ["one", "two", "three"] {
        fs::write(snaps_dir.join(format!("{id}.md")), "snapshot").unwrap();
        fs::write(snaps_dir.join(format!("{id}.meta.json")), "metadata").unwrap();
    }
    fs::write(snaps_dir.join("missing.meta.json"), "orphan metadata").unwrap();

    let err = engine.delete_prompt_backups(platform, &[]).unwrap_err();
    assert_eq!(err.message, "请至少选择一个要删除的快照");
    for (invalid, message) in [
        ("baseline", "原版基线备份受保护，不允许删除"),
        (" Baseline.MD ", "原版基线备份受保护，不允许删除"),
        ("../baseline", "无效的快照 ID: ../baseline"),
        ("..\\baseline", "无效的快照 ID: ..\\baseline"),
        ("C:backup", "无效的快照 ID: C:backup"),
        (" ", "无效的快照 ID: "),
    ] {
        let err = engine
            .delete_prompt_backups(platform, &["one".into(), invalid.into()])
            .unwrap_err();
        assert_eq!(err.message, message);
        assert!(snaps_dir.join("one.md").is_file());
        assert!(snaps_dir.join("one.meta.json").is_file());
    }

    let single = engine
        .delete_prompt_backups(platform, &["one".into()])
        .unwrap();
    assert_eq!(single.deleted_ids, ["one"]);
    assert!(single.missing_ids.is_empty());
    let batch_ids = [" three ", "missing", "two", "three", "one", "missing"].map(str::to_string);
    let batch = engine.delete_prompt_backups(platform, &batch_ids).unwrap();
    assert_eq!(batch.deleted_ids, ["three", "two"]);
    assert_eq!(batch.missing_ids, ["missing", "one"]);
    for id in ["one", "two", "three"] {
        assert!(!snaps_dir.join(format!("{id}.md")).exists());
        assert!(!snaps_dir.join(format!("{id}.meta.json")).exists());
    }
    assert!(snaps_dir.join("missing.meta.json").is_file());
    assert_eq!(fs::read_to_string(baseline).unwrap(), "original prompt");
    assert_eq!(
        fs::read_to_string(baseline_meta).unwrap(),
        "original metadata"
    );
}

#[test]
fn test_ffi_persona_draft_and_backup_actions() {
    let (_tmp, roots) = setup_fake_env();
    let call = |action, payload| {
        dispatch_json_str(
            &serde_json::json!({ "action": action, "payload": payload }).to_string(),
            Some(roots.clone()),
        )
    };
    let mut flat_draft = serde_json::to_value(edited_persona_draft(None)).unwrap();
    flat_draft["platform"] = serde_json::json!("antigravity");
    let preview = call("preview_persona_draft_diff", flat_draft).unwrap();
    assert_eq!(preview["anchor"], "top");
    assert_eq!(preview["persona_id"], "preview");
    assert!(!roots.data_dir.exists());

    let saved = call(
        "save_and_reapply_persona",
        serde_json::json!({
            "platform": "antigravity",
            "draft": edited_persona_draft(None),
            "mode": "replace_all"
        }),
    )
    .unwrap();
    assert_eq!(
        saved["prompt_info"]["active_persona"]["mode"],
        "replace_all"
    );
    let deleted = call(
        "delete_persona",
        serde_json::json!({ "id": saved["persona"]["id"] }),
    )
    .unwrap();
    assert_eq!(deleted["deleted"], saved["persona"]["id"]);
    assert_eq!(
        deleted["restored_platforms"],
        serde_json::json!(["antigravity"])
    );

    let snaps_dir = roots.snapshots_dir(PlatformId::Antigravity);
    fs::write(snaps_dir.join("one.md"), "snapshot").unwrap();
    let err = call(
        "delete_prompt_backups",
        serde_json::json!({
            "platform": "antigravity", "backup_ids": ["one", 42], "backup_id": "one"
        }),
    )
    .unwrap_err();
    assert_eq!(err.code, "INVALID_INPUT");
    assert!(snaps_dir.join("one.md").is_file());
    let deleted = call(
        "delete_prompt_backups",
        serde_json::json!({
            "platform": "antigravity", "backup_id": "one"
        }),
    )
    .unwrap();
    assert_eq!(deleted["deleted_ids"], serde_json::json!(["one"]));
    let deleted = call(
        "delete_prompt_backups",
        serde_json::json!({
            "platform": "antigravity", "backup_ids": ["one", "two"]
        }),
    )
    .unwrap();
    assert_eq!(deleted["missing_ids"], serde_json::json!(["one", "two"]));
}

#[test]
fn test_rag_companion_skill_rename_toggle_and_disabled_detail_preview() {
    let (_tmp, roots) = setup_fake_env();
    let engine = AppEngine::from_roots(roots.clone()).unwrap();

    // Seed a legacy agent-manage-rag directory to verify seamless migration & cleanup
    let legacy_dir = roots
        .home_dir
        .join(".gemini")
        .join("config")
        .join("skills")
        .join("agent-manage-rag");
    fs::create_dir_all(&legacy_dir).unwrap();
    fs::write(legacy_dir.join("SKILL.md"), "---\nname: agent-manage-rag\n---\nlegacy").unwrap();

    let skills = engine
        .list_skills(PlatformId::Antigravity, false, false)
        .unwrap();
    // Should only show canonical rag-memory-kb (no duplicate legacy item)
    assert!(skills.iter().all(|s| s.name != "agent-manage-rag"));
    let rag_item = skills
        .iter()
        .find(|s| s.name == "rag-memory-kb")
        .expect("rag-memory-kb companion should exist");
    assert!(rag_item.is_companion);
    assert!(rag_item.enabled);

    // Disabling must remove legacy dir too AND reading detail afterward must NOT fail with SKILL.md not found!
    engine
        .toggle_companion_skill_named(PlatformId::Antigravity, "rag-memory-kb", false)
        .unwrap();
    assert!(!legacy_dir.exists());

    let skills_after = engine
        .list_skills(PlatformId::Antigravity, false, false)
        .unwrap();
    let rag_disabled = skills_after
        .iter()
        .find(|s| s.name == "rag-memory-kb")
        .unwrap();
    assert!(!rag_disabled.enabled);

    let detail = engine
        .read_skill_detail(
            &std::path::PathBuf::from(&rag_disabled.path),
            PlatformId::Antigravity,
            Some(&rag_disabled.source_platform),
            Some("dark"),
        )
        .unwrap();
    assert_eq!(detail.name, "rag-memory-kb");
    assert!(detail.raw_markdown.contains("name: rag-memory-kb"));

    // Enabling writes canonical rag-memory-kb/SKILL.md
    let enabled_path = engine
        .toggle_companion_skill_named(PlatformId::Antigravity, "rag-memory-kb", true)
        .unwrap();
    assert!(std::path::Path::new(&enabled_path).join("SKILL.md").is_file());
}

#[test]
fn test_codex_and_dsh_full_write_skills_and_persona_lifecycle() {
    let (_tmp, roots) = setup_fake_env();
    // Add a readonly .system skill in Codex to verify system builtin remains readonly
    let codex_sys = roots
        .home_dir
        .join(".codex")
        .join("skills")
        .join(".system")
        .join("sys-helper");
    fs::create_dir_all(&codex_sys).unwrap();
    fs::write(
        codex_sys.join("SKILL.md"),
        "---\nname: sys-helper\ndescription: builtin\n---\nSystem helper.\n",
    )
    .unwrap();

    let mut engine = AppEngine::from_roots(roots.clone()).unwrap();
    let card = engine.list_personas().unwrap().remove(0);

    for (platform, own_skill, prompt_rel) in [
        (PlatformId::Codex, "hatch-pet", ".codex/AGENTS.md"),
        (PlatformId::Dsh, "dsh-only-tool", ".dsh/prompt-inject.md"),
    ] {
        // 1. User skills are writable; Codex .system remains readonly
        let listed = engine.list_skills(platform, false, true).unwrap();
        let own = listed.iter().find(|s| s.name == own_skill).unwrap();
        assert!(own.enabled);
        assert!(!own.readonly);
        if platform == PlatformId::Codex {
            let sys = listed.iter().find(|s| s.name == "sys-helper").unwrap();
            assert!(sys.readonly);
        }

        // 2. Disable -> vault -> re-enable roundtrip
        let disabled_path = engine
            .set_skill_enabled(platform, own_skill, false, false, ConflictPolicy::Ask)
            .unwrap();
        assert!(std::path::Path::new(&disabled_path).is_dir());
        let after_disable = engine.list_skills(platform, false, false).unwrap();
        assert!(
            !after_disable
                .iter()
                .find(|s| s.name == own_skill)
                .unwrap()
                .enabled
        );
        let enabled_path = engine
            .set_skill_enabled(platform, own_skill, true, false, ConflictPolicy::Ask)
            .unwrap();
        assert!(std::path::Path::new(&enabled_path).is_dir());

        // 3. Cross-platform skill enable from Antigravity into Codex/dsh
        let agy_skill_dir = roots
            .home_dir
            .join(".gemini")
            .join("config")
            .join("skills")
            .join("codex-subagent");
        let installed_path = engine
            .enable_external_skill(
                platform,
                "antigravity",
                &agy_skill_dir,
                true,
                ConflictPolicy::Rename,
            )
            .unwrap();
        assert!(std::path::Path::new(&installed_path).is_dir());

        // 4. Prompt backup, persona diff preview, anchor injection, baseline & clear
        let prompt_path = roots.home_dir.join(prompt_rel);
        let original = fs::read_to_string(&prompt_path).unwrap();

        let diff = engine
            .preview_persona_diff(platform, &card.id, "top", InjectionMode::Anchor)
            .unwrap();
        assert!(diff.changed);

        let applied = engine
            .apply_persona(platform, &card.id, "top", InjectionMode::Anchor)
            .unwrap();
        assert!(applied.has_baseline);
        assert!(applied.injected_in_file);
        assert!(applied.active_persona.is_some());

        let cleared = engine.clear_persona(platform).unwrap();
        assert!(!cleared.injected_in_file);
        assert!(cleared.active_persona.is_none());
        assert_eq!(cleared.preview_content.trim_end(), original.trim_end());

        // Restore from baseline explicitly works too
        let restored = engine.restore_prompt_backup(platform, "baseline").unwrap();
        assert_eq!(restored.preview_content.trim_end(), original.trim_end());
    }
}

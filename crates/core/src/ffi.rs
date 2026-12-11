use crate::config::{AppConfig, DiscoveryRoots, InjectionMode};
use crate::error::{CoreError, Result};
use crate::persona::{PersonaCard, PersonaDraft, render_persona_markdown};
use crate::platform::PlatformId;
use crate::skill::ConflictPolicy;
use crate::{AppEngine, CORE_VERSION};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::ffi::{CStr, CString};
use std::fs;
use std::io;
use std::os::raw::c_char;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::PathBuf;

static VERSION_CSTR: &[u8] = concat!(env!("CARGO_PKG_VERSION"), "\0").as_bytes();

#[derive(Debug, Deserialize)]
struct DispatchRequest {
    action: String,
    #[serde(default)]
    payload: Value,
    #[serde(default)]
    data_dir: Option<String>,
}

#[derive(Debug, Serialize)]
struct DispatchResponse {
    ok: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    data: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<crate::error::ErrorPayload>,
}

#[unsafe(no_mangle)]
pub extern "C" fn am_version() -> *const c_char {
    VERSION_CSTR.as_ptr() as *const c_char
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn am_free_string(ptr: *mut c_char) {
    if !ptr.is_null() {
        unsafe {
            let _ = CString::from_raw(ptr);
        }
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn am_log_debug(
    level: *const c_char,
    category: *const c_char,
    message: *const c_char,
) {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        if level.is_null() || category.is_null() || message.is_null() {
            return;
        }
        let lvl = unsafe { CStr::from_ptr(level) }.to_string_lossy();
        let cat = unsafe { CStr::from_ptr(category) }.to_string_lossy();
        let msg = unsafe { CStr::from_ptr(message) }.to_string_lossy();
        crate::settings::log_external(&lvl, &cat, &msg);
    }));
}

#[unsafe(no_mangle)]
pub extern "C" fn am_shutdown() {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        crate::rag::server::shutdown_all_embedded_daemons();
    }));
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn am_dispatch(request_json: *const c_char) -> *mut c_char {
    crate::settings::install_panic_hook();
    let mut action_name = String::from("<unknown>");
    let result = catch_unwind(AssertUnwindSafe(|| {
        if request_json.is_null() {
            return Err(CoreError::invalid_input("request_json 不能为空指针"));
        }
        let c_str = unsafe { CStr::from_ptr(request_json) };
        let req_str = c_str
            .to_str()
            .map_err(|e| CoreError::parse(format!("无效的 UTF-8 请求: {e}")))?;
        if let Ok(v) = serde_json::from_str::<Value>(req_str) {
            if let Some(a) = v.get("action").and_then(Value::as_str) {
                action_name = a.to_string();
            }
        }
        dispatch_json_str(req_str, None)
    }));

    let json_text = match result {
        Ok(Ok(val)) => serde_json::to_string(&DispatchResponse {
            ok: true,
            data: Some(val),
            error: None,
        })
        .unwrap_or_else(|e| {
            format!(r#"{{"ok":false,"error":{{"code":"SERIALIZE_ERROR","message":"{e}"}}}}"#)
        }),
        Ok(Err(err)) => {
            crate::settings::log_error(
                "FFI",
                &format!("action={} code={} message={}", action_name, err.code, err.message),
            );
            serde_json::to_string(&DispatchResponse {
                ok: false,
                data: None,
                error: Some(err.to_payload()),
            })
            .unwrap_or_else(|e| {
                format!(r#"{{"ok":false,"error":{{"code":"SERIALIZE_ERROR","message":"{e}"}}}}"#)
            })
        }
        Err(panic_payload) => {
            let detail = if let Some(s) = panic_payload.downcast_ref::<&str>() {
                (*s).to_string()
            } else if let Some(s) = panic_payload.downcast_ref::<String>() {
                s.clone()
            } else {
                "unknown panic".to_string()
            };
            crate::settings::log_error(
                "FFI_PANIC",
                &format!("action={} panic={}", action_name, detail),
            );
            let msg = match crate::settings::active_log_file_path() {
                Some(p) => format!("Rust 内核发生未捕获异常（已写入日志 {}）", p.display()),
                None => "Rust 内核发生未捕获异常（可在 setting.yml 中将 debug 设为 true 查看 logs 详情）".to_string(),
            };
            serde_json::to_string(&DispatchResponse {
                ok: false,
                data: None,
                error: Some(CoreError::internal(msg).with_details(json!({ "action": action_name, "panic": detail })).to_payload()),
            })
            .unwrap_or_else(|_| {
                r#"{"ok":false,"error":{"code":"PANIC","message":"panic"}}"#.to_string()
            })
        }
    };

    let clean = json_text.replace('\0', "");
    CString::new(clean)
        .unwrap_or_else(|_| CString::new(r#"{"ok":false,"error":{"code":"FFI_ERROR","message":"cstring"}}"#).unwrap())
        .into_raw()
}

pub fn dispatch_json_str(
    request_json: &str,
    roots_override: Option<DiscoveryRoots>,
) -> Result<Value> {
    let req: DispatchRequest = serde_json::from_str(request_json)?;
    let mut engine = if req.action == "preview_persona_draft_diff" {
        // The normal startup path can rewrite config and seed persona files.
        let roots = match roots_override {
            Some(roots) => roots,
            None => DiscoveryRoots::detect(req.data_dir.map(PathBuf::from))?,
        };
        let config = match fs::read_to_string(roots.config_file()) {
            Ok(content) => serde_json::from_str(&content)?,
            Err(err) if err.kind() == io::ErrorKind::NotFound => AppConfig::default(),
            Err(err) => return Err(err.into()),
        };
        AppEngine { roots, config }
    } else if let Some(roots) = roots_override {
        AppEngine::from_roots(roots)?
    } else {
        AppEngine::open(req.data_dir.map(PathBuf::from))?
    };
    dispatch_action(&mut engine, &req.action, req.payload)
}

pub fn dispatch_action(engine: &mut AppEngine, action: &str, payload: Value) -> Result<Value> {
    match action {
        "get_app_state" => Ok(serde_json::to_value(engine.app_state())?),
        "get_version" => Ok(json!({ "version": CORE_VERSION })),
        "set_theme" => {
            let theme = req_str(&payload, "theme")?;
            let saved = engine.set_theme(&theme)?;
            Ok(json!({ "theme": saved }))
        }
        "discover_platforms" => Ok(serde_json::to_value(engine.discover_platforms())?),
        "get_quota_analytics" => {
            let live_refresh = opt_bool(&payload, "live_refresh").unwrap_or(false);
            Ok(serde_json::to_value(
                engine.get_quota_analytics(live_refresh)?,
            )?)
        }
        "get_platform_token_stats" => {
            let platform = PlatformId::parse(&req_str(&payload, "platform")?)?;
            let max_context_tokens = payload
                .get("max_context_tokens")
                .and_then(|v| v.as_u64())
                .map(|v| v as usize);
            let include_readonly = opt_bool(&payload, "include_readonly").unwrap_or(false);
            Ok(serde_json::to_value(engine.get_platform_token_stats(
                platform,
                max_context_tokens,
                include_readonly,
            )?)?)
        }
        "list_skills" => {
            let platform = PlatformId::parse(&opt_str(&payload, "platform").unwrap_or_else(|| "antigravity".into()))?;
            let include_other = opt_bool(&payload, "include_other").unwrap_or(false);
            let include_readonly = opt_bool(&payload, "include_readonly").unwrap_or(true);
            Ok(serde_json::to_value(engine.list_skills(
                platform,
                include_other,
                include_readonly,
            )?)?)
        }
        "get_skill_detail" => {
            let path = PathBuf::from(req_str(&payload, "path")?);
            let platform = PlatformId::parse(&opt_str(&payload, "platform").unwrap_or_else(|| "antigravity".into()))?;
            let source_platform = opt_str(&payload, "source_platform");
            let theme = opt_str(&payload, "theme");
            Ok(serde_json::to_value(engine.read_skill_detail(
                &path,
                platform,
                source_platform.as_deref(),
                theme.as_deref(),
            )?)?)
        }
        "set_skill_enabled" => {
            let platform = PlatformId::parse(&req_str(&payload, "platform")?)?;
            let skill_name = req_str(&payload, "skill_name")?;
            let enable = opt_bool(&payload, "enable")
                .ok_or_else(|| CoreError::invalid_input("缺少布尔参数 enable"))?;
            let force_restricted = opt_bool(&payload, "force_restricted").unwrap_or(false);
            let conflict_policy = ConflictPolicy::parse(opt_str(&payload, "conflict_policy").as_deref())?;
            let path = engine.set_skill_enabled(
                platform,
                &skill_name,
                enable,
                force_restricted,
                conflict_policy,
            )?;
            Ok(json!({ "path": path, "enabled": enable }))
        }
        "enable_external_skill" => {
            let platform = PlatformId::parse(&req_str(&payload, "platform")?)?;
            let source_platform = req_str(&payload, "source_platform")?;
            let source_path = PathBuf::from(req_str(&payload, "source_path")?);
            let force_restricted = opt_bool(&payload, "force_restricted").unwrap_or(false);
            let conflict_policy = ConflictPolicy::parse(opt_str(&payload, "conflict_policy").as_deref())?;
            let path = engine.enable_external_skill(
                platform,
                &source_platform,
                &source_path,
                force_restricted,
                conflict_policy,
            )?;
            Ok(json!({ "path": path }))
        }
        "import_skill" => {
            let platform = PlatformId::parse(&req_str(&payload, "platform")?)?;
            let source_path = PathBuf::from(req_str(&payload, "source_path")?);
            let conflict_policy = ConflictPolicy::parse(opt_str(&payload, "conflict_policy").as_deref())?;
            Ok(serde_json::to_value(engine.import_skill(
                platform,
                &source_path,
                conflict_policy,
            )?)?)
        }
        "export_skill" => {
            let skill_dir = PathBuf::from(req_str(&payload, "skill_dir")?);
            let dest_path = PathBuf::from(req_str(&payload, "dest_path")?);
            let as_zip = opt_bool(&payload, "as_zip").unwrap_or(true);
            let out = engine.export_skill(&skill_dir, &dest_path, as_zip)?;
            Ok(json!({ "exported_path": out }))
        }
        "toggle_companion_skill" => {
            let platform = PlatformId::parse(&req_str(&payload, "platform")?)?;
            let enable = opt_bool(&payload, "enable")
                .ok_or_else(|| CoreError::invalid_input("缺少布尔参数 enable"))?;
            let skill_name = opt_str(&payload, "skill_name")
                .unwrap_or_else(|| crate::skill::COMPANION_SKILL_NAME.to_string());
            let path = engine.toggle_companion_skill_named(platform, &skill_name, enable)?;
            Ok(json!({ "path": path, "enabled": enable, "skill_name": skill_name }))
        }
        "get_prompt_info" => {
            let platform = PlatformId::parse(&req_str(&payload, "platform")?)?;
            Ok(serde_json::to_value(engine.get_prompt_info(platform)?)?)
        }
        "set_custom_prompt_path" => {
            let platform = PlatformId::parse(&req_str(&payload, "platform")?)?;
            let custom_path = opt_str(&payload, "custom_path");
            Ok(serde_json::to_value(
                engine.set_custom_prompt_path(platform, custom_path)?,
            )?)
        }
        "create_prompt_backup" => {
            let platform = PlatformId::parse(&req_str(&payload, "platform")?)?;
            let reason = opt_str(&payload, "reason").unwrap_or_else(|| "manual".to_string());
            Ok(serde_json::to_value(
                engine.create_prompt_backup(platform, &reason)?,
            )?)
        }
        "list_prompt_backups" => {
            let platform = PlatformId::parse(&req_str(&payload, "platform")?)?;
            Ok(serde_json::to_value(engine.list_prompt_backups(platform)?)?)
        }
        "delete_prompt_backups" => {
            let platform = PlatformId::parse(&req_str(&payload, "platform")?)?;
            let ids = if let Some(ids) = payload.get("backup_ids").and_then(Value::as_array) {
                ids.iter()
                    .map(|id| {
                        id.as_str().map(str::to_string).ok_or_else(|| {
                            CoreError::invalid_input("backup_ids 中的快照 ID 必须为字符串")
                        })
                    })
                    .collect::<Result<Vec<_>>>()?
            } else {
                opt_str(&payload, "backup_id").into_iter().collect()
            };
            Ok(serde_json::to_value(
                engine.delete_prompt_backups(platform, &ids)?,
            )?)
        }
        "restore_prompt_backup" => {
            let platform = PlatformId::parse(&req_str(&payload, "platform")?)?;
            let backup_id = req_str(&payload, "backup_id")?;
            Ok(serde_json::to_value(
                engine.restore_prompt_backup(platform, &backup_id)?,
            )?)
        }
        "list_personas" => Ok(serde_json::to_value(engine.list_personas()?)?),
        "get_persona" => {
            let id = req_str(&payload, "id")?;
            Ok(serde_json::to_value(engine.get_persona(&id)?)?)
        }
        "upsert_persona" => {
            let draft_val = payload
                .get("draft")
                .cloned()
                .unwrap_or(payload);
            let draft: PersonaDraft = serde_json::from_value(draft_val)?;
            Ok(serde_json::to_value(engine.upsert_persona(draft)?)?)
        }
        "clone_persona" => {
            let id = req_str(&payload, "id")?;
            Ok(serde_json::to_value(engine.clone_persona(&id)?)?)
        }
        "delete_persona" => {
            let id = req_str(&payload, "id")?;
            Ok(serde_json::to_value(engine.delete_persona(&id)?)?)
        }
        "create_example_persona" => Ok(serde_json::to_value(engine.create_example_persona()?)?),
        "preview_persona_markdown" => {
            let draft_val = payload.get("draft").cloned().unwrap_or(payload);
            let draft: PersonaDraft = serde_json::from_value(draft_val)?;
            let preview_card = PersonaCard {
                id: draft.id.unwrap_or_else(|| "preview".into()),
                name: if draft.name.trim().is_empty() {
                    "未命名人设".into()
                } else {
                    draft.name
                },
                summary: if draft.summary.trim().is_empty() {
                    "暂无简介".into()
                } else {
                    draft.summary
                },
                role_name: draft
                    .role_name
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty()),
                base_persona: draft.base_persona.filter(|s| !s.trim().is_empty()),
                reply_rules: draft.reply_rules.filter(|s| !s.trim().is_empty()),
                tone_style: draft.tone_style.filter(|s| !s.trim().is_empty()),
                constraints: draft.constraints.filter(|s| !s.trim().is_empty()),
                extra_sections: draft.extra_sections,
                tags: draft.tags,
                accent_color: draft.accent_color,
                is_example: false,
                created_at: String::new(),
                updated_at: String::new(),
            };
            Ok(json!({ "markdown": render_persona_markdown(&preview_card) }))
        }
        "import_persona" => {
            let path = PathBuf::from(req_str(&payload, "source_path")?);
            Ok(serde_json::to_value(engine.import_persona(&path)?)?)
        }
        "export_persona" => {
            let id = req_str(&payload, "id")?;
            let dest_path = PathBuf::from(req_str(&payload, "dest_path")?);
            let format = opt_str(&payload, "format").unwrap_or_else(|| "json".to_string());
            let out = engine.export_persona(&id, &dest_path, &format)?;
            Ok(json!({ "exported_path": out }))
        }
        "apply_persona" => {
            let platform = PlatformId::parse(&req_str(&payload, "platform")?)?;
            let persona_id = req_str(&payload, "persona_id")?;
            let anchor = opt_str(&payload, "anchor").unwrap_or_else(|| "top".to_string());
            let mode = match opt_str(&payload, "mode").as_deref() {
                Some("replace_all") => InjectionMode::ReplaceAll,
                _ => InjectionMode::Anchor,
            };
            Ok(serde_json::to_value(
                engine.apply_persona(platform, &persona_id, &anchor, mode)?,
            )?)
        }
        "preview_persona_diff" => {
            let platform = PlatformId::parse(&req_str(&payload, "platform")?)?;
            let persona_id = req_str(&payload, "persona_id")?;
            let anchor = opt_str(&payload, "anchor").unwrap_or_else(|| "line:0".to_string());
            let mode = match opt_str(&payload, "mode").as_deref() {
                Some("replace_all") => InjectionMode::ReplaceAll,
                _ => InjectionMode::Anchor,
            };
            Ok(serde_json::to_value(
                engine.preview_persona_diff(platform, &persona_id, &anchor, mode)?,
            )?)
        }
        "preview_persona_draft_diff" | "save_and_reapply_persona" => {
            let platform = PlatformId::parse(&req_str(&payload, "platform")?)?;
            let draft_val = payload
                .get("draft")
                .cloned()
                .unwrap_or_else(|| payload.clone());
            let draft: PersonaDraft = serde_json::from_value(draft_val)?;
            let anchor = opt_str(&payload, "anchor").unwrap_or_else(|| "top".into());
            let mode = match opt_str(&payload, "mode").as_deref() {
                Some("replace_all") => InjectionMode::ReplaceAll,
                _ => InjectionMode::Anchor,
            };
            if action == "preview_persona_draft_diff" {
                Ok(serde_json::to_value(
                    engine.preview_persona_draft_diff(platform, draft, &anchor, mode)?,
                )?)
            } else {
                Ok(serde_json::to_value(
                    engine.save_and_reapply_persona(platform, draft, &anchor, mode)?,
                )?)
            }
        }
        "clear_persona" => {
            let platform = PlatformId::parse(&req_str(&payload, "platform")?)?;
            Ok(serde_json::to_value(engine.clear_persona(platform)?)?)
        }
        action if action.starts_with("rag_") => dispatch_rag_action(engine, action, payload),
        other => Err(CoreError::invalid_input(format!("未知的内核指令: {other}"))),
    }
}

fn dispatch_rag_action(engine: &mut AppEngine, action: &str, payload: Value) -> Result<Value> {
    use crate::rag::db::PaginatedFilter;
    use crate::rag::manager::{RagSettings, get_or_init_manager};
    use crate::rag::server::{ensure_embedded_daemon_running, restart_embedded_daemon};
    use crate::rag::types::*;

    let mgr = get_or_init_manager(&engine.roots)?;
    match action {
        "rag_ensure_daemon" => Ok(serde_json::to_value(ensure_embedded_daemon_running(&engine.roots)?)?),
        "rag_get_overview" => {
            let _ = ensure_embedded_daemon_running(&engine.roots);
            Ok(serde_json::to_value(mgr.get_overview()?)?)
        }
        "rag_create_library" => {
            let name = req_str(&payload, "name")?;
            let lib_type: LibraryType = serde_json::from_value(
                payload
                    .get("lib_type")
                    .cloned()
                    .unwrap_or_else(|| Value::String("tips".into())),
            )?;
            let description = opt_str(&payload, "description").unwrap_or_default();
            let allowed_platforms: Option<Vec<String>> = payload
                .get("allowed_platforms")
                .and_then(|v| serde_json::from_value(v.clone()).ok());
            let activate_for = opt_str(&payload, "activate_for_platform");
            Ok(serde_json::to_value(mgr.create_library(
                &name,
                lib_type,
                &description,
                allowed_platforms,
                activate_for.as_deref(),
            )?)?)
        }
        "rag_update_library" => {
            let id = req_str(&payload, "library_id")?;
            let name = opt_str(&payload, "name");
            let description = opt_str(&payload, "description");
            let scoring: Option<ScoringConfig> = payload
                .get("scoring")
                .and_then(|v| serde_json::from_value(v.clone()).ok());
            Ok(serde_json::to_value(mgr.update_library(
                &id,
                name.as_deref(),
                description.as_deref(),
                scoring,
            )?)?)
        }
        "rag_delete_library" => {
            let id = req_str(&payload, "library_id")?;
            mgr.delete_library(&id)?;
            Ok(json!({ "deleted": id }))
        }
        "rag_set_binding" => {
            let library_id = req_str(&payload, "library_id")?;
            let platform_id = req_str(&payload, "platform_id")?;
            let is_allowed = opt_bool(&payload, "is_allowed").unwrap_or(true);
            let is_active = opt_bool(&payload, "is_active").unwrap_or(false);
            let perm_bits = payload
                .get("perm_mask")
                .and_then(Value::as_u64)
                .unwrap_or(PRESET_FULL_AGENT);
            Ok(serde_json::to_value(mgr.set_binding(
                &library_id,
                &platform_id,
                is_allowed,
                is_active,
                PermMask(perm_bits),
            )?)?)
        }
        "rag_set_active_library" => {
            let platform_id = req_str(&payload, "platform_id")?;
            let lib_type: LibraryType = serde_json::from_value(
                payload
                    .get("lib_type")
                    .cloned()
                    .ok_or_else(|| CoreError::invalid_input("缺少 lib_type"))?,
            )?;
            let library_id = req_str(&payload, "library_id")?;
            let active = opt_bool(&payload, "active").unwrap_or(true);
            Ok(serde_json::to_value(mgr.set_active_library(
                &platform_id,
                lib_type,
                &library_id,
                active,
            )?)?)
        }
        "rag_list_nodes_paginated" => {
            let library_id = req_str(&payload, "library_id")?;
            let page = payload.get("page").and_then(Value::as_u64).unwrap_or(1) as usize;
            let page_size = payload
                .get("page_size")
                .and_then(Value::as_u64)
                .unwrap_or(20) as usize;
            let search = opt_str(&payload, "search").filter(|s| !s.trim().is_empty());
            let status: Option<MemoryStatus> = payload
                .get("status")
                .and_then(|v| v.as_str())
                .filter(|s| !s.is_empty() && *s != "all")
                .and_then(|s| serde_json::from_value(Value::String(s.to_string())).ok());
            let tag = opt_str(&payload, "tag").filter(|s| !s.trim().is_empty());
            let platform = opt_str(&payload, "platform").filter(|s| !s.trim().is_empty() && s != "all");
            let sort_by: SortBy = payload
                .get("sort_by")
                .and_then(|v| serde_json::from_value(v.clone()).ok())
                .unwrap_or(SortBy::UpdatedAt);
            let sort_order: SortOrder = payload
                .get("sort_order")
                .and_then(|v| serde_json::from_value(v.clone()).ok())
                .unwrap_or(SortOrder::Desc);
            let filter = PaginatedFilter {
                page,
                page_size,
                search,
                status,
                tag,
                platform,
                sort_by,
                sort_order,
            };
            let (items, total) = mgr.list_nodes_paginated_gui(&library_id, &filter)?;
            Ok(json!({ "items": items, "total": total, "page": page, "page_size": page_size }))
        }
        "rag_get_node_detail" => {
            let library_id = req_str(&payload, "library_id")?;
            let id = payload
                .get("id")
                .and_then(Value::as_i64)
                .ok_or_else(|| CoreError::invalid_input("缺少节点 id"))?;
            let detail = mgr
                .get_node_detail_gui(&library_id, id)?
                .ok_or_else(|| CoreError::not_found(format!("Memory {id}")))?;
            Ok(serde_json::to_value(detail)?)
        }
        "rag_add_node" => {
            let library_id = req_str(&payload, "library_id")?;
            let req: AddMemoryRequest = serde_json::from_value(payload)?;
            let rt = mgr.get_runtime(&library_id)?;
            Ok(serde_json::to_value(rt.add_memory(&req, "gui_user", "")?)?)
        }
        "rag_edit_node" => {
            let library_id = req_str(&payload, "library_id")?;
            let id = payload
                .get("id")
                .and_then(Value::as_i64)
                .ok_or_else(|| CoreError::invalid_input("缺少节点 id"))?;
            let req: UpdateMemoryRequest = serde_json::from_value(payload)?;
            let rt = mgr.get_runtime(&library_id)?;
            let rec = rt.update_memory(id, &req, "gui_user", "", RevisionChangeType::GuiEdit)?;
            Ok(serde_json::to_value(rec)?)
        }
        "rag_delete_node" => {
            let library_id = req_str(&payload, "library_id")?;
            let id = payload
                .get("id")
                .and_then(Value::as_i64)
                .ok_or_else(|| CoreError::invalid_input("缺少节点 id"))?;
            let hard = opt_bool(&payload, "hard").unwrap_or(false);
            mgr.get_runtime(&library_id)?.delete_memory(id, hard)?;
            Ok(json!({ "deleted": id, "hard": hard }))
        }
        "rag_delete_revision" => {
            let library_id = req_str(&payload, "library_id")?;
            let rev_id = payload
                .get("rev_id")
                .and_then(Value::as_i64)
                .ok_or_else(|| CoreError::invalid_input("缺少 rev_id"))?;
            mgr.get_runtime(&library_id)?.delete_revision_gui(rev_id)?;
            Ok(json!({ "deleted_rev_id": rev_id }))
        }
        "rag_clear_revisions" => {
            let library_id = req_str(&payload, "library_id")?;
            let mem_id = payload
                .get("mem_id")
                .and_then(Value::as_i64)
                .ok_or_else(|| CoreError::invalid_input("缺少 mem_id"))?;
            let count = mgr.get_runtime(&library_id)?.clear_revisions_gui(mem_id)?;
            Ok(json!({ "cleared": count }))
        }
        "rag_test_query" => {
            let library_id = req_str(&payload, "library_id")?;
            let req: RagQueryRequest = serde_json::from_value(payload)?;
            let rt = mgr.get_runtime(&library_id)?;
            let resp = rt.query(&req, false, true)?;
            Ok(serde_json::to_value(resp)?)
        }
        "rag_cluster_vis" => {
            let library_id = req_str(&payload, "library_id")?;
            let max_points = payload
                .get("max_points")
                .and_then(Value::as_u64)
                .unwrap_or(600) as usize;
            let include_last_query = opt_bool(&payload, "include_last_query").unwrap_or(true);
            let rt = mgr.get_runtime(&library_id)?;
            Ok(serde_json::to_value(
                rt.cluster_visualization(max_points, include_last_query)?,
            )?)
        }
        "rag_rebuild_library" => {
            let library_id = req_str(&payload, "library_id")?;
            Ok(serde_json::to_value(mgr.rebuild_library(&library_id)?)?)
        }
        "rag_export_json" => {
            let library_id = req_str(&payload, "library_id")?;
            let dest_path = PathBuf::from(req_str(&payload, "dest_path")?);
            let include_archived = opt_bool(&payload, "include_archived").unwrap_or(false);
            let count = mgr.export_library_json(&library_id, &dest_path, include_archived)?;
            Ok(json!({ "exported_path": dest_path, "count": count }))
        }
        "rag_import_json" => {
            let library_id = req_str(&payload, "library_id")?;
            let src_path = PathBuf::from(req_str(&payload, "src_path")?);
            Ok(serde_json::to_value(
                mgr.import_library_json(&library_id, &src_path, "gui_user")?,
            )?)
        }
        "rag_list_keys" => Ok(serde_json::to_value(mgr.list_keys()?)?),
        "rag_create_key" => {
            let label = req_str(&payload, "label")?;
            let key_mode: KeyMode = serde_json::from_value(
                payload
                    .get("key_mode")
                    .cloned()
                    .unwrap_or_else(|| Value::String("per_platform".into())),
            )?;
            let allowed_platforms: Vec<String> = serde_json::from_value(
                payload
                    .get("allowed_platforms")
                    .cloned()
                    .unwrap_or_else(|| json!(["antigravity"])),
            )?;
            let max_perm_mask = PermMask(
                payload
                    .get("max_perm_mask")
                    .and_then(Value::as_u64)
                    .unwrap_or(PRESET_FULL_AGENT),
            );
            let allow_lan = opt_bool(&payload, "allow_lan").unwrap_or(false);
            let expires_at = payload.get("expires_at").and_then(Value::as_i64);
            Ok(serde_json::to_value(mgr.create_key(
                &label,
                key_mode,
                allowed_platforms,
                max_perm_mask,
                allow_lan,
                expires_at,
            )?)?)
        }
        "rag_revoke_key" => {
            let key_id = req_str(&payload, "key_id")?;
            mgr.revoke_key(&key_id)?;
            Ok(json!({ "revoked": key_id }))
        }
        "rag_get_settings" => Ok(serde_json::to_value(mgr.get_settings()?)?),
        "rag_update_settings" => {
            let prev = mgr.get_settings()?;
            let next: RagSettings = serde_json::from_value(
                payload.get("settings").cloned().unwrap_or(payload),
            )?;
            let saved = mgr.update_settings(next.clone())?;
            let need_restart = prev.lan_enabled != saved.lan_enabled
                || prev.lan_port != saved.lan_port
                || prev.lan_tls != saved.lan_tls
                || prev.local_port != saved.local_port;
            let daemon = if need_restart {
                restart_embedded_daemon(&engine.roots)?
            } else {
                ensure_embedded_daemon_running(&engine.roots)?
            };
            Ok(json!({ "settings": saved, "daemon": daemon }))
        }
        "rag_list_audit_logs" => {
            let limit = payload.get("limit").and_then(Value::as_u64).unwrap_or(100) as usize;
            Ok(serde_json::to_value(mgr.list_audit_logs(limit)?)?)
        }
        "rag_model_status" => Ok(serde_json::to_value(mgr.model_status()?)?),
        "rag_start_model_download" => {
            let model_key = req_str(&payload, "model_key")?;
            let variant = opt_str(&payload, "variant");
            let force = opt_bool(&payload, "force").unwrap_or(false);
            Ok(serde_json::to_value(mgr.start_model_download(
                &model_key,
                variant.as_deref(),
                force,
            )?)?)
        }
        "rag_cancel_model_download" => {
            let model_key = req_str(&payload, "model_key")?;
            Ok(json!({ "cancelled": mgr.cancel_model_download(&model_key) }))
        }
        "rag_set_model_dir" => {
            let model_key = req_str(&payload, "model_key")?;
            let dir = opt_str(&payload, "dir");
            Ok(serde_json::to_value(mgr.set_model_dir(&model_key, dir)?)?)
        }
        other => Err(CoreError::invalid_input(format!("未知的 RAG 指令: {other}"))),
    }
}

fn req_str(payload: &Value, key: &str) -> Result<String> {
    payload
        .get(key)
        .and_then(|v| v.as_str())
        .map(|s| s.to_string())
        .ok_or_else(|| CoreError::invalid_input(format!("缺少字符串参数: {key}")))
}

fn opt_str(payload: &Value, key: &str) -> Option<String> {
    payload
        .get(key)
        .and_then(|v| v.as_str())
        .map(|s| s.to_string())
}

fn opt_bool(payload: &Value, key: &str) -> Option<bool> {
    payload.get(key).and_then(|v| v.as_bool())
}

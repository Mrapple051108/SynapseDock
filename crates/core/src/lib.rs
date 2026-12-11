pub mod config;
pub mod error;
pub mod ffi;
pub mod markdown;
pub mod persona;
pub mod platform;
pub mod prompt;
pub mod quota;
pub mod rag;
pub mod scanner;
pub mod settings;
pub mod skill;
pub mod tokens;

use crate::config::{AppConfig, DiscoveryRoots, InjectionMode};
use crate::error::{CoreError, Result};
use crate::persona::{PersonaCard, PersonaDraft};
use crate::platform::{PlatformId, PlatformInfo};
use crate::prompt::{BackupItem, PromptDocumentInfo};
use crate::scanner::RestrictionScanResult;
use crate::skill::{ConflictPolicy, ImportSkillResult, SkillDetail, SkillItem};
use serde::Serialize;
use std::path::PathBuf;

pub const CORE_VERSION: &str = env!("CARGO_PKG_VERSION");

#[derive(Debug, Clone, Serialize)]
pub struct AppStateSnapshot {
    pub version: String,
    pub data_dir: String,
    pub theme: String,
    pub platforms: Vec<PlatformInfo>,
    pub restriction_rules_count: usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct DeletePersonaResult {
    pub deleted: String,
    pub restored_platforms: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct SaveAndReapplyPersonaResult {
    pub persona: PersonaCard,
    pub prompt_info: PromptDocumentInfo,
}

pub struct AppEngine {
    pub roots: DiscoveryRoots,
    pub config: AppConfig,
}

impl AppEngine {
    pub fn open(data_dir_override: Option<PathBuf>) -> Result<Self> {
        let roots = DiscoveryRoots::detect(data_dir_override)?;
        let _ = settings::init_runtime_settings(&roots);
        let config = AppConfig::load_or_init(&roots)?;
        persona::ensure_example_persona_if_empty(&roots)?;
        Ok(Self { roots, config })
    }

    pub fn from_roots(roots: DiscoveryRoots) -> Result<Self> {
        let _ = settings::init_runtime_settings(&roots);
        let config = AppConfig::load_or_init(&roots)?;
        persona::ensure_example_persona_if_empty(&roots)?;
        Ok(Self { roots, config })
    }

    pub fn app_state(&self) -> AppStateSnapshot {
        AppStateSnapshot {
            version: CORE_VERSION.to_string(),
            data_dir: self.roots.data_dir.to_string_lossy().to_string(),
            theme: self.config.theme.clone(),
            platforms: self.discover_platforms(),
            restriction_rules_count: self.config.restriction_rules.len(),
        }
    }

    pub fn set_theme(&mut self, theme: &str) -> Result<String> {
        let normalized = match theme.trim().to_ascii_lowercase().as_str() {
            "dark" => "dark",
            "light" => "light",
            other => {
                return Err(CoreError::invalid_input(format!(
                    "不支持的主题名称: {other} (可选 light / dark)"
                )));
            }
        };
        self.config.theme = normalized.to_string();
        self.config.save(&self.roots)?;
        Ok(self.config.theme.clone())
    }

    pub fn discover_platforms(&self) -> Vec<PlatformInfo> {
        platform::discover_all_platforms(&self.roots, &self.config)
    }

    pub fn discover_platform(&self, platform: PlatformId) -> PlatformInfo {
        platform::discover_platform(platform, &self.roots, &self.config)
    }

    pub fn list_skills(
        &self,
        platform: PlatformId,
        include_other: bool,
        include_readonly: bool,
    ) -> Result<Vec<SkillItem>> {
        skill::list_skills(
            &self.roots,
            &self.config,
            platform,
            include_other,
            include_readonly,
        )
    }

    pub fn read_skill_detail(
        &self,
        path: &PathBuf,
        current_platform: PlatformId,
        source_platform: Option<&str>,
        theme: Option<&str>,
    ) -> Result<SkillDetail> {
        let t = theme.unwrap_or(&self.config.theme);
        skill::read_skill_detail(
            &self.roots,
            &self.config,
            path,
            current_platform,
            source_platform,
            t,
        )
    }

    pub fn scan_skill(
        &self,
        path: &PathBuf,
        current_platform: PlatformId,
        source_platform: Option<&str>,
    ) -> Result<RestrictionScanResult> {
        let detail = self.read_skill_detail(path, current_platform, source_platform, None)?;
        Ok(detail.restriction)
    }

    pub fn set_skill_enabled(
        &mut self,
        platform: PlatformId,
        skill_name: &str,
        enable: bool,
        force_restricted: bool,
        conflict_policy: ConflictPolicy,
    ) -> Result<String> {
        skill::set_skill_enabled(
            &self.roots,
            &mut self.config,
            platform,
            skill_name,
            enable,
            force_restricted,
            conflict_policy,
        )
    }

    pub fn enable_external_skill(
        &mut self,
        platform: PlatformId,
        source_platform: &str,
        source_path: &PathBuf,
        force_restricted: bool,
        conflict_policy: ConflictPolicy,
    ) -> Result<String> {
        skill::enable_external_skill(
            &self.roots,
            &mut self.config,
            platform,
            source_platform,
            source_path,
            force_restricted,
            conflict_policy,
        )
    }

    pub fn import_skill(
        &mut self,
        platform: PlatformId,
        source_path: &PathBuf,
        conflict_policy: ConflictPolicy,
    ) -> Result<ImportSkillResult> {
        skill::import_skill(
            &self.roots,
            &mut self.config,
            platform,
            source_path,
            conflict_policy,
        )
    }

    pub fn export_skill(
        &self,
        skill_dir: &PathBuf,
        dest_path: &PathBuf,
        as_zip: bool,
    ) -> Result<String> {
        skill::export_skill(skill_dir, dest_path, as_zip)
    }

    pub fn toggle_companion_skill(
        &self,
        platform: PlatformId,
        enable: bool,
    ) -> Result<String> {
        skill::toggle_companion_skill(&self.roots, platform, enable)
    }

    pub fn toggle_companion_skill_named(
        &self,
        platform: PlatformId,
        skill_name: &str,
        enable: bool,
    ) -> Result<String> {
        skill::toggle_companion_skill_named(&self.roots, platform, skill_name, enable)
    }

    pub fn get_prompt_info(&self, platform: PlatformId) -> Result<PromptDocumentInfo> {
        prompt::get_prompt_info(&self.roots, &self.config, platform)
    }

    pub fn set_custom_prompt_path(
        &mut self,
        platform: PlatformId,
        custom_path: Option<String>,
    ) -> Result<PromptDocumentInfo> {
        prompt::set_custom_prompt_path(&self.roots, &mut self.config, platform, custom_path)
    }

    pub fn create_prompt_backup(
        &self,
        platform: PlatformId,
        reason: &str,
    ) -> Result<BackupItem> {
        prompt::create_snapshot(&self.roots, &self.config, platform, reason)
    }

    pub fn list_prompt_backups(&self, platform: PlatformId) -> Result<Vec<BackupItem>> {
        prompt::list_backups(&self.roots, platform)
    }

    pub fn delete_prompt_backups(
        &self,
        platform: PlatformId,
        backup_ids: &[String],
    ) -> Result<prompt::DeleteBackupsResult> {
        prompt::delete_snapshots(&self.roots, platform, backup_ids)
    }

    pub fn restore_prompt_backup(
        &mut self,
        platform: PlatformId,
        backup_id: &str,
    ) -> Result<PromptDocumentInfo> {
        prompt::restore_backup(&self.roots, &mut self.config, platform, backup_id)
    }

    pub fn list_personas(&self) -> Result<Vec<PersonaCard>> {
        persona::list_personas(&self.roots)
    }

    pub fn get_persona(&self, id: &str) -> Result<PersonaCard> {
        persona::get_persona(&self.roots, id)
    }

    pub fn upsert_persona(&self, draft: PersonaDraft) -> Result<PersonaCard> {
        persona::upsert_persona(&self.roots, draft)
    }

    pub fn clone_persona(&self, id: &str) -> Result<PersonaCard> {
        persona::clone_persona(&self.roots, id)
    }

    pub fn delete_persona(&mut self, id: &str) -> Result<DeletePersonaResult> {
        let affected_platforms: Vec<_> = self
            .config
            .active_personas
            .iter()
            .filter(|(_, state)| state.persona_id == id)
            .filter_map(|(key, _)| PlatformId::parse(key).ok())
            .collect();
        persona::delete_persona(&self.roots, id)?;

        let mut restored_platforms = Vec::new();
        for platform in affected_platforms {
            if !platform::adapter_for(platform).write_supported() {
                self.config.active_personas.remove(platform.as_str());
                self.config.save(&self.roots)?;
            } else if self.roots.baseline_file(platform).is_file() {
                prompt::restore_backup(&self.roots, &mut self.config, platform, "baseline")?;
                self.config.active_personas.remove(platform.as_str());
                self.config.save(&self.roots)?;
                restored_platforms.push(platform.as_str().to_string());
            } else {
                prompt::clear_injected_persona(&self.roots, &mut self.config, platform)?;
            }
        }
        Ok(DeletePersonaResult {
            deleted: id.to_string(),
            restored_platforms,
        })
    }

    pub fn create_example_persona(&self) -> Result<PersonaCard> {
        persona::create_reference_example_persona(&self.roots)
    }

    pub fn import_persona(&self, source_path: &PathBuf) -> Result<PersonaCard> {
        persona::import_persona(&self.roots, source_path)
    }

    pub fn export_persona(
        &self,
        id: &str,
        dest_path: &PathBuf,
        format: &str,
    ) -> Result<String> {
        persona::export_persona(&self.roots, id, dest_path, format)
    }

    pub fn apply_persona(
        &mut self,
        platform: PlatformId,
        persona_id: &str,
        anchor: &str,
        mode: InjectionMode,
    ) -> Result<PromptDocumentInfo> {
        let card = persona::get_persona(&self.roots, persona_id)?;
        prompt::inject_persona(&self.roots, &mut self.config, platform, &card, anchor, mode)
    }

    pub fn clear_persona(&mut self, platform: PlatformId) -> Result<PromptDocumentInfo> {
        prompt::clear_injected_persona(&self.roots, &mut self.config, platform)
    }

    pub fn get_quota_analytics(&self, live_refresh: bool) -> Result<quota::QuotaAnalyticsPayload> {
        quota::collect_quota_analytics(&self.roots, &self.config, live_refresh)
    }

    pub fn get_platform_token_stats(
        &self,
        platform: PlatformId,
        max_context_override: Option<usize>,
        include_readonly: bool,
    ) -> Result<tokens::PlatformTokenAnalytics> {
        tokens::compute_platform_token_analytics(
            &self.roots,
            &self.config,
            platform,
            max_context_override,
            include_readonly,
        )
    }

    pub fn preview_persona_diff(
        &self,
        platform: PlatformId,
        persona_id: &str,
        anchor: &str,
        mode: InjectionMode,
    ) -> Result<prompt::PersonaDiffPreview> {
        let card = persona::get_persona(&self.roots, persona_id)?;
        prompt::preview_persona_diff(&self.roots, &self.config, platform, &card, anchor, mode)
    }

    pub fn preview_persona_draft_diff(
        &self,
        platform: PlatformId,
        draft: PersonaDraft,
        anchor: &str,
        mode: InjectionMode,
    ) -> Result<prompt::PersonaDiffPreview> {
        let card = persona::build_card_from_draft_preview(&self.roots, draft)?;
        prompt::preview_persona_diff(&self.roots, &self.config, platform, &card, anchor, mode)
    }

    pub fn save_and_reapply_persona(
        &mut self,
        platform: PlatformId,
        draft: PersonaDraft,
        anchor: &str,
        mode: InjectionMode,
    ) -> Result<SaveAndReapplyPersonaResult> {
        platform::ensure_write_supported(platform)?;
        self.preview_persona_draft_diff(platform, draft.clone(), anchor, mode.clone())?;
        let persona = self.upsert_persona(draft)?;
        let prompt_info = prompt::inject_persona(
            &self.roots,
            &mut self.config,
            platform,
            &persona,
            anchor,
            mode,
        )?;
        Ok(SaveAndReapplyPersonaResult { persona, prompt_info })
    }
}

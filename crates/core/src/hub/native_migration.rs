//! Read-only migration of native `BepInEx/plugins` and `BepInEx/config` into Profile v2.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::{Hub, HubError};
use crate::install;
use crate::links;
use crate::paths;
use crate::profiles::{Profile, ProfileEntry, ProfileError};

mod matching;
mod scan;
#[cfg(all(test, any(windows, target_os = "linux")))]
mod tests;

use scan::{
    copy_native_configs, copy_regular_tree_readonly, scan_native_config, scan_native_plugins,
    strip_plugin_suffix,
};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum MigrationRemoteTarget {
    Cur {
        id: String,
        name: String,
        version: Option<String>,
    },
    Thunderstore {
        full_name: String,
        name: String,
        version: Option<String>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "confidence", rename_all = "camelCase")]
pub enum MigrationIdentityMatch {
    Strong {
        target: MigrationRemoteTarget,
        reason: String,
    },
    Candidate {
        target: MigrationRemoteTarget,
        reason: String,
    },
    None,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum MigrationAction {
    ImportLocal,
    MigrateRemote,
    Skip,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NativeMigrationItem {
    pub name: String,
    pub display_name: String,
    pub directory: bool,
    pub disabled: bool,
    pub guid: Option<String>,
    pub plugin_version: Option<String>,
    pub sha256: Option<String>,
    pub identity_match: MigrationIdentityMatch,
    pub default_action: MigrationAction,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NativeConfigSummary {
    pub files: Vec<String>,
    pub has_bepinex_cfg: bool,
    pub existing_conflicts: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NativeMigrationPlan {
    pub game_root: PathBuf,
    pub plugins_dir: PathBuf,
    pub config_dir: PathBuf,
    pub active_profile_name: Option<String>,
    pub suggested_profile_name: String,
    pub items: Vec<NativeMigrationItem>,
    pub config: NativeConfigSummary,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NativeMigrationChoice {
    pub name: String,
    pub action: MigrationAction,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NativeMigrationRequest {
    pub new_profile_name: Option<String>,
    pub choices: Vec<NativeMigrationChoice>,
    pub copy_config: bool,
    pub overwrite_existing_config: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NativeMigrationResult {
    pub profile_name: String,
    pub created_profile: bool,
    pub imported_local: Vec<String>,
    pub skipped: Vec<String>,
    pub remote_requests: Vec<MigrationRemoteTarget>,
    pub copied_configs: usize,
    pub skipped_configs: usize,
}

impl Hub {
    /// Read-only scan of native `BepInEx/plugins` and `BepInEx/config` with layered CUR/TS matching.
    pub fn preview_native_migration(&self) -> Result<NativeMigrationPlan, HubError> {
        let game = self.game_folder().ok_or(HubError::NoGameFolder)?;
        let game_root = game.canonicalize().map_err(HubError::Io)?;
        let loader = paths::resolve_child(&game_root, "BepInEx");
        let plugins_dir = paths::resolve_child(&loader, "plugins");
        let config_dir = paths::resolve_child(&loader, "config");

        let active_profile_name = self.active_profile().map(|(_, p)| p.name);
        let suggested_profile_name = self.suggest_migration_profile_name()?;

        let matcher = self.build_matcher_context();
        let units = scan_native_plugins(&plugins_dir)?;
        let mut items = Vec::with_capacity(units.len());
        for unit in units {
            let identity_match = self.match_native_unit(&unit, &matcher);
            let default_action = match &identity_match {
                MigrationIdentityMatch::Strong { .. } => MigrationAction::MigrateRemote,
                MigrationIdentityMatch::Candidate { .. } | MigrationIdentityMatch::None => {
                    MigrationAction::ImportLocal
                }
            };
            items.push(NativeMigrationItem {
                name: unit.name,
                display_name: unit.display_name,
                directory: unit.directory,
                disabled: unit.disabled,
                guid: unit.guid,
                plugin_version: unit.plugin_version,
                sha256: unit.sha256,
                identity_match,
                default_action,
            });
        }

        let active_config_dir = self
            .v2_plugins()?
            .and_then(|plugins| plugins.parent().map(|loader| loader.join("config")));
        let config = scan_native_config(&config_dir, active_config_dir.as_deref())?;

        Ok(NativeMigrationPlan {
            game_root,
            plugins_dir,
            config_dir,
            active_profile_name,
            suggested_profile_name,
            items,
            config,
        })
    }

    /// Applies a native migration plan without ever modifying or deleting original game files.
    pub fn apply_native_migration(
        &mut self,
        req: NativeMigrationRequest,
    ) -> Result<NativeMigrationResult, HubError> {
        self.check_pending_install()?;
        if self.game_running()? {
            return Err(HubError::GameRunning);
        }
        let _lock = self.deployment_lock()?;
        if self.game_running()? {
            return Err(HubError::GameRunning);
        }

        let plan = self.preview_native_migration()?;
        let active_before = self.active_runtime(false)?.map(|(_, profile)| profile);
        let create_new = req.new_profile_name.is_some() || active_before.is_none();

        let catalog = self.profile_catalog();
        let (created_profile, mut target_profile, created_id) = if create_new {
            let name = req
                .new_profile_name
                .as_deref()
                .map(str::trim)
                .filter(|name| !name.is_empty())
                .unwrap_or(&plan.suggested_profile_name)
                .to_owned();
            if self
                .desktop_profiles()?
                .iter()
                .any(|p| p.name.eq_ignore_ascii_case(&name))
            {
                return Err(HubError::Plan(format!("profile \"{name}\" already exists")));
            }
            let id = catalog.create_profile(name.clone())?;
            let mut profile = Profile::new(name);
            profile.id = Some(id.clone());
            (true, profile, Some(id))
        } else {
            let current = active_before.clone().ok_or(ProfileError::PlanChanged)?;
            (false, current, None)
        };

        let choice_map: BTreeMap<String, MigrationAction> = req
            .choices
            .iter()
            .map(|c| (c.name.to_ascii_lowercase(), c.action))
            .collect();

        let mut imported_local = Vec::new();
        let mut skipped = Vec::new();
        let mut remote_requests = Vec::new();
        let mut seen_remote = BTreeSet::new();
        let mut used_ids: BTreeSet<String> = target_profile
            .entries
            .iter()
            .map(|e| e.mod_id.to_ascii_lowercase())
            .collect();

        let import_result = (|| -> Result<(), HubError> {
            for item in &plan.items {
                let action = choice_map
                    .get(&item.name.to_ascii_lowercase())
                    .copied()
                    .unwrap_or(item.default_action);
                match action {
                    MigrationAction::Skip => skipped.push(item.name.clone()),
                    MigrationAction::MigrateRemote => match &item.identity_match {
                        MigrationIdentityMatch::Strong { target, .. }
                        | MigrationIdentityMatch::Candidate { target, .. } => {
                            let key = remote_target_key(target);
                            if seen_remote.insert(key) {
                                remote_requests.push(target.clone());
                            }
                        }
                        MigrationIdentityMatch::None => {
                            skipped.push(item.name.clone());
                        }
                    },
                    MigrationAction::ImportLocal => {
                        let source = plan.plugins_dir.join(&item.name);
                        let entry = self.import_native_local_item(&source, item, &mut used_ids)?;
                        target_profile.entries.push(entry);
                        imported_local.push(item.name.clone());
                    }
                }
            }

            if created_profile || !imported_local.is_empty() {
                if let Some(id) = target_profile.id.as_deref() {
                    catalog.save_snapshot(id, &target_profile)?;
                }
                self.publish_v2(active_before.as_ref(), &target_profile, || Ok(()))?;
            }
            Ok(())
        })();

        if let Err(error) = import_result {
            if let Some(id) = created_id {
                let _ = catalog.remove_profile(&id);
            }
            return Err(error);
        }

        let (copied_configs, skipped_configs) = if req.copy_config {
            let runtime_plugins = self.v2_plugins()?.ok_or(ProfileError::PlanChanged)?;
            let runtime_config = runtime_plugins
                .parent()
                .ok_or(ProfileError::PlanChanged)?
                .join("config");
            let overwrite = if created_profile {
                false
            } else {
                req.overwrite_existing_config
            };
            copy_native_configs(
                &plan.config_dir,
                &runtime_config,
                &plan.config.files,
                overwrite,
            )?
        } else {
            (0, 0)
        };

        self.logs.activity(
            "Migration",
            &format!(
                "Native migration for profile {}: {} local, {} remote, {} skipped, {} configs copied.",
                target_profile.name,
                imported_local.len(),
                remote_requests.len(),
                skipped.len(),
                copied_configs
            ),
        );

        Ok(NativeMigrationResult {
            profile_name: target_profile.name,
            created_profile,
            imported_local,
            skipped,
            remote_requests,
            copied_configs,
            skipped_configs,
        })
    }

    fn import_native_local_item(
        &self,
        source: &Path,
        item: &NativeMigrationItem,
        used_ids: &mut BTreeSet<String>,
    ) -> Result<ProfileEntry, HubError> {
        let meta = fs::symlink_metadata(source).map_err(HubError::Io)?;
        if paths::is_link(&meta) {
            return Err(HubError::Plan(format!(
                "refusing to import symlink {}",
                source.display()
            )));
        }
        let stem = strip_plugin_suffix(&item.name);
        let base_id = install::normalize_install_name(stem);
        let mut mod_id = base_id.clone();
        let mut suffix = 2u32;
        while !used_ids.insert(mod_id.to_ascii_lowercase()) {
            mod_id = format!("{base_id}-{suffix}");
            suffix += 1;
        }
        let version = item
            .plugin_version
            .as_deref()
            .map(install::normalize_install_name)
            .filter(|v| !v.is_empty())
            .unwrap_or_else(|| "0.0.0-native".to_owned());

        let staging = self.staging_root();
        fs::create_dir_all(&staging).map_err(HubError::Io)?;
        let import_res = (|| -> Result<(), HubError> {
            if item.directory {
                let staged_dir = staging.join(&mod_id);
                copy_regular_tree_readonly(source, &staged_dir)?;
                self.store
                    .import_dir(&staged_dir, &mod_id, &version, super::local_import::SOURCE)
                    .map_err(|e| HubError::Plan(e.to_string()))?;
            } else {
                let clean_name = item
                    .name
                    .strip_suffix(".disabled")
                    .or_else(|| item.name.strip_suffix(".DISABLED"))
                    .unwrap_or(&item.name);
                let staged_file = staging.join(clean_name);
                links::copy_file(source, &staged_file)
                    .map_err(|e| HubError::Io(io::Error::other(e)))?;
                self.store
                    .import_file(&staged_file, &mod_id, &version, super::local_import::SOURCE)
                    .map_err(|e| HubError::Plan(e.to_string()))?;
            }
            Ok(())
        })();
        self.discard_staging(&staging);
        import_res?;

        Ok(ProfileEntry {
            mod_id,
            version,
            enabled: !item.disabled,
            source: Some(super::local_import::SOURCE.to_owned()),
            ..Default::default()
        })
    }

    fn suggest_migration_profile_name(&self) -> Result<String, HubError> {
        let existing = self.desktop_profiles()?;
        let taken = |candidate: &str| {
            existing
                .iter()
                .any(|profile| profile.name.eq_ignore_ascii_case(candidate))
        };
        if !taken("Default") {
            return Ok("Default".to_owned());
        }
        for index in 2..=999 {
            let candidate = format!("Default {index}");
            if !taken(&candidate) {
                return Ok(candidate);
            }
        }
        Ok("Migrated".to_owned())
    }
}

fn remote_target_key(target: &MigrationRemoteTarget) -> String {
    match target {
        MigrationRemoteTarget::Cur { id, .. } => format!("cur:{}", id.to_ascii_lowercase()),
        MigrationRemoteTarget::Thunderstore { full_name, .. } => {
            format!("ts:{}", full_name.to_ascii_lowercase())
        }
    }
}

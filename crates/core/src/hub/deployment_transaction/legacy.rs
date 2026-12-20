//! Confirmed byte-preserving adoption of the old Plugins directory.
use super::*;
use crate::profiles::{
    ProfileEntry,
    generations::{OriginalEntry, collect_original},
};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LegacyMigrationPlan {
    pub game: PathBuf,
    pub plugins: PathBuf,
    pub before: Profile,
    pub additions: Vec<ProfileEntry>,
    store: PathBuf,
    inventory: BTreeMap<PathBuf, OriginalEntry>,
    missing_plugins: bool,
}

impl Hub {
    pub fn preview_legacy_migration(&self) -> Result<LegacyMigrationPlan, HubError> {
        self.check_pending_install()?;
        if !cfg!(any(target_os = "linux", windows)) || self.generation_active()? {
            return Err(plan_error(
                "Legacy migration requires an ordinary deployment on Linux or Windows".into(),
            ));
        }
        let game = self.game_folder().ok_or(HubError::NoGameFolder)?;
        let loader = crate::paths::resolve_child(&game, "BepInEx");
        let loader_metadata = loader.symlink_metadata().map_err(HubError::Io)?;
        if crate::paths::is_link(&loader_metadata) || !loader_metadata.is_dir() {
            return Err(changed());
        }
        let plugins = crate::paths::resolve_child(&loader, "plugins");
        let missing_plugins = match plugins.symlink_metadata() {
            Ok(metadata) if metadata.is_dir() && !crate::paths::is_link(&metadata) => false,
            Ok(_) => return Err(changed()),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => true,
            Err(error) => return Err(HubError::Io(error)),
        };
        let before =
            crate::legacy_package_deployment::active_or_default(&self.profiles, &self.links)?;
        let inventory = if missing_plugins {
            BTreeMap::new()
        } else {
            collect_original(&plugins)?
        };
        if inventory
            .values()
            .any(|entry| matches!(entry, OriginalEntry::Link(_)))
        {
            return Err(plan_error(
                "Legacy Plugins contains symbolic links; migration would not be lossless".into(),
            ));
        }
        for path in inventory.keys() {
            if path.components().any(|component| {
                component
                    .as_os_str()
                    .to_str()
                    .is_none_or(|name| !crate::install::is_safe_component(name))
            }) {
                return Err(plan_error(format!(
                    "Unsupported legacy path: {}",
                    path.display()
                )));
            }
        }
        let mut managed = BTreeSet::new();
        let mut ids: BTreeSet<_> = before
            .entries
            .iter()
            .map(|e| e.mod_id.to_ascii_lowercase())
            .collect();
        for entry in before.entries.iter().filter(|entry| entry.enabled) {
            let target =
                profiles::entry_target(entry, &self.store, &plugins).ok_or_else(changed)?;
            managed.insert(target.file_name().ok_or_else(changed)?.to_os_string());
        }
        let mut additions = vec![];
        for (relative, evidence) in inventory
            .iter()
            .filter(|(path, _)| path.components().count() == 1)
        {
            if managed.contains(relative.as_os_str()) {
                continue;
            }
            let name = relative
                .to_str()
                .filter(|name| crate::install::is_safe_component(name))
                .ok_or_else(changed)?;
            let directory = matches!(evidence, OriginalEntry::Directory);
            let id = if directory {
                name.to_owned()
            } else {
                format!("legacy.{name}")
            };
            if !ids.insert(id.to_ascii_lowercase()) {
                return Err(plan_error(format!("Legacy package ID collides: {id}")));
            }
            let mut hash = Sha256::new();
            for (path, item) in inventory
                .iter()
                .filter(|(path, _)| path.starts_with(relative))
            {
                hash.update(path.to_string_lossy().as_bytes());
                hash.update([0]);
                if let OriginalEntry::File(digest) = item {
                    hash.update(digest.as_bytes());
                }
                hash.update([0]);
            }
            let mut version = format!("legacy-{:x}", hash.finalize());
            let source = if directory && name == crate::bridge::install::BRIDGE_DIR {
                let plugin = plugins.join(name).join(crate::bridge::install::PLUGIN_FILE);
                let expected = crate::bridge::BRIDGE_GUID;
                if !crate::mods::read_identity(&plugin)
                    .and_then(|(_, guid)| guid)
                    .is_some_and(|guid| guid == expected)
                    || !plugins
                        .join(name)
                        .join(crate::bridge::install::CORE_FILE)
                        .is_file()
                {
                    return Err(plan_error(
                        "Existing Bridge cannot be identified safely".into(),
                    ));
                }
                version = crate::mods::read_mod_version(&plugin).ok_or_else(changed)?;
                "cuprum:bridge"
            } else if directory {
                if inventory.iter().any(|(path, item)| {
                    path.starts_with(relative)
                        && matches!(item, OriginalEntry::File(_))
                        && crate::install::is_dll_file(path)
                }) {
                    "legacy:directory"
                } else {
                    "legacy:preserved-directory"
                }
            } else {
                "legacy:file"
            };
            additions.push(ProfileEntry {
                mod_id: id,
                version,
                source: Some(source.into()),
                ..Default::default()
            });
        }
        Ok(LegacyMigrationPlan {
            game,
            plugins,
            before,
            additions,
            store: self.store.root().to_owned(),
            inventory,
            missing_plugins,
        })
    }

    pub fn apply_legacy_migration(&self, confirmed: &LegacyMigrationPlan) -> Result<(), HubError> {
        let _lock = self.deployment_lock()?;
        if self.game_running()? {
            return Err(HubError::GameRunning);
        }
        if self.preview_legacy_migration()? != *confirmed {
            return Err(changed());
        }
        self.import_legacy_additions(confirmed)?;
        if self.preview_legacy_migration()? != *confirmed {
            return Err(changed());
        }
        if confirmed.missing_plugins {
            fs::create_dir(&confirmed.plugins).map_err(HubError::Io)?;
        }
        if self.profiles.load(&confirmed.before.name).is_none() {
            self.profiles
                .save(&confirmed.before)
                .map_err(HubError::Io)?;
        }
        let before = self
            .profiles
            .prepare_generation_profile(&confirmed.before.name)
            .map_err(HubError::Io)?;
        let mut after = before.clone();
        after.active = true;
        after.entries.extend(confirmed.additions.clone());
        let deployment = GenerationStore::open(&confirmed.game)?;
        let next = deployment.build(&after, &self.store)?;
        deployment.preview_exact_migration(next.id())?;
        self.commit_generation(&deployment, next.id(), next.id(), &before, &after)
    }

    fn import_legacy_additions(&self, confirmed: &LegacyMigrationPlan) -> Result<(), HubError> {
        for entry in &confirmed.additions {
            let source = entry.source.as_deref().ok_or_else(changed)?;
            let directory = source != "legacy:file";
            let name = if directory {
                entry.mod_id.as_str()
            } else {
                entry.mod_id.strip_prefix("legacy.").ok_or_else(changed)?
            };
            let path = confirmed.plugins.join(name);
            if self
                .store
                .read_entry(&entry.mod_id, &entry.version)
                .is_none()
            {
                if directory {
                    self.store
                        .import_dir(&path, &entry.mod_id, &entry.version, source)
                        .map_err(|e| plan_error(e.to_string()))?;
                } else {
                    self.store
                        .import_file(&path, &entry.mod_id, &entry.version, source)
                        .map_err(|e| plan_error(e.to_string()))?;
                }
            }
        }
        Ok(())
    }
}

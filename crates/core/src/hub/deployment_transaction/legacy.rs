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

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProfileSetupPlan {
    legacy: LegacyMigrationPlan,
    saved: Vec<Profile>,
    loader_data: BTreeMap<PathBuf, BTreeMap<PathBuf, OriginalEntry>>,
}

impl ProfileSetupPlan {
    pub fn game_folder(&self) -> &std::path::Path {
        &self.legacy.game
    }

    pub fn profile_name(&self) -> &str {
        &self.legacy.before.name
    }

    pub fn mod_count(&self) -> usize {
        self.legacy.before.entries.len() + self.legacy.additions.len()
    }

    pub fn needs_migration(&self) -> bool {
        self.mod_count() > 0
            || !self.saved.is_empty()
            || self
                .loader_data
                .values()
                .any(|inventory| !inventory.is_empty())
    }
}

impl Hub {
    pub fn preview_profile_setup(&self) -> Result<ProfileSetupPlan, HubError> {
        self.check_pending_install()?;
        if !cfg!(any(target_os = "linux", windows)) || self.generation_active()? {
            return Err(changed());
        }
        let game = self.game_folder().ok_or(HubError::NoGameFolder)?;
        if crate::paths::is_inside(self.store.root(), &game)
            || crate::paths::is_inside(&self.app_data, &game)
            || crate::paths::is_inside(&game, &self.app_data)
        {
            return Err(plan_error(format!(
                "Game directory {} overlaps the Store or application data",
                game.display()
            )));
        }
        let loader = crate::paths::resolve_child(&game, "BepInEx");
        let deployment = GenerationStore::open(&game)?;
        let legacy = if GenerationStore::managed_installation(&game)? {
            let active = deployment.active_id()?.ok_or_else(changed)?;
            let plugins = deployment.verified_plugins(&active)?;
            LegacyMigrationPlan {
                game,
                inventory: collect_original(&plugins)?,
                plugins,
                before: deployment.verify(&active)?.profile().clone(),
                additions: Vec::new(),
                store: self.store.root().to_owned(),
                missing_plugins: false,
            }
        } else {
            self.check_link_index()?;
            self.preview_legacy_migration()?
        };
        let mut saved = Vec::new();
        for name in self.profiles.list() {
            let profile = self.profiles.load(&name).ok_or_else(changed)?;
            saved.push(profile);
        }
        let mut loader_data = BTreeMap::new();
        for name in ["config", "patchers"] {
            let path = crate::paths::resolve_child(&loader, name);
            match path.symlink_metadata() {
                Ok(metadata) if metadata.is_dir() && !crate::paths::is_link(&metadata) => {
                    let inventory = collect_original(&path)?;
                    if inventory
                        .values()
                        .any(|item| matches!(item, OriginalEntry::Link(_)))
                    {
                        return Err(plan_error(format!(
                            "Cannot migrate links in {}",
                            path.display()
                        )));
                    }
                    loader_data.insert(path, inventory);
                }
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => (),
                _ => return Err(plan_error(format!("Cannot migrate {}", path.display()))),
            }
        }
        Ok(ProfileSetupPlan {
            legacy,
            saved,
            loader_data,
        })
    }

    pub fn apply_profile_setup(&self, confirmed: &ProfileSetupPlan) -> Result<(), HubError> {
        let _lock = self.deployment_lock()?;
        if self.game_running()? {
            return Err(HubError::GameRunning);
        }
        if self.preview_profile_setup()? != *confirmed {
            return Err(changed());
        }
        self.import_legacy_additions(&confirmed.legacy)?;

        let mut profile = confirmed.legacy.before.clone();
        profile.entries.extend(confirmed.legacy.additions.clone());
        let mut saved = vec![profile.clone()];
        saved.extend(
            confirmed
                .saved
                .iter()
                .filter(|item| item.name != profile.name)
                .cloned(),
        );
        let catalog = self.profile_catalog();
        profile.id = Some(catalog.import_profiles(&saved)?);
        profile.active = false;
        self.publish_v2_checked(None, &profile, true, |plugins| {
            if self.preview_profile_setup()? != *confirmed
                || collect_original(plugins)? != confirmed.legacy.inventory
            {
                return Err(changed());
            }
            let runtime_loader = plugins.parent().ok_or_else(changed)?;
            for (source, expected) in &confirmed.loader_data {
                let folder = source.file_name().ok_or_else(changed)?;
                let mut copied = collect_original(&runtime_loader.join(folder))?;
                let default_config = PathBuf::from("BepInEx.cfg");
                if folder.eq_ignore_ascii_case("config") && !expected.contains_key(&default_config)
                {
                    copied.remove(&default_config);
                }
                if &copied != expected {
                    return Err(changed());
                }
            }
            Ok(())
        })
    }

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

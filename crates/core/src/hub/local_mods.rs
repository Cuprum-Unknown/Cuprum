//! Installed-mod snapshots and ownership-aware local changes.

use std::path::{Path, PathBuf};

use super::{Hub, HubError};
use crate::mods::{self, InstalledMod};
use crate::profiles::{self, ProfileEntry, ProfileError};
use crate::{paths, sources};

impl Hub {
    pub fn plugins_dir(&self) -> Result<PathBuf, HubError> {
        let game = self.game_folder().ok_or(HubError::NoGameFolder)?;
        let root = paths::game_paths(&game)?;
        Ok(mods::plugins_dir(&root)?)
    }

    pub fn scan_mods(&self) -> Result<Vec<InstalledMod>, HubError> {
        let game = self.game_folder().ok_or(HubError::NoGameFolder)?;
        let root = paths::game_paths(&game)?;
        let Some(plugins) = mods::find_plugins_dir(&root) else {
            return Ok(Vec::new());
        };
        let mut mods = mods::scan(
            &plugins,
            &self.metadata,
            &self.catalogs,
            &self.settings.ignored_dependency_names,
        )?;
        self.apply_profile_identity(&plugins, &mut mods);
        let disabled = self.disabled_profile_mods(&plugins, &mods);
        mods.extend(disabled);
        self.annotate_thunderstore_versions(&plugins, &mut mods);
        mods::annotate(
            &mut mods,
            &self.catalogs,
            &self.settings.ignored_dependency_names,
        );
        self.logs.activity(
            "Mods",
            &format!("Scanned {} mod(s) in {}.", mods.len(), plugins.display()),
        );
        Ok(mods)
    }

    pub fn is_managed_path(&self, path: &Path) -> bool {
        self.links.get(path).is_some()
            || self
                .profile_targets()
                .iter()
                .any(|target| target.as_path() == path)
    }

    pub fn managed_mod_status(&self, mods: &[InstalledMod]) -> Vec<bool> {
        let targets: std::collections::BTreeSet<_> = self.profile_targets().into_iter().collect();
        mods.iter()
            .map(|item| {
                self.links.get(&item.source_path).is_some() || targets.contains(&item.source_path)
            })
            .collect()
    }

    pub fn annotate_installed_mods(&self, mods: &mut [InstalledMod]) {
        mods::annotate(
            mods,
            &self.catalogs,
            &self.settings.ignored_dependency_names,
        );
    }

    pub fn set_mod_enabled(
        &mut self,
        item: &InstalledMod,
        enabled: bool,
    ) -> Result<usize, HubError> {
        if self.generation_active()? {
            let (_, profile, index) = self
                .profile_entry_index(&item.source_path)
                .ok_or(HubError::ManagedByProfile)?;
            return self.set_profile_entry_enabled(item, enabled, (profile, index));
        }
        self.check_link_index()?;
        if let Some((_, profile, index)) = self.profile_entry_index(&item.source_path) {
            return self.set_profile_entry_enabled(item, enabled, (profile, index));
        }
        if self.links.get(&item.source_path).is_some() {
            return Err(HubError::ManagedByProfile);
        }
        let plugins = self.plugins_dir()?;
        let changed = mods::set_enabled(&plugins, item, enabled)?;
        self.logs.activity(
            "Mods",
            &format!(
                "{} {} ({} DLL file(s), {}).",
                if enabled { "Enabled" } else { "Disabled" },
                item.name,
                changed,
                item.source_path.display()
            ),
        );
        Ok(changed)
    }

    pub fn set_all_mods_enabled(&mut self, enabled: bool) -> Result<usize, HubError> {
        if self.generation_active()? {
            let (_, mut profile) = self.active_profile().ok_or(HubError::ManagedByProfile)?;
            let previous = profile.clone();
            let mut count = 0;
            for entry in &mut profile.entries {
                if protected_runtime_entry(entry) {
                    continue;
                }
                if entry.enabled != enabled {
                    entry.enabled = enabled;
                    count += 1;
                }
            }
            self.apply_generation_profile_change(&previous, &profile)?;
            return Ok(count);
        }
        self.check_link_index()?;
        self.ensure_game_closed()?;
        let plugins = self.plugins_dir()?;
        let mut changed = 0;
        if let Some((_, mut profile)) = self.active_profile() {
            let mut dirty = false;
            for entry in &mut profile.entries {
                if entry.enabled != enabled {
                    entry.enabled = enabled;
                    dirty = true;
                    changed += 1;
                }
            }
            if dirty {
                self.apply_profile_change(&profile, None)?;
            }
        }
        changed += mods::set_all_enabled_except(&plugins, enabled, &self.managed_targets())?;
        self.logs.activity(
            "Mods",
            &format!(
                "{} {changed} item(s) in {}.",
                if enabled { "Enabled" } else { "Disabled" },
                plugins.display()
            ),
        );
        Ok(changed)
    }

    pub fn delete_scope(&self, item: &InstalledMod) -> Result<mods::DeleteScope, HubError> {
        let plugins = self.plugins_dir()?;
        Ok(mods::delete_scope(&plugins, item)?)
    }

    pub fn delete_mod(&mut self, item: &InstalledMod) -> Result<usize, HubError> {
        if self.generation_active()? {
            return self.remove_profile_entry(item);
        }
        self.check_link_index()?;
        if self.profile_entry_index(&item.source_path).is_some() {
            return self.remove_profile_entry(item);
        }
        if self.links.get(&item.source_path).is_some() {
            return Err(HubError::ManagedByProfile);
        }
        self.ensure_game_closed()?;
        let plugins = self.plugins_dir()?;
        let removed = mods::delete_mod(&plugins, item)?;
        self.logs.activity(
            "Mods",
            &format!(
                "Deleted {} ({} file(s), {}).",
                item.name,
                removed,
                item.source_path.display()
            ),
        );
        Ok(removed)
    }

    pub fn delete_all_scope(&self) -> Result<mods::DeleteScope, HubError> {
        let plugins = self.plugins_dir()?;
        Ok(mods::delete_all_scope(&plugins)?)
    }

    pub fn delete_all_mods(&mut self) -> Result<usize, HubError> {
        if self.generation_active()? {
            let (_, mut profile) = self.active_profile().ok_or(HubError::ManagedByProfile)?;
            let previous = profile.clone();
            let before = profile.entries.len();
            profile
                .entries
                .retain(|entry| protected_runtime_entry(entry));
            let count = before - profile.entries.len();
            self.apply_generation_profile_change(&previous, &profile)?;
            return Ok(count);
        }
        self.check_link_index()?;
        self.ensure_game_closed()?;
        let plugins = self.plugins_dir()?;
        let mut changed = 0;
        if let Some((_, mut profile)) = self.active_profile()
            && !profile.entries.is_empty()
        {
            changed += profile.entries.len();
            profile.entries.clear();
            self.apply_profile_change(&profile, None)?;
        }
        changed += mods::delete_all_except(&plugins, &self.managed_targets())?;
        self.logs.activity(
            "Mods",
            &format!("Deleted {changed} item(s) from {}.", plugins.display()),
        );
        Ok(changed)
    }

    pub(super) fn set_profile_entry_enabled(
        &mut self,
        item: &InstalledMod,
        enabled: bool,
        (mut profile, index): (profiles::Profile, usize),
    ) -> Result<usize, HubError> {
        if self.generation_active()? {
            if protected_runtime_entry(&profile.entries[index]) {
                return Err(HubError::ManagedByProfile);
            }
            if profile.entries[index].enabled == enabled {
                return Ok(0);
            }
            let previous = profile.clone();
            profile.entries[index].enabled = enabled;
            self.apply_generation_profile_change(&previous, &profile)?;
            return Ok(1);
        }
        self.ensure_game_closed()?;
        if profile.entries[index].enabled == enabled {
            return Ok(0);
        }
        profile.entries[index].enabled = enabled;
        self.apply_profile_toggle(&profile, index, &item.source_path)?;
        self.logs.activity(
            "Profiles",
            &format!(
                "{} {} in profile {}.",
                if enabled { "Enabled" } else { "Disabled" },
                item.name,
                profile.name
            ),
        );
        Ok(1)
    }

    fn remove_profile_entry(&mut self, item: &InstalledMod) -> Result<usize, HubError> {
        if self.generation_active()? {
            let (_, mut profile, index) = self
                .profile_entry_index(&item.source_path)
                .ok_or(HubError::ManagedByProfile)?;
            if protected_runtime_entry(&profile.entries[index]) {
                return Err(HubError::ManagedByProfile);
            }
            let previous = profile.clone();
            profile.entries.remove(index);
            self.apply_generation_profile_change(&previous, &profile)?;
            return Ok(1);
        }
        self.ensure_game_closed()?;
        let Some((name, mut profile, index)) = self.profile_entry_index(&item.source_path) else {
            return Err(HubError::ManagedByProfile);
        };
        profile.entries.remove(index);
        self.apply_profile_change(&profile, Some(&item.source_path))?;
        self.logs.activity(
            "Profiles",
            &format!("Removed {} from profile {name}.", item.name),
        );
        Ok(1)
    }

    pub(super) fn disabled_profile_mods(
        &self,
        plugins: &Path,
        scanned: &[InstalledMod],
    ) -> Vec<InstalledMod> {
        let Some((_, profile)) = self.active_profile() else {
            return Vec::new();
        };
        let mut added = Vec::new();
        for entry in profile.entries.iter().filter(|entry| !entry.enabled) {
            let Some(payload) = self.store.resolve(&entry.mod_id, &entry.version) else {
                continue;
            };
            let Some(manifest) = self.store.read_entry(&entry.mod_id, &entry.version) else {
                continue;
            };
            let target = profiles::deployment_target(&manifest.files, &entry.mod_id, plugins);
            if scanned
                .iter()
                .chain(added.iter())
                .any(|item| item.source_path == target)
            {
                continue;
            }
            added.extend(self.build_disabled_profile_mod(
                entry,
                &payload,
                &target,
                profiles::deployment(&manifest.files),
            ));
        }
        added
    }

    pub(super) fn apply_profile_identity(&self, plugins: &Path, mods: &mut [InstalledMod]) {
        let Some((_, profile)) = self.active_profile() else {
            return;
        };
        for entry in profile.entries.iter().filter(|entry| entry.enabled) {
            let Some(source) = self.source_entry_for(entry) else {
                continue;
            };
            if source.matcher.dll.is_empty() {
                continue;
            }
            let Some(target) = profiles::entry_target(entry, &self.store, plugins) else {
                continue;
            };
            let Some(index) = mods.iter().position(|item| item.source_path == target) else {
                continue;
            };
            let Some(item) = self.build_sourced_profile_mod(entry, &target) else {
                continue;
            };
            mods[index] = item;
        }
    }

    pub(super) fn source_entry_for(&self, entry: &ProfileEntry) -> Option<&sources::SourceEntry> {
        let source = entry.source.as_deref()?;
        let entries = &self.sources.as_ref()?.entries;
        if let Some(slug) = source.strip_prefix("github:") {
            return entries
                .iter()
                .find(|item| item.repo.slug().eq_ignore_ascii_case(slug));
        }
        let id = source.strip_prefix("nexus:")?.parse().ok()?;
        let mut matches = entries.iter().filter(|item| item.nexus_id == Some(id));
        let item = matches.next()?;
        matches.next().is_none().then_some(item)
    }

    pub(super) fn active_profile(&self) -> Option<(String, profiles::Profile)> {
        let name = self.profiles.active()?;
        let profile = self.profiles.load(&name)?;
        Some((name, profile))
    }

    pub(super) fn profile_targets(&self) -> Vec<PathBuf> {
        let Some((_, profile)) = self.active_profile() else {
            return Vec::new();
        };
        let Ok(plugins) = self.plugins_dir() else {
            return Vec::new();
        };
        profile
            .entries
            .iter()
            .filter_map(|entry| profiles::entry_target(entry, &self.store, &plugins))
            .collect()
    }

    pub(super) fn profile_entry_index(
        &self,
        path: &Path,
    ) -> Option<(String, profiles::Profile, usize)> {
        let (name, profile) = self.active_profile()?;
        let plugins = self.plugins_dir().ok()?;
        let index = profile.entries.iter().position(|entry| {
            profiles::entry_target(entry, &self.store, &plugins)
                .is_some_and(|target| paths::same_target(&target, path))
        })?;
        Some((name, profile, index))
    }

    fn managed_targets(&self) -> Vec<PathBuf> {
        let mut targets: Vec<PathBuf> = self
            .links
            .entries()
            .map(|(target, _)| PathBuf::from(target))
            .collect();
        for target in self.profile_targets() {
            if !targets.contains(&target) {
                targets.push(target);
            }
        }
        targets
    }

    pub(super) fn check_link_index(&self) -> Result<(), HubError> {
        self.check_pending_install()?;
        self.check_legacy_deployment()?;
        self.links.check_loaded().map_err(|source| {
            ProfileError::Io {
                path: self.links.path().to_path_buf(),
                source,
            }
            .into()
        })
    }
}

fn protected_runtime_entry(entry: &profiles::ProfileEntry) -> bool {
    matches!(
        entry.source.as_deref(),
        Some("cuprum:bridge" | "legacy:preserved-directory")
    ) || entry.source.as_deref() == Some("legacy:file")
        && !entry.mod_id.to_ascii_lowercase().ends_with(".dll")
}

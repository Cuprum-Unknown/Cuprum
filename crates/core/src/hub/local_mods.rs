//! Installed-mod snapshots and ownership-aware local changes.

use std::path::{Path, PathBuf};

use super::{Hub, HubError};
use crate::mods::{self, InstalledMod};
use crate::profiles::{self, ProfileEntry, ProfileError};
use crate::{paths, sources};

/// A unique, editable target in the runtime shown by the installed list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LocalTarget {
    pub(super) path: PathBuf,
    pub(super) entry: ProfileEntry,
    profile_id: Option<String>,
}

impl LocalTarget {
    pub fn path(&self) -> &Path {
        &self.path
    }
    pub fn name(&self) -> &str {
        &self.entry.mod_id
    }
    pub fn version(&self) -> &str {
        &self.entry.version
    }
    pub fn enabled(&self) -> bool {
        self.entry.enabled
    }
    pub fn source(&self) -> Option<&str> {
        self.entry.source.as_deref()
    }
    /// CUR Bridge keeps its individual controls, outside multi-selection.
    pub fn selectable(&self) -> bool {
        !protected_runtime_entry(&self.entry) && self.source() != Some(crate::cur::BRIDGE_ID)
    }
    pub fn is_cur(&self) -> bool {
        self.source().is_some_and(crate::cur::valid_id)
    }
}

/// Single-pass active profile metadata used by UI row builders without repeated disk reads.
#[derive(Debug, Clone, Default)]
pub struct LocalModSnapshot {
    pub managed_paths: std::collections::BTreeSet<PathBuf>,
    pub legacy_github_paths: std::collections::BTreeSet<PathBuf>,
    pub targets: std::collections::BTreeMap<PathBuf, LocalTarget>,
    pub cur_installed: std::collections::BTreeMap<String, (String, bool)>,
    pub thunderstore_installed: Vec<(String, String)>,
}

impl Hub {
    pub fn local_mod_snapshot(&self) -> LocalModSnapshot {
        let mut snapshot = LocalModSnapshot::default();
        let Some((_, profile)) = self.active_profile() else {
            return snapshot;
        };
        let plugins = self.plugins_dir().ok();
        let mut seen_targets = std::collections::BTreeSet::new();
        for entry in profile.entries {
            if let Some(source) = entry.source.as_deref() {
                if source.starts_with(crate::cur::PREFIX) {
                    snapshot
                        .cur_installed
                        .insert(source.to_owned(), (entry.version.clone(), entry.enabled));
                } else if let Some(ts_id) = source.strip_prefix(crate::thunderstore::SOURCE_PREFIX)
                {
                    snapshot
                        .thunderstore_installed
                        .push((ts_id.to_owned(), entry.version.clone()));
                }
            }
            let Some(plugins) = plugins.as_deref() else {
                continue;
            };
            let Some(path) = profiles::entry_target(&entry, &self.store, plugins) else {
                continue;
            };
            snapshot.managed_paths.insert(path.clone());
            if entry
                .source
                .as_deref()
                .is_some_and(|source| source.starts_with("github:"))
            {
                snapshot.legacy_github_paths.insert(path.clone());
            }
            if !seen_targets.insert(path.clone()) || protected_runtime_entry(&entry) {
                snapshot.targets.remove(&path);
                continue;
            }
            snapshot.targets.insert(
                path.clone(),
                LocalTarget {
                    path,
                    entry,
                    profile_id: profile.id.clone(),
                },
            );
        }
        snapshot
    }

    pub fn local_targets(&self) -> std::collections::BTreeMap<PathBuf, LocalTarget> {
        let mut targets = std::collections::BTreeMap::new();
        let (Some((_, profile)), Ok(plugins)) = (self.active_profile(), self.plugins_dir()) else {
            return targets;
        };
        let mut seen = std::collections::BTreeSet::new();
        for entry in profile.entries {
            let Some(path) = profiles::entry_target(&entry, &self.store, &plugins) else {
                continue;
            };
            if !seen.insert(path.clone()) || protected_runtime_entry(&entry) {
                targets.remove(&path);
                continue;
            }
            targets.insert(
                path.clone(),
                LocalTarget {
                    path,
                    entry,
                    profile_id: profile.id.clone(),
                },
            );
        }
        targets
    }

    pub(super) fn resolve_selection(
        &self,
        profile: &profiles::Profile,
        plugins: &Path,
        selected: &[LocalTarget],
    ) -> Result<std::collections::BTreeSet<usize>, HubError> {
        let mut indices = std::collections::BTreeSet::new();
        if selected.is_empty() {
            return Err(HubError::ManagedByProfile);
        }
        let paths: Vec<_> = profile
            .entries
            .iter()
            .map(|e| profiles::entry_target(e, &self.store, plugins))
            .collect();
        for target in selected {
            let mut matches = paths
                .iter()
                .enumerate()
                .filter(|(_, path)| path.as_deref() == Some(target.path()));
            let (index, _) = matches.next().ok_or(ProfileError::PlanChanged)?;
            if matches.next().is_some() || !indices.insert(index) || !target.selectable() {
                return Err(HubError::ManagedByProfile);
            }
            if profile.id != target.profile_id || profile.entries[index] != target.entry {
                return Err(ProfileError::PlanChanged.into());
            }
        }
        Ok(indices)
    }

    pub fn set_selected_mods_enabled(
        &self,
        selected: &[LocalTarget],
        enabled: bool,
    ) -> Result<usize, HubError> {
        self.require_generation_deployment()?;
        let (_, before) = self.active_profile().ok_or(HubError::ManagedByProfile)?;
        let indices = self.resolve_selection(&before, &self.plugins_dir()?, selected)?;
        let mut after = before.clone();
        let mut count = 0;
        for i in indices {
            if after.entries[i].enabled != enabled {
                after.entries[i].enabled = enabled;
                count += 1;
            }
        }
        if count > 0 {
            self.toggle_entries(&before, &after)?;
        }
        Ok(count)
    }

    pub fn plugins_dir(&self) -> Result<PathBuf, HubError> {
        let game = self.game_folder().ok_or(HubError::NoGameFolder)?;
        if let Some(plugins) = self.v2_plugins()? {
            return Ok(plugins);
        }
        let root = paths::game_paths(&game)?;
        Ok(mods::plugins_dir(&root)?)
    }

    pub fn scan_mods(&self) -> Result<Vec<InstalledMod>, HubError> {
        let game = self.game_folder().ok_or(HubError::NoGameFolder)?;
        let root = paths::game_paths(&game)?;
        let active_runtime = self.active_runtime_with_plugins()?;
        let (plugins, active_generation, active_profile) = match active_runtime {
            Some((plugins, generation, profile)) => (plugins, Some(generation), Some(profile)),
            None => {
                let Some(plugins) = mods::find_plugins_dir(&root) else {
                    return Ok(Vec::new());
                };
                (plugins, None, None)
            }
        };
        let mut mods = mods::scan(
            &plugins,
            &self.metadata,
            &self.catalogs,
            &self.settings.ignored_dependency_names,
        )?;
        if let Some(profile) = active_profile.as_ref() {
            if let Some(generation) = active_generation.as_ref()
                && !generation.dev_targets().is_empty()
            {
                let managed_targets: std::collections::BTreeSet<PathBuf> = profile
                    .entries
                    .iter()
                    .filter_map(|entry| profiles::entry_target(entry, &self.store, &plugins))
                    .collect();
                mods.retain_mut(|item| {
                    let is_dev = item
                        .source_path
                        .file_name()
                        .and_then(|name| name.to_str())
                        .is_some_and(|name| generation.is_dev_target(name));
                    if !is_dev {
                        return true;
                    }
                    let is_managed = managed_targets
                        .iter()
                        .any(|target| paths::same_target(target, &item.source_path));
                    if is_managed {
                        item.declared_dependencies.clear();
                        true
                    } else {
                        false
                    }
                });
            }
            self.apply_profile_identity_with(&plugins, profile, &mut mods);
            let disabled = self.disabled_profile_mods_with(&plugins, profile, &mods);
            mods.extend(disabled);
            self.annotate_thunderstore_versions_with(&plugins, profile, &mut mods);
        }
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

    fn active_runtime_with_plugins(
        &self,
    ) -> Result<
        Option<(
            PathBuf,
            profiles::generations::Generation,
            profiles::Profile,
        )>,
        HubError,
    > {
        let Some(installation) = self.v2_installation()? else {
            return Ok(None);
        };
        let catalog = self.profile_catalog();
        let Some(launch) = catalog.selected_launch(&installation)? else {
            return Ok(None);
        };
        let loader = launch
            .preloader
            .ancestors()
            .nth(2)
            .ok_or(ProfileError::PlanChanged)?;
        let (_, generation, profile) = catalog.snapshot_for_launch(&launch, false)?;
        Ok(Some((loader.join("plugins"), generation, profile)))
    }

    pub fn managed_mod_status(&self, mods: &[InstalledMod]) -> Vec<bool> {
        let targets: std::collections::BTreeSet<_> = self.profile_targets().into_iter().collect();
        mods.iter()
            .map(|item| targets.contains(&item.source_path))
            .collect()
    }

    pub fn set_mod_enabled(&self, item: &InstalledMod, enabled: bool) -> Result<usize, HubError> {
        self.require_generation_deployment()?;
        let (_, mut profile, index) = self
            .profile_entry_index(&item.source_path)
            .ok_or(HubError::ManagedByProfile)?;
        if protected_runtime_entry(&profile.entries[index]) {
            return Err(HubError::ManagedByProfile);
        }
        if profile.entries[index].enabled == enabled {
            return Ok(0);
        }
        let previous = profile.clone();
        profile.entries[index].enabled = enabled;
        self.toggle_entries(&previous, &profile)?;
        Ok(1)
    }

    pub fn set_all_mods_enabled(&self, enabled: bool) -> Result<usize, HubError> {
        self.require_generation_deployment()?;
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
        if count == 0 {
            return Ok(0);
        }
        self.toggle_entries(&previous, &profile)?;
        Ok(count)
    }

    pub(super) fn disabled_profile_mods_with(
        &self,
        plugins: &Path,
        profile: &profiles::Profile,
        scanned: &[InstalledMod],
    ) -> Vec<InstalledMod> {
        let mut added = Vec::new();
        for entry in profile.entries.iter().filter(|entry| !entry.enabled) {
            let Some(payload) = self.store.resolve(&entry.mod_id, &entry.version) else {
                continue;
            };
            let Some(manifest) = self.store.read_entry(&entry.mod_id, &entry.version) else {
                continue;
            };
            let deployment = profiles::manifest_deployment(&manifest);
            let target = deployment.target(&entry.mod_id, &manifest.source, plugins);
            if scanned
                .iter()
                .chain(added.iter())
                .any(|item| item.source_path == target)
            {
                continue;
            }
            added.extend(self.build_disabled_profile_mod(entry, &payload, &target, deployment));
        }
        added
    }

    pub(super) fn apply_profile_identity_with(
        &self,
        plugins: &Path,
        profile: &profiles::Profile,
        mods: &mut [InstalledMod],
    ) {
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

    pub fn active_profile(&self) -> Option<(String, profiles::Profile)> {
        let (_, profile) = self.active_runtime(false).ok().flatten()?;
        Some((profile.name.clone(), profile))
    }

    pub(super) fn profile_for_planning(&self) -> Result<profiles::Profile, HubError> {
        Ok(self
            .active_runtime(false)?
            .map(|(_, profile)| profile)
            .unwrap_or_default())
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

    pub fn legacy_github_targets(&self) -> Vec<PathBuf> {
        let Some((_, profile)) = self.active_profile() else {
            return Vec::new();
        };
        let Ok(plugins) = self.plugins_dir() else {
            return Vec::new();
        };
        profile
            .entries
            .iter()
            .filter(|entry| {
                entry
                    .source
                    .as_deref()
                    .is_some_and(|source| source.starts_with("github:"))
            })
            .filter_map(|entry| profiles::entry_target(entry, &self.store, &plugins))
            .collect()
    }

    pub fn has_legacy_github_source(&self, item: &InstalledMod) -> bool {
        self.legacy_github_targets()
            .iter()
            .any(|target| paths::same_target(target, &item.source_path))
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
}

pub(super) fn protected_runtime_entry(entry: &profiles::ProfileEntry) -> bool {
    matches!(
        entry.source.as_deref(),
        Some("cuprum:bridge" | "legacy:preserved-directory")
    ) || entry.source.as_deref() == Some("legacy:file")
        && !entry.mod_id.to_ascii_lowercase().ends_with(".dll")
}

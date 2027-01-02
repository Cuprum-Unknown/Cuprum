//! Profile catalog and selected runtime for each local installation.
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
pub(crate) mod doorstop;
pub(crate) use doorstop::setup_digest;

use serde::{Deserialize, Serialize};

use super::generations::{
    at, history, invalid, lock_file, new_id, read_json, require_directory, runtime_image, valid_id,
};
use super::{DependencyException, DevModEntry, Profile, ProfileEntry, ProfileError, is_valid_name};
use crate::{atomic, paths, store::Store};

const VERSION: u32 = 2;
const FILE: &str = "Profiles-v2.json";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ProfileV2 {
    pub name: String,
    pub entries: Vec<ModVersion>,
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub accepted_mismatches: BTreeSet<DependencyException>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub dev_mods: Vec<DevModEntry>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ModVersion {
    pub mod_id: String,
    pub version: String,
    pub enabled: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub automatic: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub dependencies: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cur: Option<crate::cur::Relations>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub metapack: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub no_plugin_unit: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Installation {
    pub game_root: PathBuf,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RuntimeSelection {
    pub profile_id: String,
    pub runtime_id: String,
}

use doorstop::native_target;
#[cfg(test)]
use doorstop::proton_path;
pub use doorstop::{DoorstopLaunch, NativeRestoreMode, NativeRestoreReport};

#[must_use]
pub(crate) struct SelectionCommit {
    launch: DoorstopLaunch,
    pub(crate) cleanup_error: Option<ProfileError>,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Catalog {
    schema_version: u32,
    pub profiles: BTreeMap<String, ProfileV2>,
    pub installations: BTreeMap<String, Installation>,
}

#[derive(Debug)]
pub(crate) struct InstallationRuntimes {
    pub(crate) active: Option<String>,
    pub(crate) live: Vec<(String, super::generations::Generation)>,
    pub(crate) orphaned: Vec<PathBuf>,
}

#[derive(Clone, Copy)]
enum SnapshotVerify {
    None,
    Lightweight,
    Full,
}

#[derive(Debug)]
pub struct ProfileCatalog {
    app_data: PathBuf,
}

impl ProfileCatalog {
    pub fn new(app_data: impl Into<PathBuf>) -> Self {
        Self {
            app_data: app_data.into(),
        }
    }

    pub fn load(&self) -> Result<Catalog, ProfileError> {
        let file = self.app_data.join(FILE);
        let state: Catalog = match read_json(&file) {
            Ok(state) => state,
            Err(ProfileError::Io { source, .. }) if source.kind() == io::ErrorKind::NotFound => {
                return Ok(Catalog {
                    schema_version: VERSION,
                    profiles: BTreeMap::new(),
                    installations: BTreeMap::new(),
                });
            }
            Err(error) => return Err(error),
        };
        if state.schema_version != VERSION {
            return Err(invalid(&file, "unsupported profile catalog version"));
        }
        for (id, profile) in &state.profiles {
            if !valid_id(id, "profile") {
                return Err(invalid(&file, "invalid profile ID"));
            }
            validate_profile(profile)?;
        }
        for (id, install) in &state.installations {
            if !valid_id(id, "installation") || !install.game_root.is_absolute() {
                return Err(invalid(&file, "invalid installation record"));
            }
        }
        Ok(state)
    }

    pub fn create_profile(&self, name: String) -> Result<String, ProfileError> {
        self.update(|state| {
            let profile = ProfileV2 {
                accepted_mismatches: BTreeSet::new(),
                name,
                entries: Vec::new(),
                dev_mods: Vec::new(),
            };
            validate_profile(&profile)?;
            let id = new_id("profile");
            state.profiles.insert(id.clone(), profile);
            Ok(id)
        })
    }

    pub(crate) fn create_imported_profile(&self, input: &Profile) -> Result<String, ProfileError> {
        self.update(|state| {
            let profile = ProfileV2 {
                accepted_mismatches: BTreeSet::new(),
                name: input.name.clone(),
                entries: Self::entries_from(input),
                dev_mods: Vec::new(),
            };
            validate_profile(&profile)?;
            if state
                .profiles
                .values()
                .any(|p| p.name.eq_ignore_ascii_case(&profile.name))
            {
                return Err(ProfileError::PlanChanged);
            }
            let id = new_id("profile");
            state.profiles.insert(id.clone(), profile);
            Ok(id)
        })
    }

    pub fn rename_profile(&self, id: &str, name: String) -> Result<(), ProfileError> {
        validate_display_name(&name)?;
        self.update(|state| {
            let profile = state
                .profiles
                .get_mut(id)
                .ok_or_else(|| unknown("profile", id))?;
            profile.name = name;
            Ok(())
        })
    }

    pub fn set_entries(&self, id: &str, entries: Vec<ModVersion>) -> Result<(), ProfileError> {
        self.save_entries(id, entries, BTreeSet::new(), None)
    }

    pub(crate) fn set_dev_mods(
        &self,
        id: &str,
        dev_mods: Vec<DevModEntry>,
    ) -> Result<(), ProfileError> {
        self.update(|state| {
            let profile = state
                .profiles
                .get_mut(id)
                .ok_or_else(|| unknown("profile", id))?;
            profile.dev_mods = dev_mods;
            validate_profile(profile)
        })
    }

    pub(crate) fn save_snapshot(&self, id: &str, input: &Profile) -> Result<(), ProfileError> {
        self.save_entries(
            id,
            Self::entries_from(input),
            input.accepted_mismatches.clone(),
            Some(input.dev_mods.clone()),
        )
    }

    fn save_entries(
        &self,
        id: &str,
        entries: Vec<ModVersion>,
        exceptions: BTreeSet<DependencyException>,
        dev_mods: Option<Vec<DevModEntry>>,
    ) -> Result<(), ProfileError> {
        self.update(|state| {
            let profile = state
                .profiles
                .get_mut(id)
                .ok_or_else(|| unknown("profile", id))?;
            profile.entries = entries;
            profile.accepted_mismatches = exceptions;
            if let Some(dev_mods) = dev_mods {
                profile.dev_mods = dev_mods;
            }
            validate_profile(profile)
        })
    }

    pub fn register_installation(&self, game_root: &Path) -> Result<String, ProfileError> {
        let game_root = at(game_root, game_root.canonicalize())?;
        require_directory(&game_root)?;
        if paths::is_inside(&self.app_data, &game_root)
            || paths::is_inside(&game_root, &self.app_data)
        {
            return Err(invalid(
                &game_root,
                "game installation and application data overlap",
            ));
        }
        self.update(|state| {
            if let Some((id, _)) = state
                .installations
                .iter()
                .find(|(_, install)| paths::same_directory(&install.game_root, &game_root))
            {
                return Ok(id.clone());
            }
            let id = new_id("installation");
            if state.installations.contains_key(&id) {
                return Err(invalid(
                    &game_root,
                    "installation ID already exists, retry registration",
                ));
            }
            state
                .installations
                .insert(id.clone(), Installation { game_root });
            Ok(id)
        })
    }

    pub(crate) fn entries_from(profile: &Profile) -> Vec<ModVersion> {
        profile
            .entries
            .iter()
            .map(|entry| ModVersion {
                mod_id: entry.mod_id.clone(),
                version: entry.version.clone(),
                enabled: entry.enabled,
                source: entry.source.clone(),
                automatic: entry.automatic,
                dependencies: entry.dependencies.clone(),
                cur: entry.cur.clone(),
                metapack: entry.metapack,
                no_plugin_unit: entry.no_plugin_unit,
            })
            .collect()
    }

    pub fn snapshot_profile(id: &str, profile: &ProfileV2) -> Profile {
        let mut input = Profile::new(&profile.name);
        input.id = Some(id.to_owned());
        input
            .accepted_mismatches
            .clone_from(&profile.accepted_mismatches);
        input.dev_mods.clone_from(&profile.dev_mods);
        input.entries = profile
            .entries
            .iter()
            .map(|entry| ProfileEntry {
                mod_id: entry.mod_id.clone(),
                version: entry.version.clone(),
                enabled: entry.enabled,
                source: entry.source.clone(),
                automatic: entry.automatic,
                dependencies: entry.dependencies.clone(),
                cur: entry.cur.clone(),
                metapack: entry.metapack,
                no_plugin_unit: entry.no_plugin_unit,
            })
            .collect();
        input
    }

    pub(crate) fn installation_for_game(
        &self,
        game: &Path,
    ) -> Result<Option<String>, ProfileError> {
        let game = at(game, game.canonicalize())?;
        Ok(self
            .load()?
            .installations
            .into_iter()
            .find(|(_, install)| paths::same_directory(&install.game_root, &game))
            .map(|(id, _)| id))
    }

    pub(crate) fn active_snapshot(
        &self,
        installation: &str,
        verify: bool,
    ) -> Result<Option<(String, Profile)>, ProfileError> {
        let Some(launch) = self.selected_launch(installation)? else {
            return Ok(None);
        };
        let (id, _, profile) = self.snapshot_for_launch(&launch, verify)?;
        Ok(Some((id, profile)))
    }

    pub(crate) fn active_snapshot_lightweight(
        &self,
        installation: &str,
    ) -> Result<Option<(String, Profile)>, ProfileError> {
        let Some(launch) = self.selected_launch(installation)? else {
            return Ok(None);
        };
        let (id, _, profile) =
            self.snapshot_for_launch_mode(&launch, SnapshotVerify::Lightweight)?;
        Ok(Some((id, profile)))
    }

    pub(crate) fn snapshot_for_launch(
        &self,
        launch: &DoorstopLaunch,
        verify: bool,
    ) -> Result<(String, super::generations::Generation, Profile), ProfileError> {
        let mode = if verify {
            SnapshotVerify::Full
        } else {
            SnapshotVerify::None
        };
        self.snapshot_for_launch_mode(launch, mode)
    }

    fn snapshot_for_launch_mode(
        &self,
        launch: &DoorstopLaunch,
        verify: SnapshotVerify,
    ) -> Result<(String, super::generations::Generation, Profile), ProfileError> {
        let root = launch
            .preloader
            .ancestors()
            .nth(4)
            .ok_or_else(|| invalid(&launch.preloader, "invalid runtime hierarchy"))?;
        let id = root
            .file_name()
            .and_then(|name| name.to_str())
            .filter(|id| valid_id(id, "runtime"))
            .ok_or_else(|| invalid(root, "invalid runtime ID"))?;
        let generation = match verify {
            SnapshotVerify::None => runtime_image::snapshot(root, false)?,
            SnapshotVerify::Lightweight => runtime_image::snapshot_lightweight(root)?,
            SnapshotVerify::Full => runtime_image::snapshot(root, true)?,
        };
        let mut profile = generation.profile().clone();
        let parent = root
            .parent()
            .ok_or_else(|| invalid(root, "invalid runtime hierarchy"))?;
        if profile.id.as_deref() != Some(runtime_image::published_profile_id(parent, id)?.as_str())
        {
            return Err(invalid(
                root,
                "deployment snapshot belongs to a different profile",
            ));
        }
        let state = self.load()?;
        let saved = profile
            .id
            .as_ref()
            .and_then(|id| state.profiles.get(id))
            .ok_or_else(|| invalid(root, "runtime profile is missing"))?;
        profile.name.clone_from(&saved.name);
        profile.active = true;
        Ok((id.to_owned(), generation, profile))
    }

    pub(crate) fn runtime_root(&self, installation: &str, id: &str) -> PathBuf {
        self.app_data.join("Runtimes").join(installation).join(id)
    }

    pub(crate) fn runtime_history(
        &self,
        installation: &str,
        profile_id: &str,
    ) -> Result<Vec<(String, super::generations::Generation)>, ProfileError> {
        Ok(self
            .all_runtimes(installation)?
            .into_iter()
            .filter(|(_, snapshot)| snapshot.profile().id.as_deref() == Some(profile_id))
            .collect())
    }

    pub(crate) fn all_runtimes(
        &self,
        installation: &str,
    ) -> Result<Vec<(String, super::generations::Generation)>, ProfileError> {
        Ok(self.classify_runtimes(installation)?.live)
    }

    pub(crate) fn classify_runtimes(
        &self,
        installation: &str,
    ) -> Result<InstallationRuntimes, ProfileError> {
        let state = self.load()?;
        state.installation(installation)?;
        let active = self.active_snapshot(installation, false)?.map(|(id, _)| id);
        let parent = self.app_data.join("Runtimes").join(installation);
        for path in [&self.app_data.join("Runtimes"), &parent] {
            match require_directory(path) {
                Err(ProfileError::Io { source, .. })
                    if source.kind() == io::ErrorKind::NotFound =>
                {
                    return Ok(InstallationRuntimes {
                        active,
                        live: vec![],
                        orphaned: vec![],
                    });
                }
                checked => checked?,
            }
        }
        let mut live = Vec::new();
        let mut orphaned = Vec::new();
        let entries = match fs::read_dir(&parent) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                return Ok(InstallationRuntimes {
                    active,
                    live,
                    orphaned,
                });
            }
            result => at(&parent, result)?,
        };
        for entry in entries {
            let entry = at(&parent, entry)?;
            let id = entry.file_name().to_string_lossy().into_owned();
            if valid_id(&id, "runtime") {
                let root = entry.path();
                require_directory(&root)?;
                let is_active = active.as_deref() == Some(id.as_str());
                if !is_active && history::pending(&root)? {
                    orphaned.push(root);
                    continue;
                }
                let profile_id = runtime_image::published_profile_id(&parent, &id)?;
                if !is_active && !state.profiles.contains_key(&profile_id) {
                    orphaned.push(root);
                    continue;
                }
                let snapshot = runtime_image::snapshot(&root, false)?;
                if snapshot.profile().id.as_deref() != Some(profile_id.as_str()) {
                    return Err(ProfileError::PlanChanged);
                }
                live.push((id, snapshot));
            }
        }
        live.sort_by(|a, b| b.1.id().cmp(a.1.id()));
        orphaned.sort();
        Ok(InstallationRuntimes {
            active,
            live,
            orphaned,
        })
    }

    pub(crate) fn dev_mods_dir(&self, profile_id: &str) -> PathBuf {
        self.app_data.join("DevMods").join(profile_id)
    }

    pub(crate) fn remove_profile(&self, id: &str) -> Result<(), ProfileError> {
        self.update(|state| {
            for install_id in state.installations.keys() {
                if let Some(launch) = self.read_launch(state, install_id)?
                    && let Some(root) = launch.preloader.ancestors().nth(4)
                    && runtime_image::snapshot(root, false)?
                        .profile()
                        .id
                        .as_deref()
                        == Some(id)
                {
                    return Err(invalid(
                        root,
                        "select a different profile before removing this profile",
                    ));
                }
            }
            state
                .profiles
                .remove(id)
                .ok_or_else(|| unknown("profile", id))?;
            Ok(())
        })?;
        if valid_id(id, "profile") {
            let dev_dir = self.dev_mods_dir(id);
            match fs::symlink_metadata(&dev_dir) {
                Ok(meta) if !paths::is_link(&meta) && meta.is_dir() => {
                    at(&dev_dir, crate::links::remove_dir_all(&dev_dir))?;
                }
                Ok(_) => return Err(invalid(&dev_dir, "expected an ordinary directory")),
                Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                Err(error) => return at(&dev_dir, Err(error)),
            }
        }
        Ok(())
    }

    pub fn build_runtime(
        &self,
        installation_id: &str,
        profile_id: &str,
        store: &Store,
        previous_runtime: Option<&str>,
    ) -> Result<String, ProfileError> {
        let state = self.load()?;
        let install = state.installation(installation_id)?;
        let profile = state
            .profiles
            .get(profile_id)
            .ok_or_else(|| unknown("profile", profile_id))?;
        let input = Self::snapshot_profile(profile_id, profile);
        self.build_snapshot(
            installation_id,
            &install.game_root,
            &input,
            store,
            previous_runtime,
        )?
        .publish()
    }

    pub(crate) fn build_snapshot(
        &self,
        installation_id: &str,
        game_root: &Path,
        input: &Profile,
        store: &Store,
        previous_runtime: Option<&str>,
    ) -> Result<runtime_image::StagedRuntime, ProfileError> {
        let folder = self.app_data.join("Runtimes");
        let parent = folder.join(installation_id);
        if paths::is_inside(&parent, game_root) || paths::is_inside(&parent, store.root()) {
            return Err(invalid(
                &parent,
                "runtime directory overlaps the game or Store",
            ));
        }
        create_directory(&folder)?;
        create_directory(&parent)?;
        let dev_mods_dir = input.id.as_deref().map(|id| self.dev_mods_dir(id));
        runtime_image::build_loader(
            game_root,
            &parent,
            input,
            store,
            previous_runtime,
            dev_mods_dir.as_deref(),
        )
    }

    pub(crate) fn verify_runtime(&self, installation: &str, id: &str) -> Result<(), ProfileError> {
        let parent = self.app_data.join("Runtimes").join(installation);
        runtime_image::published_profile_id(&parent, id)?;
        runtime_image::snapshot(&parent.join(id), true)?;
        Ok(())
    }

    pub fn select_runtime(
        &self,
        installation_id: &str,
        selection: RuntimeSelection,
    ) -> Result<DoorstopLaunch, ProfileError> {
        let previous = self.selected_launch(installation_id)?;
        let commit = self.select_if_current_checked(
            installation_id,
            previous.as_ref(),
            selection.clone(),
            || self.verify_runtime(installation_id, &selection.runtime_id),
        )?;
        Ok(commit.launch)
    }

    pub(crate) fn select_if_current(
        &self,
        installation_id: &str,
        expected: Option<&DoorstopLaunch>,
        selection: RuntimeSelection,
    ) -> Result<SelectionCommit, ProfileError> {
        self.select_if_current_checked(installation_id, expected, selection, || Ok(()))
    }

    pub(crate) fn select_if_current_checked(
        &self,
        installation_id: &str,
        expected: Option<&DoorstopLaunch>,
        selection: RuntimeSelection,
        check: impl FnOnce() -> Result<(), ProfileError>,
    ) -> Result<SelectionCommit, ProfileError> {
        let state = self.load()?;
        let install = state.installation(installation_id)?;
        if !state.profiles.contains_key(&selection.profile_id) {
            return Err(unknown("profile", &selection.profile_id));
        }
        let launch = self.resolve(installation_id, &install.game_root, &selection)?;
        let previous_target = expected.map(DoorstopLaunch::target).transpose()?;
        doorstop::select_checked(
            &install.game_root,
            &launch.target()?,
            previous_target.as_deref(),
            || {
                if super::generations::toggle::pending(&self.app_data)
                    || history::compacted(
                        &self.runtime_root(installation_id, &selection.runtime_id),
                    )?
                {
                    return Err(ProfileError::PlanChanged);
                }
                check()?;
                // A pending runtime would disappear from history once Doorstop points elsewhere.
                if let Some(old) = expected {
                    history::mark_selected(old)?;
                }
                Ok(())
            },
        )?;
        // Doorstop has committed. Returning Err here would trigger pre-commit rollback.
        Ok(SelectionCommit {
            cleanup_error: history::mark_selected(&launch).err(),
            launch,
        })
    }

    pub fn selected_launch(
        &self,
        installation_id: &str,
    ) -> Result<Option<DoorstopLaunch>, ProfileError> {
        let state = self.load()?;
        self.read_launch(&state, installation_id)
    }

    pub(crate) fn selected_for_game(&self, game: &Path) -> Result<bool, ProfileError> {
        let state = self.load()?;
        let Some((id, _)) = state
            .installations
            .iter()
            .find(|(_, install)| paths::same_directory(&install.game_root, game))
        else {
            return Ok(false);
        };
        Ok(self.read_launch(&state, id)?.is_some())
    }

    fn read_launch(
        &self,
        state: &Catalog,
        id: &str,
    ) -> Result<Option<DoorstopLaunch>, ProfileError> {
        let install = state.installation(id)?;
        let Some(target) = doorstop::active_target(&install.game_root)? else {
            return Ok(None);
        };
        let Some(native) = native_target(&target) else {
            return Ok(None);
        };
        let parent = self.app_data.join("Runtimes").join(id);
        let parent = match parent.canonicalize() {
            Ok(parent) => parent,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return at(&parent, Err(error)),
        };
        let Some(runtime) = native.ancestors().nth(4) else {
            return Ok(None);
        };
        if !runtime
            .parent()
            .is_some_and(|folder| paths::same_directory(folder, &parent))
        {
            return Ok(None);
        }
        let runtime_id = runtime
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or_default();
        let profile_id = runtime_image::published_profile_id(&parent, runtime_id)?;
        if !state.profiles.contains_key(&profile_id) {
            return Err(unknown("profile", &profile_id));
        }
        let selection = RuntimeSelection {
            profile_id,
            runtime_id: runtime_id.to_owned(),
        };
        let launch = self.resolve(id, &install.game_root, &selection)?;
        if !paths::same_target(&native, &launch.preloader) {
            return Err(invalid(
                &native,
                "Doorstop target differs from the published preloader",
            ));
        }
        Ok(Some(launch))
    }

    fn resolve(
        &self,
        installation_id: &str,
        game_root: &Path,
        selection: &RuntimeSelection,
    ) -> Result<DoorstopLaunch, ProfileError> {
        let folder = self.app_data.join("Runtimes");
        require_directory(&folder)?;
        let parent = folder.join(installation_id);
        require_directory(&parent)?;
        let preloader = runtime_image::published_preloader(
            &parent,
            &selection.runtime_id,
            &selection.profile_id,
        )?;
        let executable = runtime_image::installed_executable(game_root)?;
        Ok(DoorstopLaunch {
            executable,
            preloader,
        })
    }

    fn update<T>(
        &self,
        change: impl FnOnce(&mut Catalog) -> Result<T, ProfileError>,
    ) -> Result<T, ProfileError> {
        at(&self.app_data, fs::create_dir_all(&self.app_data))?;
        require_directory(&self.app_data)?;
        let lock = self.app_data.join("profiles-v2.lock");
        let _guard = at(&lock, lock_file(&lock))?;
        let mut state = self.load()?;
        let result = change(&mut state)?;
        let file = self.app_data.join(FILE);
        let bytes = at(
            &file,
            serde_json::to_vec_pretty(&state).map_err(io::Error::other),
        )?;
        at(&file, atomic::replace(&file, &bytes))?;
        Ok(result)
    }
}

impl Catalog {
    fn installation(&self, id: &str) -> Result<&Installation, ProfileError> {
        self.installations
            .get(id)
            .ok_or_else(|| unknown("installation", id))
    }
}

fn validate_display_name(name: &str) -> Result<(), ProfileError> {
    if name.trim().is_empty() || name.chars().any(char::is_control) {
        return Err(ProfileError::InvalidName(name.to_owned()));
    }
    Ok(())
}

fn validate_profile(profile: &ProfileV2) -> Result<(), ProfileError> {
    validate_display_name(&profile.name)?;
    let mut seen = BTreeSet::new();
    for entry in &profile.entries {
        if !is_valid_name(&entry.mod_id) || !is_valid_name(&entry.version) {
            return Err(ProfileError::InvalidEntry {
                mod_id: entry.mod_id.clone(),
                version: entry.version.clone(),
            });
        }
        if !seen.insert(entry.mod_id.to_ascii_lowercase()) {
            return Err(ProfileError::DuplicateMod(entry.mod_id.clone()));
        }
    }
    let mut dev_seen = BTreeSet::new();
    for dev in &profile.dev_mods {
        if !crate::install::is_safe_component(&dev.name)
            || dev.name.contains(['\\', '/'])
            || dev.name.chars().any(char::is_control)
        {
            return Err(ProfileError::InvalidName(dev.name.clone()));
        }
        if !dev_seen.insert(dev.name.to_ascii_lowercase()) {
            return Err(ProfileError::DuplicateMod(dev.name.clone()));
        }
    }
    Ok(())
}

fn create_directory(path: &Path) -> Result<(), ProfileError> {
    match fs::create_dir(path) {
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => require_directory(path),
        result => at(path, result),
    }
}

fn unknown(kind: &str, id: &str) -> ProfileError {
    ProfileError::Io {
        path: PathBuf::from(FILE),
        source: io::Error::new(io::ErrorKind::NotFound, format!("unknown {kind} {id:?}")),
    }
}

#[cfg(test)]
mod tests;

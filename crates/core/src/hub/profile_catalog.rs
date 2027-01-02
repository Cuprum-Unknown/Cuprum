//! Desktop profile operations and runtime selection.
use super::{Hub, HubError};
#[cfg(test)]
use crate::profiles::catalog::RuntimeSelection;
use crate::profiles::{
    Profile, ProfileError,
    catalog::{
        ProfileCatalog,
        doorstop::{self, NativeRestoreReport},
    },
};
use serde::Serialize;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NativeRestorePlan {
    pub game_root: PathBuf,
    pub doorstop_path: PathBuf,
    pub has_original_backup: bool,
    pub active_profile_name: Option<String>,
}

impl Hub {
    pub(super) fn profile_catalog(&self) -> ProfileCatalog {
        ProfileCatalog::new(&self.app_data)
    }

    pub(super) fn v2_installation(&self) -> Result<Option<String>, HubError> {
        let Some(game) = self.game_folder() else {
            return Ok(None);
        };
        Ok(self.profile_catalog().installation_for_game(&game)?)
    }

    pub(super) fn active_runtime(
        &self,
        verify: bool,
    ) -> Result<Option<(String, Profile)>, HubError> {
        let Some(installation) = self.v2_installation()? else {
            return Ok(None);
        };
        Ok(self
            .profile_catalog()
            .active_snapshot(&installation, verify)?)
    }

    pub(super) fn active_runtime_lightweight(&self) -> Result<Option<(String, Profile)>, HubError> {
        let Some(installation) = self.v2_installation()? else {
            return Ok(None);
        };
        Ok(self
            .profile_catalog()
            .active_snapshot_lightweight(&installation)?)
    }

    pub fn desktop_profiles(&self) -> Result<Vec<Profile>, HubError> {
        let active = self.active_runtime(false)?.map(|(_, profile)| profile);
        let mut profiles: Vec<_> = self
            .profile_catalog()
            .load()?
            .profiles
            .into_iter()
            .map(|(id, saved)| {
                active
                    .as_ref()
                    .filter(|profile| profile.id.as_deref() == Some(id.as_str()))
                    .cloned()
                    .unwrap_or_else(|| ProfileCatalog::snapshot_profile(&id, &saved))
            })
            .collect();
        profiles.sort_by(|a, b| a.name.cmp(&b.name));
        Ok(profiles)
    }

    pub fn desktop_profile(&self, name: &str) -> Result<Profile, HubError> {
        self.desktop_profiles()?
            .into_iter()
            .find(|profile| profile.name == name)
            .ok_or_else(|| HubError::ProfileNotFound(name.to_owned()))
    }

    pub fn save_desktop_profile(
        &self,
        name: &str,
        snapshot: bool,
        overwrite: bool,
    ) -> std::io::Result<()> {
        use std::io::{Error, ErrorKind};
        let catalog = self.profile_catalog();
        let profiles = self.desktop_profiles().map_err(Error::other)?;
        let existing = profiles.iter().find(|profile| profile.name == name);
        if let Some(existing) = existing {
            if !overwrite {
                return Err(Error::new(
                    ErrorKind::AlreadyExists,
                    "profile already exists",
                ));
            }
            if existing.active {
                return Err(Error::other(
                    "select another profile before replacing this profile",
                ));
            }
        }
        let current = if snapshot {
            let current = profiles
                .iter()
                .find(|p| p.active)
                .ok_or_else(|| Error::other("no active profile"))?;
            Some(current)
        } else {
            None
        };
        let id = match existing.and_then(|p| p.id.clone()) {
            Some(id) => id,
            None => catalog
                .create_profile(name.to_owned())
                .map_err(Error::other)?,
        };
        if let Some(current) = current {
            catalog.save_snapshot(&id, current).map_err(Error::other)?;
        } else if overwrite {
            catalog.set_entries(&id, Vec::new()).map_err(Error::other)?;
        }
        Ok(())
    }

    pub fn rename_desktop_profile(&self, from: &str, to: &str) -> std::io::Result<()> {
        use std::io::{Error, ErrorKind};
        if self.desktop_profile(to).is_ok() {
            return Err(Error::new(
                ErrorKind::AlreadyExists,
                "profile name already exists",
            ));
        }
        let profile = self.desktop_profile(from).map_err(Error::other)?;
        self.profile_catalog()
            .rename_profile(profile.id.as_deref().unwrap_or_default(), to.to_owned())
            .map_err(Error::other)?;
        Ok(())
    }

    pub fn remove_desktop_profile(&self, name: &str) -> Result<(), HubError> {
        let profile = self.desktop_profile(name)?;
        Ok(self
            .profile_catalog()
            .remove_profile(profile.id.as_deref().unwrap_or_default())?)
    }

    pub(super) fn v2_plugins(&self) -> Result<Option<PathBuf>, HubError> {
        let Some(id) = self.v2_installation()? else {
            return Ok(None);
        };
        let Some(launch) = self.profile_catalog().selected_launch(&id)? else {
            return Ok(None);
        };
        let loader = launch
            .preloader
            .ancestors()
            .nth(2)
            .ok_or(ProfileError::PlanChanged)?;
        Ok(Some(loader.join("plugins")))
    }

    pub(super) fn unmanaged_plugins(&self) -> Result<Vec<PathBuf>, HubError> {
        let Some(plugins) = self.v2_plugins()? else {
            return Ok(Vec::new());
        };
        let catalog = self.profile_catalog();
        let installation = self.v2_installation()?.ok_or(ProfileError::PlanChanged)?;
        let launch = catalog
            .selected_launch(&installation)?
            .ok_or(ProfileError::PlanChanged)?;
        let (_, generation, _) = catalog.snapshot_for_launch(&launch, false)?;
        Ok(generation.unmanaged(&plugins)?)
    }

    /// Previews restoring the game's `doorstop_config.ini` back to native launch.
    pub fn preview_restore_native_launch(&self) -> Result<NativeRestorePlan, HubError> {
        self.check_pending_install()?;
        if self.game_running()? {
            return Err(HubError::GameRunning);
        }
        let game = self.game_folder().ok_or(HubError::NoGameFolder)?;
        let game_root = game.canonicalize().map_err(HubError::Io)?;
        let (_, active_profile) = self.active_runtime(false)?.ok_or_else(|| {
            HubError::Plan("Doorstop is not currently managed by a Cuprum profile".into())
        })?;
        let doorstop_path = doorstop::config_path(&game_root);
        let has_original_backup = doorstop::has_original_backup(&game_root)?;
        Ok(NativeRestorePlan {
            game_root,
            doorstop_path,
            has_original_backup,
            active_profile_name: Some(active_profile.name),
        })
    }

    /// Atomically restores native Doorstop launch configuration without deleting profiles, Store, DevMods, or game files.
    pub fn restore_native_launch(
        &mut self,
        plan: &NativeRestorePlan,
    ) -> Result<NativeRestoreReport, HubError> {
        let _lock = self.deployment_lock()?;
        let current = self.preview_restore_native_launch()?;
        if current != *plan {
            return Err(ProfileError::PlanChanged.into());
        }
        let report = doorstop::restore_native(&plan.game_root)?;
        self.logs
            .activity("Profiles", "Restored native Doorstop launch configuration.");
        Ok(report)
    }

    /// Read-only count of non-symlink top-level mod entries (`.dll`, `.dll.disabled`, or directories)
    /// in the native game's `BepInEx/plugins` folder.
    pub fn native_plugins_count(&self) -> usize {
        let Some(game) = self.game_folder() else {
            return 0;
        };
        let loader = crate::paths::resolve_child(&game, "BepInEx");
        let plugins = crate::paths::resolve_child(&loader, "plugins");
        count_native_plugin_entries(&plugins)
    }
}

pub(super) fn is_native_plugin_file_name(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower.ends_with(".dll") || lower.ends_with(".dll.disabled")
}

fn count_native_plugin_entries(plugins: &Path) -> usize {
    let Ok(meta) = fs::symlink_metadata(plugins) else {
        return 0;
    };
    if !meta.is_dir() || crate::paths::is_link(&meta) {
        return 0;
    }
    let Ok(entries) = fs::read_dir(plugins) else {
        return 0;
    };
    let mut count = 0;
    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(meta) = fs::symlink_metadata(&path) else {
            continue;
        };
        if crate::paths::is_link(&meta) {
            continue;
        }
        let Some(name) = entry.file_name().to_str().map(str::to_owned) else {
            continue;
        };
        if !crate::install::is_safe_component(&name) {
            continue;
        }
        if meta.is_dir() || (meta.is_file() && is_native_plugin_file_name(&name)) {
            count += 1;
        }
    }
    count
}

#[cfg(test)]
pub(super) fn activate_profile_fixture(hub: &Hub, profile: &Profile) {
    use std::fs;
    let game = hub.game_folder().unwrap();
    fs::create_dir_all(game.join("BepInEx/core")).unwrap();
    fs::write(game.join("CasualtiesUnknown.exe"), b"game").unwrap();
    fs::write(game.join("BepInEx/core/BepInEx.Preloader.dll"), b"loader").unwrap();
    fs::write(
        game.join("doorstop_config.ini"),
        "[General]\nenabled=true\ntarget_assembly=BepInEx/core/BepInEx.Preloader.dll\n",
    )
    .unwrap();
    let catalog = hub.profile_catalog();
    let install = catalog.register_installation(&game).unwrap();
    let id = catalog
        .load()
        .unwrap()
        .profiles
        .into_iter()
        .find(|(_, saved)| saved.name == profile.name)
        .map(|(id, _)| id)
        .unwrap_or_else(|| catalog.create_profile(profile.name.clone()).unwrap());
    catalog.save_snapshot(&id, profile).unwrap();
    let runtime_id = catalog
        .build_runtime(&install, &id, &hub.store, None)
        .unwrap();
    catalog
        .select_runtime(
            &install,
            RuntimeSelection {
                profile_id: id,
                runtime_id,
            },
        )
        .unwrap();
}

#[cfg(all(test, any(windows, target_os = "linux")))]
#[allow(clippy::unwrap_used)]
fn setup_fixture(root: &std::path::Path) -> (Hub, PathBuf) {
    use std::fs;

    let game = root.join("game");
    fs::create_dir_all(game.join("BepInEx/core")).unwrap();
    fs::write(game.join("CasualtiesUnknown.exe"), b"game").unwrap();
    fs::write(game.join("BepInEx/core/BepInEx.Preloader.dll"), b"loader").unwrap();
    fs::write(
        game.join("doorstop_config.ini"),
        "[General]\nenabled=true\ntarget_assembly=BepInEx/core/BepInEx.Preloader.dll\n",
    )
    .unwrap();
    fs::write(game.join("BepInEx/core/BepInEx.dll"), b"mono").unwrap();
    fs::write(game.join("winhttp.dll"), b"doorstop").unwrap();
    let mut hub = Hub::open_at(root.join("app"));
    hub.settings.game_path = game.to_string_lossy().into_owned();
    (hub, game)
}

#[cfg(all(test, any(windows, target_os = "linux")))]
#[test]
fn profile_setup_creates_and_activates_default_for_a_clean_installation() {
    let root = crate::test_support::temp_dir("profile-setup-default");
    let (hub, game) = setup_fixture(&root);
    let plan = hub.preview_profile_setup().unwrap();

    assert_eq!(plan.profile_name(), "Default");
    assert!(!game.join("doorstop_config.ini.cuprum-original").exists());
    assert!(hub.desktop_profiles().unwrap().is_empty());
    hub.apply_profile_setup(&plan).unwrap();
    assert!(hub.desktop_profile("Default").unwrap().active);
    assert!(!game.join("BepInEx/plugins").exists());

    std::fs::remove_dir_all(root).unwrap();
}

#[cfg(all(test, any(windows, target_os = "linux")))]
#[test]
fn profile_setup_leaves_existing_data_out_of_the_new_runtime() {
    use std::fs;
    let root = crate::test_support::temp_dir("profile-setup-independent");
    let (hub, game) = setup_fixture(&root);
    let loader = game.join("BepInEx");
    for path in [
        "plugins/Loose/example.dll",
        "config/mod.cfg",
        "patchers/old.dll",
    ] {
        let file = loader.join(path);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, b"original").unwrap();
    }
    let offline = hub.app_data.join("Profiles/Offline.json");
    fs::create_dir_all(offline.parent().unwrap()).unwrap();
    fs::write(&offline, b"untouched").unwrap();
    let original = fs::read(game.join("doorstop_config.ini")).unwrap();
    let plan = hub.preview_profile_setup().unwrap();
    hub.apply_profile_setup(&plan).unwrap();
    let profiles = hub.desktop_profiles().unwrap();
    assert_eq!(profiles.len(), 1);
    assert!(profiles[0].active && profiles[0].entries.is_empty());
    assert_eq!(fs::read(&offline).unwrap(), b"untouched");
    assert!(hub.store.list().unwrap().is_empty());
    let plugins = hub.plugins_dir().unwrap();
    let runtime = plugins.parent().unwrap();
    for path in [
        "plugins/Loose/example.dll",
        "config/mod.cfg",
        "patchers/old.dll",
    ] {
        assert_eq!(fs::read(loader.join(path)).unwrap(), b"original");
        assert!(!runtime.join(path).exists());
    }
    assert!(runtime.join("config/BepInEx.cfg").is_file());
    assert_eq!(
        fs::read(game.join("doorstop_config.ini.cuprum-original")).unwrap(),
        original
    );
    assert!(hub.preview_profile_setup().is_err());
    assert!(hub.apply_profile_setup(&plan).is_err());
    assert_eq!(hub.desktop_profiles().unwrap().len(), 1);
    fs::remove_dir_all(root).unwrap();
}

#[cfg(all(test, any(windows, target_os = "linux")))]
#[test]
fn profile_setup_avoids_name_collisions_and_rechecks_the_preview() {
    use std::fs;
    let root = crate::test_support::temp_dir("profile-setup-collision");
    let (hub, game) = setup_fixture(&root);
    let stale = hub.preview_profile_setup().unwrap();
    hub.save_desktop_profile("default", false, false).unwrap();
    hub.save_desktop_profile("Default 2", false, false).unwrap();
    assert!(hub.apply_profile_setup(&stale).is_err());
    let plan = hub.preview_profile_setup().unwrap();
    assert_eq!(plan.profile_name(), "Default 3");
    let ini = game.join("doorstop_config.ini");
    let changed = "[General]\nenabled=false\ntarget_assembly=other.dll\n";
    fs::write(&ini, changed).unwrap();
    assert!(hub.apply_profile_setup(&plan).is_err());
    assert_eq!(fs::read_to_string(&ini).unwrap(), changed);
    assert_eq!(hub.desktop_profiles().unwrap().len(), 2);
    hub.apply_profile_setup(&hub.preview_profile_setup().unwrap())
        .unwrap();
    assert!(hub.desktop_profile("Default 3").unwrap().active);
    assert!(!hub.desktop_profile("default").unwrap().active);
    assert!(!hub.desktop_profile("Default 2").unwrap().active);
    fs::remove_dir_all(root).unwrap();
}

#[cfg(all(test, any(windows, target_os = "linux")))]
#[test]
fn profile_setup_rolls_back_new_profile_on_selection_failure() {
    use std::fs;
    let root = crate::test_support::temp_dir("profile-setup-rollback");
    let (hub, game) = setup_fixture(&root);
    hub.save_desktop_profile("Keep", false, false).unwrap();
    let before = hub.desktop_profiles().unwrap();
    let original = fs::read(game.join("doorstop_config.ini")).unwrap();
    let plan = hub.preview_profile_setup().unwrap();
    fs::create_dir(game.join("doorstop_config.ini.cuprum-original")).unwrap();
    assert!(hub.apply_profile_setup(&plan).is_err());
    assert_eq!(hub.desktop_profiles().unwrap(), before);
    assert_eq!(
        fs::read(game.join("doorstop_config.ini")).unwrap(),
        original
    );
    assert!(!hub.generation_active().unwrap());
    fs::remove_dir_all(root).unwrap();
}

#[cfg(all(test, any(windows, target_os = "linux")))]
#[test]
fn desktop_first_selection_uses_doorstop_without_a_legacy_profile() {
    use std::fs;
    let root = crate::test_support::temp_dir("desktop-first-v2");
    let game = root.join("game");
    fs::create_dir_all(game.join("BepInEx/core")).unwrap();
    fs::write(game.join("CasualtiesUnknown.exe"), b"game").unwrap();
    fs::write(game.join("BepInEx/core/BepInEx.Preloader.dll"), b"loader").unwrap();
    let original = "[General]\nenabled=true\ntarget_assembly=BepInEx/core/BepInEx.Preloader.dll\n";
    fs::write(game.join("doorstop_config.ini"), original).unwrap();
    let app = root.join("app");
    let mut hub = Hub::open_at(app.clone());
    hub.settings.game_path = game.to_string_lossy().into_owned();

    assert!(hub.desktop_profiles().unwrap().is_empty());
    hub.save_desktop_profile("First", false, false).unwrap();
    assert_eq!(
        fs::read_to_string(game.join("doorstop_config.ini")).unwrap(),
        original
    );
    let plan = hub.plan_profile("First").unwrap();
    hub.apply_confirmed_profile("First", &plan).unwrap();
    assert!(hub.desktop_profile("First").unwrap().active);
    assert!(hub.generation_active().unwrap());
    assert!(
        hub.plugins_dir()
            .unwrap()
            .starts_with(app.canonicalize().unwrap().join("Runtimes"))
    );
    assert!(!app.join("Profiles").exists());
    assert!(!game.join("BepInEx/plugins").exists());
    assert_eq!(
        fs::read_to_string(game.join("doorstop_config.ini.cuprum-original")).unwrap(),
        original
    );
    fs::remove_dir_all(root).unwrap();
}

#[cfg(all(test, any(windows, target_os = "linux")))]
#[test]
fn restore_native_launch_restores_doorstop_and_preserves_profiles_and_store() {
    use crate::profiles::catalog::doorstop::NativeRestoreMode;

    let root = crate::test_support::temp_dir("hub-restore-native");
    let (mut hub, game) = setup_fixture(&root);
    let original = fs::read(game.join("doorstop_config.ini")).unwrap();

    // Not managed by Cuprum yet -> preview fails.
    assert!(hub.preview_restore_native_launch().is_err());

    let setup = hub.preview_profile_setup().unwrap();
    hub.apply_profile_setup(&setup).unwrap();
    assert!(hub.generation_active().unwrap());

    let plan = hub.preview_restore_native_launch().unwrap();
    assert!(plan.has_original_backup);
    assert_eq!(plan.active_profile_name.as_deref(), Some("Default"));

    // Pending toggle recovery blocks restore.
    let toggle_marker = hub.app_data.join("Toggle-v2.json");
    fs::write(&toggle_marker, b"{}").unwrap();
    assert!(hub.preview_restore_native_launch().is_err());
    assert!(hub.restore_native_launch(&plan).is_err());
    fs::remove_file(&toggle_marker).unwrap();

    let report = hub.restore_native_launch(&plan).unwrap();
    assert_eq!(report.mode, NativeRestoreMode::RestoredBackup);
    assert_eq!(
        fs::read(game.join("doorstop_config.ini")).unwrap(),
        original
    );
    assert!(!game.join("doorstop_config.ini.cuprum-original").exists());
    assert!(!hub.generation_active().unwrap());

    // Profiles are preserved and can be re-selected later.
    let profiles = hub.desktop_profiles().unwrap();
    assert_eq!(profiles.len(), 1);
    assert_eq!(profiles[0].name, "Default");
    assert!(!profiles[0].active);

    // Re-activate profile, delete backup, and test fallback reset path.
    let apply_plan = hub.plan_profile("Default").unwrap();
    hub.apply_confirmed_profile("Default", &apply_plan).unwrap();
    assert!(hub.generation_active().unwrap());
    fs::remove_file(game.join("doorstop_config.ini.cuprum-original")).unwrap();

    let plan2 = hub.preview_restore_native_launch().unwrap();
    assert!(!plan2.has_original_backup);
    let report2 = hub.restore_native_launch(&plan2).unwrap();
    assert_eq!(report2.mode, NativeRestoreMode::ResetDefaultTarget);
    assert!(!hub.generation_active().unwrap());

    fs::remove_dir_all(root).unwrap();
}

#[cfg(all(test, any(windows, target_os = "linux")))]
#[test]
fn native_plugins_count_counts_regular_entries_and_skips_symlinks() {
    let root = crate::test_support::temp_dir("hub-native-plugins-count");
    let (hub, game) = setup_fixture(&root);
    assert_eq!(hub.native_plugins_count(), 0);

    let plugins = game.join("BepInEx/plugins");
    fs::create_dir_all(plugins.join("ModDir")).unwrap();
    fs::write(plugins.join("Alpha.dll"), b"dll").unwrap();
    fs::write(plugins.join("Beta.dll.disabled"), b"dll").unwrap();
    fs::write(plugins.join("readme.txt"), b"ignored").unwrap();

    #[cfg(unix)]
    {
        let external = root.join("outside.dll");
        fs::write(&external, b"ext").unwrap();
        std::os::unix::fs::symlink(&external, plugins.join("Link.dll")).unwrap();
    }

    assert_eq!(hub.native_plugins_count(), 3);
    fs::remove_dir_all(root).unwrap();
}

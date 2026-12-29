//! Desktop profile operations and runtime selection.
use super::{Hub, HubError};
#[cfg(test)]
use crate::profiles::catalog::RuntimeSelection;
use crate::profiles::{Profile, ProfileError, catalog::ProfileCatalog};
use std::path::PathBuf;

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

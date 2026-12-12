//! Desktop profile operations and runtime selection.
use super::{Hub, HubError};
use crate::profiles::{
    Profile, ProfileError,
    catalog::{ProfileCatalog, RuntimeSelection},
    generations::{history, runtime_image::LoaderData},
};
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
                    .unwrap_or_else(|| ProfileCatalog::old_profile(&id, &saved))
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
        let entries = if snapshot {
            let current = profiles
                .iter()
                .find(|p| p.active)
                .ok_or_else(|| Error::other("no active profile"))?;
            ProfileCatalog::entries_from(current)
        } else {
            Vec::new()
        };
        let id = match existing.and_then(|p| p.id.clone()) {
            Some(id) => id,
            None => catalog
                .create_profile(name.to_owned())
                .map_err(Error::other)?,
        };
        if overwrite || snapshot {
            catalog.set_entries(&id, entries).map_err(Error::other)?;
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

    pub(super) fn publish_v2(
        &self,
        expected: Option<&Profile>,
        profile: &Profile,
        cancel: impl FnOnce() -> Result<(), HubError>,
    ) -> Result<(), HubError> {
        self.publish_v2_checked(expected, profile, false, |_| cancel())
    }

    pub(super) fn publish_v2_checked(
        &self,
        expected: Option<&Profile>,
        profile: &Profile,
        migrate_loader_data: bool,
        validate: impl FnOnce(&std::path::Path) -> Result<(), HubError>,
    ) -> Result<(), HubError> {
        self.check_pending_install()?;
        let game = self.game_folder().ok_or(HubError::NoGameFolder)?;
        if self.game_running()? {
            return Err(HubError::GameRunning);
        }
        let catalog = self.profile_catalog();
        let installation = catalog.register_installation(&game)?;
        let selected = catalog.selected_launch(&installation)?;
        let active = catalog.active_snapshot(&installation, true)?;
        if active.as_ref().map(|(_, profile)| profile) != expected {
            return Err(ProfileError::PlanChanged.into());
        }
        self.validate_generation_dependencies(profile)?;
        let profile_id = profile.id.as_deref().ok_or(ProfileError::PlanChanged)?;
        let previous =
            if let Some((runtime, _)) = active.as_ref().filter(|(_, old)| old.id == profile.id) {
                Some(runtime.clone())
            } else if migrate_loader_data {
                None
            } else {
                let mut previous = None;
                for (id, _) in catalog.runtime_history(&installation, profile_id)? {
                    if !history::compacted(&catalog.runtime_root(&installation, &id))? {
                        catalog.verify_runtime(&installation, &id)?;
                        previous = Some(id);
                        break;
                    }
                }
                previous
            };
        let staged = catalog.build_snapshot(
            &installation,
            &game,
            profile,
            &self.store,
            if migrate_loader_data {
                LoaderData::Legacy
            } else {
                LoaderData::Previous(previous.as_deref())
            },
        )?;
        let plugins = staged.plugins();
        self.validate_runtime_payload(&plugins)?;
        validate(&plugins)?;
        // Keep the selected snapshot authoritative if recording the last-used entries fails.
        if let Some((_, active)) = active.as_ref()
            && let Some(id) = active.id.as_deref()
        {
            catalog.set_entries(id, ProfileCatalog::entries_from(active))?;
        }
        let runtime_id = staged.publish()?;
        catalog.select_if_current(
            &installation,
            selected.as_ref(),
            RuntimeSelection {
                profile_id: profile_id.to_owned(),
                runtime_id,
            },
        )?;
        Ok(())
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
    catalog
        .set_entries(&id, ProfileCatalog::entries_from(profile))
        .unwrap();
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
    assert!(!plan.needs_migration());
    assert!(hub.desktop_profiles().unwrap().is_empty());
    hub.apply_profile_setup(&plan).unwrap();
    assert!(hub.desktop_profile("Default").unwrap().active);
    assert!(!game.join("BepInEx/plugins").exists());

    std::fs::remove_dir_all(root).unwrap();
}

#[cfg(all(test, any(windows, target_os = "linux")))]
#[test]
fn profile_setup_preserves_old_deployment_and_rejects_changed_inputs() {
    use std::fs;

    let root = crate::test_support::temp_dir("profile-setup-migration");
    let (hub, game) = setup_fixture(&root);
    let loader = game.join("BepInEx");
    let plugin = "Loose/unknown.txt";
    for folder in ["plugins/Loose", "config", "patchers"] {
        fs::create_dir_all(loader.join(folder)).unwrap();
    }
    fs::write(loader.join("plugins").join(plugin), b"plugin data").unwrap();
    fs::write(loader.join("config/mod.cfg"), b"before").unwrap();
    fs::write(loader.join("patchers/example.dat"), b"patcher data").unwrap();
    hub.profiles.save(&Profile::new("Offline")).unwrap();

    let stale = hub.preview_profile_setup().unwrap();
    fs::write(loader.join("config/mod.cfg"), b"after").unwrap();
    assert!(hub.apply_profile_setup(&stale).is_err());
    assert!(!hub.generation_active().unwrap());

    let plan = hub.preview_profile_setup().unwrap();
    assert!(plan.needs_migration());
    hub.apply_profile_setup(&plan).unwrap();
    let plugins = hub.plugins_dir().unwrap();
    let runtime_loader = plugins.parent().unwrap();
    assert!(hub.desktop_profile("Default").unwrap().active);
    assert!(!hub.desktop_profile("Offline").unwrap().active);
    assert_eq!(fs::read(plugins.join(plugin)).unwrap(), b"plugin data");
    assert_eq!(
        fs::read(loader.join("plugins").join(plugin)).unwrap(),
        b"plugin data"
    );
    assert_eq!(
        fs::read(runtime_loader.join("config/mod.cfg")).unwrap(),
        b"after"
    );
    assert_eq!(
        fs::read(runtime_loader.join("patchers/example.dat")).unwrap(),
        b"patcher data"
    );
    assert_eq!(fs::read(loader.join("config/mod.cfg")).unwrap(), b"after");
    assert!(game.join("doorstop_config.ini.cuprum-original").is_file());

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

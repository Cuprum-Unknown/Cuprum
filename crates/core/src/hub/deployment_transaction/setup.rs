//! First selection in the wizard always starts with an independent, empty profile.
use super::{GenerationStore, Hub, HubError, Profile, changed, plan_error};
use crate::profiles::catalog::setup_digest;
use std::{
    collections::BTreeSet,
    path::{Path, PathBuf},
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProfileSetupPlan {
    game: PathBuf,
    store: PathBuf,
    name: String,
    doorstop: [u8; 32],
}

impl ProfileSetupPlan {
    pub fn game_folder(&self) -> &Path {
        &self.game
    }

    pub fn profile_name(&self) -> &str {
        &self.name
    }
}

impl Hub {
    pub fn preview_profile_setup(&self) -> Result<ProfileSetupPlan, HubError> {
        self.check_pending_install()?;
        if !cfg!(any(target_os = "linux", windows)) || self.generation_active()? {
            return Err(changed());
        }
        let status = self.bepinex_status()?;
        if !status.complete || status.il2cpp {
            return Err(plan_error(
                "A complete Mono BepInEx installation is required".into(),
            ));
        }
        let game = status.root.canonicalize().map_err(HubError::Io)?;
        if crate::paths::is_inside(self.store.root(), &game)
            || crate::paths::is_inside(&self.app_data, &game)
            || crate::paths::is_inside(&game, &self.app_data)
        {
            return Err(plan_error(format!(
                "Game directory {} overlaps the Store or application data",
                game.display()
            )));
        }
        GenerationStore::open(&game)?;
        // Check for interrupted adoption without importing its plugins or settings.
        GenerationStore::managed_installation(&game)?;
        let names: BTreeSet<_> = self
            .profile_catalog()
            .load()?
            .profiles
            .values()
            .map(|profile| profile.name.to_ascii_lowercase())
            .collect();
        let mut name = String::from("Default");
        let mut suffix = 2;
        while names.contains(&name.to_ascii_lowercase()) {
            name = format!("Default {suffix}");
            suffix += 1;
        }
        Ok(ProfileSetupPlan {
            doorstop: setup_digest(&game)?,
            game,
            store: self.store.root().to_owned(),
            name,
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
        let catalog = self.profile_catalog();
        let mut profile = Profile::new(&confirmed.name);
        let id = catalog.create_imported_profile(&profile)?;
        profile.id = Some(id.clone());
        let result = self.publish_v2(None, &profile, || {
            if setup_digest(&confirmed.game)? != confirmed.doorstop
                || self.desktop_profile(&confirmed.name)? != profile
            {
                return Err(changed());
            }
            Ok(())
        });
        if result.is_err() {
            catalog.remove_profile(&id)?;
        }
        result
    }
}

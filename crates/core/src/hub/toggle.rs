//! Keep the selected Doorstop target fixed during a recoverable enable/disable operation.
use super::*;
use crate::profiles::{Profile, ProfileError, generations::toggle};

impl Hub {
    pub(super) fn toggle_entries(&self, before: &Profile, after: &Profile) -> Result<(), HubError> {
        let _lock = self.thunderstore_apply_lock()?;
        self.check_pending_install()?;
        let game = self.game_folder().ok_or(HubError::NoGameFolder)?;
        let _doorstop = toggle::doorstop_lock(&game)?;
        if self.game_running()? {
            return Err(HubError::GameRunning);
        }
        let catalog = self.profile_catalog();
        let install = self.v2_installation()?.ok_or(ProfileError::PlanChanged)?;
        let launch = catalog
            .selected_launch(&install)?
            .ok_or(ProfileError::PlanChanged)?;
        let (runtime, snapshot, profile) = catalog.snapshot_for_launch(&launch, true)?;
        if &profile != before {
            return Err(ProfileError::PlanChanged.into());
        }
        self.validate_generation_dependencies(after)?;
        let root = catalog.runtime_root(&install, &runtime);
        let transaction = toggle::Toggle::prepare(
            install.clone(),
            runtime,
            &root,
            snapshot,
            after,
            &self.store,
        )?;
        let recheck = || -> Result<(), HubError> {
            if self.game_running()? {
                return Err(HubError::GameRunning);
            }
            if catalog.selected_launch(&install)?.as_ref() != Some(&launch) {
                return Err(ProfileError::PlanChanged.into());
            }
            Ok(())
        };
        recheck()?;
        transaction.start(&self.app_data, &root)?;
        let result = (|| -> Result<(), HubError> {
            transaction.apply(&root)?;
            self.validate_runtime_payload(&root.join("game/BepInEx/plugins"))?;
            recheck()?;
            transaction.commit(&self.app_data, &root)?;
            Ok(())
        })();
        if result.is_err() && toggle::pending(&self.app_data) {
            recheck()?;
            transaction.recover(&self.app_data, &root, &self.store)?;
        }
        result
    }

    pub(super) fn recover_toggle(&self) -> Result<(), HubError> {
        let game = self.game_folder().ok_or(HubError::NoGameFolder)?;
        let _doorstop = toggle::doorstop_lock(&game)?;
        if self.game_running()? {
            return Err(HubError::GameRunning);
        }
        let install = self.v2_installation()?.ok_or(ProfileError::PlanChanged)?;
        let catalog = self.profile_catalog();
        let (runtime, _) = catalog
            .active_snapshot(&install, false)?
            .ok_or(ProfileError::PlanChanged)?;
        toggle::read(&self.app_data)?.recover(
            &self.app_data,
            &catalog.runtime_root(&install, &runtime),
            &self.store,
        )?;
        Ok(())
    }
}

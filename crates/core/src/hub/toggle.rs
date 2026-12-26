//! Keep the selected Doorstop target fixed during a recoverable enable/disable operation.
use super::*;
use crate::profiles::{Profile, ProfileError, generations::toggle};
use crate::transactions::TransactionPlan;

impl Hub {
    pub(super) fn toggle_entries(&self, before: &Profile, after: &Profile) -> Result<(), HubError> {
        self.toggle_checked(before, after, None)
    }

    /// Only replay the enabled flags. Rebuild all other fields from the locked snapshot.
    pub fn confirm_enable(&mut self, plan: &TransactionPlan) -> Result<usize, HubError> {
        self.require_generation_deployment()?;
        let mut after = plan.before.clone();
        let mut count = 0;
        for (entry, target) in after.entries.iter_mut().zip(&plan.after.entries) {
            if !entry.enabled && target.enabled && !local_mods::protected_runtime_entry(entry) {
                entry.enabled = true;
                count += 1;
            }
        }
        if count == 0 {
            return Err(ProfileError::PlanChanged.into());
        }
        self.toggle_checked(&plan.before, &after, Some(plan))?;
        Ok(count)
    }

    fn toggle_checked(
        &self,
        before: &Profile,
        after: &Profile,
        confirmed: Option<&TransactionPlan>,
    ) -> Result<(), HubError> {
        let _lock = self.deployment_lock()?;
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
        let (runtime, snapshot, profile) = catalog.snapshot_for_launch(&launch, false)?;
        if &profile != before {
            return Err(ProfileError::PlanChanged.into());
        }
        let root = catalog.runtime_root(&install, &runtime);
        let mut target = TransactionPlan::for_toggle(before, after).map_err(HubError::Plan)?;
        self.validate_generation_plan(&target)?;
        if target.pending_mismatches().next().is_some() {
            target.generation_active = true;
            target.deployment_context = Some((root.clone(), self.store.root().to_owned()));
            if confirmed.is_none() {
                return Err(HubError::EnableConfirmation(Box::new(target)));
            }
            if confirmed != Some(&target) {
                return Err(ProfileError::PlanChanged.into());
            }
        } else if confirmed.is_some() {
            return Err(ProfileError::PlanChanged.into());
        }
        let multi_target_changed = target.changes.iter().any(|change| {
            change.action != crate::transactions::PackageAction::Keep
                && change.after.as_ref().is_some_and(|entry| {
                    self.store
                        .read_entry(&entry.mod_id, &entry.version)
                        .is_some_and(|manifest| manifest.is_v2_layout())
                })
        });
        if multi_target_changed {
            return self.publish_v2(Some(before), &target.after, || Ok(()));
        }
        let transaction = toggle::Toggle::prepare(
            install.clone(),
            runtime,
            &root,
            snapshot,
            &target.after,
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

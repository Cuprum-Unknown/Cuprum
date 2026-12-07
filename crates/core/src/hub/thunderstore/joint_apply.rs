//! Confirmed joint upgrades publish a complete generation, never individual live plugins.
use super::*;
use crate::transactions::{PackageAction, TransactionPlan};

impl Hub {
    pub fn apply_thunderstore_transaction(
        &mut self,
        confirmed: &TransactionPlan,
        progress: &mut dyn FnMut(DownloadProgress),
    ) -> Result<(), HubError> {
        self.apply_thunderstore_transaction_control(
            confirmed,
            progress,
            &std::sync::atomic::AtomicBool::new(false),
        )
    }

    pub fn apply_thunderstore_transaction_control(
        &mut self,
        confirmed: &TransactionPlan,
        progress: &mut dyn FnMut(DownloadProgress),
        cancel: &std::sync::atomic::AtomicBool,
    ) -> Result<(), HubError> {
        self.apply_joint_control(
            confirmed,
            |hub| hub.stage_joint_changes(confirmed, progress, Some(cancel)),
            Some(cancel),
        )
    }

    #[cfg(test)]
    pub(super) fn apply_joint_with(
        &mut self,
        confirmed: &TransactionPlan,
        stage: impl FnOnce(&Self) -> Result<(), HubError>,
    ) -> Result<(), HubError> {
        self.apply_joint_control(confirmed, stage, None)
    }

    fn apply_joint_control(
        &mut self,
        confirmed: &TransactionPlan,
        stage: impl FnOnce(&Self) -> Result<(), HubError>,
        cancel: Option<&std::sync::atomic::AtomicBool>,
    ) -> Result<(), HubError> {
        check_cancel(cancel)?;
        let _lock = self.thunderstore_apply_lock()?;
        self.require_generation_deployment()?;
        if self.game_running()? {
            return Err(HubError::GameRunning);
        }
        let (package, version) = confirmed.request.as_ref().ok_or_else(changed)?;
        self.recheck_joint_plan(package, version, confirmed)?;
        if confirmed
            .changes
            .iter()
            .all(|c| c.action == PackageAction::Keep)
        {
            return Ok(());
        }
        let before = confirmed.before.clone();
        if !before.active || self.profile_for_planning()? != before {
            return Err(changed());
        }
        stage(self)?;
        check_cancel(cancel)?;
        self.recheck_joint_plan(package, version, confirmed)?;
        let mut after = confirmed.after.clone();
        after.id = before.id.clone();
        after.active = true;
        self.publish_v2(Some(&before), &after, || check_cancel(cancel))
    }

    fn recheck_joint_plan(
        &self,
        package: &str,
        version: &str,
        confirmed: &TransactionPlan,
    ) -> Result<(), HubError> {
        use crate::transactions::solver::SolveError;

        match self.preview_thunderstore_transaction(package, version) {
            Ok(plan) if plan == *confirmed => Ok(()),
            Ok(_) | Err(HubError::DependencyResolution(SolveError::Conflict(_))) => Err(changed()),
            Err(error) => Err(error),
        }
    }

    fn stage_joint_changes(
        &self,
        confirmed: &TransactionPlan,
        progress: &mut dyn FnMut(DownloadProgress),
        cancel: Option<&std::sync::atomic::AtomicBool>,
    ) -> Result<(), HubError> {
        let catalogue = self
            .thunderstore_catalogue()
            .cached()
            .map_err(HubError::Io)?;
        for change in &confirmed.changes {
            check_cancel(cancel)?;
            match change.action {
                PackageAction::Keep => continue,
                PackageAction::Install | PackageAction::Upgrade => (),
                _ => return Err(changed()),
            }
            let entry = change.after.as_ref().ok_or_else(changed)?;
            let source = entry
                .source
                .as_deref()
                .and_then(|s| s.strip_prefix(SOURCE_PREFIX))
                .ok_or_else(changed)?;
            let package = catalogue
                .iter()
                .find(|p| p.full_name.eq_ignore_ascii_case(source))
                .ok_or_else(changed)?;
            let version = package
                .versions
                .iter()
                .find(|v| v.version_number == entry.version)
                .ok_or_else(changed)?;
            let cache = self.joint_verified_cache(entry, version)?;
            if let Some(manifest) = self.store.read_entry(&entry.mod_id, &entry.version)
                && self
                    .store
                    .resolve(&entry.mod_id, &entry.version)
                    .is_some_and(|payload| {
                        Some(&manifest.source) == entry.source.as_ref()
                            && crate::store::verify_payload(&payload, &manifest).is_ok()
                            && fs::read(&cache).is_ok_and(|bytes| {
                                serde_json::to_vec(&manifest)
                                    .is_ok_and(|expected| expected == bytes)
                            })
                    })
            {
                continue;
            }
            let dir = unique_download_dir(&self.download_cache())?;
            let staged = self.stage_thunderstore_control(package, version, &dir, progress, cancel);
            let _ = fs::remove_dir_all(dir);
            let staged = staged?;
            let result = (|| {
                if staged.mod_id != entry.mod_id
                    || Some(&staged.source) != entry.source.as_ref()
                    || staged.dependencies != entry.dependencies
                {
                    return Err(changed());
                }
                self.check_identity_conflicts(&staged, &[])?;
                packages::import_package(&staged, &self.store)?;
                if !self
                    .store
                    .read_entry(&entry.mod_id, &entry.version)
                    .is_some_and(|m| Some(&m.source) == entry.source.as_ref())
                {
                    return Err(changed());
                }
                let manifest = self
                    .store
                    .read_entry(&entry.mod_id, &entry.version)
                    .ok_or_else(changed)?;
                crate::atomic::replace(&cache, &serde_json::to_vec(&manifest)?)
                    .map_err(HubError::Io)?;
                Ok(())
            })();
            self.discard_staging(&staged.staging);
            result?;
        }
        Ok(())
    }
    pub(super) fn joint_verified_cache(
        &self,
        entry: &profiles::ProfileEntry,
        version: &Version,
    ) -> Result<PathBuf, HubError> {
        use sha2::{Digest, Sha256};
        let key = serde_json::to_vec(&(entry, version))?;
        Ok(self
            .download_cache()
            .join("joint-verified")
            .join(format!("{:x}.json", Sha256::digest(key))))
    }
}

fn changed() -> HubError {
    profiles::ProfileError::PlanChanged.into()
}

fn check_cancel(cancel: Option<&std::sync::atomic::AtomicBool>) -> Result<(), HubError> {
    if cancel.is_some_and(|flag| flag.load(std::sync::atomic::Ordering::Relaxed)) {
        return Err(HubError::Cancelled);
    }
    Ok(())
}

//! Confirmed joint upgrades publish a complete generation, never individual live plugins.
use super::*;
use crate::profiles::generations::GenerationStore;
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
        self.check_pending_install()?;
        if !cfg!(target_os = "linux") {
            return Err(plan_error(
                "Joint deployment is experimental and currently Linux-only".into(),
            ));
        }
        if self.game_running()? {
            return Err(HubError::GameRunning);
        }
        let (package, version) = confirmed.request.as_ref().ok_or_else(changed)?;
        if self.preview_thunderstore_transaction(package, version)? != *confirmed {
            return Err(changed());
        }
        if confirmed
            .changes
            .iter()
            .all(|c| c.action == PackageAction::Keep)
        {
            return Ok(());
        }
        let game = self.game_folder().ok_or(HubError::NoGameFolder)?;
        let deployment = GenerationStore::open(&game)?;
        let mut before = confirmed.before.clone();
        if !before.active {
            return Err(plan_error(
                "Activate a managed profile before joint deployment".into(),
            ));
        }
        if before.id.is_none() {
            before = self
                .profiles
                .prepare_generation_profile(&before.name)
                .map_err(HubError::Io)?;
            let mut expected = confirmed.before.clone();
            expected.id = before.id.clone();
            if expected != before {
                return Err(changed());
            }
        }
        let old = match deployment.active_id()? {
            Some(id) => {
                let old = deployment.verify(&id)?;
                let mut expected = before.clone();
                expected.active = false;
                if old.profile() != &expected {
                    return Err(changed());
                }
                old
            }
            None => {
                let old = deployment.build(&before, &self.store)?;
                // Fail before downloads if the legacy directory contains unmanaged files.
                deployment.preview_exact_migration(old.id())?;
                old
            }
        };
        stage(self)?;
        check_cancel(cancel)?;
        let mut expected = self.preview_thunderstore_transaction(package, version)?;
        if expected.before != before || expected.after.id != before.id {
            return Err(changed());
        }
        expected.before.id = confirmed.before.id.clone();
        expected.after.id = confirmed.after.id.clone();
        if expected != *confirmed {
            return Err(changed());
        }
        let mut after = confirmed.after.clone();
        after.id = before.id.clone();
        after.active = true;
        self.validate_generation_dependencies(&after)?;
        let next = deployment.build(&after, &self.store)?;
        self.validate_generation_payload(&deployment, next.id())?;
        check_cancel(cancel)?;
        self.commit_generation(&deployment, old.id(), next.id(), &before, &after)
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
        return Err(plan_error("Joint transaction preparation cancelled".into()));
    }
    Ok(())
}

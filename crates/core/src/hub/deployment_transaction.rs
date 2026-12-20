//! Shared generation activation and recovery coordinator.
use super::thunderstore::{BEPINEX_PACK, BEPINEX_PACK_VERSION, plan_error, satisfies_bepinex_pack};
use super::{Hub, HubError};
use crate::{
    packages::{self, PackagePlan},
    profiles::{self, Profile, generations::GenerationStore},
    transactions::{DependencyState, TransactionPlan},
};
use serde::{Deserialize, Serialize};
use std::{fs, path::PathBuf};

mod localization;
mod runtime;

impl Hub {
    pub(super) fn deployment_lock(&self) -> Result<fs::File, HubError> {
        // Keep the original filename so all processes contend for the same lock.
        let file = fs::File::options()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(self.app_data.join("Thunderstore.lock"))
            .map_err(HubError::Io)?;
        file.try_lock()
            .map_err(std::io::Error::from)
            .map_err(HubError::Io)?;
        Ok(file)
    }

    pub(in crate::hub) fn commit_generation(
        &self,
        deployment: &GenerationStore,
        old: &str,
        next: &str,
        before: &Profile,
        after: &Profile,
    ) -> Result<(), HubError> {
        if self.profiles.load(&before.name).as_ref() != Some(before) {
            return Err(changed());
        }
        let migration = match deployment.active_id()? {
            Some(active) if active == old => {
                deployment.verify(old)?;
                None
            }
            None if old == next => Some(deployment.preview_exact_migration(next)?),
            _ => return Err(changed()),
        };
        let previous_target = if before.name == after.name {
            None
        } else {
            let previous = self.profiles.load(&after.name).ok_or_else(changed)?;
            let mut expected = after.clone();
            expected.active = false;
            if previous != expected {
                return Err(changed());
            }
            Some(previous)
        };
        let game = self.game_folder().ok_or(HubError::NoGameFolder)?;
        self.remember_deployment_root(&game)?;
        let receipt = JointReceipt {
            previous_target,
            game,
            store: self.store.root().to_owned(),
            old: old.into(),
            next: next.into(),
            before: before.clone(),
            after: after.clone(),
        };
        crate::atomic::replace(&self.joint_receipt_path(), &serde_json::to_vec(&receipt)?)
            .map_err(HubError::Io)?;
        if let Some(migration) = migration {
            deployment.migrate(&migration)?;
        } else {
            deployment.activate(old, &deployment.verify(next)?)?;
        }
        self.finish_joint_receipt(&receipt)
    }

    fn joint_receipt_path(&self) -> PathBuf {
        self.app_data.join("Joint-deployment.json")
    }

    pub fn joint_recovery_pending(&self) -> bool {
        if self.localization_pending() {
            return true;
        }
        if profiles::generations::toggle::pending(&self.app_data) {
            return true;
        }
        match self.joint_receipt_path().symlink_metadata() {
            Ok(_) => true,
            Err(error) => error.kind() != std::io::ErrorKind::NotFound,
        }
    }

    pub fn recover_joint_transaction(&self) -> Result<(), HubError> {
        if !self.joint_recovery_pending() {
            return Ok(());
        }
        let _lock = self.deployment_lock()?;
        if self.localization_pending() {
            self.recover_localization()?;
        }
        if profiles::generations::toggle::pending(&self.app_data) {
            self.recover_toggle()?;
            if !self.joint_recovery_pending() {
                return Ok(());
            }
        }
        let path = self.joint_receipt_path();
        let metadata = match path.symlink_metadata() {
            Ok(metadata) => metadata,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
            Err(error) => return Err(recovery_error(&path, error)),
        };
        if crate::paths::is_link(&metadata) || !metadata.is_file() {
            return Err(recovery_error(
                &path,
                "expected a regular deployment recovery record",
            ));
        }
        let bytes = fs::read(&path).map_err(|error| recovery_error(&path, error))?;
        let receipt =
            serde_json::from_slice(&bytes).map_err(|error| recovery_error(&path, error))?;
        self.finish_joint_receipt(&receipt)
    }

    fn finish_joint_receipt(&self, receipt: &JointReceipt) -> Result<(), HubError> {
        let path = self.joint_receipt_path();
        if !self
            .game_folder()
            .is_some_and(|game| crate::paths::same_directory(&game, &receipt.game))
            || !crate::paths::same_directory(self.store.root(), &receipt.store)
        {
            return Err(recovery_error(
                &path,
                "the selected game or Store differs from the recovery record",
            ));
        }
        let deployment = GenerationStore::open(&receipt.game)?;
        let active = deployment.active_id()?;
        let selected = match active.as_deref() {
            Some(id) => id,
            None if receipt.old == receipt.next => {
                if self.profiles.load(&receipt.before.name).as_ref() != Some(&receipt.before) {
                    return Err(recovery_error(
                        &path,
                        "the profile changed during first adoption",
                    ));
                }
                deployment.recover_migration()?;
                return fs::remove_file(&path).map_err(|error| recovery_error(&path, error));
            }
            None if self.profiles.load(&receipt.before.name).as_ref() == Some(&receipt.before) => {
                receipt.old.as_str()
            }
            None if self.profiles.load(&receipt.after.name).as_ref() == Some(&receipt.after) => {
                receipt.next.as_str()
            }
            None => {
                return Err(recovery_error(
                    &path,
                    "Plugins is missing and the saved profiles identify neither recorded generation",
                ));
            }
        };
        let target = if selected == receipt.next {
            &receipt.after
        } else if selected == receipt.old {
            &receipt.before
        } else {
            return Err(changed());
        };
        let mut expected = target.clone();
        expected.active = false;
        let generation = deployment.verify(selected)?;
        if generation.profile() != &expected {
            return Err(changed());
        }
        let current = self.profiles.load(&target.name).ok_or_else(changed)?;
        if let Some(previous_target) = &receipt.previous_target {
            let mut before = self
                .profiles
                .load(&receipt.before.name)
                .ok_or_else(changed)?;
            let mut after = self
                .profiles
                .load(&receipt.after.name)
                .ok_or_else(changed)?;
            before.active = true;
            after.active = false;
            if before != receipt.before
                || &after != previous_target
                || !self
                    .profiles
                    .active()
                    .is_some_and(|name| name == receipt.before.name || name == receipt.after.name)
            {
                return Err(changed());
            }
        } else {
            let matches_content = |expected: &Profile| {
                let mut actual = current.clone();
                actual.active = expected.active;
                &actual == expected
            };
            let marker = self.profiles.active();
            let marker_matches = marker.as_deref() == Some(target.name.as_str())
                || (marker.is_none() && !receipt.before.active);
            if !marker_matches
                || !(matches_content(&receipt.before) || matches_content(&receipt.after))
            {
                return Err(recovery_error(
                    &path,
                    "the saved profile or active marker differs from the recovery record",
                ));
            }
        }
        if active.is_none() {
            deployment.restore_missing_selector(&generation)?;
        }
        if &current != target {
            self.profiles.save_deployed(target)?;
        }
        fs::remove_file(&path).map_err(|error| recovery_error(&path, error))
    }
}

fn recovery_error(path: &std::path::Path, error: impl std::fmt::Display) -> HubError {
    profiles::ProfileError::Io {
        path: path.to_owned(),
        source: std::io::Error::other(error.to_string()),
    }
    .into()
}

fn changed() -> HubError {
    profiles::ProfileError::PlanChanged.into()
}

#[derive(Serialize, Deserialize)]
struct JointReceipt {
    #[serde(default)]
    previous_target: Option<Profile>,
    game: PathBuf,
    store: PathBuf,
    old: String,
    next: String,
    before: Profile,
    after: Profile,
}

mod legacy;
mod profile;
mod setup;
#[cfg(all(test, any(target_os = "linux", windows)))]
mod tests;
pub use legacy::LegacyMigrationPlan;
pub use setup::ProfileSetupPlan;

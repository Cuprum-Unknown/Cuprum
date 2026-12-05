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

impl Hub {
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
        if let Some(active) = deployment.active_id()? {
            if active != old {
                return Err(changed());
            }
            deployment.verify(old)?;
        }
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
        if deployment.active_id()?.is_none() {
            let migration = deployment.preview_exact_migration(old)?;
            deployment.migrate(&migration)?;
        }
        deployment.activate(old, &deployment.verify(next)?)?;
        self.finish_joint_receipt(&receipt)
    }

    fn joint_receipt_path(&self) -> PathBuf {
        self.app_data.join("Joint-deployment.json")
    }

    pub fn joint_recovery_pending(&self) -> bool {
        match self.joint_receipt_path().symlink_metadata() {
            Ok(_) => true,
            Err(error) => error.kind() != std::io::ErrorKind::NotFound,
        }
    }

    pub fn recover_joint_transaction(&self) -> Result<(), HubError> {
        if !self.joint_recovery_pending() {
            return Ok(());
        }
        let _lock = self.thunderstore_apply_lock()?;
        let metadata = self
            .joint_receipt_path()
            .symlink_metadata()
            .map_err(HubError::Io)?;
        if crate::paths::is_link(&metadata) || !metadata.is_file() {
            return Err(changed());
        }
        let receipt: JointReceipt =
            serde_json::from_slice(&fs::read(self.joint_receipt_path()).map_err(HubError::Io)?)?;
        self.finish_joint_receipt(&receipt)
    }

    fn finish_joint_receipt(&self, receipt: &JointReceipt) -> Result<(), HubError> {
        if self.game_folder().as_ref() != Some(&receipt.game) || self.store.root() != receipt.store
        {
            return Err(changed());
        }
        let deployment = GenerationStore::open(&receipt.game)?;
        let Some(active) = deployment.active_id()? else {
            deployment.recover_migration()?;
            deployment.preview_exact_migration(&receipt.old)?;
            if self.profiles.load(&receipt.before.name).as_ref() != Some(&receipt.before) {
                return Err(changed());
            }
            return fs::remove_file(self.joint_receipt_path()).map_err(HubError::Io);
        };
        let target = if active == receipt.next {
            &receipt.after
        } else if active == receipt.old {
            &receipt.before
        } else {
            return Err(changed());
        };
        let mut expected = target.clone();
        expected.active = false;
        if deployment.verify(&active)?.profile() != &expected {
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
        } else if current != receipt.before && current != receipt.after {
            return Err(changed());
        }
        self.profiles.save_deployed(target)?;
        fs::remove_file(self.joint_receipt_path()).map_err(HubError::Io)
    }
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
#[cfg(all(test, target_os = "linux"))]
mod tests;
pub use legacy::LegacyMigrationPlan;

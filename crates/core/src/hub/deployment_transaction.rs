//! Deployment lock and v2 recovery coordinator.
use super::thunderstore::{BEPINEX_PACK, BEPINEX_PACK_VERSION, plan_error, satisfies_bepinex_pack};
use super::{Hub, HubError};
use crate::{
    packages::{self, PackagePlan},
    profiles::{self, Profile},
    transactions::{DependencyState, TransactionPlan},
};
use std::{fs, path::PathBuf};

mod localization;
mod runtime;

pub(super) struct DeploymentLock(fs::File);

impl Drop for DeploymentLock {
    fn drop(&mut self) {
        let _ = self.0.unlock();
    }
}

impl Hub {
    pub(super) fn deployment_lock(&self) -> Result<DeploymentLock, HubError> {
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
        Ok(DeploymentLock(file))
    }

    pub fn joint_recovery_pending(&self) -> bool {
        self.localization_pending() || profiles::generations::toggle::pending(&self.app_data)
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
        }
        Ok(())
    }
}

fn changed() -> HubError {
    profiles::ProfileError::PlanChanged.into()
}

mod profile;
mod setup;
#[cfg(all(test, any(target_os = "linux", windows)))]
mod tests;
pub use setup::ProfileSetupPlan;

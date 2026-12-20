//! BepInEx runtime preparation, installation and post-install setup.

use std::fs;
use std::path::PathBuf;
use std::time::Duration;

use super::{Hub, HubError};
use crate::install::{self, UpgradePlan};
use crate::network::{DownloadProgress, ReleaseAsset};

#[derive(Debug, Clone)]
pub struct BepInExInstall {
    pub release: install::Release,
    pub staging: PathBuf,
    pub plan: UpgradePlan,
}

impl Hub {
    pub fn apply_install(&self, plan: &UpgradePlan) -> Result<install::ApplyReport, HubError> {
        self.ensure_game_closed()?;
        let report = install::apply_upgrade(plan, &self.backup_root())
            .map_err(|error| HubError::Apply(error.to_string()))?;
        self.logs.activity(
            "Install",
            &format!(
                "Installed {} file(s); backup at {}.",
                report.replaced.len() + report.created.len(),
                report
                    .backup
                    .as_ref()
                    .map(|path| path.display().to_string())
                    .unwrap_or_else(|| String::from("none"))
            ),
        );
        Ok(report)
    }

    pub fn bepinex_status(&self) -> Result<install::Status, HubError> {
        let root = self.game_folder().ok_or(HubError::NoGameFolder)?;
        Ok(install::detect(&root))
    }

    pub fn prepare_bepinex(
        &self,
        flavor: install::Flavor,
        mode: install::Mode,
    ) -> Result<BepInExInstall, HubError> {
        self.prepare_bepinex_with_progress(flavor, mode, &mut |_| {})
    }

    pub fn prepare_bepinex_with_progress(
        &self,
        flavor: install::Flavor,
        mode: install::Mode,
        progress: &mut dyn FnMut(DownloadProgress),
    ) -> Result<BepInExInstall, HubError> {
        let root = self.game_folder().ok_or(HubError::NoGameFolder)?;
        self.ensure_game_closed()?;
        let release = install::release_for(flavor);
        let downloads = self.download_cache();
        fs::create_dir_all(&downloads).map_err(HubError::Io)?;
        let archive = downloads.join(release.file_name);
        let verified =
            archive.is_file() && install::verify_sha256(&archive, release.sha256).is_ok();
        if !verified {
            let _ = fs::remove_file(&archive);
            let network = self.network.as_ref().ok_or(HubError::NetworkUnavailable)?;
            network
                .clone()
                .with_github_proxy(self.settings.github_proxy_fallback)
                .download_release(
                    ReleaseAsset {
                        url: release.url,
                        sha256: release.sha256,
                    },
                    &archive,
                    install::MAX_ARCHIVE_BYTES,
                    Duration::from_secs(300),
                    progress,
                    None,
                )
                .map_err(HubError::Network)?;
            install::verify_sha256(&archive, release.sha256)
                .map_err(|error| HubError::Install(error.to_string()))?;
        }
        let staging = self.staging_root();
        let staged = match install::stage_archive(&archive, &staging) {
            Ok(staged) => staged,
            Err(error) => {
                let _ = fs::remove_dir_all(&staging);
                return Err(HubError::Install(error.to_string()));
            }
        };
        let plan = match install::plan_install(&root, &staged, mode) {
            Ok(plan) => plan,
            Err(error) => {
                let _ = fs::remove_dir_all(&staged.staging_root);
                return Err(HubError::Plan(error.to_string()));
            }
        };
        self.logs.activity(
            "BepInEx",
            &format!(
                "Prepared {} with {} file(s).",
                release.label(),
                plan.files.len()
            ),
        );
        Ok(BepInExInstall {
            release,
            staging,
            plan,
        })
    }

    pub fn finish_bepinex(&self, install: &BepInExInstall) -> Result<PathBuf, HubError> {
        let root = self.game_folder().ok_or(HubError::NoGameFolder)?;
        let plugins = install::ensure_plugins(&root).map_err(HubError::Io)?;
        self.logs.activity(
            "BepInEx",
            &format!(
                "{} is ready; plugins live in {}.",
                install.release.label(),
                plugins.display()
            ),
        );
        Ok(plugins)
    }
}

//! Pending install staging, archive download and apply/discard.

use super::state::Ui;
use super::task_issues::THUNDERSTORE_INSTALL_TASK;
use super::tasks::DownloadTracker;
use cuprum_core::hub::{Hub, HubError};
use cuprum_core::mods::{DependencyIssue, InstalledMod};
use cuprum_core::packages::PackagePlan;
use nsh_core::prelude::*;
pub(super) fn accept_pending(ui: &Ui, pending: PendingInstall) -> bool {
    if ui.pending_install.get().is_some() {
        ui.hub().discard_staging(&pending.package.staging);
        ui.notice.set(t!("notice.pending_first"));
        return false;
    }
    ui.pending_install.set(Some(pending));
    ui.apply_status.set(String::new());
    true
}

#[derive(Clone, PartialEq, Eq)]
pub struct PendingInstall {
    pub mod_name: String,
    pub package: PackagePlan,
    pub game_running: bool,
}

impl PendingInstall {
    pub(super) fn is_local(&self) -> bool {
        self.package.source == "local"
    }

    pub(super) fn is_thunderstore(&self) -> bool {
        self.package
            .source
            .starts_with(cuprum_core::thunderstore::SOURCE_PREFIX)
    }
}

#[derive(Clone, PartialEq, Eq)]
pub struct DependencyPrompt {
    pub issues: Vec<DependencyIssue>,
}

pub(super) enum RemoteAttempt {
    Ready(Box<PendingInstall>),
    Blocked(Vec<DependencyIssue>),
}

pub(super) fn prepare_update(
    hub: &Hub,
    item: &InstalledMod,
    nexus_id: &str,
) -> Result<RemoteAttempt, HubError> {
    if hub.has_legacy_github_source(item) {
        return Err(HubError::Update(String::from(
            "legacy GitHub mod identities are only supported offline",
        )));
    }
    let mut tracker = DownloadTracker::start(item.name.clone());
    let download = hub.download_nexus_latest_cached_with_progress(nexus_id, &mut |progress| {
        tracker.report(progress)
    })?;
    let staging = hub.staging_root();
    let label = format!("nexus:{nexus_id}");
    let staged = hub.prepare_package_update(&download.path, item, &staging, &label);
    hub.discard_download(&download.path);
    let package = match staged {
        Ok(package) => package,
        Err(HubError::Dependencies(issues)) => return Ok(RemoteAttempt::Blocked(issues)),
        Err(error) => return Err(error),
    };
    let game_running = hub.game_running()?;
    Ok(RemoteAttempt::Ready(Box::new(PendingInstall {
        mod_name: item.name.clone(),
        package,
        game_running,
    })))
}

impl Ui {
    pub fn apply_pending(&self) {
        let Some(pending) = self.pending_install.get() else {
            return;
        };
        if self.apply_running.get() {
            return;
        }
        if pending.is_thunderstore() {
            self.clear_task_failure(THUNDERSTORE_INSTALL_TASK);
        }
        self.apply_running.set(true);
        self.apply_cancel.set(false);
        self.apply_status.set(if pending.game_running {
            t!("notice.waiting_for_game")
        } else if pending.is_local() {
            t!("local.import_applying")
        } else {
            t!("notice.applying")
        });
        let hub = self.hub.clone();
        let ui = self.clone();
        self.spawn_worker(async move {
            if ui.apply_cancel.get() {
                let staging = pending.package.staging.clone();
                let hub_for_cleanup = hub.clone();
                let _ = blocking(move || {
                    let hub = hub_for_cleanup
                        .lock()
                        .unwrap_or_else(|poisoned| poisoned.into_inner());
                    hub.discard_staging(&staging);
                })
                .await;
                ui.pending_install.set(None);
                ui.apply_status.set(t!("notice.update_cancelled_status"));
                ui.notice.set(t!("notice.update_cancelled"));
            } else {
                let package = pending.package.clone();
                let worker_hub = hub.clone();
                let result = blocking(move || {
                    let mut hub = worker_hub
                        .lock()
                        .unwrap_or_else(|poisoned| poisoned.into_inner());
                    hub.apply_package(&package)
                })
                .await;
                let operation = if pending.is_local() {
                    "task.issue_import"
                } else if pending.is_thunderstore() {
                    THUNDERSTORE_INSTALL_TASK
                } else {
                    "task.issue_install"
                };
                match result {
                    Ok(Ok(report)) => {
                        ui.clear_task_failure(operation);
                        let staging = pending.package.staging.clone();
                        let cleanup_hub = hub.clone();
                        let _ = blocking(move || {
                            let hub = cleanup_hub
                                .lock()
                                .unwrap_or_else(|poisoned| poisoned.into_inner());
                            hub.discard_staging(&staging);
                        })
                        .await;
                        let count = report.files;
                        let backup = report
                            .backup
                            .as_ref()
                            .map(|path| path.display().to_string())
                            .unwrap_or_else(|| t!("common.none"));
                        let name = pending.mod_name.clone();
                        ui.pending_install.set(None);
                        ui.apply_status.set(String::new());
                        ui.refresh_mods();
                        if pending.is_local() || pending.is_thunderstore() {
                            ui.profiles_refresh();
                            let key = if pending.is_local() {
                                "local.import_installed"
                            } else {
                                "remote.thunderstore_installed"
                            };
                            ui.notice
                                .set(t!(key, name = name, profile = report.profile));
                        } else {
                            ui.notice.set(t!(
                                "notice.updated",
                                name = name,
                                count = count,
                                backup = backup
                            ));
                        }
                    }
                    Ok(Err(HubError::GameRunning)) => {
                        ui.pending_install.set(Some(PendingInstall {
                            game_running: true,
                            ..pending.clone()
                        }));
                        ui.apply_status.set(String::new());
                        ui.notice.set(if pending.is_local() {
                            t!("local.import_game_running")
                        } else {
                            t!("notice.game_still_running")
                        });
                    }
                    Ok(Err(error)) => {
                        ui.task_failed(operation, &error);
                        ui.apply_status.set(String::new());
                        if !pending.is_thunderstore() {
                            ui.notice.set(t!("notice.install_failed", error = error));
                        }
                    }
                    Err(error) => {
                        if pending.is_thunderstore() {
                            ui.thunderstore_worker_failed(error.is_cancelled());
                        } else {
                            ui.task_failed_with(operation, "task.reason_failed");
                            ui.notice
                                .set(t!("notice.install_worker_stopped", error = error));
                        }
                        ui.apply_status.set(String::new());
                    }
                }
            }
            ui.apply_running.set(false);
        });
    }

    pub fn discard_pending(&self) {
        if self.apply_running.get() {
            self.apply_cancel.set(true);
            self.apply_status.set(t!("notice.cancelling"));
            return;
        }
        let Some(pending) = self.pending_install.get() else {
            return;
        };
        {
            let hub = self.hub();
            hub.discard_staging(&pending.package.staging);
        }
        self.pending_install.set(None);
        self.apply_status.set(String::new());
        self.notice.set(if pending.is_local() {
            t!("local.import_discarded")
        } else {
            t!("notice.discarded")
        });
    }

    pub fn dismiss_dependency_prompt(&self) {
        self.dependency_prompt.set(None);
        self.notice.set(String::new());
    }
}

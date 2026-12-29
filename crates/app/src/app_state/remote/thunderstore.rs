use cuprum_core::thunderstore::{Catalogue, Package};
use nsh_core::prelude::*;

use super::{DependencyPrompt, PendingInstall, RemoteRow, Ui, accept_pending};
use crate::app_state::reports::{InstallRequest, Operation, Stage};
use crate::app_state::task_issues::THUNDERSTORE_INSTALL_TASK;
use crate::app_state::tasks::DownloadTracker;
use cuprum_core::hub::HubError;

fn browse_package(full_name: &str) -> bool {
    !["BepInEx-BepInExPack", "Kesomannen-GaleModManager"]
        .iter()
        .any(|excluded| full_name.eq_ignore_ascii_case(excluded))
}

pub(in crate::app_state) fn append_thunderstore(
    rows: &mut Vec<RemoteRow>,
    packages: &[Package],
    installed: &[(String, String)],
    hub: &cuprum_core::hub::Hub,
    mods: &[cuprum_core::mods::InstalledMod],
) {
    let candidates = hub.thunderstore_migration_candidates(packages, mods);
    rows.extend(
        packages
            .iter()
            .filter(|package| browse_package(&package.full_name))
            .map(|package| {
                let lower = package.full_name.to_ascii_lowercase();
                let thunderstore_version = installed.iter().find_map(|(name, version)| {
                    name.eq_ignore_ascii_case(&package.full_name)
                        .then(|| version.clone())
                });
                let installed_migration = if thunderstore_version.is_some() {
                    None
                } else {
                    candidates.get(&lower).cloned()
                };
                RemoteRow {
                    key: format!("thunderstore:{lower}"),
                    nexus: None,
                    installed: installed_migration,
                    thunderstore: Some(package.clone()),
                    thunderstore_version,
                }
            }),
    );
}

#[allow(
    clippy::large_enum_variant,
    reason = "short-lived prepared value; the planning variant is already boxed"
)]
enum Prepared {
    Joint(cuprum_core::transactions::TransactionPlan),
    Single(Box<PendingInstall>),
}

impl Ui {
    pub fn preview_store_gc(&self) {
        if self.mod_files_busy() || self.profiles.is_busy() {
            return;
        }
        let ctx = self.hub_snapshot();
        let ui = self.clone();
        self.remote_busy
            .set(Some(crate::app_state::state::RemoteWork::StorePreview));
        self.spawn_worker(async move {
            let result = blocking(move || ctx.preview_store_gc().map_err(|e| e.to_string())).await;
            ui.remote_busy.set(None);
            ui.store_gc
                .set(Some(result.unwrap_or_else(|e| Err(e.to_string()))));
            ui.task_focus.set(Some("store-gc"));
            ui.task_open.set(true);
        });
    }

    pub fn apply_store_gc(&self) {
        if self.mod_files_busy() || self.profiles.is_busy() {
            return;
        }
        let Some(Ok(plan)) = self.store_gc.get() else {
            return;
        };
        let ctx = self.hub_snapshot();
        let ui = self.clone();
        let history = plan.history.len();
        self.remote_busy
            .set(Some(crate::app_state::state::RemoteWork::StoreCleanup));
        self.spawn_worker(async move {
            let result = blocking(move || ctx.apply_store_gc(&plan)).await;
            ui.remote_busy.set(None);
            ui.store_gc.set(None);
            match result {
                Ok(Ok(count)) => {
                    ui.notice
                        .set(t!("remote.gc_done", count = count, history = history))
                }
                Ok(Err(error)) => ui.notice.set(t!("remote.cleanup_failed", error = error)),
                Err(error) => ui.notice.set(t!("remote.cleanup_failed", error = error)),
            }
        });
    }

    pub fn apply_joint_upgrade(&self) {
        if self.mod_files_busy() || self.profiles.is_busy() {
            return;
        }
        let Some(Ok(plan)) = self.joint_preview.get() else {
            return;
        };
        if plan
            .request
            .as_ref()
            .is_some_and(|(id, _)| id.starts_with(cuprum_core::cur::PREFIX))
        {
            self.apply_cur(plan);
            return;
        }
        let request = plan.request.as_ref().map(|(id, version)| {
            let name = self.thunderstore_packages.with(|packages| {
                packages
                    .iter()
                    .find(|item| item.full_name.eq_ignore_ascii_case(id))
                    .map_or_else(|| id.clone(), |item| item.name.clone())
            });
            InstallRequest {
                id: id.clone(),
                name,
                version: version.clone(),
            }
        });
        self.clear_report(Operation::Thunderstore);
        let ctx = self.hub_snapshot();
        let ui = self.clone();
        self.joint_cancel
            .store(false, std::sync::atomic::Ordering::Relaxed);
        let cancel = self.joint_cancel.clone();
        self.remote_busy
            .set(Some(crate::app_state::state::RemoteWork::JointApply));
        self.spawn_worker(async move {
            let mut tracker = DownloadTracker::start("Thunderstore");
            let result = blocking(move || {
                cuprum_core::logs::with_task_log_scope("joint-apply", || {
                    ctx.apply_thunderstore_transaction_control(
                        &plan,
                        &mut |p| tracker.report(p),
                        &cancel,
                    )
                })
            })
            .await;
            ui.remote_busy.set(None);
            match result {
                Ok(Ok(())) => {
                    ui.joint_preview.set(None);
                    ui.pacman_modal_open.set(false);
                    ui.refresh_mods_quiet();
                    ui.profiles_refresh();
                    let label = request
                        .as_ref()
                        .map(|r| format!("{} {}", r.name, r.version))
                        .unwrap_or_else(|| t!("remote.joint_preview"));
                    ui.record_task_history(
                        "joint-apply",
                        label,
                        true,
                        t!("remote.joint_applied"),
                        true,
                    );
                    ui.notice.set(t!("remote.joint_applied"));
                }
                Ok(Err(error)) => {
                    if matches!(
                        &error,
                        HubError::Profile(
                            cuprum_core::profiles::ProfileError::PlanChanged
                                | cuprum_core::profiles::ProfileError::DuplicatePlugin { .. }
                        )
                    ) {
                        ui.joint_preview.set(None);
                    }
                    ui.record_error(Operation::Thunderstore, Stage::Apply, &error, request);
                }
                Err(error) => ui.report_worker_failed(
                    Operation::Thunderstore,
                    Stage::Apply,
                    error.is_cancelled(),
                ),
            }
        });
    }

    pub fn refresh_thunderstore(&self) {
        self.refresh_thunderstore_with_retry(None);
    }

    pub fn refresh_conflict_catalogue(&self) {
        if let Some(request) = self.reported_install_request() {
            self.refresh_thunderstore_with_retry(Some(request));
        }
    }

    fn refresh_thunderstore_with_retry(&self, retry: Option<InstallRequest>) {
        if self.thunderstore_refreshing.get()
            || (retry.is_some() && (self.mod_files_busy() || self.profiles.is_busy()))
        {
            return;
        }
        self.thunderstore_refreshing.set(true);
        if retry.is_some() {
            self.remote_busy
                .set(Some(crate::app_state::state::RemoteWork::ConflictRefresh));
        }
        let catalogue = Catalogue::new(std::path::Path::new(&self.app_data));
        let ui = self.clone();
        self.spawn_worker(async move {
            let result = blocking(move || catalogue.refresh()).await;
            ui.thunderstore_refreshing.set(false);
            if retry.is_some() {
                ui.remote_busy.set(None);
            }
            match result {
                Ok(Ok(packages)) => {
                    ui.thunderstore_packages.set(packages);
                    ui.thunderstore_error.set(None);
                    ui.refresh_mods_quiet();
                    if let Some(request) = retry {
                        ui.install_thunderstore(request.id, request.name, request.version);
                    }
                }
                Ok(Err(error)) => {
                    ui.thunderstore_error.set(Some(error.to_string()));
                    if retry.is_some() {
                        ui.catalogue_refresh_failed(retry, &error);
                    }
                }
                Err(error) => {
                    ui.thunderstore_error.set(Some(error.to_string()));
                    if retry.is_some() {
                        ui.report_worker_failed(
                            Operation::Thunderstore,
                            Stage::Refresh,
                            error.is_cancelled(),
                        );
                    }
                }
            }
        });
    }

    fn reported_install_request(&self) -> Option<InstallRequest> {
        self.reports
            .with(|reports| reports.get(&Operation::Thunderstore)?.request.clone())
    }

    pub fn retry_thunderstore_preview(&self) {
        if let Some(request) = self.reported_install_request() {
            self.install_thunderstore(request.id, request.name, request.version);
        }
    }

    pub fn try_compatible_thunderstore(&self) {
        if self.mod_files_busy() || self.profiles.is_busy() {
            return;
        }
        let Some(request) = self.reported_install_request() else {
            return;
        };
        let ctx = self.hub_snapshot();
        let ui = self.clone();
        let attempted = request.clone();
        self.remote_busy
            .set(Some(crate::app_state::state::RemoteWork::Alternatives));
        self.spawn_worker(async move {
            let result = blocking(move || {
                ctx.preview_compatible_thunderstore(&attempted.id, &attempted.version)
            })
            .await;
            ui.remote_busy.set(None);
            match result {
                Ok(Ok(Some(plan))) => {
                    ui.clear_report(Operation::Thunderstore);
                    ui.joint_rollback.set(None);
                    ui.joint_preview.set(Some(Ok(plan)));
                    ui.task_focus.set(Some("joint-preview"));
                    ui.task_open.set(true);
                }
                Ok(Ok(None)) => ui.no_compatible_version(),
                Ok(Err(error)) => ui.record_error(
                    Operation::Thunderstore,
                    Stage::CheckVersions,
                    &error,
                    Some(request),
                ),
                Err(error) => ui.report_worker_failed(
                    Operation::Thunderstore,
                    Stage::CheckVersions,
                    error.is_cancelled(),
                ),
            }
        });
    }

    pub fn install_thunderstore(&self, id: String, name: String, version: String) {
        self.prepare_thunderstore_action(id, name, version, false);
    }
    pub fn migrate_thunderstore(&self, id: String, name: String, version: String) {
        self.prepare_thunderstore_action(id, name, version, true);
    }
    fn prepare_thunderstore_action(
        &self,
        id: String,
        name: String,
        version: String,
        migrate: bool,
    ) {
        if self.install_preparing() || self.profiles.is_busy() {
            self.notice.set(t!("notice.busy"));
            return;
        }
        if self.pending_install.get().is_some() {
            self.notice.set(t!("notice.pending_first"));
            return;
        }
        if self.dependency_prompt.get().is_some() {
            self.notice.set(t!("dependency.resolve_first"));
            return;
        }
        self.clear_task_failure(THUNDERSTORE_INSTALL_TASK);
        if !migrate {
            self.joint_preview.set(None);
            self.joint_rollback.set(None);
        }
        self.remote_busy
            .set(Some(crate::app_state::state::RemoteWork::Prepare));
        self.notice.set(t!("remote.preparing", name = name.clone()));
        let request = InstallRequest {
            id: id.clone(),
            name: name.clone(),
            version: version.clone(),
        };
        let ctx = self.hub_snapshot();
        let ui = self.clone();
        self.spawn_worker(async move {
            let mut tracker = DownloadTracker::start(name.clone());
            let result = blocking(move || {
                if !migrate {
                    return Ok(Prepared::Joint(
                        ctx.preview_thunderstore_transaction(&id, &version)?,
                    ));
                }
                let game_running = ctx.game_running()?;
                let package =
                    ctx.prepare_thunderstore_migration(&id, &version, &mut |progress| {
                        tracker.report(progress)
                    })?;
                Ok::<_, HubError>(Prepared::Single(Box::new(PendingInstall {
                    mod_name: name,
                    package,
                    game_running,
                })))
            })
            .await;
            ui.remote_busy.set(None);
            match result {
                Ok(Ok(Prepared::Joint(plan))) => {
                    let auto_apply = crate::app_state::is_auto_applicable(&plan);
                    ui.joint_rollback.set(None);
                    ui.joint_preview.set(Some(Ok(plan)));
                    if auto_apply {
                        ui.apply_joint_upgrade();
                    } else {
                        ui.pacman_modal_open.set(true);
                    }
                }
                Ok(Ok(Prepared::Single(pending))) => {
                    ui.clear_task_failure(THUNDERSTORE_INSTALL_TASK);
                    let name = pending.mod_name.clone();
                    if accept_pending(&ui, *pending) {
                        ui.notice.set(t!("remote.ready", name = name));
                    }
                }
                Ok(Err(cuprum_core::hub::HubError::Dependencies(issues))) => {
                    ui.dependency_prompt.set(Some(DependencyPrompt { issues }));
                    ui.notice.set(t!("dependency.blocked"));
                }
                Ok(Err(error)) => {
                    ui.record_error(
                        Operation::Thunderstore,
                        Stage::Prepare,
                        &error,
                        (!migrate).then_some(request),
                    );
                    ui.focus_report(Operation::Thunderstore);
                }
                Err(error) => {
                    ui.report_worker_failed(
                        Operation::Thunderstore,
                        Stage::Prepare,
                        error.is_cancelled(),
                    );
                }
            }
        });
    }
}

#[cfg(test)]
mod browse_tests {
    use super::browse_package;

    #[test]
    fn excludes_runtime_and_other_mod_manager_but_not_normal_plugins() {
        assert!(!browse_package("BepInEx-BepInExPack"));
        assert!(!browse_package("kesomannen-galemodmanager"));
        assert!(browse_package("MonoDetour-MonoDetour_BepInEx_5"));
        assert!(browse_package("Jimmyking-CUCoreLib"));
    }
}

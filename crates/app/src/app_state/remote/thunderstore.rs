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
    rows.extend(
        packages
            .iter()
            .filter(|package| browse_package(&package.full_name))
            .map(|package| RemoteRow {
                key: format!("thunderstore:{}", package.full_name.to_ascii_lowercase()),
                github: None,
                nexus: None,
                installed: if installed
                    .iter()
                    .any(|(name, _)| name.eq_ignore_ascii_case(&package.full_name))
                {
                    None
                } else {
                    hub.thunderstore_migration_candidate(&package.full_name, mods)
                },
                thunderstore: Some(package.clone()),
                thunderstore_version: installed.iter().find_map(|(name, version)| {
                    name.eq_ignore_ascii_case(&package.full_name)
                        .then(|| version.clone())
                }),
            }),
    );
}

enum Prepared {
    Joint(cuprum_core::transactions::TransactionPlan),
    Single(Box<PendingInstall>),
}

impl Ui {

    pub fn preview_store_gc(&self) {
        if self.mod_files_busy() || self.profiles.is_busy() {
            return;
        }
        let hub = self.hub.clone();
        let ui = self.clone();
        self.remote_busy.set(Some(crate::app_state::state::RemoteWork::StorePreview));
        self.spawn_worker(async move {
            let result = blocking(move || {
                hub.lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .preview_store_gc()
                    .map_err(|e| e.to_string())
            })
            .await;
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
        let hub = self.hub.clone();
        let ui = self.clone();
        self.remote_busy.set(Some(crate::app_state::state::RemoteWork::StoreCleanup));
        self.spawn_worker(async move {
            let result = blocking(move || {
                hub.lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .apply_store_gc(&plan)
            })
            .await;
            ui.remote_busy.set(None);
            ui.store_gc.set(None);
            match result {
                Ok(Ok(count)) => ui.notice.set(t!("remote.gc_done", count = count)),
                Ok(Err(error)) => ui.notice.set(t!("remote.failed", error = error)),
                Err(error) => ui.notice.set(error.to_string()),
            }
        });
    }

    pub fn preview_joint_rollback(&self) {
        if self.mod_files_busy() || self.profiles.is_busy() {
            return;
        }
        let hub = self.hub.clone();
        let ui = self.clone();
        self.remote_busy.set(Some(crate::app_state::state::RemoteWork::RollbackPreview));
        self.spawn_worker(async move {
            let result = blocking(move || {
                let hub = hub.lock().unwrap_or_else(|p| p.into_inner());
                let next = hub
                    .joint_rollback_candidates()?
                    .into_iter()
                    .next()
                    .ok_or_else(|| HubError::Plan("No previous deployment snapshot".into()))?;
                let before = hub
                    .active_profile()
                    .map(|(_, profile)| profile)
                    .ok_or_else(|| HubError::Plan("No active profile".into()))?;
                let mut after = next.profile().clone();
                after.active = true;
                let plan = cuprum_core::transactions::TransactionPlan::between(&before, &after)
                    .map_err(HubError::Plan)?;
                Ok::<_, HubError>((next, plan))
            })
            .await;
            ui.remote_busy.set(None);
            match result {
                Ok(Ok((next, plan))) => {
                    ui.joint_rollback.set(Some(next));
                    ui.joint_preview.set(Some(Ok(plan)));
                    ui.task_focus.set(Some("joint-preview"));
                    ui.task_open.set(true);
                }
                Ok(Err(error)) => ui.notice.set(t!("remote.failed", error = error)),
                Err(error) => ui.notice.set(error.to_string()),
            }
        });
    }

    pub fn apply_joint_rollback(&self) {
        if self.mod_files_busy() || self.profiles.is_busy() {
            return;
        }
        let Some(next) = self.joint_rollback.get() else {
            return;
        };
        let Some(Ok(plan)) = self.joint_preview.get() else {
            return;
        };
        let hub = self.hub.clone();
        let ui = self.clone();
        self.remote_busy.set(Some(crate::app_state::state::RemoteWork::Rollback));
        self.spawn_worker(async move {
            let result = blocking(move || {
                let hub = hub.lock().unwrap_or_else(|p| p.into_inner());
                if hub.active_profile().map(|(_, profile)| profile).as_ref() != Some(&plan.before) {
                    return Err(HubError::Plan("Rollback preview changed".into()));
                }
                hub.rollback_joint_generation(next.id(), next.profile())
            })
            .await;
            ui.remote_busy.set(None);
            match result {
                Ok(Ok(())) => {
                    ui.joint_preview.set(None);
                    ui.joint_rollback.set(None);
                    ui.refresh_mods();
                    ui.profiles_refresh();
                    ui.notice.set(t!("remote.joint_applied"));
                }
                Ok(Err(error)) => ui.notice.set(t!("remote.failed", error = error)),
                Err(error) => ui.notice.set(error.to_string()),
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
                packages.iter().find(|item| item.full_name.eq_ignore_ascii_case(id))
                    .map_or_else(|| id.clone(), |item| item.name.clone())
            });
            InstallRequest { id: id.clone(), name, version: version.clone() }
        });
        self.clear_report(Operation::Thunderstore);
        let hub = self.hub.clone();
        let ui = self.clone();
        self.joint_cancel
            .store(false, std::sync::atomic::Ordering::Relaxed);
        let cancel = self.joint_cancel.clone();
        self.remote_busy.set(Some(crate::app_state::state::RemoteWork::JointApply));
        self.spawn_worker(async move {
            let mut tracker = DownloadTracker::start("Thunderstore");
            let result = blocking(move || {
                hub.lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .apply_thunderstore_transaction_control(
                        &plan,
                        &mut |p| tracker.report(p),
                        &cancel,
                    )
            })
            .await;
            ui.remote_busy.set(None);
            match result {
                Ok(Ok(())) => {
                    ui.joint_preview.set(None);
                    ui.refresh_mods();
                    ui.profiles_refresh();
                    ui.notice.set(t!("remote.joint_applied"));
                }
                Ok(Err(error)) => {
                    if matches!(&error, HubError::Profile(
                        cuprum_core::profiles::ProfileError::PlanChanged
                        | cuprum_core::profiles::ProfileError::DuplicatePlugin { .. }
                    )) {
                        ui.joint_preview.set(None);
                    }
                    ui.record_error(Operation::Thunderstore, Stage::Apply, &error, request);
                }
                Err(error) => ui.report_worker_failed(Operation::Thunderstore, Stage::Apply, error.is_cancelled()),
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
            self.remote_busy.set(Some(crate::app_state::state::RemoteWork::ConflictRefresh));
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
                    ui.refresh_mods();
                    ui.rebuild_remote();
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
                        ui.report_worker_failed(Operation::Thunderstore, Stage::Refresh, error.is_cancelled());
                    }
                }
            }
        });
    }

    fn reported_install_request(&self) -> Option<InstallRequest> {
        self.reports.with(|reports| reports.get(&Operation::Thunderstore)?.request.clone())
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
        let Some(request) = self.reported_install_request() else { return };
        let hub = self.hub.clone();
        let ui = self.clone();
        let attempted = request.clone();
        self.remote_busy.set(Some(crate::app_state::state::RemoteWork::Alternatives));
        self.spawn_worker(async move {
            let result = blocking(move || {
                let hub = hub.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
                hub.preview_compatible_thunderstore(&attempted.id, &attempted.version)
            }).await;
            ui.remote_busy.set(None);
            match result {
                Ok(Ok(Some(plan))) => {
                    ui.clear_report(Operation::Thunderstore);
                    ui.joint_preview.set(Some(Ok(plan)));
                    ui.task_focus.set(Some("joint-preview"));
                    ui.task_open.set(true);
                }
                Ok(Ok(None)) => ui.no_compatible_version(),
                Ok(Err(error)) => ui.record_error(Operation::Thunderstore, Stage::CheckVersions, &error, Some(request)),
                Err(error) => ui.report_worker_failed(Operation::Thunderstore, Stage::CheckVersions, error.is_cancelled()),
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
        self.remote_busy.set(Some(crate::app_state::state::RemoteWork::Prepare));
        self.notice.set(t!("remote.preparing", name = name.clone()));
        let request = InstallRequest { id: id.clone(), name: name.clone(), version: version.clone() };
        let hub = self.hub.clone();
        let ui = self.clone();
        self.spawn_worker(async move {
            let mut tracker = DownloadTracker::start(name.clone());
            let result = blocking(move || {
                let hub = hub.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
                if !migrate {
                    return Ok(Prepared::Joint(
                        hub.preview_thunderstore_transaction(&id, &version)?,
                    ));
                }
                let game_running = hub.game_running()?;
                let package =
                    hub.prepare_thunderstore_migration(&id, &version, &mut |progress| {
                        tracker.report(progress)
                    })?;
                Ok::<_, HubError>(Prepared::Single(Box::new(PendingInstall {
                    mod_name: name,
                    package,
                    notes: Vec::new(),
                    game_running,
                })))
            })
            .await;
            ui.remote_busy.set(None);
            match result {
                Ok(Ok(Prepared::Joint(plan))) => {
                    ui.joint_rollback.set(None);
                    ui.joint_preview.set(Some(Ok(plan)));
                    ui.task_focus.set(Some("joint-preview"));
                    ui.task_open.set(true);
                }
                Ok(Ok(Prepared::Single(pending))) => {
                    ui.clear_task_failure(THUNDERSTORE_INSTALL_TASK);
                    let name = pending.mod_name.clone();
                    if accept_pending(&ui, *pending) {
                        ui.notice.set(t!("remote.ready", name = name));
                    }
                }
                Ok(Err(cuprum_core::hub::HubError::Dependencies(issues))) => {
                    ui.dependency_prompt.set(Some(DependencyPrompt {
                        target: None,
                        issues,
                    }));
                    ui.notice.set(t!("dependency.blocked"));
                }
                Ok(Err(error)) => {
                    ui.record_error(Operation::Thunderstore, Stage::Prepare, &error, (!migrate).then_some(request));
                    ui.focus_report(Operation::Thunderstore);
                }
                Err(error) => {
                    ui.report_worker_failed(Operation::Thunderstore, Stage::Prepare, error.is_cancelled());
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

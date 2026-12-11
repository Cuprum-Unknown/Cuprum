use cuprum_core::cur::Index;
use cuprum_core::hub::{Hub, HubError};
use nsh_core::prelude::*;
use std::sync::Arc;

use super::{Ui, tasks::DownloadTracker};

impl Ui {
    pub fn refresh_cur(&self) {
        if self.cur_refreshing.get() {
            return;
        }
        self.cur_refreshing.set(true);
        self.cur_error.set(None);
        let ui = self.clone();
        self.spawn_worker(async move {
            let result = blocking(Hub::fetch_cur_index).await;
            match result {
                Ok(Ok(index)) => ui.cur_index.set(Some(Arc::new(index))),
                Ok(Err(error)) => ui.cur_error.set(Some(error.to_string())),
                Err(error) => ui.cur_error.set(Some(error.to_string())),
            }
            ui.cur_refreshing.set(false);
        });
    }

    pub fn preview_cur(&self, index: Arc<Index>, id: String, version: String) {
        if self.mod_files_busy() || self.profiles.is_busy() {
            return;
        }
        let ui = self.clone();
        let hub = self.hub.clone();
        self.remote_busy.set(Some(crate::app_state::state::RemoteWork::CurPreview));
        self.spawn_worker(async move {
            let result = blocking(move || {
                hub.lock()
                    .unwrap_or_else(|error| error.into_inner())
                    .preview_cur_transaction(&index, &id, &version)
                    .map_err(|error| error.to_string())
            })
            .await;
            ui.remote_busy.set(None);
            ui.joint_rollback.set(None);
            ui.joint_preview
                .set(Some(result.unwrap_or_else(|error| Err(error.to_string()))));
            ui.task_focus.set(Some("joint-preview"));
            ui.task_open.set(true);
        });
    }

    pub(super) fn apply_cur(&self, plan: cuprum_core::transactions::TransactionPlan) {
        let ui = self.clone();
        let hub = self.hub.clone();
        let cancel = self.joint_cancel.clone();
        cancel.store(false, std::sync::atomic::Ordering::Relaxed);
        self.remote_busy.set(Some(crate::app_state::state::RemoteWork::JointApply));
        self.spawn_worker(async move {
            let mut tracker = DownloadTracker::start("CUR");
            let result = blocking(move || {
                hub.lock()
                    .unwrap_or_else(|error| error.into_inner())
                    .apply_cur_transaction(&plan, &mut |progress| tracker.report(progress), &cancel)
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
                    if matches!(
                        &error,
                        HubError::Profile(cuprum_core::profiles::ProfileError::PlanChanged)
                    ) {
                        ui.joint_preview.set(None);
                    }
                    ui.notice.set(t!("remote.failed", error = error));
                }
                Err(error) => ui.notice.set(error.to_string()),
            }
        });
    }
}

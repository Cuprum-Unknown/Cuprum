//! Browse distinct package deployments and bind confirmation to the displayed target.
use super::{Ui, state::RemoteWork};
use cuprum_core::{hub::HubError, profiles::Profile, transactions::TransactionPlan};
use nsh_core::prelude::*;
use std::sync::Arc;

#[derive(Clone, PartialEq, Eq)]
pub(crate) struct Rollback {
    before: Profile,
    snapshots: Arc<[(String, Profile)]>,
    index: usize,
}

impl Rollback {
    pub(super) fn position(&self) -> (usize, usize) {
        (self.index, self.snapshots.len())
    }

    fn plan(&self) -> Result<TransactionPlan, String> {
        let (_, snapshot) = self
            .snapshots
            .get(self.index)
            .ok_or_else(|| t!("remote.rollback_empty"))?;
        let mut after = snapshot.clone();
        after.name.clone_from(&self.before.name);
        after.active = true;
        TransactionPlan::between(&self.before, &after)
    }
}

impl Ui {
    pub fn preview_joint_rollback(&self) {
        if self.mod_files_busy() || self.profiles.is_busy() {
            return;
        }
        let hub = self.hub.clone();
        let ui = self.clone();
        self.remote_busy.set(Some(RemoteWork::RollbackPreview));
        self.spawn_worker(async move {
            let result = blocking(move || {
                let hub = hub.lock().unwrap_or_else(|p| p.into_inner());
                let snapshots = hub
                    .joint_rollback_candidates()?
                    .into_iter()
                    .map(|item| (item.id().to_owned(), item.profile().clone()))
                    .collect();
                let before = hub.active_profile().ok_or(HubError::ManagedByProfile)?.1;
                Ok::<_, HubError>(Rollback {
                    before,
                    snapshots,
                    index: 0,
                })
            })
            .await;
            ui.remote_busy.set(None);
            match result {
                Ok(Ok(rollback)) => {
                    ui.show_rollback(rollback);
                    ui.task_focus.set(Some("joint-preview"));
                    ui.task_open.set(true);
                }
                Ok(Err(error)) => ui
                    .notice
                    .set(t!("remote.rollback_preview_failed", error = error)),
                Err(error) => ui
                    .notice
                    .set(t!("remote.rollback_preview_failed", error = error)),
            }
        });
    }

    fn show_rollback(&self, rollback: Rollback) {
        let plan = rollback.plan();
        self.joint_rollback.set(Some(rollback));
        self.joint_preview.set(Some(plan));
    }

    pub fn select_rollback(&self, index: usize) {
        if self.mod_files_busy() || self.profiles.is_busy() {
            return;
        }
        if let Some(mut rollback) = self.joint_rollback.get()
            && index < rollback.snapshots.len()
        {
            rollback.index = index;
            self.show_rollback(rollback);
        }
    }

    pub fn apply_joint_rollback(&self) {
        if self.mod_files_busy() || self.profiles.is_busy() {
            return;
        }
        let Some(rollback) = self.joint_rollback.get() else {
            return;
        };
        let Some(Ok(plan)) = self.joint_preview.get() else {
            return;
        };
        if rollback.plan().as_ref() != Ok(&plan) {
            return;
        }
        let hub = self.hub.clone();
        let ui = self.clone();
        self.remote_busy.set(Some(RemoteWork::Rollback));
        self.spawn_worker(async move {
            let result = blocking(move || {
                let hub = hub.lock().unwrap_or_else(|p| p.into_inner());
                if hub.active_profile().map(|(_, profile)| profile).as_ref() != Some(&plan.before) {
                    return Err(HubError::Profile(
                        cuprum_core::profiles::ProfileError::PlanChanged,
                    ));
                }
                let (id, snapshot) = &rollback.snapshots[rollback.index];
                hub.rollback_joint_generation(id, snapshot)
            })
            .await;
            ui.remote_busy.set(None);
            match result {
                Ok(Ok(())) => {
                    ui.joint_preview.set(None);
                    ui.joint_rollback.set(None);
                    ui.refresh_mods();
                    ui.profiles_refresh();
                    ui.notice.set(t!("remote.rollback_done"));
                }
                Ok(Err(error)) => ui.notice.set(t!("remote.rollback_failed", error = error)),
                Err(error) => ui.notice.set(t!("remote.rollback_failed", error = error)),
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cuprum_core::profiles::ProfileEntry;

    #[test]
    fn older_snapshot_previews_current_profile_name_and_original_package() {
        let mut before = Profile::new("Renamed");
        before.active = true;
        before.entries.push(ProfileEntry {
            mod_id: "Example".into(),
            version: "3".into(),
            ..Default::default()
        });
        let mut old = before.clone();
        old.name = "Original".into();
        old.active = false;
        old.entries[0].version = "1".into();
        let mut recent = old.clone();
        recent.entries[0].version = "2".into();
        let mut view = Rollback {
            before,
            snapshots: Arc::from([("latest".into(), recent), ("older".into(), old)]),
            index: 0,
        };
        assert_eq!(view.plan().unwrap().after.entries[0].version, "2");
        view.index = 1;
        let target = view.plan().unwrap().after;
        assert_eq!(target.name, "Renamed");
        assert_eq!(target.entries[0].version, "1");
        assert_eq!(view.snapshots[1].1.name, "Original");
    }
}

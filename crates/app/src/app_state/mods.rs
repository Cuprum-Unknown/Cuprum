//! Mod list actions: toggles, source checks and pins, details and launch.

use super::install::{DependencyPrompt, RemoteAttempt, accept_pending, prepare_update};
use super::rows::build_local_rows;
use super::state::Ui;
use cuprum_core::{
    hub::{HubError, LocalTarget},
    transactions::TransactionPlan,
};
use nsh_core::prelude::*;
use std::collections::BTreeSet;

enum ToggleScope {
    All,
    Selected(Vec<LocalTarget>),
    Confirmed(Box<TransactionPlan>),
}

impl Ui {
    pub fn rebuild_local_rows(&self) {
        let loaded: BTreeSet<String> = self
            .bridge
            .get()
            .status
            .session
            .map(|session| session.mods.into_iter().map(|entry| entry.guid).collect())
            .unwrap_or_default();
        let (rows, cur_installed) = {
            let hub = self.hub();
            (
                build_local_rows(&hub, &self.mods.get(), &loaded),
                super::cur::installed_map(&hub),
            )
        };
        let valid: BTreeSet<String> = rows
            .iter()
            .filter(|r| r.selectable())
            .map(|row| row.focus_key())
            .collect();
        let selection = self.batch_selection.get();
        let pruned = super::batch::prune(&selection, &valid);
        if pruned != selection {
            self.batch_selection.set(pruned);
        }
        self.local_rows.set(rows);
        self.cur_installed.set(cur_installed);
    }

    pub fn set_mod_enabled(&self, key: String, enabled: bool) {
        if self.pending_install.get().is_some() {
            self.notice.set(t!("notice.pending_first"));
            return;
        }
        if self.install_preparing() {
            self.notice.set(t!("notice.busy"));
            return;
        }
        if self.toggle_busy.get().is_some() || self.bulk_busy.get() {
            self.notice.set(t!("notice.change_busy"));
            return;
        }
        let row = self
            .local_rows
            .get()
            .into_iter()
            .find(|row| row.focus_key() == key);
        let Some(row) = row else {
            self.notice.set(t!("notice.mod_gone"));
            return;
        };
        if row.managed && self.profiles.is_busy() {
            self.notice.set(t!("notice.busy"));
            return;
        }
        let item = row.item;
        let name = item.name.clone();
        self.toggle_busy.set(Some(key));
        self.notice.set(if enabled {
            t!("notice.enabling", name = name)
        } else {
            t!("notice.disabling", name = name)
        });
        let hub = self.hub.clone();
        let ui = self.clone();
        self.spawn_worker(async move {
            let result = blocking(move || {
                let mut hub = hub.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
                hub.set_mod_enabled(&item, enabled)
                    .map(|count| (count, hub.scan_mods(), hub.metadata().to_vec()))
            })
            .await;
            match result {
                Ok(Ok((count, Ok(mods), metadata))) => {
                    ui.apply_scanned_mods(mods, &metadata);
                    ui.notice.set(if enabled {
                        t!("notice.enabled", name = name, count = count)
                    } else {
                        t!("notice.disabled", name = name, count = count)
                    });
                }
                Ok(Ok((_, Err(error), _))) => {
                    ui.notice.set(t!("notice.scan_failed", error = error))
                }
                Ok(Err(HubError::EnableConfirmation(plan))) => ui.preview_enable(*plan),
                Ok(Err(error)) => ui.notice.set(if enabled {
                    t!("notice.enable_failed", name = name, error = error)
                } else {
                    t!("notice.disable_failed", name = name, error = error)
                }),
                Err(error) => ui
                    .notice
                    .set(t!("notice.toggle_worker_stopped", error = error)),
            }
            ui.toggle_busy.set(None);
        });
    }

    pub fn set_all_mods_enabled(&self, enabled: bool) {
        self.change_mods_enabled(ToggleScope::All, enabled);
    }

    pub fn set_selected_enabled(&self, targets: Vec<LocalTarget>, enabled: bool) {
        if !targets.is_empty() {
            self.change_mods_enabled(ToggleScope::Selected(targets), enabled);
        }
    }

    fn preview_enable(&self, plan: TransactionPlan) {
        self.enable_preview.set(Some(plan));
        self.task_focus.set(Some("enable-preview"));
        self.task_open.set(true);
        self.notice.set(t!("remote.force_warning"));
    }

    pub fn confirm_enable(&self) {
        if let Some(plan) = self.enable_preview.get() {
            self.change_mods_enabled(ToggleScope::Confirmed(Box::new(plan)), true);
        }
    }

    fn change_mods_enabled(&self, scope: ToggleScope, enabled: bool) {
        let selected = !matches!(scope, ToggleScope::All);
        if self.mod_files_busy()
            || self.profiles.is_busy()
            || self.dependency_prompt.get().is_some()
        {
            self.notice.set(t!("notice.busy"));
            return;
        }
        if self.mods.get().is_empty() {
            self.notice.set(t!("notice.no_mods_to_change"));
            return;
        }
        if matches!(scope, ToggleScope::Confirmed(_)) {
            self.enable_preview.set(None);
            self.task_focus.set(None);
        }
        self.bulk_busy.set(true);
        self.notice.set(if selected {
            t!("local.applying")
        } else if enabled {
            t!("notice.enabling_all")
        } else {
            t!("notice.disabling_all")
        });
        let hub = self.hub.clone();
        let ui = self.clone();
        self.spawn_worker(async move {
            let result = blocking(move || {
                let mut hub = hub.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
                match scope {
                    ToggleScope::Selected(entries) => {
                        hub.set_selected_mods_enabled(&entries, enabled)
                    }
                    ToggleScope::All => hub.set_all_mods_enabled(enabled),
                    ToggleScope::Confirmed(plan) => hub.confirm_enable(&plan),
                }
                .map(|count| (count, hub.scan_mods(), hub.metadata().to_vec()))
            })
            .await;
            ui.bulk_busy.set(false);
            match result {
                Ok(Ok((count, Ok(mods), metadata))) => {
                    ui.apply_scanned_mods(mods, &metadata);
                    ui.notice.set(if selected {
                        t!("local.changed", count = count)
                    } else if enabled {
                        t!("notice.enabled_all", count = count)
                    } else {
                        t!("notice.disabled_all", count = count)
                    });
                }
                Ok(Ok((_, Err(error), _))) => {
                    ui.notice.set(t!("notice.scan_failed", error = error))
                }
                Ok(Err(HubError::EnableConfirmation(plan))) => ui.preview_enable(*plan),
                Ok(Err(error)) => ui.notice.set(if selected {
                    t!("notice.selected_failed", error = error)
                } else if enabled {
                    t!("notice.enable_all_failed", error = error)
                } else {
                    t!("notice.disable_all_failed", error = error)
                }),
                Err(error) => ui
                    .notice
                    .set(t!("notice.toggle_worker_stopped", error = error)),
            }
        });
    }

    pub fn install_preparing(&self) -> bool {
        self.local_import_busy.get()
            || self.update_busy.get().is_some()
            || self.remote_busy.get().is_some()
            || self.apply_running.get()
            || self.batch_progress.get().is_some()
    }

    pub fn mod_files_busy(&self) -> bool {
        self.toggle_busy.get().is_some()
            || self.bulk_busy.get()
            || self.delete_busy.get()
            || self.delete_prompt.get().is_some()
            || self.pending_install.get().is_some()
            || self.install_preparing()
    }

    pub fn update_source(&self, key: String) {
        if self.update_busy.get().is_some() {
            self.notice.set(t!("notice.update_preparing"));
            return;
        }
        if self.pending_install.get().is_some() {
            self.notice.set(t!("notice.pending_first"));
            return;
        }
        if self.remote_busy.get().is_some()
            || self.apply_running.get()
            || self.batch_progress.get().is_some()
            || self.dependency_prompt.get().is_some()
            || self.profiles.is_busy()
        {
            self.notice.set(t!("notice.busy"));
            return;
        }
        let row = self
            .local_rows
            .get()
            .into_iter()
            .find(|row| row.focus_key() == key);
        let Some(row) = row else {
            self.notice.set(t!("notice.mod_gone"));
            return;
        };
        if !row.can_update() {
            self.notice.set(t!("notice.not_ready_for_update"));
            return;
        }
        let item = row.item.clone();
        if let Some(id) = &item.thunderstore_package {
            if let Some(version) = &item.expected_version {
                self.install_thunderstore(id.clone(), item.name.clone(), version.clone());
            }
            return;
        }
        let Some(nexus_id) = item.metadata_id.clone() else {
            return;
        };
        let name = item.name.clone();
        self.update_busy.set(Some(key));
        self.notice.set(t!("notice.preparing_update", name = name));
        let hub = self.hub.clone();
        let ui = self.clone();
        self.spawn_worker(async move {
            let result = blocking(move || {
                let hub = hub.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
                prepare_update(&hub, &item, &nexus_id)
            })
            .await;
            match result {
                Ok(Ok(RemoteAttempt::Ready(pending))) => {
                    let name = pending.mod_name.clone();
                    let files = pending.package.files.len();
                    if accept_pending(&ui, *pending) {
                        ui.notice
                            .set(t!("notice.update_ready", name = name, files = files));
                    }
                }
                Ok(Ok(RemoteAttempt::Blocked(issues))) => {
                    ui.dependency_prompt.set(Some(DependencyPrompt { issues }));
                    ui.notice.set(t!("dependency.blocked"));
                }
                Ok(Err(error)) => ui.notice.set(t!("notice.update_failed", error = error)),
                Err(error) => ui
                    .notice
                    .set(t!("notice.update_worker_stopped", error = error)),
            }
            ui.update_busy.set(None);
        });
    }

    pub fn launch_game(&self) {
        if self.launch_busy.get_untracked() {
            return;
        }
        self.launch_busy.set(true);
        let hub = self.hub.clone();
        let ui = self.clone();
        self.spawn_worker(async move {
            let result = blocking(move || {
                let mut hub = hub.lock().unwrap_or_else(|error| error.into_inner());
                let result = hub.launch_game();
                let bridge = result.is_ok().then(|| hub.start_bridge());
                (result, bridge)
            })
            .await;
            ui.launch_busy.set(false);
            match result {
                Ok((Ok(app_id), bridge)) => {
                    let mut text = t!("notice.launched", app = app_id);
                    if let Some(Err(error)) = bridge {
                        text.push(' ');
                        text.push_str(&t!("notice.bridge_failed", error = error));
                    }
                    ui.notice.set(text);
                }
                Ok((Err(error), _)) => ui.notice.set(t!("notice.launch_failed", error = error)),
                Err(error) => ui.notice.set(t!("notice.launch_failed", error = error)),
            }
        });
    }
    pub fn detect_game(&self) {
        let found = {
            let mut hub = self.hub();
            hub.detect_game_folder()
        };
        match found {
            Some(path) => {
                let settings = {
                    let hub = self.hub();
                    hub.settings().clone()
                };
                self.settings.set(settings);
                self.notice.set(t!(
                    "notice.game_folder_set",
                    path = path.display().to_string()
                ));
                self.profiles_refresh();
                self.refresh_mods();
                self.refresh_bepinex();
            }
            None => self.notice.set(t!("notice.game_not_found")),
        }
    }
}

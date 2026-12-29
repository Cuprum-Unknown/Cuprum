//! Mod list actions: toggles, source checks and pins, details and launch.

use super::rows::build_local_rows_from_snapshot;
use super::state::{Ui, compute_mod_refresh};
use crate::i18n;
use cuprum_core::{
    hub::{HubError, LocalTarget},
    transactions::TransactionPlan,
};
use nsh_core::prelude::*;
use std::collections::BTreeSet;

pub(crate) fn prune_selection(
    selection: &BTreeSet<String>,
    valid: &BTreeSet<String>,
) -> BTreeSet<String> {
    selection.intersection(valid).cloned().collect()
}

enum ToggleScope {
    All,
    Selected(Vec<LocalTarget>),
    Confirmed(Box<TransactionPlan>),
}

impl Ui {
    pub fn rebuild_local_rows(&self) {
        let loaded = self.loaded_guids();
        let (rows, cur_installed) = {
            let hub = self.hub();
            let snapshot = hub.local_mod_snapshot();
            let cur = snapshot
                .cur_installed
                .iter()
                .map(|(source, (version, enabled))| {
                    (
                        source.clone(),
                        super::cur::CurInstalled {
                            version: version.clone(),
                            enabled: *enabled,
                        },
                    )
                })
                .collect();
            (
                build_local_rows_from_snapshot(&snapshot, &self.mods.get(), &loaded),
                cur,
            )
        };
        let valid: BTreeSet<String> = rows
            .iter()
            .filter(|r| r.selectable())
            .map(|row| row.focus_key())
            .collect();
        let selection = self.batch_selection.get();
        let pruned = prune_selection(&selection, &valid);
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
        let ctx = self.hub_snapshot();
        let ts_packages = self.thunderstore_packages.get();
        let loaded = self.loaded_guids();
        let language = i18n::current_locale();
        let ui = self.clone();
        self.spawn_worker(async move {
            let result = blocking(move || {
                ctx.set_mod_enabled(&item, enabled).map(|count| {
                    (
                        count,
                        compute_mod_refresh(&ctx, &ts_packages, &loaded, language.as_str()),
                    )
                })
            })
            .await;
            match result {
                Ok(Ok((count, Ok(snapshot)))) => {
                    ui.apply_mod_refresh(snapshot);
                    ui.notice.set(if enabled {
                        t!("notice.enabled", name = name, count = count)
                    } else {
                        t!("notice.disabled", name = name, count = count)
                    });
                }
                Ok(Ok((_, Err(error)))) => ui.notice.set(t!("notice.scan_failed", error = error)),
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
        let ctx = self.hub_snapshot();
        let ts_packages = self.thunderstore_packages.get();
        let loaded = self.loaded_guids();
        let language = i18n::current_locale();
        let ui = self.clone();
        self.spawn_worker(async move {
            let result = blocking(move || {
                match scope {
                    ToggleScope::Selected(entries) => {
                        ctx.set_selected_mods_enabled(&entries, enabled)
                    }
                    ToggleScope::All => ctx.set_all_mods_enabled(enabled),
                    ToggleScope::Confirmed(plan) => ctx.confirm_enable(&plan),
                }
                .map(|count| {
                    (
                        count,
                        compute_mod_refresh(&ctx, &ts_packages, &loaded, language.as_str()),
                    )
                })
            })
            .await;
            ui.bulk_busy.set(false);
            match result {
                Ok(Ok((count, Ok(snapshot)))) => {
                    ui.apply_mod_refresh(snapshot);
                    ui.notice.set(if selected {
                        t!("local.changed", count = count)
                    } else if enabled {
                        t!("notice.enabled_all", count = count)
                    } else {
                        t!("notice.disabled_all", count = count)
                    });
                }
                Ok(Ok((_, Err(error)))) => ui.notice.set(t!("notice.scan_failed", error = error)),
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
        self.local_import_busy.get() || self.remote_busy.get().is_some() || self.apply_running.get()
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
        if self.pending_install.get().is_some() {
            self.notice.set(t!("notice.pending_first"));
            return;
        }
        if self.remote_busy.get().is_some()
            || self.apply_running.get()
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
        if let Some(nexus_id) = item.metadata_id {
            self.open_nexus_download(nexus_id);
        }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pruning_drops_stale_keys() {
        let selection: BTreeSet<String> =
            ["a", "b", "c"].iter().map(|key| key.to_string()).collect();
        let valid: BTreeSet<String> = ["b", "c", "d"].iter().map(|key| key.to_string()).collect();
        let pruned = prune_selection(&selection, &valid);
        assert_eq!(pruned.len(), 2);
        assert!(pruned.contains("b"));
        assert!(pruned.contains("c"));
    }
}

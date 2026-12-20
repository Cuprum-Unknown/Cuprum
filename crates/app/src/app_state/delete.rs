//! Delete confirmation for a single mod, an explicit selection or all mods.

use super::state::Ui;
use cuprum_core::hub::{DeleteDrift, HubError};
use cuprum_core::mods::{DeleteScope, InstalledMod};
use nsh_core::prelude::*;

#[derive(Clone, PartialEq, Eq)]
pub enum DeleteTarget {
    Mod(Box<InstalledMod>),
    Selected(Vec<cuprum_core::hub::LocalTarget>),
    All,
}

impl DeleteTarget {
    pub fn label(&self) -> String {
        match self {
            DeleteTarget::Mod(item) => item.name.clone(),
            DeleteTarget::Selected(items) => t!("local.selected", count = items.len()),
            DeleteTarget::All => t!("delete.all_mods"),
        }
    }
}

#[derive(Clone, PartialEq, Eq)]
pub struct DeletePrompt {
    pub target: DeleteTarget,
    pub scope: DeleteScope,
    pub managed: bool,
    pub drift: Option<Box<DeleteDrift>>,
}

impl DeletePrompt {
    pub fn selected_labels(&self) -> Vec<String> {
        match &self.target {
            DeleteTarget::Selected(items) => items
                .iter()
                .map(|item| format!("{} · {}", item.name(), item.version()))
                .collect(),
            _ => Vec::new(),
        }
    }

    pub fn title_key(&self) -> &'static str {
        match &self.target {
            DeleteTarget::Mod(_) => "panel.delete_mod",
            DeleteTarget::Selected(_) => "delete.selection_title",
            DeleteTarget::All => "panel.delete_all",
        }
    }

    pub fn action_key(&self) -> &'static str {
        match &self.target {
            DeleteTarget::Mod(_) => "common.delete",
            DeleteTarget::Selected(_) => "common.delete",
            DeleteTarget::All => "common.delete_all",
        }
    }

    pub fn summary_key(&self) -> &'static str {
        if matches!(&self.target, DeleteTarget::Selected(_)) {
            "delete.selected_summary"
        } else if self.managed {
            "delete.summary_profile"
        } else {
            "delete.summary"
        }
    }

    pub fn irreversible_key(&self) -> &'static str {
        if self.managed {
            "delete.profile_reversible"
        } else {
            "delete.irreversible"
        }
    }

    pub fn scope_note_key(&self) -> &'static str {
        if self.managed && !matches!(&self.target, DeleteTarget::Selected(_)) {
            return "delete.scope_profile";
        }
        match &self.target {
            DeleteTarget::Mod(_) => "delete.scope_mod",
            DeleteTarget::Selected(_) => "delete.selected_scope",
            DeleteTarget::All => "delete.scope_all",
        }
    }
}

impl Ui {
    pub fn request_delete_mod(&self, key: String) {
        let row = self
            .local_rows
            .get()
            .into_iter()
            .find(|row| row.focus_key() == key);
        let Some(row) = row else {
            self.notice.set(t!("notice.mod_gone"));
            return;
        };
        self.start_delete(DeleteTarget::Mod(Box::new(row.item.clone())));
    }

    pub fn request_delete_selected(&self, items: Vec<cuprum_core::hub::LocalTarget>) {
        if !items.is_empty() {
            self.start_delete(DeleteTarget::Selected(items));
        }
    }

    pub fn request_delete_all(&self) {
        self.start_delete(DeleteTarget::All);
    }

    fn start_delete(&self, target: DeleteTarget) {
        if self.pending_install.get().is_some() {
            self.notice.set(t!("notice.pending_first"));
            return;
        }
        if self.install_preparing()
            || self.profiles.is_busy()
            || self.dependency_prompt.get().is_some()
        {
            self.notice.set(t!("notice.busy"));
            return;
        }
        if self.delete_prompt.get().is_some() {
            return;
        }
        if self.delete_busy.get() || self.toggle_busy.get().is_some() || self.bulk_busy.get() {
            self.notice.set(t!("notice.file_change_busy"));
            return;
        }
        let label = target.label();
        self.delete_busy.set(true);
        self.notice
            .set(t!("notice.collecting_delete", label = label));
        let hub = self.hub.clone();
        let ui = self.clone();
        self.spawn_worker(async move {
            let scope_target = target.clone();
            let result = blocking(move || {
                let hub = hub.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
                let managed = match &scope_target {
                    DeleteTarget::Mod(item) => hub.is_managed_path(&item.source_path),
                    DeleteTarget::Selected(_) => true,
                    DeleteTarget::All => false,
                };
                let scope = match &scope_target {
                    DeleteTarget::Mod(item) => hub.delete_scope(item),
                    DeleteTarget::Selected(items) => Ok(DeleteScope {
                        roots: items.iter().map(|t| t.path().to_owned()).collect(),
                        files: 0,
                    }),
                    DeleteTarget::All => hub.delete_all_scope(),
                }?;
                Ok::<_, cuprum_core::hub::HubError>((managed, scope))
            })
            .await;
            ui.delete_busy.set(false);
            match result {
                Ok(Ok((managed, scope))) => {
                    if scope.roots.is_empty() {
                        ui.notice.set(t!("notice.plugins_empty"));
                        return;
                    }
                    if managed {
                        ui.notice.set(t!("notice.profile_remove", label = label));
                    } else {
                        ui.notice.set(t!(
                            "notice.delete_scope",
                            label = label,
                            files = scope.files,
                            paths = scope.roots.len()
                        ));
                    }
                    ui.delete_prompt.set(Some(DeletePrompt {
                        target,
                        scope,
                        managed,
                        drift: None,
                    }));
                }
                Ok(Err(error)) => {
                    ui.notice
                        .set(t!("notice.list_failed", label = label, error = error))
                }
                Err(error) => ui
                    .notice
                    .set(t!("notice.delete_worker_stopped", error = error)),
            }
        });
    }

    pub fn confirm_delete(&self) {
        let Some(prompt) = self.delete_prompt.get() else {
            return;
        };
        if self.delete_busy.get() {
            return;
        }
        if self.pending_install.get().is_some() {
            self.notice.set(t!("notice.pending_first"));
            return;
        }
        if self.install_preparing()
            || self.profiles.is_busy()
            || self.dependency_prompt.get().is_some()
        {
            self.notice.set(t!("notice.busy"));
            return;
        }
        let label = prompt.target.label();
        let managed = prompt.managed;
        let failure = match &prompt.target {
            DeleteTarget::Mod(item) => t!(
                "notice.delete_mod_failed",
                name = item.name,
                path = item.source_path.display().to_string()
            ),
            DeleteTarget::Selected(_) => t!("delete.selection_failed"),
            DeleteTarget::All => t!("notice.delete_all_failed"),
        };
        self.delete_busy.set(true);
        self.notice.set(t!("notice.deleting", label = label));
        let hub = self.hub.clone();
        let ui = self.clone();
        self.spawn_worker(async move {
            let target = prompt.target.clone();
            let drift = prompt.drift.clone();
            let result = blocking(move || {
                let mut hub = hub.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
                match &target {
                    DeleteTarget::Mod(item) => match drift.as_deref() {
                        Some(drift) => hub.delete_mod_with_drift(item, drift),
                        None => hub.delete_mod(item),
                    },
                    DeleteTarget::Selected(items) => {
                        hub.delete_selected_mods(items, drift.as_deref())
                    }
                    DeleteTarget::All => hub.delete_all_mods(),
                }
            })
            .await;
            if let Ok(Err(HubError::DeleteDrift(drift))) = result {
                ui.delete_prompt.set(Some(DeletePrompt {
                    drift: Some(drift),
                    ..prompt
                }));
                ui.delete_busy.set(false);
                ui.notice.set(t!("delete.drift_summary"));
                return;
            }
            ui.delete_prompt.set(None);
            ui.delete_busy.set(false);
            match result {
                Ok(Ok(count)) => {
                    ui.refresh_mods();
                    ui.refresh_bridge_install();
                    ui.notice.set(if managed {
                        t!("notice.profile_removed", label = label)
                    } else {
                        t!("notice.deleted", count = count)
                    });
                }
                Ok(Err(error)) => {
                    ui.notice
                        .set(t!("notice.delete_failed", failure = failure, error = error))
                }
                Err(error) => ui
                    .notice
                    .set(t!("notice.delete_worker_stopped", error = error)),
            }
        });
    }

    pub fn cancel_delete(&self) {
        if self.delete_busy.get() || self.delete_prompt.get().is_none() {
            return;
        }
        self.delete_prompt.set(None);
        self.notice.set(t!("notice.delete_cancelled"));
    }
}

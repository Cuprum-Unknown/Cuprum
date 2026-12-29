//! Removal confirmation for a single mod or an explicit selection.

use super::state::{Ui, compute_mod_refresh};
use crate::i18n;
use cuprum_core::hub::{DeleteDrift, HubError};
use cuprum_core::mods::InstalledMod;
use nsh_core::prelude::*;

#[derive(Clone, PartialEq, Eq)]
pub enum DeleteTarget {
    Mod(Box<InstalledMod>),
    Selected(Vec<cuprum_core::hub::LocalTarget>),
}

impl DeleteTarget {
    pub fn label(&self) -> String {
        match self {
            DeleteTarget::Mod(item) => item.name.clone(),
            DeleteTarget::Selected(items) => t!("local.selected", count = items.len()),
        }
    }
}

#[derive(Clone, PartialEq, Eq)]
pub struct DeletePrompt {
    pub target: DeleteTarget,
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
        }
    }

    pub fn roots(&self) -> Vec<std::path::PathBuf> {
        match &self.target {
            DeleteTarget::Mod(item) => vec![item.source_path.clone()],
            DeleteTarget::Selected(items) => {
                items.iter().map(|item| item.path().to_owned()).collect()
            }
        }
    }

    pub fn summary_key(&self) -> &'static str {
        match &self.target {
            DeleteTarget::Mod(_) => "delete.summary_profile",
            DeleteTarget::Selected(_) => "delete.selected_summary",
        }
    }

    pub fn scope_note_key(&self) -> &'static str {
        match &self.target {
            DeleteTarget::Mod(_) => "delete.scope_profile",
            DeleteTarget::Selected(_) => "delete.selected_scope",
        }
    }
}

impl Ui {
    pub fn request_delete_mod(&self, key: String) {
        let row = self
            .local_rows
            .get()
            .into_iter()
            .find(|row| row.target.is_some() && row.focus_key() == key);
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
        self.delete_prompt.set(Some(DeletePrompt {
            target,
            drift: None,
        }));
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
        let failure = match &prompt.target {
            DeleteTarget::Mod(item) => t!(
                "notice.delete_mod_failed",
                name = item.name,
                path = item.source_path.display().to_string()
            ),
            DeleteTarget::Selected(_) => t!("delete.selection_failed"),
        };
        self.delete_busy.set(true);
        self.notice.set(t!("notice.deleting", label = label));
        let ctx = self.hub_snapshot();
        let ts_packages = self.thunderstore_packages.get();
        let loaded = self.loaded_guids();
        let language = i18n::current_locale();
        let ui = self.clone();
        self.spawn_worker(async move {
            let target = prompt.target.clone();
            let drift = prompt.drift.clone();
            let result = blocking(move || {
                let deleted = match &target {
                    DeleteTarget::Mod(item) => match drift.as_deref() {
                        Some(drift) => ctx.delete_mod_with_drift(item, drift),
                        None => ctx.delete_mod(item),
                    },
                    DeleteTarget::Selected(items) => {
                        ctx.delete_selected_mods(items, drift.as_deref())
                    }
                }?;
                Ok::<_, HubError>((
                    deleted,
                    compute_mod_refresh(&ctx, &ts_packages, &loaded, language.as_str()),
                ))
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
                Ok(Ok((_, Ok(snapshot)))) => {
                    ui.apply_mod_refresh(snapshot);
                    ui.notice.set(t!("notice.profile_removed", label = label));
                }
                Ok(Ok((_, Err(error)))) => {
                    ui.refresh_mods_quiet();
                    ui.notice.set(t!("notice.scan_failed", error = error));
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

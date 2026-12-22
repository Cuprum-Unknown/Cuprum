//! The app owns the confirmed translation preview independently of page lifetime.
use super::{Ui, profiles::ProfilesBusy};
use cuprum_core::hub::{CupkgPlan, Hub, HubError, Localization, LocalizationPlan};
use nsh_core::{
    file_dialog::{FileFilter, OpenDialog},
    prelude::*,
};
use std::sync::Arc;

#[derive(Clone, Copy)]
pub(crate) struct LocalizationUi {
    pub rows: Signal<Vec<Localization>>,
    pub plan: Signal<Option<Arc<LocalizationPlan>>>,
    pub pack: Signal<Option<Arc<CupkgPlan>>>,
    pub error: Signal<String>,
    pub scanning: Signal<bool>,
}

impl LocalizationUi {
    pub fn new() -> Self {
        Self {
            rows: signal(vec![]),
            plan: signal(None),
            pack: signal(None),
            error: signal(String::new()),
            scanning: signal(false),
        }
    }
}

impl Ui {
    pub(crate) fn refresh_languages(&self) {
        let state = self.languages;
        if state.scanning.get() {
            return;
        }
        state.scanning.set(true);
        state.error.set(String::new());
        let ui = self.clone();
        let game = self.settings.get().game_path;
        let hub = self.hub.clone();
        self.spawn_worker(async move {
            let result = blocking(move || {
                hub.lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .localizations()
            })
            .await;
            state.scanning.set(false);
            if ui.settings.get().game_path != game {
                ui.refresh_languages();
                return;
            }
            state.rows.set(vec![]);
            match result {
                Ok(Ok(rows)) => state.rows.set(rows),
                Ok(Err(e)) => state.error.set(t!("lang.scan_failed", error = e)),
                Err(e) => state.error.set(t!("lang.scan_failed", error = e)),
            }
        });
    }

    pub(crate) fn pick_language(&self, row: Option<Localization>) {
        if !self.can_import_local() {
            return;
        }
        let picked = pick_paths(
            OpenDialog::files()
                .filter(FileFilter::new("JSON", ["json"]))
                .title(t!("lang.import")),
        );
        let ui = self.clone();
        self.profiles.busy.set(ProfilesBusy::Plan);
        self.spawn_worker(async move {
            let choice = picked.await;
            ui.profiles.busy.set(ProfilesBusy::None);
            match choice {
                Ok(Some(files)) => {
                    if let Some(path) = files.into_iter().next() {
                        ui.prepare_language(move |hub| hub.plan_localization(&path, row.as_ref()));
                    }
                }
                Ok(None) => (),
                Err(e) => ui
                    .languages
                    .error
                    .set(t!("common.file_picker_failed", error = e)),
            }
        });
    }

    pub(crate) fn prepare_language(
        &self,
        plan: impl FnOnce(&Hub) -> Result<LocalizationPlan, HubError> + Send + 'static,
    ) {
        if !self.can_import_local() {
            return;
        }
        let ui = self.clone();
        let state = self.languages;
        let hub = self.hub.clone();
        self.profiles.busy.set(ProfilesBusy::Plan);
        state.error.set(String::new());
        self.spawn_worker(async move {
            let result =
                blocking(move || plan(&hub.lock().unwrap_or_else(|p| p.into_inner()))).await;
            ui.profiles.busy.set(ProfilesBusy::None);
            match result {
                Ok(Ok(preview)) => state.plan.set(Some(Arc::new(preview))),
                Ok(Err(error)) => state.error.set(t!("lang.preview_failed", error = error)),
                Err(e) => state.error.set(t!("lang.preview_failed", error = e)),
            }
        });
    }

    pub(crate) fn confirm_language(&self, plan: Arc<LocalizationPlan>) {
        let state = self.languages;
        if !self.can_import_local()
            || !state
                .plan
                .with(|p| p.as_ref().is_some_and(|old| Arc::ptr_eq(old, &plan)))
        {
            return;
        }
        let hub = self.hub.clone();
        let ui = self.clone();
        self.profiles.busy.set(ProfilesBusy::Apply);
        state.plan.set(None);
        self.spawn_worker(async move {
            let result = blocking(move || {
                hub.lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .apply_localization(&plan)
            })
            .await;
            ui.profiles.busy.set(ProfilesBusy::None);
            match result {
                Ok(Ok(())) => {
                    ui.notice.set(t!("lang.done"));
                    ui.refresh_languages();
                }
                Ok(Err(error)) => state.error.set(t!("lang.apply_failed", error = error)),
                Err(e) => state.error.set(t!("lang.apply_failed", error = e)),
            }
        });
    }
}

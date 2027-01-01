//! The app owns the confirmed translation preview independently of page lifetime.
use super::{Ui, cur::cur_registry, profiles::ProfilesBusy};
use cuprum_core::cur::{self, CurSourceConfig};
use cuprum_core::hub::{CupkgPlan, Hub, HubError, Localization, LocalizationPlan};
use nsh_core::{file_dialog::FileFilter, prelude::*};
use std::cmp::Ordering;
use std::sync::Arc;

#[derive(Clone, Copy)]
pub(crate) struct LocalizationUi {
    pub rows: Signal<Vec<Localization>>,
    pub plan: Signal<Option<Arc<LocalizationPlan>>>,
    pub pack: Signal<Option<Arc<CupkgPlan>>>,
    pub error: Signal<String>,
    pub scanning: Signal<bool>,
    pub checking_cur: Signal<Option<String>>,
}

impl LocalizationUi {
    pub fn new() -> Self {
        Self {
            rows: signal(vec![]),
            plan: signal(None),
            pack: signal(None),
            error: signal(String::new()),
            scanning: signal(false),
            checking_cur: signal(None),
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

    pub(crate) fn check_cur_localization_update(
        &self,
        cur_source: String,
        current_version: Option<String>,
    ) {
        let state = self.languages;
        if state.checking_cur.with(Option::is_some)
            || self.mod_files_busy()
            || self.profiles.is_busy()
        {
            return;
        }
        state.checking_cur.set(Some(cur_source.clone()));
        state.error.set(String::new());
        let ui = self.clone();
        let hub = self.hub.clone();
        let cur_sources = self.settings.get().cur_sources;
        self.spawn_worker(async move {
            let id = cur_source.clone();
            let result = blocking(move || {
                let registry = cur_registry(&hub);
                let (source_cfg, catalog, recipes) = if cur::valid_official_id(&id) {
                    let catalog = registry.fetch_catalog()?;
                    let recipes = if catalog.packages().iter().any(|pkg| pkg.id == id) {
                        registry.fetch_package(&catalog, &id)?
                    } else {
                        Vec::new()
                    };
                    (None::<CurSourceConfig>, catalog, recipes)
                } else {
                    let repo_id = id
                        .strip_prefix(cur::PREFIX)
                        .and_then(|rest| rest.split('/').next())
                        .unwrap_or_default();
                    let Some(cfg) = cur_sources
                        .into_iter()
                        .find(|src| src.enabled && src.id == repo_id)
                    else {
                        return Ok::<_, HubError>(None);
                    };
                    let catalog = registry.fetch_repo_catalog(&cfg)?;
                    let recipes = if catalog.packages().iter().any(|pkg| pkg.id == id) {
                        registry.fetch_repo_package(&cfg, &catalog, &id)?
                    } else {
                        Vec::new()
                    };
                    (Some(cfg), catalog, recipes)
                };
                let latest = recipes
                    .into_iter()
                    .filter(|recipe| recipe.available())
                    .max_by_key(|recipe| recipe.parsed_version())
                    .map(|recipe| recipe.version_key());
                Ok::<_, HubError>(latest.map(|ver| (source_cfg, catalog, ver)))
            })
            .await;
            state.checking_cur.set(None);
            match result {
                Ok(Ok(Some((source_cfg, catalog, latest)))) => {
                    let newer = current_version.as_deref().is_none_or(|cur| {
                        cur::compare_versions(&latest, cur) == Some(Ordering::Greater)
                    });
                    if newer {
                        ui.preview_cur_package(source_cfg, Arc::new(catalog), cur_source, latest);
                    } else {
                        ui.notice.set(t!("lang.cur_up_to_date", version = latest));
                    }
                }
                Ok(Ok(None)) => state.error.set(t!("lang.cur_unavailable")),
                Ok(Err(error)) => state
                    .error
                    .set(t!("lang.cur_update_failed", error = error)),
                Err(error) => state
                    .error
                    .set(t!("lang.cur_update_failed", error = error)),
            }
        });
    }

    pub(crate) fn pick_language(&self, row: Option<Localization>) {
        if !self.can_import_local() {
            return;
        }
        let picked = file_dialog()
            .filter(FileFilter::new("JSON", ["json"]))
            .title(t!("lang.import"))
            .open_file();
        let ui = self.clone();
        self.profiles.busy.set(ProfilesBusy::Plan);
        self.spawn_worker(async move {
            let choice = picked.await;
            ui.profiles.busy.set(ProfilesBusy::None);
            match choice {
                Ok(Some(path)) => {
                    ui.prepare_language(move |hub| hub.plan_localization(&path, row.as_ref()));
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

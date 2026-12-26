use cuprum_core::cur::{BRIDGE_ID, CurSourceConfig, Recipe, RepoCatalog, SourceOrigin};
use cuprum_core::hub::{CurRegistry, Hub, HubError};
use cuprum_core::transactions::TransactionPlan;
use nsh_core::file_dialog::{FileFilter, OpenDialog};
use nsh_core::prelude::*;
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use super::{Ui, state::RemoteWork, tasks::DownloadTracker};

#[derive(Clone, PartialEq, Eq)]
pub(crate) enum CurPackageState {
    Loading,
    Ready(Arc<Vec<Recipe>>),
    Failed(String),
}

#[derive(Clone, Copy)]
pub(crate) struct CurBrowser {
    state: Signal<CurBrowserState>,
    pub catalog: Memo<Option<Arc<RepoCatalog>>>,
}

#[derive(Clone, Default, PartialEq, Eq)]
struct CurBrowserState {
    catalog: Option<Arc<RepoCatalog>>,
    details: BTreeMap<String, CurPackageState>,
}

impl CurBrowser {
    pub(super) fn new() -> Self {
        let state = signal(CurBrowserState::default());
        Self {
            state,
            catalog: computed(move || state.with(|state| state.catalog.clone())),
        }
    }

    fn replace(&self, catalog: RepoCatalog) {
        if self
            .state
            .with(|state| state.catalog.as_deref() == Some(&catalog))
        {
            return;
        }
        self.state.set(CurBrowserState {
            catalog: Some(Arc::new(catalog)),
            details: BTreeMap::new(),
        });
    }

    fn contains(&self, catalog: &Arc<RepoCatalog>) -> bool {
        self.state.with(|state| {
            state
                .catalog
                .as_ref()
                .is_some_and(|current| Arc::ptr_eq(current, catalog))
        })
    }

    fn package(&self, catalog: &Arc<RepoCatalog>, id: &str) -> Option<CurPackageState> {
        if !self.contains(catalog) {
            return None;
        }
        self.state.with(|state| state.details.get(id).cloned())
    }

    fn start(&self, catalog: &Arc<RepoCatalog>, id: &str) -> bool {
        if !self.contains(catalog)
            || matches!(
                self.package(catalog, id),
                Some(CurPackageState::Loading | CurPackageState::Ready(_))
            )
        {
            return false;
        }
        self.state.update(|state| {
            state
                .details
                .insert(id.to_owned(), CurPackageState::Loading);
        });
        true
    }

    fn finish(&self, catalog: &Arc<RepoCatalog>, id: String, result: CurPackageState) {
        if self.contains(catalog) {
            self.state.update(|state| {
                state.details.insert(id, result);
            });
        }
    }
}

impl Ui {
    pub fn refresh_cur(&self) {
        if self.cur_refreshing.get() {
            return;
        }
        self.cur_refreshing.set(true);
        self.cur_error.set(None);
        let ui = self.clone();
        let first_load = self.cur_browser.catalog.with(Option::is_none);
        self.spawn_worker(async move {
            if first_load {
                let cached_hub = ui.hub.clone();
                if let Ok(Ok(Some(catalog))) =
                    blocking(move || cur_registry(&cached_hub).cached_catalog()).await
                {
                    ui.cur_browser.replace(catalog);
                }
            }
            let hub = ui.hub.clone();
            let result = blocking(move || cur_registry(&hub).fetch_catalog()).await;
            match result {
                Ok(Ok(catalog)) => ui.cur_browser.replace(catalog),
                Ok(Err(error)) => ui.cur_error.set(Some(error.to_string())),
                Err(error) => ui.cur_error.set(Some(error.to_string())),
            }
            ui.cur_refreshing.set(false);
        });
    }

    pub fn cur_package(&self, catalog: &Arc<RepoCatalog>, id: &str) -> Option<CurPackageState> {
        self.cur_browser.package(catalog, id)
    }

    pub fn load_cur_package(&self, catalog: Arc<RepoCatalog>, id: String) {
        if !self.cur_browser.start(&catalog, &id) {
            return;
        }
        let ui = self.clone();
        self.spawn_worker(async move {
            let hub = ui.hub.clone();
            let request_id = id.clone();
            let snapshot = catalog.clone();
            let result =
                blocking(move || cur_registry(&hub).fetch_package(&snapshot, &request_id)).await;
            let state = match result {
                Ok(Ok(recipes)) => CurPackageState::Ready(Arc::new(recipes)),
                Ok(Err(error)) => CurPackageState::Failed(error.to_string()),
                Err(error) => CurPackageState::Failed(error.to_string()),
            };
            ui.cur_browser.finish(&catalog, id, state);
        });
    }

    pub fn add_cur_source(&self, id: String, catalog_url: String) -> bool {
        let result = self
            .hub
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .add_cur_source(id, catalog_url);
        match result {
            Ok(()) => {
                let updated = self
                    .hub
                    .lock()
                    .unwrap_or_else(|error| error.into_inner())
                    .settings()
                    .clone();
                self.settings.set(updated);
                true
            }
            Err(error) => {
                self.notice.set(error.to_string());
                false
            }
        }
    }

    pub fn toggle_cur_source(&self, id: String, enabled: bool) {
        let result = self
            .hub
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .toggle_cur_source(&id, enabled);
        match result {
            Ok(()) => {
                let updated = self
                    .hub
                    .lock()
                    .unwrap_or_else(|error| error.into_inner())
                    .settings()
                    .clone();
                self.settings.set(updated);
            }
            Err(error) => self.notice.set(error.to_string()),
        }
    }

    pub fn remove_cur_source(&self, id: String) {
        let result = self
            .hub
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .remove_cur_source(&id);
        match result {
            Ok(()) => {
                let updated = self
                    .hub
                    .lock()
                    .unwrap_or_else(|error| error.into_inner())
                    .settings()
                    .clone();
                self.settings.set(updated);
            }
            Err(error) => self.notice.set(error.to_string()),
        }
    }

    pub fn fetch_cur_repo_catalog(
        &self,
        source: CurSourceConfig,
        target: Signal<Option<Result<Arc<RepoCatalog>, String>>>,
        busy: Signal<bool>,
    ) {
        if busy.get() {
            return;
        }
        busy.set(true);
        let ui = self.clone();
        self.spawn_worker(async move {
            let cached_hub = ui.hub.clone();
            let repo_id = source.id.clone();
            if target.with(Option::is_none)
                && let Ok(Ok(Some(catalog))) =
                    blocking(move || cur_registry(&cached_hub).cached_repo_catalog(&repo_id)).await
            {
                target.set(Some(Ok(Arc::new(catalog))));
            }
            let hub = ui.hub.clone();
            let fetched = blocking(move || cur_registry(&hub).fetch_repo_catalog(&source)).await;
            match fetched {
                Ok(Ok(catalog)) => target.set(Some(Ok(Arc::new(catalog)))),
                Ok(Err(error)) => target.set(Some(Err(error.to_string()))),
                Err(error) => target.set(Some(Err(error.to_string()))),
            }
            busy.set(false);
        });
    }

    pub fn fetch_cur_repo_package(
        &self,
        source: CurSourceConfig,
        catalog: Arc<RepoCatalog>,
        id: String,
        target: Signal<Option<Result<Arc<Vec<Recipe>>, String>>>,
    ) {
        let ui = self.clone();
        self.spawn_worker(async move {
            let hub = ui.hub.clone();
            let result =
                blocking(move || cur_registry(&hub).fetch_repo_package(&source, &catalog, &id))
                    .await;
            let state = match result {
                Ok(Ok(recipes)) => Ok(Arc::new(recipes)),
                Ok(Err(error)) => Err(error.to_string()),
                Err(error) => Err(error.to_string()),
            };
            target.set(Some(state));
        });
    }

    pub fn preview_cur_repo(
        &self,
        source: CurSourceConfig,
        catalog: Arc<RepoCatalog>,
        id: String,
        version: String,
    ) {
        if self.mod_files_busy() || self.profiles.is_busy() {
            return;
        }
        self.cur_manual_files.set(BTreeMap::new());
        let ui = self.clone();
        self.remote_busy.set(Some(RemoteWork::CurPreview));
        self.spawn_worker(async move {
            let hub = ui.hub.clone();
            let result = blocking(move || {
                hub.lock()
                    .unwrap_or_else(|error| error.into_inner())
                    .preview_cur_repo_recipe(&source, &catalog, &id, &version)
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

    pub fn pick_local_cur_recipe(&self) {
        if self.mod_files_busy() || self.profiles.is_busy() {
            return;
        }
        let title = t!("cur.local_recipe_dialog");
        let picked = pick_paths(
            OpenDialog::files()
                .filter(FileFilter::new(title.clone(), ["toml", "json"]))
                .title(title),
        );
        let ui = self.clone();
        self.spawn_worker(async move {
            match picked.await {
                Ok(Some(paths)) => {
                    if let Some(path) = paths.into_iter().next() {
                        ui.preview_local_cur_recipe(path);
                    }
                }
                Ok(None) => {}
                Err(error) => ui.notice.set(error),
            }
        });
    }

    pub fn preview_local_cur_recipe(&self, path: PathBuf) {
        if self.mod_files_busy() || self.profiles.is_busy() {
            return;
        }
        let ui = self.clone();
        self.cur_manual_files.set(BTreeMap::new());
        self.remote_busy.set(Some(RemoteWork::CurPreview));
        self.spawn_worker(async move {
            let hub = ui.hub.clone();
            let result = blocking(move || {
                hub.lock()
                    .unwrap_or_else(|error| error.into_inner())
                    .preview_cur_local_recipe(&path)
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

    pub fn pick_cur_manual_source(&self, index: usize) {
        if self.mod_files_busy() || self.profiles.is_busy() {
            return;
        }
        let target = self.joint_preview.with(|preview| {
            let Some(Ok(plan)) = preview else {
                return None;
            };
            plan.cur_recipes
                .iter()
                .flat_map(|recipe| recipe.manual_sources())
                .nth(index)
                .map(|source| {
                    let hint = match &source.origin {
                        SourceOrigin::Manual { filename_hint, .. } => filename_hint.clone(),
                        SourceOrigin::Https { .. } => source.id.clone(),
                    };
                    (source.id.clone(), hint)
                })
        });
        let Some((source_id, hint)) = target else {
            return;
        };
        let picked =
            pick_paths(OpenDialog::files().title(t!("cur.pick_manual_source", hint = hint)));
        let ui = self.clone();
        self.spawn_worker(async move {
            match picked.await {
                Ok(Some(paths)) => {
                    if let Some(path) = paths.into_iter().next() {
                        ui.cur_manual_files.update(|files| {
                            files.insert(source_id, path);
                        });
                    }
                }
                Ok(None) => {}
                Err(error) => ui.notice.set(error),
            }
        });
    }

    pub fn preview_cur(&self, catalog: Arc<RepoCatalog>, id: String, version: String) {
        self.preview_cur_impl(catalog, id, version, true);
    }

    pub(super) fn preview_cur_bridge(&self, catalog: Arc<RepoCatalog>, version: String) {
        self.preview_cur_impl(catalog, BRIDGE_ID.into(), version, false);
    }

    fn preview_cur_impl(
        &self,
        catalog: Arc<RepoCatalog>,
        id: String,
        version: String,
        current_only: bool,
    ) {
        if self.mod_files_busy()
            || self.profiles.is_busy()
            || (current_only && !self.cur_browser.contains(&catalog))
        {
            return;
        }
        self.cur_manual_files.set(BTreeMap::new());
        let ui = self.clone();
        self.remote_busy.set(Some(RemoteWork::CurPreview));
        self.spawn_worker(async move {
            let hub = ui.hub.clone();
            let snapshot = catalog.clone();
            let result = blocking(move || {
                hub.lock()
                    .unwrap_or_else(|error| error.into_inner())
                    .preview_cur_snapshot(&snapshot, &id, &version)
                    .map_err(|error| error.to_string())
            })
            .await;
            ui.remote_busy.set(None);
            if current_only && !ui.cur_browser.contains(&catalog) {
                return;
            }
            ui.joint_rollback.set(None);
            ui.joint_preview
                .set(Some(result.unwrap_or_else(|error| Err(error.to_string()))));
            ui.task_focus.set(Some("joint-preview"));
            ui.task_open.set(true);
        });
    }

    pub(super) fn apply_cur(&self, plan: TransactionPlan) {
        let ui = self.clone();
        let hub = self.hub.clone();
        let cancel = self.joint_cancel.clone();
        let manual_files = self.cur_manual_files.get();
        cancel.store(false, std::sync::atomic::Ordering::Relaxed);
        self.remote_busy.set(Some(RemoteWork::JointApply));
        self.spawn_worker(async move {
            let mut tracker = DownloadTracker::start("CUR");
            let result = blocking(move || {
                let locked = hub.lock().unwrap_or_else(|error| error.into_inner());
                if plan.cur_local_recipe_path.is_some() {
                    locked.apply_cur_local_recipe(
                        &plan,
                        &manual_files,
                        &mut |progress| tracker.report(progress),
                        &cancel,
                    )
                } else {
                    locked.apply_cur_transaction(
                        &plan,
                        &manual_files,
                        &mut |progress| tracker.report(progress),
                        &cancel,
                    )
                }
            })
            .await;
            ui.remote_busy.set(None);
            match result {
                Ok(Ok(())) => {
                    ui.joint_preview.set(None);
                    ui.cur_manual_files.set(BTreeMap::new());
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
                        ui.cur_manual_files.set(BTreeMap::new());
                    }
                    ui.notice.set(t!("remote.apply_failed", error = error));
                }
                Err(error) => ui.notice.set(t!("remote.apply_failed", error = error)),
            }
        });
    }
}

pub(super) fn cur_registry(hub: &Mutex<Hub>) -> CurRegistry {
    hub.lock()
        .unwrap_or_else(|error| error.into_inner())
        .cur_registry()
}

#[cfg(test)]
mod tests {
    use super::*;
    use nsh_core::element::reactive::{Runtime, create_root};

    fn catalog(revision: char) -> RepoCatalog {
        let revision = revision.to_string().repeat(40);
        let document = format!(r#"{{"schema_version":3,"revision":"{revision}","packages":[]}}"#);
        RepoCatalog::parse(None, document.as_bytes()).unwrap()
    }

    #[test]
    fn package_errors_are_isolated_and_retryable() {
        let runtime = Runtime::default();
        let _entered = runtime.enter();
        let (_owner, browser) = create_root(CurBrowser::new);
        browser.replace(catalog('a'));
        let snapshot = browser.catalog.get().unwrap();
        assert!(browser.start(&snapshot, "a"));
        assert!(!browser.start(&snapshot, "a"));
        assert!(browser.start(&snapshot, "b"));
        browser.finish(
            &snapshot,
            "a".into(),
            CurPackageState::Failed("offline".into()),
        );
        assert!(matches!(
            browser.package(&snapshot, "a"),
            Some(CurPackageState::Failed(_))
        ));
        assert!(matches!(
            browser.package(&snapshot, "b"),
            Some(CurPackageState::Loading)
        ));
        assert!(browser.start(&snapshot, "a"));
    }

    #[test]
    fn catalog_refresh_reuses_equal_snapshot_and_drops_stale_details() {
        let runtime = Runtime::default();
        let _entered = runtime.enter();
        let (_owner, browser) = create_root(CurBrowser::new);
        browser.replace(catalog('a'));
        let first = browser.catalog.get().unwrap();
        assert!(browser.start(&first, "a"));
        browser.replace(catalog('a'));
        assert!(browser.contains(&first));
        assert!(matches!(
            browser.package(&first, "a"),
            Some(CurPackageState::Loading)
        ));

        browser.replace(catalog('b'));
        let next = browser.catalog.get().unwrap();
        assert!(!browser.contains(&first));
        assert!(browser.start(&next, "a"));
        browser.finish(&first, "a".into(), CurPackageState::Failed("stale".into()));
        assert!(matches!(
            browser.package(&next, "a"),
            Some(CurPackageState::Loading)
        ));
        assert!(browser.package(&first, "a").is_none());
    }
}

use cuprum_core::cur::{
    BRIDGE_ID, CurSourceConfig, PREFIX, Recipe, RepoCatalog, SourceOrigin, compare_versions,
};
use cuprum_core::hub::{CurRegistry, Hub, HubError};
use cuprum_core::transactions::TransactionPlan;
use nsh_core::file_dialog::FileFilter;
use nsh_core::prelude::*;
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use super::{Ui, state::RemoteWork, tasks::DownloadTracker};

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum CurSourceKey {
    Official,
    Repo(String),
}

impl CurSourceKey {
    pub(crate) fn from_config(source: Option<&CurSourceConfig>) -> Self {
        match source {
            Some(cfg) => Self::Repo(cfg.id.clone()),
            None => Self::Official,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct CurInstalled {
    pub version: String,
    pub enabled: bool,
}

impl CurInstalled {
    pub(crate) fn has_update(&self, latest: Option<&str>) -> bool {
        latest.is_some_and(|candidate| {
            compare_versions(candidate, &self.version) == Some(std::cmp::Ordering::Greater)
        })
    }

    pub(crate) fn is_upgrade(&self, candidate: &str) -> bool {
        compare_versions(candidate, &self.version) == Some(std::cmp::Ordering::Greater)
    }
}

pub(super) fn installed_map(hub: &Hub) -> BTreeMap<String, CurInstalled> {
    let mut installed = BTreeMap::new();
    let Some((_, profile)) = hub.active_profile() else {
        return installed;
    };
    for entry in profile.entries {
        if let Some(source) = entry.source
            && source.starts_with(PREFIX)
        {
            installed.insert(
                source,
                CurInstalled {
                    version: entry.version,
                    enabled: entry.enabled,
                },
            );
        }
    }
    installed
}

#[derive(Clone, PartialEq, Eq)]
pub(crate) enum CurPackageState {
    Loading,
    Ready(Arc<Vec<Recipe>>),
    Failed(String),
}

#[derive(Clone, Copy)]
pub(crate) struct CurBrowser {
    sources: Signal<BTreeMap<CurSourceKey, CurSourceState>>,
}

#[derive(Clone, Default, PartialEq, Eq)]
struct CurSourceState {
    catalog: Option<Arc<RepoCatalog>>,
    details: BTreeMap<String, CurPackageState>,
    refreshing: bool,
    error: Option<String>,
}

impl CurBrowser {
    pub(super) fn new() -> Self {
        Self {
            sources: signal(BTreeMap::new()),
        }
    }

    pub(crate) fn catalog(&self, key: &CurSourceKey) -> Option<Arc<RepoCatalog>> {
        self.sources
            .with(|map| map.get(key).and_then(|state| state.catalog.clone()))
    }

    pub(crate) fn refreshing(&self, key: &CurSourceKey) -> bool {
        self.sources
            .with(|map| map.get(key).is_some_and(|state| state.refreshing))
    }

    pub(crate) fn error(&self, key: &CurSourceKey) -> Option<String> {
        self.sources
            .with(|map| map.get(key).and_then(|state| state.error.clone()))
    }

    fn begin_refresh(&self, key: &CurSourceKey) -> bool {
        if self.refreshing(key) {
            return false;
        }
        self.sources.update(|map| {
            let entry = map.entry(key.clone()).or_default();
            entry.refreshing = true;
            entry.error = None;
        });
        true
    }

    fn replace_cached(&self, key: &CurSourceKey, catalog: RepoCatalog) {
        self.sources.update(|map| {
            let entry = map.entry(key.clone()).or_default();
            if entry.catalog.is_none() {
                entry.catalog = Some(Arc::new(catalog));
                entry.details.clear();
            }
        });
    }

    fn replace(&self, key: &CurSourceKey, catalog: RepoCatalog) {
        self.sources.update(|map| {
            let entry = map.entry(key.clone()).or_default();
            if entry.catalog.as_deref() != Some(&catalog) {
                entry.catalog = Some(Arc::new(catalog));
                entry.details.clear();
            }
            entry.error = None;
            entry.refreshing = false;
        });
    }

    fn fail_refresh(&self, key: &CurSourceKey, error: String) {
        self.sources.update(|map| {
            let entry = map.entry(key.clone()).or_default();
            entry.error = Some(error);
            entry.refreshing = false;
        });
    }

    fn remove_repo(&self, repo_id: &str) {
        self.sources.update(|map| {
            map.remove(&CurSourceKey::Repo(repo_id.to_owned()));
        });
    }

    fn contains(&self, key: &CurSourceKey, catalog: &Arc<RepoCatalog>) -> bool {
        self.sources.with(|map| {
            map.get(key)
                .and_then(|state| state.catalog.as_ref())
                .is_some_and(|current| Arc::ptr_eq(current, catalog))
        })
    }

    pub(crate) fn package(
        &self,
        key: &CurSourceKey,
        catalog: &Arc<RepoCatalog>,
        id: &str,
    ) -> Option<CurPackageState> {
        if !self.contains(key, catalog) {
            return None;
        }
        self.sources.with(|map| {
            map.get(key)
                .and_then(|state| state.details.get(id).cloned())
        })
    }

    fn start(&self, key: &CurSourceKey, catalog: &Arc<RepoCatalog>, id: &str) -> bool {
        if !self.contains(key, catalog)
            || matches!(
                self.package(key, catalog, id),
                Some(CurPackageState::Loading | CurPackageState::Ready(_))
            )
        {
            return false;
        }
        self.sources.update(|map| {
            if let Some(entry) = map.get_mut(key) {
                entry
                    .details
                    .insert(id.to_owned(), CurPackageState::Loading);
            }
        });
        true
    }

    fn finish(
        &self,
        key: &CurSourceKey,
        catalog: &Arc<RepoCatalog>,
        id: String,
        result: CurPackageState,
    ) {
        if self.contains(key, catalog) {
            self.sources.update(|map| {
                if let Some(entry) = map.get_mut(key) {
                    entry.details.insert(id, result);
                }
            });
        }
    }
}

impl Ui {
    pub fn refresh_cur_source(&self, source: Option<CurSourceConfig>) {
        let key = CurSourceKey::from_config(source.as_ref());
        if !self.cur_browser.begin_refresh(&key) {
            return;
        }
        let ui = self.clone();
        let first_load = self.cur_browser.catalog(&key).is_none();
        self.spawn_worker(async move {
            if first_load {
                let cached_hub = ui.hub.clone();
                let cached_source = source.clone();
                let cached = blocking(move || match cached_source {
                    Some(cfg) => cur_registry(&cached_hub).cached_repo_catalog(&cfg.id),
                    None => cur_registry(&cached_hub).cached_catalog(),
                })
                .await;
                if let Ok(Ok(Some(catalog))) = cached {
                    ui.cur_browser.replace_cached(&key, catalog);
                }
            }
            let hub = ui.hub.clone();
            let fetch_source = source.clone();
            let result = blocking(move || match fetch_source {
                Some(cfg) => cur_registry(&hub).fetch_repo_catalog(&cfg),
                None => cur_registry(&hub).fetch_catalog(),
            })
            .await;
            match result {
                Ok(Ok(catalog)) => ui.cur_browser.replace(&key, catalog),
                Ok(Err(error)) => ui.cur_browser.fail_refresh(&key, error.to_string()),
                Err(error) => ui.cur_browser.fail_refresh(&key, error.to_string()),
            }
        });
    }

    pub fn load_cur_source_package(
        &self,
        source: Option<CurSourceConfig>,
        catalog: Arc<RepoCatalog>,
        id: String,
    ) {
        let key = CurSourceKey::from_config(source.as_ref());
        if !self.cur_browser.start(&key, &catalog, &id) {
            return;
        }
        let ui = self.clone();
        self.spawn_worker(async move {
            let hub = ui.hub.clone();
            let request_id = id.clone();
            let snapshot = catalog.clone();
            let fetch_source = source.clone();
            let result = blocking(move || match fetch_source {
                Some(cfg) => cur_registry(&hub).fetch_repo_package(&cfg, &snapshot, &request_id),
                None => cur_registry(&hub).fetch_package(&snapshot, &request_id),
            })
            .await;
            let state = match result {
                Ok(Ok(recipes)) => CurPackageState::Ready(Arc::new(recipes)),
                Ok(Err(error)) => CurPackageState::Failed(error.to_string()),
                Err(error) => CurPackageState::Failed(error.to_string()),
            };
            ui.cur_browser.finish(&key, &catalog, id, state);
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
                self.cur_browser.remove_repo(&id);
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

    pub fn pick_local_cur_recipe(&self) {
        if self.mod_files_busy() || self.profiles.is_busy() {
            return;
        }
        let title = t!("cur.local_recipe_dialog");
        let picked = file_dialog()
            .filter(FileFilter::new(title.clone(), ["toml", "json"]))
            .title(title)
            .open_file();
        let ui = self.clone();
        self.spawn_worker(async move {
            match picked.await {
                Ok(Some(path)) => ui.preview_local_cur_recipe(path),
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
            let ctx = ui.hub_snapshot();
            let result = blocking(move || {
                ctx.preview_cur_local_recipe(&path)
                    .map_err(|error| error.to_string())
            })
            .await;
            ui.remote_busy.set(None);
            ui.joint_rollback.set(None);
            let outcome = result.unwrap_or_else(|error| Err(error.to_string()));
            let auto_apply = outcome
                .as_ref()
                .is_ok_and(crate::app_state::is_auto_applicable);
            ui.joint_preview.set(Some(outcome));
            if auto_apply {
                ui.apply_joint_upgrade();
            } else {
                ui.pacman_modal_open.set(true);
            }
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
        let picked = file_dialog()
            .title(t!("cur.pick_manual_source", hint = hint))
            .open_file();
        let ui = self.clone();
        self.spawn_worker(async move {
            match picked.await {
                Ok(Some(path)) => {
                    ui.cur_manual_files.update(|files| {
                        files.insert(source_id, path);
                    });
                }
                Ok(None) => {}
                Err(error) => ui.notice.set(error),
            }
        });
    }

    pub fn preview_cur_source(
        &self,
        source: Option<CurSourceConfig>,
        catalog: Arc<RepoCatalog>,
        id: String,
        version: String,
    ) {
        self.preview_cur_impl(source, catalog, id, version, true);
    }

    pub(super) fn preview_cur_bridge(&self, catalog: Arc<RepoCatalog>, version: String) {
        self.preview_cur_impl(None, catalog, BRIDGE_ID.into(), version, false);
    }

    fn preview_cur_impl(
        &self,
        source: Option<CurSourceConfig>,
        catalog: Arc<RepoCatalog>,
        id: String,
        version: String,
        current_only: bool,
    ) {
        let key = CurSourceKey::from_config(source.as_ref());
        if self.mod_files_busy()
            || self.profiles.is_busy()
            || (current_only && !self.cur_browser.contains(&key, &catalog))
        {
            return;
        }
        self.cur_manual_files.set(BTreeMap::new());
        let ui = self.clone();
        self.remote_busy.set(Some(RemoteWork::CurPreview));
        self.spawn_worker(async move {
            let ctx = ui.hub_snapshot();
            let snapshot = catalog.clone();
            let result = blocking(move || {
                match &source {
                    Some(cfg) => ctx.preview_cur_repo_recipe(cfg, &snapshot, &id, &version),
                    None => ctx.preview_cur_snapshot(&snapshot, &id, &version),
                }
                .map_err(|error| error.to_string())
            })
            .await;
            ui.remote_busy.set(None);
            if current_only && !ui.cur_browser.contains(&key, &catalog) {
                return;
            }
            ui.joint_rollback.set(None);
            let outcome = result.unwrap_or_else(|error| Err(error.to_string()));
            let auto_apply = outcome
                .as_ref()
                .is_ok_and(crate::app_state::is_auto_applicable);
            ui.joint_preview.set(Some(outcome));
            if auto_apply {
                ui.apply_joint_upgrade();
            } else {
                ui.pacman_modal_open.set(true);
            }
        });
    }

    pub(super) fn apply_cur(&self, plan: TransactionPlan) {
        let ui = self.clone();
        let ctx = self.hub_snapshot();
        let cancel = self.joint_cancel.clone();
        let manual_files = self.cur_manual_files.get();
        cancel.store(false, std::sync::atomic::Ordering::Relaxed);
        self.remote_busy.set(Some(RemoteWork::JointApply));
        self.spawn_worker(async move {
            let mut tracker = DownloadTracker::start("CUR");
            let result = blocking(move || {
                cuprum_core::logs::with_task_log_scope("cur-apply", || {
                    if plan.cur_local_recipe_path.is_some() {
                        ctx.apply_cur_local_recipe(
                            &plan,
                            &manual_files,
                            &mut |progress| tracker.report(progress),
                            &cancel,
                        )
                    } else {
                        ctx.apply_cur_transaction(
                            &plan,
                            &manual_files,
                            &mut |progress| tracker.report(progress),
                            &cancel,
                        )
                    }
                })
            })
            .await;
            ui.remote_busy.set(None);
            match result {
                Ok(Ok(())) => {
                    ui.joint_preview.set(None);
                    ui.pacman_modal_open.set(false);
                    ui.cur_manual_files.set(BTreeMap::new());
                    ui.refresh_mods_quiet();
                    ui.profiles_refresh();
                    ui.record_task_history(
                        "cur-apply",
                        t!("cur.transaction"),
                        true,
                        t!("remote.joint_applied"),
                        true,
                    );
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

    fn catalog(repo: Option<&str>, revision: char) -> RepoCatalog {
        let revision = revision.to_string().repeat(40);
        let document = format!(r#"{{"schema_version":3,"revision":"{revision}","packages":[]}}"#);
        RepoCatalog::parse(repo, document.as_bytes()).unwrap()
    }

    #[test]
    fn package_errors_are_isolated_and_retryable() {
        let runtime = Runtime::default();
        let _entered = runtime.enter();
        let (_owner, browser) = create_root(CurBrowser::new);
        let key = CurSourceKey::Official;
        browser.replace(&key, catalog(None, 'a'));
        let snapshot = browser.catalog(&key).unwrap();
        assert!(browser.start(&key, &snapshot, "a"));
        assert!(!browser.start(&key, &snapshot, "a"));
        assert!(browser.start(&key, &snapshot, "b"));
        browser.finish(
            &key,
            &snapshot,
            "a".into(),
            CurPackageState::Failed("offline".into()),
        );
        assert!(matches!(
            browser.package(&key, &snapshot, "a"),
            Some(CurPackageState::Failed(_))
        ));
        assert!(matches!(
            browser.package(&key, &snapshot, "b"),
            Some(CurPackageState::Loading)
        ));
        assert!(browser.start(&key, &snapshot, "a"));
    }

    #[test]
    fn catalog_refresh_reuses_equal_snapshot_and_isolates_sources() {
        let runtime = Runtime::default();
        let _entered = runtime.enter();
        let (_owner, browser) = create_root(CurBrowser::new);
        let official = CurSourceKey::Official;
        let repo = CurSourceKey::Repo("friends".into());

        browser.replace(&official, catalog(None, 'a'));
        browser.replace(&repo, catalog(Some("friends"), 'c'));
        let first = browser.catalog(&official).unwrap();
        let repo_snap = browser.catalog(&repo).unwrap();
        assert!(browser.start(&official, &first, "a"));
        assert!(browser.start(&repo, &repo_snap, "x"));

        browser.replace(&official, catalog(None, 'a'));
        assert!(browser.contains(&official, &first));
        assert!(matches!(
            browser.package(&official, &first, "a"),
            Some(CurPackageState::Loading)
        ));

        browser.replace(&official, catalog(None, 'b'));
        let next = browser.catalog(&official).unwrap();
        assert!(!browser.contains(&official, &first));
        assert!(browser.start(&official, &next, "a"));
        browser.finish(
            &official,
            &first,
            "a".into(),
            CurPackageState::Failed("stale".into()),
        );
        assert!(matches!(
            browser.package(&official, &next, "a"),
            Some(CurPackageState::Loading)
        ));
        assert!(browser.package(&official, &first, "a").is_none());
        // Updating official must not disturb third-party repo cache.
        assert!(matches!(
            browser.package(&repo, &repo_snap, "x"),
            Some(CurPackageState::Loading)
        ));
    }

    #[test]
    fn installed_version_detects_pkgrel_and_upstream_upgrades() {
        let installed = CurInstalled {
            version: "1.2.0".into(),
            enabled: true,
        };
        assert!(installed.has_update(Some("1.2.0-2")));
        assert!(installed.has_update(Some("1.3.0")));
        assert!(!installed.has_update(Some("1.2.0")));
        assert!(!installed.has_update(Some("1.1.9")));
        assert!(!installed.has_update(None));
    }
}

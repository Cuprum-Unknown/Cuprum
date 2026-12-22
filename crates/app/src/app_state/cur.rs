use cuprum_core::cur::{BRIDGE_ID, Catalog, Index};
use cuprum_core::hub::{CurRegistry, Hub, HubError};
use cuprum_core::transactions::TransactionPlan;
use nsh_core::prelude::*;
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use super::{Ui, state::RemoteWork, tasks::DownloadTracker};

#[derive(Clone, PartialEq, Eq)]
pub(crate) enum CurPackageState {
    Loading,
    Ready(Arc<Index>),
    Failed(String),
}

#[derive(Clone, Copy)]
pub(crate) struct CurBrowser {
    state: Signal<CurBrowserState>,
    pub catalog: Memo<Option<Arc<Catalog>>>,
}

#[derive(Clone, Default, PartialEq, Eq)]
struct CurBrowserState {
    catalog: Option<Arc<Catalog>>,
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

    fn replace(&self, catalog: Catalog) {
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

    fn contains(&self, catalog: &Arc<Catalog>) -> bool {
        self.state.with(|state| {
            state
                .catalog
                .as_ref()
                .is_some_and(|current| Arc::ptr_eq(current, catalog))
        })
    }

    fn package(&self, catalog: &Arc<Catalog>, id: &str) -> Option<CurPackageState> {
        if !self.contains(catalog) {
            return None;
        }
        self.state.with(|state| state.details.get(id).cloned())
    }

    fn start(&self, catalog: &Arc<Catalog>, id: &str) -> bool {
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

    fn finish(&self, catalog: &Arc<Catalog>, id: String, result: CurPackageState) {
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

    pub fn cur_package(&self, catalog: &Arc<Catalog>, id: &str) -> Option<CurPackageState> {
        self.cur_browser.package(catalog, id)
    }

    pub fn load_cur_package(&self, catalog: Arc<Catalog>, id: String) {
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
                Ok(Ok(index)) => CurPackageState::Ready(Arc::new(index)),
                Ok(Err(error)) => CurPackageState::Failed(error.to_string()),
                Err(error) => CurPackageState::Failed(error.to_string()),
            };
            ui.cur_browser.finish(&catalog, id, state);
        });
    }

    pub fn preview_cur(&self, catalog: Arc<Catalog>, id: String, version: String) {
        self.preview_cur_impl(catalog, id, version, true);
    }

    pub(super) fn preview_cur_bridge(&self, catalog: Arc<Catalog>, version: String) {
        self.preview_cur_impl(catalog, BRIDGE_ID.into(), version, false);
    }

    fn preview_cur_impl(
        &self,
        catalog: Arc<Catalog>,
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
        cancel.store(false, std::sync::atomic::Ordering::Relaxed);
        self.remote_busy.set(Some(RemoteWork::JointApply));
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

    fn catalog(revision: char) -> Catalog {
        let revision = revision.to_string().repeat(40);
        let document = format!(r#"{{"schema_version":2,"revision":"{revision}","packages":[]}}"#);
        Catalog::parse(document.as_bytes()).unwrap()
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

//! App-owned package drafts. Only the worker that built a preview may publish it.

use super::Ui;
use super::profiles::ProfilesBusy;
use cuprum_core::hub::{CupkgItem, CupkgPlan, Hub, HubError};
use nsh_core::file_dialog::{FileFilter, OpenDialog, SaveDialog};
use nsh_core::prelude::*;
use std::path::{Path, PathBuf};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

#[derive(Clone, PartialEq)]
pub(crate) enum CupkgSource {
    Import,
    Export(String),
    Index,
    Meta(String),
}

#[derive(Clone, Copy)]
pub(crate) struct CupkgUi {
    pub source: Signal<Option<(CupkgSource, PathBuf)>>,
    pub name: Signal<String>,
    pub versions: Signal<Vec<String>>,
    pub plan: Signal<Option<Arc<CupkgPlan>>>,
    pub error: Signal<String>,
    pub page: Signal<usize>,
    pub cancel: Signal<Option<Arc<AtomicBool>>>,
    pub cancelling: Signal<bool>,
}

impl CupkgUi {
    pub(super) fn new() -> Self {
        Self {
            source: signal(None),
            name: signal(String::new()),
            versions: signal(Vec::new()),
            plan: signal_with(None, SignalEquals::Never),
            error: signal(String::new()),
            page: signal(0),
            cancel: signal_with(None, SignalEquals::Never),
            cancelling: signal(false),
        }
    }

    pub fn request_cancel(self) {
        if let Some(flag) = self.cancel.get() {
            flag.store(true, Ordering::Relaxed);
            self.cancelling.set(true);
        }
    }

    pub fn reset(self) {
        self.source.set(None);
        self.versions.set(Vec::new());
        self.rename("");
    }

    pub fn rename(self, name: &str) {
        self.name.set(name.to_owned());
        self.error.set(String::new());
        self.page.set(0);
        self.plan.set(None);
    }

    fn current(self, shown: &Arc<CupkgPlan>) -> bool {
        self.plan
            .with(|plan| plan.as_ref().is_some_and(|plan| Arc::ptr_eq(plan, shown)))
    }
}

enum Preview {
    Versions(Vec<String>),
    Pack(Arc<CupkgPlan>),
    Changed,
}

fn pack_error(error: HubError, export: bool) -> String {
    match error {
        HubError::CupkgReleaseUnavailable(release) if export => {
            t!("cupkg.refresh_catalogue", release = release)
        }
        HubError::CupkgReleaseUnavailable(release) => {
            t!("cupkg.unavailable", release = release)
        }
        HubError::CupkgDependencyMismatch {
            release,
            missing,
            extra,
        } => {
            let mut details = Vec::new();
            if !missing.is_empty() {
                details.push(t!(
                    "cupkg.missing_dependencies",
                    dependencies = missing.join(", ")
                ));
            }
            if !extra.is_empty() {
                details.push(t!(
                    "cupkg.extra_dependencies",
                    dependencies = extra.join(", ")
                ));
            }
            let key = if export {
                "cupkg.profile_mismatch"
            } else {
                "cupkg.pack_mismatch"
            };
            format!("{}\n{}", t!(key, release = release), details.join("\n"))
        }
        HubError::Profile(cuprum_core::profiles::ProfileError::PlanChanged) => t!("cupkg.changed"),
        HubError::Plan(reason) | HubError::Apply(reason) | HubError::Install(reason) => {
            t!("cupkg.failed", error = reason)
        }
        other => t!("cupkg.failed", error = other),
    }
}

fn toggle_embed(items: &[CupkgItem], index: usize) -> Option<Vec<usize>> {
    if items.get(index)?.source != "local" {
        return None;
    }
    let mut embed = Vec::new();
    for (i, item) in items.iter().enumerate() {
        if item.source == "local" && item.embedded != (i == index) {
            embed.push(i);
        }
    }
    Some(embed)
}

fn preview(
    hub: &Hub,
    source: CupkgSource,
    path: &Path,
    name: &str,
    change: Option<(Arc<CupkgPlan>, usize)>,
) -> Result<Preview, HubError> {
    let plan = match source {
        CupkgSource::Index => return hub.cupkg_meta_versions(path).map(Preview::Versions),
        CupkgSource::Meta(key) => hub.plan_cupkg_meta(path, &key, name)?,
        CupkgSource::Import => hub.plan_cupkg_import(path, name)?,
        CupkgSource::Export(profile) => {
            let mut languages = vec![];
            let embed = match &change {
                Some((old, index)) if old.blockers.is_empty() => {
                    let count = old.items.len();
                    languages = old
                        .translations()
                        .iter()
                        .enumerate()
                        .filter(|(i, item)| item.included != (*index == count + i))
                        .map(|(_, item)| item.sha256.clone())
                        .collect();
                    if *index < count {
                        let Some(indices) = toggle_embed(&old.items, *index) else {
                            return Ok(Preview::Changed);
                        };
                        indices
                    } else if *index < count + old.translations().len() {
                        old.items
                            .iter()
                            .enumerate()
                            .filter(|(_, x)| x.embedded)
                            .map(|(i, _)| i)
                            .collect()
                    } else {
                        return Ok(Preview::Changed);
                    }
                }
                Some(_) => return Ok(Preview::Changed),
                None => Vec::new(),
            };
            let plan = hub.plan_cupkg_with_translations(&profile, path, &embed, &languages)?;
            // An index is only authorized for the identity shown at that index.
            if let Some((old, _)) = change
                && plan.blockers.is_empty()
            {
                for i in &embed {
                    let Some(item) = plan.items.get(*i) else {
                        return Ok(Preview::Changed);
                    };
                    if !item.embedded
                        || item.source != "local"
                        || item.label != old.items[*i].label
                        || item.version != old.items[*i].version
                    {
                        return Ok(Preview::Changed);
                    }
                }
            }
            plan
        }
    };
    Ok(Preview::Pack(Arc::new(plan)))
}

impl Ui {
    fn cupkg_ready(&self) -> bool {
        if self.settings.with(|s| s.game_path.trim().is_empty()) {
            self.notice.set(t!("profiles.error_no_game"));
        } else if self.pending_install.with(Option::is_some) {
            self.notice.set(t!("notice.pending_first"));
        } else if !self.can_import_local() {
            self.notice.set(t!("notice.busy"));
        } else {
            return true;
        }
        false
    }

    pub(crate) fn pick_cupkg(&self, source: CupkgSource) {
        if !self.cupkg_ready() {
            return;
        }
        let ui = self.clone();
        self.profiles.busy.set(ProfilesBusy::Plan);
        match &source {
            CupkgSource::Export(name) => {
                let picked = pick_save_path(
                    SaveDialog::new()
                        .file_name(format!("{name}.cupkg"))
                        .filter(FileFilter::new("Cuprum", ["cupkg"]))
                        .title(t!("cupkg.export")),
                );
                self.spawn_worker(async move {
                    let result = picked.await.map(|choice| {
                        choice.map(|mut path| {
                            if path.extension().is_none() {
                                path.set_extension("cupkg");
                            }
                            path
                        })
                    });
                    ui.cupkg_picked(source, result);
                });
            }
            _ => {
                let (title, extension) = if source == CupkgSource::Index {
                    (t!("cupkg.index"), "json")
                } else {
                    (t!("cupkg.import"), "cupkg")
                };
                let picked = pick_paths(
                    OpenDialog::files()
                        .filter(FileFilter::new(title.clone(), [extension]))
                        .title(title),
                );
                self.spawn_worker(async move {
                    let result = picked.await.map(|choice| choice?.into_iter().next());
                    ui.cupkg_picked(source, result);
                });
            }
        }
    }

    fn cupkg_picked(&self, source: CupkgSource, result: Result<Option<PathBuf>, String>) {
        self.profiles.busy.set(ProfilesBusy::None);
        match result {
            Ok(Some(path)) => {
                let draft = self.profiles.cupkg;
                draft.reset();
                draft.source.set(Some((source, path)));
                self.preview_cupkg(None);
            }
            Ok(None) => {}
            Err(error) => self.notice.set(t!("cupkg.failed", error = error)),
        }
    }

    pub(crate) fn choose_cupkg_version(&self, key: &str) {
        let draft = self.profiles.cupkg;
        let Some((CupkgSource::Index, path)) = draft.source.get() else {
            return;
        };
        if self.profiles.is_busy() || !draft.versions.with(|v| v.iter().any(|k| k == key)) {
            return;
        }
        draft
            .source
            .set(Some((CupkgSource::Meta(key.to_owned()), path)));
        draft.page.set(0);
        self.preview_cupkg(None);
    }

    pub(crate) fn preview_cupkg(&self, change: Option<(Arc<CupkgPlan>, usize)>) {
        let draft = self.profiles.cupkg;
        let Some((source, path)) = draft.source.get() else {
            return;
        };
        if !self.cupkg_ready() || change.as_ref().is_some_and(|(old, _)| !draft.current(old)) {
            return;
        }
        self.profiles.busy.set(ProfilesBusy::Plan);
        draft.plan.set(None);
        draft.error.set(String::new());
        let name = draft.name.get().trim().to_owned();
        let export = matches!(source, CupkgSource::Export(_));
        let hub = self.hub.clone();
        let ui = self.clone();
        self.spawn_worker(async move {
            let result = blocking(move || {
                let hub = hub.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
                preview(&hub, source, &path, &name, change)
            })
            .await;
            match result {
                Ok(Ok(Preview::Versions(keys))) => draft.versions.set(keys),
                Ok(Ok(Preview::Pack(plan))) => draft.plan.set(Some(plan)),
                Ok(Ok(Preview::Changed)) => draft.error.set(t!("cupkg.changed")),
                Ok(Err(error)) => draft.error.set(pack_error(error, export)),
                Err(error) => draft.error.set(t!("cupkg.failed", error = error)),
            }
            ui.profiles.busy.set(ProfilesBusy::None);
        });
    }

    pub(crate) fn cupkg_applying(&self) -> bool {
        self.profiles.busy.get() == ProfilesBusy::Apply
    }

    pub(crate) fn confirm_cupkg(&self, shown: Arc<CupkgPlan>) {
        let draft = self.profiles.cupkg;
        let Some((source, _)) = draft.source.get() else {
            return;
        };
        if !shown.blockers.is_empty() || !draft.current(&shown) || !self.cupkg_ready() {
            return;
        }
        self.profiles.busy.set(ProfilesBusy::Apply);
        draft.plan.set(None);
        let export = matches!(source, CupkgSource::Export(_));
        let cancel = (!shown.hosts.is_empty()).then(|| Arc::new(AtomicBool::new(false)));
        draft.cancelling.set(false);
        draft.cancel.set(cancel.clone());
        let name = shown.name.clone();
        let attached = (!export && !shown.translations().is_empty()).then(|| shown.clone());
        let hub = self.hub.clone();
        let ui = self.clone();
        self.spawn_worker(async move {
            let result = blocking(move || {
                let hub = hub.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
                hub.apply_cupkg_controlled(&shown, cancel.as_deref())?;
                Ok::<_, HubError>((!export).then(|| (hub.scan_mods(), hub.metadata().to_vec())))
            })
            .await;
            draft.cancel.set(None);
            draft.cancelling.set(false);
            ui.profiles.busy.set(ProfilesBusy::None);
            match result {
                Ok(Err(HubError::Cancelled)) => {
                    draft.reset();
                    ui.notice.set(t!("cupkg.cancelled"));
                }
                Ok(Ok(scan)) => {
                    draft.reset();
                    if let Some((result, metadata)) = scan {
                        match result {
                            Ok(mods) => {
                                ui.apply_scanned_mods(mods, &metadata);
                                ui.notice.set(t!("cupkg.imported", name = name));
                            }
                            Err(error) => ui.notice.set(t!("notice.scan_failed", error = error)),
                        }
                    } else {
                        ui.notice.set(t!("cupkg.exported", name = name));
                    }
                    if let Some(pack) = attached {
                        ui.languages.plan.set(None);
                        ui.languages.pack.set(Some(pack));
                        ui.page.set(crate::shell::nav::LANGUAGES);
                    }
                    ui.profiles_refresh();
                }
                Ok(Err(error)) => draft.error.set(pack_error(error, export)),
                Err(error) => draft.error.set(t!("cupkg.failed", error = error)),
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nsh_core::element::reactive::{Runtime, create_root};

    fn item(source: &str, embedded: bool) -> CupkgItem {
        CupkgItem {
            source: source.into(),
            version: "1".into(),
            enabled: true,
            automatic: false,
            embedded,
            label: "Example".into(),
        }
    }

    #[test]
    fn authorization_is_local_only_and_uses_full_manifest_indices() {
        let items = [
            item("cur", false),
            item("local", true),
            item("local", false),
        ];
        assert_eq!(toggle_embed(&items, 0), None);
        assert_eq!(toggle_embed(&items, 1), Some(vec![]));
        assert_eq!(toggle_embed(&items, 2), Some(vec![1, 2]));
        assert_eq!(toggle_embed(&items, 3), None);
    }

    #[test]
    fn cancel_clears_draft_and_previous_index_choices() {
        let runtime = Runtime::default();
        let _entered = runtime.enter();
        let (_owner, draft) = create_root(CupkgUi::new);
        draft
            .source
            .set(Some((CupkgSource::Index, "index.json".into())));
        draft.versions.set(vec!["Example@1".into()]);
        draft.name.set("Other".into());
        draft.page.set(2);
        draft.error.set("old error".into());
        draft.reset();
        assert!(draft.source.get().is_none());
        assert!(draft.name.get().is_empty());
        assert!(draft.versions.get().is_empty());
        assert!(draft.error.get().is_empty());
        assert_eq!(draft.page.get(), 0);
    }
}

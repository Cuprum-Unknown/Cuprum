//! CUR v3 community packages workbench: multi-source master-detail browser.

mod detail;
mod help;
mod list;
mod toolbar;

use std::cmp::Ordering;
use std::collections::BTreeMap;
use std::sync::Arc;

use cuprum_core::cur::{CurSourceConfig, PackageKind, RepoCatalog, RepoSummary};
use nsh_core::prelude::*;

use crate::app_state::{CATALOGUE_PAGE_SIZE, CurInstalled, CurSourceKey, Ui, catalogue_page_count};
use crate::components::scaled;
use crate::pages::mod_browser::{compact_browser, layout};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum InstallFilter {
    All,
    Installed,
    Updates,
    NotInstalled,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum KindFilter {
    All,
    Mod,
    Patch,
    Fork,
    Assets,
    Localization,
    Metapack,
}

impl KindFilter {
    pub(super) fn package_kind(self) -> Option<PackageKind> {
        match self {
            Self::All => None,
            Self::Mod => Some(PackageKind::Mod),
            Self::Patch => Some(PackageKind::Patch),
            Self::Fork => Some(PackageKind::Fork),
            Self::Assets => Some(PackageKind::Assets),
            Self::Localization => Some(PackageKind::Localization),
            Self::Metapack => Some(PackageKind::Metapack),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum CurSort {
    Name,
    Kind,
    UpdatesFirst,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum CurViewMode {
    Cards,
    List,
}

#[derive(Clone, Copy)]
pub(super) struct CurPageState {
    pub selected_source: Signal<CurSourceKey>,
    pub active_config: Memo<Option<CurSourceConfig>>,
    pub query: Signal<String>,
    pub status_filter: Signal<InstallFilter>,
    pub kind_filter: Signal<KindFilter>,
    pub sort: Signal<CurSort>,
    pub view_mode: Signal<CurViewMode>,
    pub requested_page: Signal<usize>,
    pub scroll_offset: Signal<f32>,
    pub help_open: Signal<bool>,
    pub selection: layout::DetailSelection,
    pub compact: Memo<bool>,
    pub wide: Memo<bool>,
    pub catalog: Memo<Option<Arc<RepoCatalog>>>,
    pub total: Memo<usize>,
    pub page: Memo<usize>,
    pub page_rows: Memo<Vec<(Arc<RepoCatalog>, RepoSummary)>>,
}

impl CurPageState {
    fn new(ui: &Ui, extent: Signal<(f32, f32)>) -> Self {
        let z = ui.zoom;
        let compact = computed(move || {
            let (w, h) = extent.get();
            compact_browser(w, h, z.get())
        });
        let wide = computed(move || !compact.get() && extent.get().0 >= 760.0 * f32::from(z.get()));
        let selected_source = signal(CurSourceKey::Official);
        let settings = ui.settings;
        let active_config = computed(move || match selected_source.get() {
            CurSourceKey::Official => None,
            CurSourceKey::Repo(id) => settings
                .get()
                .cur_sources
                .into_iter()
                .find(|source| source.enabled && source.id == id),
        });
        let browser = ui.cur_browser;
        let catalog = computed(move || {
            let key = match selected_source.get() {
                CurSourceKey::Official => CurSourceKey::Official,
                CurSourceKey::Repo(id) => {
                    if active_config.with(|cfg| cfg.as_ref().is_some_and(|c| c.id == id)) {
                        CurSourceKey::Repo(id)
                    } else {
                        CurSourceKey::Official
                    }
                }
            };
            browser.catalog(&key)
        });
        let query = signal(String::new());
        let status_filter = signal(InstallFilter::All);
        let kind_filter = signal(KindFilter::All);
        let sort = signal(CurSort::Name);
        let installed = ui.cur_installed;
        let filtered = computed(move || {
            let snapshot = catalog.get()?;
            let q = query.get().trim().to_lowercase();
            let status = status_filter.get();
            let kind = kind_filter.get().package_kind();
            let sort_by = sort.get();
            let installed_map = installed.get();
            let mut indices: Vec<usize> = snapshot
                .packages()
                .iter()
                .enumerate()
                .filter_map(|(index, summary)| {
                    matches_package(summary, &q, kind, status, &installed_map).then_some(index)
                })
                .collect();
            sort_indices(snapshot.packages(), &mut indices, sort_by, &installed_map);
            Some((snapshot, indices))
        });
        let requested_page = signal(0usize);
        let total = computed(move || {
            filtered.with(|value| value.as_ref().map_or(0, |(_, rows)| rows.len()))
        });
        let page = computed(move || {
            requested_page
                .get()
                .min(catalogue_page_count(total.get()) - 1)
        });
        let page_rows = computed(move || {
            let start = page.get() * CATALOGUE_PAGE_SIZE;
            filtered.with(|value| {
                let Some((snapshot, indices)) = value else {
                    return Vec::new();
                };
                indices
                    .iter()
                    .skip(start)
                    .take(CATALOGUE_PAGE_SIZE)
                    .map(|&index| (snapshot.clone(), snapshot.packages()[index].clone()))
                    .collect()
            })
        });
        let selection = layout::DetailSelection::new();
        effect(move || {
            selection.focus.set_order(
                page_rows.with(|rows| rows.iter().map(|(_, summary)| summary.id.clone()).collect()),
                false,
            )
        });
        Self {
            selected_source,
            active_config,
            query,
            status_filter,
            kind_filter,
            sort,
            view_mode: signal(CurViewMode::Cards),
            requested_page,
            scroll_offset: signal(0.0),
            help_open: signal(false),
            selection,
            compact,
            wide,
            catalog,
            total,
            page,
            page_rows,
        }
    }

    pub(super) fn active_key(self) -> CurSourceKey {
        match self.selected_source.get() {
            CurSourceKey::Official => CurSourceKey::Official,
            CurSourceKey::Repo(id) => {
                if self
                    .active_config
                    .with(|cfg| cfg.as_ref().is_some_and(|c| c.id == id))
                {
                    CurSourceKey::Repo(id)
                } else {
                    CurSourceKey::Official
                }
            }
        }
    }

    pub(super) fn reset_scroll(self) {
        self.scroll_offset.set(0.0);
        self.restore_scroll();
    }

    pub(super) fn restore_scroll(self) {
        self.selection.focus.scroll.scroll_to(
            point(px(0.0), px(self.scroll_offset.get_untracked())),
            false,
        );
    }

    pub(super) fn search(self, value: &str) {
        if value != self.query.get_untracked() {
            self.query.set(value.to_owned());
            self.requested_page.set(0);
            self.reset_scroll();
        }
    }

    pub(super) fn select_source(self, key: CurSourceKey) {
        if self.selected_source.get_untracked() != key {
            self.selected_source.set(key);
            self.selection.clear();
            self.requested_page.set(0);
            self.reset_scroll();
        }
    }

    pub(super) fn set_status(self, filter: InstallFilter) {
        if self.status_filter.get_untracked() != filter {
            self.status_filter.set(filter);
            self.requested_page.set(0);
            self.reset_scroll();
        }
    }

    pub(super) fn set_kind(self, kind: KindFilter) {
        if self.kind_filter.get_untracked() != kind {
            self.kind_filter.set(kind);
            self.requested_page.set(0);
            self.reset_scroll();
        }
    }

    pub(super) fn set_sort(self, next: CurSort) {
        if self.sort.get_untracked() != next {
            self.sort.set(next);
            self.requested_page.set(0);
            self.reset_scroll();
        }
    }

    pub(super) fn set_view_mode(self, next: CurViewMode) {
        if self.view_mode.get_untracked() != next {
            self.view_mode.set(next);
            self.selection.clear();
            self.reset_scroll();
        }
    }

    pub(super) fn go_to(self, page: usize) {
        self.selection.clear();
        self.requested_page.set(page);
        self.reset_scroll();
    }

    pub(super) fn has_filters(self) -> bool {
        self.query.with(|q| !q.trim().is_empty())
            || self.status_filter.get() != InstallFilter::All
            || self.kind_filter.get() != KindFilter::All
    }

    pub(super) fn clear_filters(self) {
        self.query.set(String::new());
        self.status_filter.set(InstallFilter::All);
        self.kind_filter.set(KindFilter::All);
        self.requested_page.set(0);
        self.reset_scroll();
    }
}

pub fn cur(ui: &Ui) -> impl IntoElement {
    let z = ui.zoom;
    let extent = signal((0.0_f32, 0.0_f32));
    let state = CurPageState::new(ui, extent);

    // Fallback to official source if a selected custom source is disabled or removed in Settings.
    let settings = ui.settings;
    effect(move || {
        if let CurSourceKey::Repo(id) = state.selected_source.get() {
            let exists = settings
                .get()
                .cur_sources
                .iter()
                .any(|source| source.enabled && source.id == id);
            if !exists {
                state.select_source(CurSourceKey::Official);
            }
        }
    });

    // Fetch active source catalog on first visit or when switching to an unloaded source.
    let load_ui = ui.clone();
    effect(move || {
        let key = state.active_key();
        let cfg = state.active_config.get();
        untracked(|| {
            if load_ui.cur_browser.catalog(&key).is_none()
                && !load_ui.cur_browser.refreshing(&key)
                && load_ui.cur_browser.error(&key).is_none()
            {
                load_ui.refresh_cur_source(cfg);
            }
        });
    });

    // Load package shard automatically whenever a package detail is opened.
    let shard_ui = ui.clone();
    effect(move || {
        let Some(id) = state.selection.current() else {
            return;
        };
        let Some(catalog) = state.catalog.get() else {
            return;
        };
        let key = state.active_key();
        let cfg = state.active_config.get();
        untracked(|| {
            if catalog.summary(&id).is_some()
                && shard_ui.cur_browser.package(&key, &catalog, &id).is_none()
            {
                shard_ui.load_cur_source_package(cfg, catalog, id);
            }
        });
    });

    let selected_summary = computed(move || {
        let id = state.selection.current()?;
        let catalog = state.catalog.get()?;
        let summary = catalog.summary(&id)?.clone();
        Some((catalog, summary))
    });

    let header_ui = ui.clone();
    let help_ui = ui.clone();
    let list_ui = ui.clone();
    let detail_ui = ui.clone();

    view()
        .flex_col()
        .flex_1()
        .min_h(px(0.0))
        .min_w(px(0.0))
        .on_layout(move |bounds: &Bounds<Points>| {
            extent.set((bounds.size.width.0, bounds.size.height.0))
        })
        .p(scaled(&z, 12.0))
        .gap(scaled(&z, 8.0))
        .child(when(
            move || {
                !state.compact.get() && (state.wide.get() || state.selection.current().is_none())
            },
            move || toolbar::header(&header_ui, state),
        ))
        .child(when(
            move || !state.compact.get() && state.help_open.get(),
            move || help::section(&help_ui, state.help_open),
        ))
        .child(layout::split_view(
            z,
            state.wide,
            state.selection,
            move || selected_summary.with(Option::is_some),
            move || list::pane(&list_ui, state),
            move || detail::pane(&detail_ui, state, selected_summary),
        ))
}

pub(super) fn kind_label(kind: PackageKind) -> String {
    match kind {
        PackageKind::Mod => t!("cur.kind_mod"),
        PackageKind::Patch => t!("cur.kind_patch"),
        PackageKind::Fork => t!("cur.kind_fork"),
        PackageKind::Assets => t!("cur.kind_assets"),
        PackageKind::Localization => t!("cur.kind_localization"),
        PackageKind::Metapack => t!("cur.kind_metapack"),
    }
}

fn kind_rank(kind: PackageKind) -> u8 {
    match kind {
        PackageKind::Mod => 0,
        PackageKind::Patch => 1,
        PackageKind::Fork => 2,
        PackageKind::Assets => 3,
        PackageKind::Localization => 4,
        PackageKind::Metapack => 5,
    }
}

fn matches_package(
    summary: &RepoSummary,
    query: &str,
    kind: Option<PackageKind>,
    status: InstallFilter,
    installed: &BTreeMap<String, CurInstalled>,
) -> bool {
    if kind.is_some_and(|wanted| summary.kind != wanted) {
        return false;
    }
    let entry = installed.get(&summary.id);
    let status_ok = match status {
        InstallFilter::All => true,
        InstallFilter::Installed => entry.is_some(),
        InstallFilter::NotInstalled => entry.is_none(),
        InstallFilter::Updates => {
            entry.is_some_and(|item| item.has_update(summary.latest_version.as_deref()))
        }
    };
    if !status_ok {
        return false;
    }
    query.is_empty()
        || summary.id.to_lowercase().contains(query)
        || summary.name.to_lowercase().contains(query)
        || summary
            .summary
            .as_deref()
            .is_some_and(|text| text.to_lowercase().contains(query))
        || summary
            .tags
            .iter()
            .any(|tag| tag.to_lowercase().contains(query))
}

fn sort_indices(
    packages: &[RepoSummary],
    indices: &mut [usize],
    sort: CurSort,
    installed: &BTreeMap<String, CurInstalled>,
) {
    indices.sort_by(|&a, &b| {
        let left = &packages[a];
        let right = &packages[b];
        let primary = match sort {
            CurSort::Name => Ordering::Equal,
            CurSort::Kind => kind_rank(left.kind).cmp(&kind_rank(right.kind)),
            CurSort::UpdatesFirst => {
                let rank = |summary: &RepoSummary| match installed.get(&summary.id) {
                    Some(entry) if entry.has_update(summary.latest_version.as_deref()) => 0u8,
                    Some(_) => 1u8,
                    None => 2u8,
                };
                rank(left).cmp(&rank(right))
            }
        };
        primary
            .then_with(|| left.name.to_lowercase().cmp(&right.name.to_lowercase()))
            .then_with(|| left.id.cmp(&right.id))
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn summary(id: &str, name: &str, kind: PackageKind, latest: Option<&str>) -> RepoSummary {
        RepoSummary {
            id: id.into(),
            name: name.into(),
            kind,
            latest_version: latest.map(str::to_owned),
            summary: Some("Example package".into()),
            tags: vec!["utility".into(), "mp".into()],
            sha256: "a".repeat(64),
        }
    }

    #[test]
    fn filters_by_kind_status_and_tags() {
        let mut installed = BTreeMap::new();
        installed.insert(
            "cur:alice/alpha".into(),
            CurInstalled {
                version: "1.0.0".into(),
                enabled: true,
            },
        );
        let alpha = summary("cur:alice/alpha", "Alpha", PackageKind::Mod, Some("1.1.0"));
        let beta = summary("cur:bob/beta", "Beta", PackageKind::Assets, Some("2.0.0"));

        assert!(matches_package(
            &alpha,
            "utility",
            Some(PackageKind::Mod),
            InstallFilter::Updates,
            &installed
        ));
        assert!(!matches_package(
            &alpha,
            "",
            Some(PackageKind::Assets),
            InstallFilter::All,
            &installed
        ));
        assert!(matches_package(
            &beta,
            "mp",
            None,
            InstallFilter::NotInstalled,
            &installed
        ));
        assert!(!matches_package(
            &beta,
            "",
            None,
            InstallFilter::Installed,
            &installed
        ));
    }

    #[test]
    fn sorts_updates_first_then_installed_then_alphabetical() {
        let packages = vec![
            summary("cur:z/zeta", "Zeta", PackageKind::Mod, Some("1.0.0")),
            summary("cur:a/alpha", "Alpha", PackageKind::Assets, Some("1.2.0")),
            summary("cur:m/mid", "Mid", PackageKind::Patch, Some("1.0.0")),
        ];
        let mut installed = BTreeMap::new();
        installed.insert(
            "cur:a/alpha".into(),
            CurInstalled {
                version: "1.0.0".into(),
                enabled: true,
            },
        );
        installed.insert(
            "cur:m/mid".into(),
            CurInstalled {
                version: "1.0.0".into(),
                enabled: true,
            },
        );
        let mut order = vec![0, 1, 2];
        sort_indices(&packages, &mut order, CurSort::UpdatesFirst, &installed);
        assert_eq!(order, vec![1, 2, 0]);

        sort_indices(&packages, &mut order, CurSort::Kind, &installed);
        assert_eq!(order, vec![0, 2, 1]);
    }
}

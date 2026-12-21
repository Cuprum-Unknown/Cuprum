//! Installed list filters, selection toolbar and collapsible profile monitor.
use super::*;
use crate::components::{action_menu, action_menu_item, meter, text_input};
use nsh_base::MenuEvent;

const STATE: [&str; 5] = [
    "local.any_state",
    "local.enabled",
    "status.disabled",
    "status.update_available",
    "local.issues",
];
const SOURCE: [&str; 6] = [
    "local.any_source",
    "local.src_cur",
    "local.src_ts",
    "local.src_nexus",
    "local.src_disk",
    "local.src_legacy",
];

pub(super) fn source(row: &LocalModRow) -> &'static str {
    let target = row.target.as_ref();
    if row.legacy_github {
        SOURCE[5]
    } else if target.is_some_and(|t| t.is_cur()) {
        SOURCE[1]
    } else if row.item.thunderstore_package.is_some() {
        SOURCE[2]
    } else if target
        .and_then(|t| t.source())
        .is_some_and(|s| s == "local" || s.starts_with("legacy:"))
    {
        SOURCE[4]
    } else if row.item.metadata_id.is_some() {
        SOURCE[3]
    } else {
        SOURCE[4]
    }
}

#[derive(Clone, Copy)]
pub(super) struct Filters {
    query: Signal<String>,
    state: Signal<usize>,
    origin: Signal<usize>,
}
impl Filters {
    pub fn new() -> Self {
        Self {
            query: signal(String::new()),
            state: signal(0),
            origin: signal(0),
        }
    }
    fn active(self) -> bool {
        self.state.get() != 0 || self.origin.get() != 0 || self.query.with(|s| !s.trim().is_empty())
    }
    pub fn apply(self, mut rows: Vec<LocalModRow>) -> Vec<LocalModRow> {
        let query = self.query.get().trim().to_lowercase();
        let status = self.state.get();
        let origin = self.origin.get();
        rows.retain(|row| {
            let item = &row.item;
            let matches = match status {
                1 => !item.disabled,
                2 => item.disabled,
                3 => row.can_update(),
                4 => !item.missing_dependencies.is_empty() || !item.incompatible_with.is_empty(),
                _ => true,
            };
            matches
                && (origin == 0 || source(row) == SOURCE[origin])
                && (query.is_empty()
                    || [
                        Some(item.name.as_str()),
                        item.guid.as_deref(),
                        item.author.as_deref(),
                        row.target.as_ref().map(|t| t.name()),
                    ]
                    .into_iter()
                    .flatten()
                    .any(|s| s.to_lowercase().contains(&query)))
        });
        rows
    }
}

fn filter(
    z: &Signal<u8>,
    id: &'static str,
    items: &'static [&'static str],
    index: Signal<usize>,
) -> impl IntoElement + use<> {
    let keys = Keyboard::get();
    cleanup(move || keys.menu_open(id, false));
    let mut menu = action_menu(z, move || format!("{} ▾", t!(items[index.get()]))).on_open_change(
        move |event: &MenuEvent| {
            if let MenuEvent::OpenChange(open, _) = event {
                keys.menu_open(id, *open)
            }
        },
    );
    for (i, &key) in items.iter().enumerate() {
        menu = menu.child(
            action_menu_item(z)
                .on_select(move || index.set(i))
                .child(pix(move || t!(key), 11., TEXT, z)),
        );
    }
    menu
}

pub(super) fn toolbar(
    ui: &Ui,
    filters: Filters,
    selection: Selection,
    visible: Memo<Vec<LocalModRow>>,
) -> View {
    let z = ui.zoom;
    let keys = Keyboard::get();
    let refresh = ui.clone();
    let bulk = ui.clone();
    let monitor = ui.local_monitor;
    view()
        .flex_col()
        .gap(scaled(&z, 4.))
        .pb(scaled(&z, 4.))
        .flex_shrink_0()
        .child(
            view()
                .flex_row()
                .flex_wrap()
                .items_center()
                .gap(scaled(&z, 5.))
                .element_ref(&keys.local.fallback)
                .focusable(true)
                .focus_visible(focus_ring(&z))
                .label(move || t!("nav.local_mods"))
                .child(pix(move || nav::title(nav::LOCAL), 14., TEXT, &z))
                .child(view().flex_1())
                .child(import_button(&z, ui))
                .child(when(
                    move || selection.keys.with(|keys| keys.is_empty()) && !filters.active(),
                    move || bulk_menu(&z, &bulk),
                ))
                .child(dynamic(move || {
                    let action = refresh.clone();
                    button(
                        &z,
                        move || t!("common.refresh"),
                        !refresh.mod_files_busy(),
                        move || action.refresh_mods(),
                    )
                }))
                .child(button(
                    &z,
                    move || {
                        t!(if monitor.get() {
                            "local.fold_monitor"
                        } else {
                            "local.monitor"
                        })
                    },
                    true,
                    move || monitor.update(|v| *v = !*v),
                )),
        )
        .child(
            view()
                .flex_row()
                .flex_wrap()
                .items_center()
                .gap(scaled(&z, 5.))
                .child(
                    text_input(&z)
                        .flex_1()
                        .min_w(scaled(&z, 104.))
                        .value(filters.query)
                        .placeholder(move || t!("local.search"))
                        .on_change(move |s: &str| filters.query.set(s.to_owned())),
                )
                .child(filter(&z, "local-state", &STATE, filters.state))
                .child(filter(&z, "local-source", &SOURCE, filters.origin)),
        )
        .child(selection.toolbar(ui, visible))
}

pub(super) fn monitor(ui: &Ui, rows: Memo<Vec<LocalModRow>>) -> View {
    let z = ui.zoom;
    let profiles = ui.profiles.rows;
    view()
        .flex_col()
        .gap(scaled(&z, 5.))
        .p(scaled(&z, 7.))
        .border(scaled(&z, 1.))
        .border_color(theme_color(BORDER))
        .bg(theme_color(ACCENT_SURFACE))
        .child(pix(
            move || {
                profiles.with(|rows| {
                    rows.iter()
                        .find(|p| p.active)
                        .map(|p| p.name.clone())
                        .unwrap_or_else(|| t!("wizard.profile.later"))
                })
            },
            12.,
            ACCENT,
            &z,
        ))
        .child(dynamic(move || {
            let (total, enabled, updates) = rows.with(|rows| {
                (
                    rows.len(),
                    rows.iter().filter(|r| !r.item.disabled).count(),
                    rows.iter().filter(|r| r.can_batch_update()).count(),
                )
            });
            let mut info = view().flex_col().gap(scaled(&z, 4.));
            for (key, n, color) in [
                ("local.enabled", enabled, ACCENT),
                ("local.updatable", updates, WARN),
            ] {
                info = info
                    .child(
                        view()
                            .flex_row()
                            .items_center()
                            .justify_between()
                            .flex_wrap()
                            .child(pix(move || t!(key), 10., TEXT, &z))
                            .child(pix(format!("{n} / {total}"), 11., color, &z)),
                    )
                    .child(meter(&z, n as f32 / total.max(1) as f32, color));
            }
            info
        }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use cuprum_core::mods::InstalledMod;

    fn row(path: &str, disabled: bool, store: bool) -> LocalModRow {
        LocalModRow {
            key: path.into(),
            loaded: false,
            managed: false,
            legacy_github: false,
            target: None,
            item: InstalledMod {
                name: "Example".into(),
                source_path: path.into(),
                author: Some("Aster".into()),
                guid: Some("example.hud".into()),
                disabled,
                status: if disabled {
                    ModStatus::Disabled
                } else {
                    ModStatus::OutOfDate
                },
                metadata_id: Some("100".into()),
                thunderstore_package: store.then(|| "Org-Package".to_owned()),
                thunderstore_deprecated: false,
                dll_paths: vec![],
                declared_dependencies: vec![],
                missing_dependencies: vec![],
                incompatible_with: vec![],
                modified_at: None,
                expected_modified_at: None,
                nexus_url: None,
                description: None,
                installed_version: None,
                assembly_version: None,
                bepinex_version: None,
                expected_version: None,
            },
        }
    }

    #[test]
    fn disabled_siblings_are_distinct_and_protected_rows_are_skipped() {
        let enabled = row("a.dll", false, false);
        let mut disabled = row("a.dll.disabled", true, false);
        disabled
            .item
            .dll_paths
            .push(disabled.item.source_path.clone());
        assert_ne!(enabled.focus_key(), disabled.focus_key());
        assert!(!disabled.selectable());
        let mut protected = enabled;
        protected.managed = true;
        assert!(!protected.selectable());
        assert!(!protected.can_batch_update());
    }

    #[test]
    fn loose_rows_remain_searchable_without_batch_actions() {
        let rows = [
            row("a", false, false),
            row("b", true, false),
            row("c", false, true),
        ];
        assert_eq!(
            rows.iter()
                .map(LocalModRow::focus_key)
                .collect::<std::collections::BTreeSet<_>>()
                .len(),
            3
        );
        assert_eq!(rows.iter().filter(|r| r.can_batch_update()).count(), 0);
        let runtime = nsh_core::element::reactive::Runtime::default();
        let _entered = runtime.enter();
        let (_owner, filters) = nsh_core::element::reactive::create_root(Filters::new);
        filters.query.set(" ASTER ".into());
        assert_eq!(filters.apply(rows.to_vec()).len(), 3);
        filters.origin.set(2);
        assert!(filters.apply(rows.to_vec()) == vec![rows[2].clone()]);
        filters.state.set(2);
        assert!(filters.apply(rows.to_vec()).is_empty());
        filters.origin.set(0);
        filters.query.set("EXAMPLE.HUD".into());
        assert!(filters.apply(rows.to_vec()) == vec![rows[1].clone()]);
    }
}

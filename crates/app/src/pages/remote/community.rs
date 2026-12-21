use crate::app_state::{CATALOGUE_PAGE_SIZE, CurPackageState, Ui, catalogue_page_count};
use crate::components::{button, choice_button, pix, scaled};
use crate::palette::{DANGER, TEXT, TEXT_MUTED};
use cuprum_core::cur::{Catalog, Category, Index, Release, Summary};
use cuprum_core::version::HubVersion;
use nsh_core::prelude::*;
use std::sync::Arc;

use super::help;

pub(super) fn catalogue(ui: &Ui) -> View {
    let z = ui.zoom;
    let load = ui.clone();
    effect(move || {
        untracked(|| {
            if load.cur_browser.catalog.with(Option::is_none) {
                load.refresh_cur();
            }
        });
    });
    let help_open = signal(false);
    let help_ui = ui.clone();
    let error = ui.cur_error;
    view()
        .flex_col()
        .gap(scaled(&z, 8.0))
        .child(catalogue_header(ui, help_open))
        .child(when(
            move || help_open.get(),
            move || help::section(&help_ui),
        ))
        .child(when(
            move || error.with(Option::is_some),
            move || {
                pix(
                    move || {
                        error.with(|error| {
                            t!(
                                "cur.refresh_failed",
                                error = error.as_deref().unwrap_or_default()
                            )
                        })
                    },
                    12.0,
                    DANGER,
                    &z,
                )
                .role(AccessibilityRole::Alert)
            },
        ))
        .child(packages(ui))
}

fn catalogue_header(ui: &Ui, help_open: Signal<bool>) -> View {
    let z = ui.zoom;
    let refresh = ui.clone();
    let busy = ui.cur_refreshing;
    view()
        .flex_row()
        .flex_wrap()
        .items_center()
        .justify_between()
        .gap(scaled(&z, 8.0))
        .child(pix(move || t!("cur.registry"), 12.0, TEXT, &z))
        .child(
            view()
                .flex_row()
                .flex_wrap()
                .items_center()
                .gap(scaled(&z, 8.0))
                .child(dynamic(move || {
                    let refresh = refresh.clone();
                    let refreshing = busy.get();
                    button(
                        &z,
                        move || {
                            if refreshing {
                                t!("cur.refreshing")
                            } else {
                                t!("cur.refresh")
                            }
                        },
                        !refreshing,
                        move || refresh.refresh_cur(),
                    )
                    .role(AccessibilityRole::Button)
                    .accessibility_state(AccessibilityState {
                        busy: refreshing,
                        disabled: refreshing,
                        ..AccessibilityState::default()
                    })
                }))
                .child(
                    choice_button(
                        &z,
                        move || t!("cur.help"),
                        move || help_open.get(),
                        move || help_open.update(|open| *open = !*open),
                    )
                    .role(AccessibilityRole::Button)
                    .accessibility_state(move || AccessibilityState {
                        expanded: Some(help_open.get()),
                        ..AccessibilityState::default()
                    }),
                ),
        )
}

fn packages(ui: &Ui) -> impl IntoElement {
    let catalog = ui.cur_browser.catalog;
    let query = ui.remote_query;
    let matches = computed(move || {
        let snapshot = catalog.get()?;
        let query = query.get().trim().to_lowercase();
        let matches = snapshot
            .packages()
            .iter()
            .enumerate()
            .filter_map(|(index, summary)| {
                (summary.id.contains(&query) || summary.name.to_lowercase().contains(&query))
                    .then_some(index)
            })
            .collect::<Vec<_>>();
        Some((snapshot, matches))
    });
    let requested = signal(0usize);
    effect(move || {
        query.with(|_| ());
        requested.set(0);
    });
    let total = move || matches.with(|matches| matches.as_ref().map_or(0, |(_, rows)| rows.len()));
    let page = computed(move || requested.get().min(catalogue_page_count(total()) - 1));
    let rows = computed(move || {
        let start = page.get() * CATALOGUE_PAGE_SIZE;
        matches.with(|matches| {
            let Some((snapshot, indices)) = matches else {
                return Vec::new();
            };
            indices
                .iter()
                .skip(start)
                .take(CATALOGUE_PAGE_SIZE)
                .map(|&index| (snapshot.clone(), snapshot.packages()[index].clone()))
                .collect::<Vec<_>>()
        })
    });
    let ui = ui.clone();
    let z = ui.zoom;
    view()
        .flex_col()
        .gap(scaled(&z, 8.0))
        .child(when(
            move || catalog.with(Option::is_some) && rows.with(Vec::is_empty),
            move || pix(move || t!("cur.empty"), 12.0, TEXT_MUTED, &z),
        ))
        .child(each(
            rows,
            |(snapshot, summary)| (Arc::as_ptr(snapshot) as usize, summary.id.clone()),
            move |row, _| {
                let (snapshot, summary) = row.get();
                package_row(&ui, snapshot, summary)
            },
        ))
        .child(when(
            move || total() > CATALOGUE_PAGE_SIZE,
            move || {
                super::pager(
                    &z,
                    move || page.get(),
                    total,
                    move |page| requested.set(page),
                )
            },
        ))
}

fn package_row(ui: &Ui, catalog: Arc<Catalog>, summary: Summary) -> View {
    let z = ui.zoom;
    let expanded = signal(false);
    let title = format!("{} · {}", summary.name, summary.id);
    let latest = summary.latest_version;
    let category = summary.category;
    let details_ui = ui.clone();
    let trigger_ui = ui.clone();
    let trigger_catalog = catalog.clone();
    let trigger_id = summary.id.clone();
    view()
        .flex_col()
        .gap(scaled(&z, 4.0))
        .child(
            view()
                .flex_row()
                .flex_wrap()
                .items_center()
                .gap(scaled(&z, 8.0))
                .child(
                    view()
                        .flex_1()
                        .flex_col()
                        .child(pix(move || title.clone(), 12.0, TEXT, &z))
                        .child(pix(
                            move || {
                                let kind = match category {
                                    Category::Mod => t!("cur.kind_mod"),
                                    Category::Patch => t!("cur.kind_patch"),
                                    Category::Fork => t!("cur.kind_fork"),
                                };
                                match &latest {
                                    Some(version) => format!("{kind} · {version}"),
                                    None => format!("{kind} · {}", t!("cur.package_empty")),
                                }
                            },
                            12.0,
                            TEXT_MUTED,
                            &z,
                        )),
                )
                .child(
                    choice_button(
                        &z,
                        move || t!("cur.package_details"),
                        move || expanded.get(),
                        move || {
                            if expanded.get() {
                                expanded.set(false);
                            } else {
                                if trigger_ui
                                    .cur_package(&trigger_catalog, &trigger_id)
                                    .is_none()
                                {
                                    trigger_ui.load_cur_package(
                                        trigger_catalog.clone(),
                                        trigger_id.clone(),
                                    );
                                }
                                expanded.set(true);
                            }
                        },
                    )
                    .role(AccessibilityRole::Button)
                    .accessibility_state(move || AccessibilityState {
                        expanded: Some(expanded.get()),
                        ..AccessibilityState::default()
                    }),
                ),
        )
        .child(when(
            move || expanded.get(),
            move || package_details(details_ui.clone(), catalog.clone(), summary.id.clone()),
        ))
}

fn package_details(ui: Ui, catalog: Arc<Catalog>, id: String) -> impl IntoElement {
    let z = ui.zoom;
    let status_ui = ui.clone();
    let status_catalog = catalog.clone();
    let status_id = id.clone();
    let state = computed(move || status_ui.cur_package(&status_catalog, &status_id));
    dynamic(move || {
        let details = view().flex_col().gap(scaled(&z, 8.0));
        match state.get() {
            Some(CurPackageState::Ready(index)) => render_versions(&ui, catalog.clone(), &index),
            Some(CurPackageState::Failed(error)) => {
                let retry = ui.clone();
                let snapshot = catalog.clone();
                let id = id.clone();
                details
                    .child(
                        pix(
                            move || t!("cur.package_failed", error = error),
                            12.0,
                            DANGER,
                            &z,
                        )
                        .role(AccessibilityRole::Alert),
                    )
                    .child(view().items_start().child(button(
                        &z,
                        move || t!("cur.package_retry"),
                        true,
                        move || retry.load_cur_package(snapshot.clone(), id.clone()),
                    )))
            }
            Some(CurPackageState::Loading) => details.child(
                pix(move || t!("cur.package_loading"), 12.0, TEXT_MUTED, &z).accessibility_state(
                    AccessibilityState {
                        busy: true,
                        ..AccessibilityState::default()
                    },
                ),
            ),
            None => details,
        }
    })
}

fn render_versions(ui: &Ui, catalog: Arc<Catalog>, index: &Index) -> View {
    let z = ui.zoom;
    let mut list = view().flex_col().gap(scaled(&z, 8.0));
    let mut releases: Vec<_> = index.available().collect();
    releases.sort_by_cached_key(|release| {
        std::cmp::Reverse(HubVersion::parse(&release.package.version))
    });
    if releases.is_empty() {
        return list.child(pix(move || t!("cur.package_empty"), 12.0, TEXT_MUTED, &z));
    }
    for release in releases {
        list = list.child(version_row(ui, catalog.clone(), release));
    }
    list
}

fn version_row(ui: &Ui, catalog: Arc<Catalog>, release: &Release) -> View {
    let z = ui.zoom;
    let package = &release.package;
    let title = package.fork_of.as_ref().map_or_else(
        || package.version.clone(),
        |upstream| format!("{} · {upstream}", package.version),
    );
    let attribution = format!("{} · {}", package.license, package.source);
    let id = package.id.clone();
    let version = package.version.clone();
    let preview = ui.clone();
    view()
        .flex_col()
        .gap(scaled(&z, 4.0))
        .child(
            view()
                .flex_row()
                .flex_wrap()
                .items_center()
                .gap(scaled(&z, 8.0))
                .child(
                    view()
                        .flex_1()
                        .flex_col()
                        .child(pix(move || title.clone(), 12.0, TEXT, &z))
                        .child(pix(move || attribution.clone(), 12.0, TEXT_MUTED, &z)),
                )
                .child(dynamic(move || {
                    let enabled = !preview.mod_files_busy();
                    let (preview, catalog, id, version) = (
                        preview.clone(),
                        catalog.clone(),
                        id.clone(),
                        version.clone(),
                    );
                    button(
                        &z,
                        move || t!("cur.preview"),
                        enabled,
                        move || preview.preview_cur(catalog.clone(), id.clone(), version.clone()),
                    )
                })),
        )
        .child(
            package
                .description
                .clone()
                .map(|body| description(ui, body)),
        )
}

fn description(ui: &Ui, body: String) -> View {
    let z = ui.zoom;
    let expanded = signal(false);
    let ui = ui.clone();
    view()
        .flex_col()
        .items_start()
        .child(
            choice_button(
                &z,
                move || t!("cur.description"),
                move || expanded.get(),
                move || expanded.update(|value| *value = !*value),
            )
            .role(AccessibilityRole::Button)
            .accessibility_state(move || AccessibilityState {
                expanded: Some(expanded.get()),
                ..AccessibilityState::default()
            }),
        )
        .child(when(
            move || expanded.get(),
            move || crate::components::markdown(ui.clone(), body.clone().into()),
        ))
}

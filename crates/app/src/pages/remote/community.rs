use crate::app_state::{CATALOGUE_PAGE_SIZE, CurPackageState, Ui, catalogue_page_count};
use crate::components::{button, choice_button, pix, scaled, wrap_row};
use crate::palette::{DANGER, TEXT, TEXT_MUTED};
use cuprum_core::cur::{CurSourceConfig, PackageKind, Recipe, RepoCatalog, RepoSummary};
use nsh_core::prelude::*;
use std::sync::Arc;

use super::help;

#[derive(Clone, PartialEq, Eq)]
enum SelectedSource {
    Official,
    Repo(String),
}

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
    let selected_source = signal(SelectedSource::Official);
    let kind_filter = signal(None::<PackageKind>);
    let help_ui = ui.clone();
    let error = ui.cur_error;
    let settings = ui.settings;
    let body_ui = ui.clone();
    view()
        .flex_col()
        .gap(scaled(&z, 8.0))
        .child(catalogue_header(ui, help_open))
        .child(when(
            move || help_open.get(),
            move || help::section(&help_ui),
        ))
        .child(source_and_kind_filters(
            &z,
            settings,
            selected_source,
            kind_filter,
        ))
        .child(dynamic(move || {
            let source = selected_source.get();
            match source {
                SelectedSource::Official => view()
                    .flex_col()
                    .gap(scaled(&z, 8.0))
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
                    .child(official_packages(&body_ui, kind_filter)),
                SelectedSource::Repo(repo_id) => {
                    let config = settings
                        .get()
                        .cur_sources
                        .into_iter()
                        .find(|s| s.enabled && s.id == repo_id);
                    match config {
                        Some(source) => repo_catalogue(&body_ui, source, kind_filter),
                        None => {
                            selected_source.set(SelectedSource::Official);
                            view()
                        }
                    }
                }
            }
        }))
}

fn source_and_kind_filters(
    z: &Signal<u8>,
    settings: Signal<cuprum_core::settings::Settings>,
    selected_source: Signal<SelectedSource>,
    kind_filter: Signal<Option<PackageKind>>,
) -> View {
    let z_src = *z;
    let z_kind = *z;
    view()
        .flex_col()
        .gap(scaled(z, 6.0))
        .child(dynamic(move || {
            let sources: Vec<CurSourceConfig> = settings
                .get()
                .cur_sources
                .into_iter()
                .filter(|s| s.enabled)
                .collect();
            if sources.is_empty() {
                return view();
            }
            let mut row = wrap_row(&z_src, 6.0).child(choice_button(
                &z_src,
                move || t!("cur.source_official"),
                move || selected_source.get() == SelectedSource::Official,
                move || selected_source.set(SelectedSource::Official),
            ));
            for source in sources {
                let id = source.id.clone();
                let label = format!("cur:{id}/");
                let check_id = id.clone();
                row = row.child(choice_button(
                    &z_src,
                    move || label.clone(),
                    move || selected_source.get() == SelectedSource::Repo(check_id.clone()),
                    move || selected_source.set(SelectedSource::Repo(id.clone())),
                ));
            }
            row
        }))
        .child(
            wrap_row(&z_kind, 6.0)
                .child(choice_button(
                    &z_kind,
                    move || t!("cur.filter_all"),
                    move || kind_filter.get().is_none(),
                    move || kind_filter.set(None),
                ))
                .child(kind_choice(
                    &z_kind,
                    kind_filter,
                    PackageKind::Mod,
                    "cur.kind_mod",
                ))
                .child(kind_choice(
                    &z_kind,
                    kind_filter,
                    PackageKind::Patch,
                    "cur.kind_patch",
                ))
                .child(kind_choice(
                    &z_kind,
                    kind_filter,
                    PackageKind::Fork,
                    "cur.kind_fork",
                ))
                .child(kind_choice(
                    &z_kind,
                    kind_filter,
                    PackageKind::Assets,
                    "cur.kind_assets",
                ))
                .child(kind_choice(
                    &z_kind,
                    kind_filter,
                    PackageKind::Localization,
                    "cur.kind_localization",
                ))
                .child(kind_choice(
                    &z_kind,
                    kind_filter,
                    PackageKind::Metapack,
                    "cur.kind_metapack",
                )),
        )
}

fn kind_choice(
    z: &Signal<u8>,
    kind_filter: Signal<Option<PackageKind>>,
    kind: PackageKind,
    label_key: &'static str,
) -> Text {
    choice_button(
        z,
        move || t!(label_key),
        move || kind_filter.get() == Some(kind),
        move || kind_filter.set(Some(kind)),
    )
}

fn kind_label(kind: PackageKind) -> String {
    match kind {
        PackageKind::Mod => t!("cur.kind_mod"),
        PackageKind::Patch => t!("cur.kind_patch"),
        PackageKind::Fork => t!("cur.kind_fork"),
        PackageKind::Assets => t!("cur.kind_assets"),
        PackageKind::Localization => t!("cur.kind_localization"),
        PackageKind::Metapack => t!("cur.kind_metapack"),
    }
}

fn matches_summary(summary: &RepoSummary, query: &str, filter: Option<PackageKind>) -> bool {
    filter.is_none_or(|kind| summary.kind == kind)
        && (query.is_empty()
            || summary.id.contains(query)
            || summary.name.to_lowercase().contains(query)
            || summary
                .summary
                .as_deref()
                .is_some_and(|text| text.to_lowercase().contains(query))
            || summary.tags.iter().any(|tag| tag.contains(query)))
}

fn repo_catalogue(
    ui: &Ui,
    source: CurSourceConfig,
    kind_filter: Signal<Option<PackageKind>>,
) -> View {
    let z = ui.zoom;
    let state = signal(None::<Result<Arc<RepoCatalog>, String>>);
    let busy = signal(false);
    let load_ui = ui.clone();
    let load_src = source.clone();
    effect(move || {
        untracked(|| {
            if state.with(Option::is_none) {
                load_ui.fetch_cur_repo_catalog(load_src.clone(), state, busy);
            }
        });
    });
    let query = ui.remote_query;
    let row_ui = ui.clone();
    let refresh_ui = ui.clone();
    let refresh_src = source.clone();
    view()
        .flex_col()
        .gap(scaled(&z, 8.0))
        .child(wrap_row(&z, 8.0).child(button(
            &z,
            move || {
                if busy.get() {
                    t!("cur.refreshing")
                } else {
                    t!("cur.refresh")
                }
            },
            true,
            move || refresh_ui.fetch_cur_repo_catalog(refresh_src.clone(), state, busy),
        )))
        .child(dynamic(move || match state.get() {
            None => view().child(pix(move || t!("cur.refreshing"), 12.0, TEXT_MUTED, &z)),
            Some(Err(err)) => view().child(
                pix(
                    move || t!("cur.refresh_failed", error = err),
                    12.0,
                    DANGER,
                    &z,
                )
                .role(AccessibilityRole::Alert),
            ),
            Some(Ok(catalog)) => {
                let q = query.get().trim().to_lowercase();
                let filter = kind_filter.get();
                let items: Vec<RepoSummary> = catalog
                    .packages()
                    .iter()
                    .filter(|s| matches_summary(s, &q, filter))
                    .cloned()
                    .collect();
                if items.is_empty() {
                    return view().child(pix(move || t!("cur.empty"), 12.0, TEXT_MUTED, &z));
                }
                let mut list = view().flex_col().gap(scaled(&z, 8.0));
                for summary in items {
                    list = list.child(repo_package_row(
                        &row_ui,
                        source.clone(),
                        catalog.clone(),
                        summary,
                    ));
                }
                list
            }
        }))
}

fn repo_package_row(
    ui: &Ui,
    source: CurSourceConfig,
    catalog: Arc<RepoCatalog>,
    summary: RepoSummary,
) -> View {
    let z = ui.zoom;
    let expanded = signal(false);
    let shard = signal(None::<Result<Arc<Vec<Recipe>>, String>>);
    let load_ui = ui.clone();
    let load_src = source.clone();
    let load_cat = catalog.clone();
    let load_id = summary.id.clone();
    let preview_ui = ui.clone();
    view()
        .flex_col()
        .gap(scaled(&z, 4.0))
        .child(
            wrap_row(&z, 8.0)
                .child(summary_header(&z, &summary))
                .child(choice_button(
                    &z,
                    move || t!("cur.package_details"),
                    move || expanded.get(),
                    move || {
                        if expanded.get() {
                            expanded.set(false);
                        } else {
                            if shard.with(Option::is_none) {
                                load_ui.fetch_cur_repo_package(
                                    load_src.clone(),
                                    load_cat.clone(),
                                    load_id.clone(),
                                    shard,
                                );
                            }
                            expanded.set(true);
                        }
                    },
                )),
        )
        .child(when(
            move || expanded.get(),
            move || {
                let ui = preview_ui.clone();
                let source = source.clone();
                let catalog = catalog.clone();
                dynamic(move || match shard.get() {
                    None => {
                        view().child(pix(move || t!("cur.package_loading"), 12.0, TEXT_MUTED, &z))
                    }
                    Some(Err(error)) => view().child(
                        pix(
                            move || t!("cur.package_failed", error = error),
                            12.0,
                            DANGER,
                            &z,
                        )
                        .role(AccessibilityRole::Alert),
                    ),
                    Some(Ok(recipes)) => {
                        render_recipes(&ui, Some(source.clone()), catalog.clone(), &recipes)
                    }
                })
            },
        ))
}

fn catalogue_header(ui: &Ui, help_open: Signal<bool>) -> View {
    let z = ui.zoom;
    let refresh = ui.clone();
    let local_recipe = ui.clone();
    let busy = ui.cur_refreshing;
    wrap_row(&z, 8.0)
        .justify_between()
        .child(pix(move || t!("cur.registry"), 12.0, TEXT, &z).max_w(percentage(1.0)))
        .child(
            wrap_row(&z, 8.0)
                .child(dynamic(move || {
                    let local_recipe = local_recipe.clone();
                    let enabled =
                        !local_recipe.mod_files_busy() && !local_recipe.profiles.is_busy();
                    button(
                        &z,
                        move || t!("cur.load_local_recipe"),
                        enabled,
                        move || local_recipe.pick_local_cur_recipe(),
                    )
                    .role(AccessibilityRole::Button)
                }))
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

fn official_packages(ui: &Ui, kind_filter: Signal<Option<PackageKind>>) -> impl IntoElement {
    let catalog = ui.cur_browser.catalog;
    let query = ui.remote_query;
    let matches = computed(move || {
        let snapshot = catalog.get()?;
        let query = query.get().trim().to_lowercase();
        let filter = kind_filter.get();
        let matches = snapshot
            .packages()
            .iter()
            .enumerate()
            .filter_map(|(index, summary)| {
                matches_summary(summary, &query, filter).then_some(index)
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
                official_package_row(&ui, snapshot, summary)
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

fn official_package_row(ui: &Ui, catalog: Arc<RepoCatalog>, summary: RepoSummary) -> View {
    let z = ui.zoom;
    let expanded = signal(false);
    let details_ui = ui.clone();
    let trigger_ui = ui.clone();
    let trigger_catalog = catalog.clone();
    let trigger_id = summary.id.clone();
    view()
        .flex_col()
        .gap(scaled(&z, 4.0))
        .child(
            wrap_row(&z, 8.0).child(summary_header(&z, &summary)).child(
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
                                trigger_ui
                                    .load_cur_package(trigger_catalog.clone(), trigger_id.clone());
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
            move || {
                official_package_details(details_ui.clone(), catalog.clone(), summary.id.clone())
            },
        ))
}

fn summary_header(z: &Signal<u8>, summary: &RepoSummary) -> View {
    let title = format!("{} · {}", summary.name, summary.id);
    let latest = summary.latest_version.clone();
    let kind = summary.kind;
    let sub_summary = summary.summary.clone();
    view()
        .flex_1()
        .basis(scaled(z, 140.0))
        .min_w(px(0.0))
        .max_w(percentage(1.0))
        .flex_col()
        .child(pix(move || title.clone(), 12.0, TEXT, z))
        .child(pix(
            move || match &latest {
                Some(version) => format!("{} · {version}", kind_label(kind)),
                None => format!("{} · {}", kind_label(kind), t!("cur.package_empty")),
            },
            12.0,
            TEXT_MUTED,
            z,
        ))
        .child(sub_summary.map(|s| pix(move || s.clone(), 11.0, TEXT_MUTED, z)))
}

fn official_package_details(ui: Ui, catalog: Arc<RepoCatalog>, id: String) -> impl IntoElement {
    let z = ui.zoom;
    let status_ui = ui.clone();
    let status_catalog = catalog.clone();
    let status_id = id.clone();
    let state = computed(move || status_ui.cur_package(&status_catalog, &status_id));
    dynamic(move || {
        let details = view().flex_col().gap(scaled(&z, 8.0));
        match state.get() {
            Some(CurPackageState::Ready(recipes)) => {
                render_recipes(&ui, None, catalog.clone(), &recipes)
            }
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

fn render_recipes(
    ui: &Ui,
    source: Option<CurSourceConfig>,
    catalog: Arc<RepoCatalog>,
    recipes: &[Recipe],
) -> View {
    let z = ui.zoom;
    let mut list = view().flex_col().gap(scaled(&z, 8.0));
    let mut available: Vec<&Recipe> = recipes.iter().filter(|r| r.available()).collect();
    available.sort_by_key(|r| std::cmp::Reverse(r.parsed_version()));
    if available.is_empty() {
        return list.child(pix(move || t!("cur.package_empty"), 12.0, TEXT_MUTED, &z));
    }
    for recipe in available {
        list = list.child(recipe_version_row(
            ui,
            source.clone(),
            catalog.clone(),
            recipe,
        ));
    }
    list
}

fn recipe_version_row(
    ui: &Ui,
    source: Option<CurSourceConfig>,
    catalog: Arc<RepoCatalog>,
    recipe: &Recipe,
) -> View {
    let z = ui.zoom;
    let package = &recipe.package;
    let version = recipe.version_key();
    let title = package.fork_of.as_ref().map_or_else(
        || version.clone(),
        |upstream| format!("{version} · {upstream}"),
    );
    let attribution = format!("{} · {}", package.license, package.upstream);
    let id = package.id.clone();
    let preview = ui.clone();
    view()
        .flex_col()
        .gap(scaled(&z, 4.0))
        .child(
            wrap_row(&z, 8.0)
                .child(
                    view()
                        .flex_1()
                        .basis(scaled(&z, 140.0))
                        .min_w(px(0.0))
                        .max_w(percentage(1.0))
                        .flex_col()
                        .child(pix(move || title.clone(), 12.0, TEXT, &z))
                        .child(pix(move || attribution.clone(), 12.0, TEXT_MUTED, &z)),
                )
                .child(dynamic(move || {
                    let enabled = !preview.mod_files_busy();
                    let (preview, source, catalog, id, version) = (
                        preview.clone(),
                        source.clone(),
                        catalog.clone(),
                        id.clone(),
                        version.clone(),
                    );
                    button(
                        &z,
                        move || t!("cur.preview"),
                        enabled,
                        move || match &source {
                            Some(src) => preview.preview_cur_repo(
                                src.clone(),
                                catalog.clone(),
                                id.clone(),
                                version.clone(),
                            ),
                            None => {
                                preview.preview_cur(catalog.clone(), id.clone(), version.clone())
                            }
                        },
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

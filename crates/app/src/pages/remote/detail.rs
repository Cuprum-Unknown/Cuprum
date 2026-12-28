//! CUR package detail workbench: summary header, version selector, description, relations and sources.

mod tabs;

use std::sync::Arc;

use cuprum_core::cur::{CurSourceConfig, Recipe, RepoCatalog, RepoSummary};
use nsh_core::prelude::*;

use crate::app_state::{CurInstalled, CurPackageState, Ui};
use crate::components::{
    action_menu, action_menu_item, button, choice_button, copy_button, focus_ring, pix, pix_c,
    primary_button, scaled, spinner, wrap_row,
};
use crate::pages::mod_browser::{feedback, layout};
use crate::palette::*;

use super::CurPageState;
use super::list::{kind_pill, status_color, status_text};
use tabs::tab_body;

#[derive(Clone, Copy, PartialEq, Eq)]
enum DetailTab {
    Description,
    Relations,
    Sources,
}

pub(super) fn pane(
    ui: &Ui,
    state: CurPageState,
    selected: Memo<Option<(Arc<RepoCatalog>, RepoSummary)>>,
) -> View {
    let ui = ui.clone();
    view()
        .flex_col()
        .flex_1()
        .min_h(px(0.0))
        .min_w(px(0.0))
        .child(dynamic(move || {
            let (catalog, summary) = selected.get()?;
            Some(package_detail(&ui, state, catalog, summary))
        }))
}

fn package_detail(
    ui: &Ui,
    state: CurPageState,
    catalog: Arc<RepoCatalog>,
    summary: RepoSummary,
) -> View {
    let z = ui.zoom;
    let chosen_version = signal(None::<String>);
    let active_tab = signal(DetailTab::Description);
    let id = summary.id.clone();
    let ui = ui.clone();

    view()
        .flex_col()
        .flex_1()
        .min_h(px(0.0))
        .min_w(px(0.0))
        .child(dynamic(move || {
            let key = state.active_key();
            let source_cfg = state.active_config.get();
            match ui.cur_browser.package(&key, &catalog, &id) {
                None | Some(CurPackageState::Loading) => view()
                    .flex_col()
                    .flex_1()
                    .p(scaled(&z, 12.0))
                    .gap(scaled(&z, 8.0))
                    .child(pix(summary.name.clone(), 15.0, TEXT, &z))
                    .child(
                        view()
                            .flex_row()
                            .items_center()
                            .gap(scaled(&z, 8.0))
                            .child(spinner(&z).label(move || t!("cur.package_loading")))
                            .child(pix(move || t!("cur.package_loading"), 12.0, TEXT_MUTED, &z)),
                    ),
                Some(CurPackageState::Failed(error)) => {
                    let retry_ui = ui.clone();
                    let retry_cfg = source_cfg.clone();
                    let retry_cat = catalog.clone();
                    let retry_id = id.clone();
                    let retry = button(
                        &z,
                        move || t!("cur.package_retry"),
                        true,
                        move || {
                            retry_ui.load_cur_source_package(
                                retry_cfg.clone(),
                                retry_cat.clone(),
                                retry_id.clone(),
                            );
                        },
                    );
                    view()
                        .flex_col()
                        .flex_1()
                        .p(scaled(&z, 12.0))
                        .gap(scaled(&z, 8.0))
                        .child(pix(summary.name.clone(), 15.0, TEXT, &z))
                        .child(feedback::failure(
                            z,
                            move || t!("cur.package_failed_summary"),
                            move || error.clone(),
                            Some(retry),
                        ))
                }
                Some(CurPackageState::Ready(recipes)) => {
                    let mut available: Vec<Recipe> =
                        recipes.iter().filter(|r| r.available()).cloned().collect();
                    available.sort_by_key(|r| std::cmp::Reverse(r.parsed_version()));
                    if available.is_empty() {
                        return view()
                            .flex_col()
                            .flex_1()
                            .p(scaled(&z, 12.0))
                            .gap(scaled(&z, 8.0))
                            .child(pix(summary.name.clone(), 15.0, TEXT, &z))
                            .child(pix(move || t!("cur.package_empty"), 12.0, TEXT_MUTED, &z));
                    }
                    let available = Arc::new(available);
                    let chosen_recipe = {
                        let list = available.clone();
                        computed(move || {
                            let wanted = chosen_version.get();
                            list.iter()
                                .find(|recipe| {
                                    wanted.as_deref() == Some(recipe.version_key().as_str())
                                })
                                .or_else(|| list.first())
                                .cloned()
                        })
                    };
                    let compact = state.compact.get();
                    let header = view()
                        .flex_col()
                        .min_w(px(0.0))
                        .child(summary_header(
                            &ui,
                            state,
                            source_cfg.clone(),
                            catalog.clone(),
                            available.clone(),
                            chosen_version,
                            chosen_recipe,
                        ))
                        .child(tab_bar(&z, chosen_recipe, active_tab));
                    let body = tab_body(&ui, state, catalog.clone(), chosen_recipe, active_tab);
                    layout::reading_pane(compact, header, body)
                }
            }
        }))
}

fn summary_header(
    ui: &Ui,
    state: CurPageState,
    source_cfg: Option<CurSourceConfig>,
    catalog: Arc<RepoCatalog>,
    available: Arc<Vec<Recipe>>,
    chosen_version: Signal<Option<String>>,
    chosen_recipe: Memo<Option<Recipe>>,
) -> View {
    let z = ui.zoom;
    let installed_signal = ui.cur_installed;
    let link_ui = ui.clone();
    let preview_ui = ui.clone();
    let latest_version = available.first().map(Recipe::version_key);
    let source_label = match &source_cfg {
        Some(cfg) => format!("cur:{}/", cfg.id),
        None => t!("cur.source_official"),
    };

    view()
        .flex_col()
        .min_w(px(0.0))
        .gap(scaled(&z, 6.0))
        .p(scaled(&z, 10.0))
        .bg(theme_color(SURFACE_RAISED))
        .border_b(scaled(&z, 1.0))
        .border_b_color(theme_color(BORDER_DIM))
        .child(dynamic(move || {
            let recipe = chosen_recipe.get()?;
            let pkg = &recipe.package;
            let id_copy = pkg.id.clone();
            let id_display = pkg.id.clone();
            let id_for_status = pkg.id.clone();
            let id_for_color = pkg.id.clone();
            let latest_for_status = latest_version.clone();
            let latest_for_color = latest_version.clone();
            let upstream_url = pkg.upstream.clone();
            let open_ui = link_ui.clone();
            let license_text = pkg.license.clone();
            let repo_text = source_label.clone();
            let published_date = recipe
                .publication
                .as_ref()
                .map(|pub_info| short_date(&pub_info.published_at));
            let fork_of = pkg.fork_of.clone();
            let fork_cat = catalog.clone();

            let has_manual = !recipe.manual_sources().is_empty();
            let has_external = !recipe.external_hosts().is_empty();

            let mut meta = wrap_row(&z, 8.0)
                .child(pix(move || id_display.clone(), 11.0, TEXT_DIM, &z))
                .child(copy_button(&z, "cur.copy_id", move || {
                    Some(id_copy.clone())
                }))
                .child(pix(move || license_text.clone(), 11.0, TEXT_MUTED, &z))
                .child(pix(move || repo_text.clone(), 11.0, TEXT_MUTED, &z));

            if let Some(date) = published_date {
                meta = meta.child(pix(
                    move || t!("cur.published_on", date = date),
                    11.0,
                    TEXT_MUTED,
                    &z,
                ));
            }
            if !upstream_url.is_empty() {
                meta = meta.child(
                    pix(move || t!("cur.upstream_link"), 11.0, LINK, &z)
                        .underline()
                        .cursor(Cursor::Pointer)
                        .role(AccessibilityRole::Link)
                        .focusable(true)
                        .focus_visible(focus_ring(&z))
                        .on_press(move || open_ui.open_link(&upstream_url)),
                );
            }

            let mut header = view()
                .flex_col()
                .min_w(px(0.0))
                .gap(scaled(&z, 6.0))
                .child(
                    wrap_row(&z, 6.0)
                        .child(pix(pkg.name.clone(), 15.0, TEXT, &z).max_w(percentage(1.0)))
                        .child(kind_pill(&z, pkg.kind))
                        .child(pix_c(
                            move || {
                                installed_signal.with(|map| {
                                    status_text(
                                        map.get(&id_for_status),
                                        latest_for_status.as_deref(),
                                    )
                                })
                            },
                            11.0,
                            theme_color_with(move || {
                                installed_signal.with(|map| {
                                    status_color(
                                        map.get(&id_for_color),
                                        latest_for_color.as_deref(),
                                    )
                                })
                            }),
                            &z,
                        )),
                )
                .child(meta);

            if let Some(upstream_pkg) = fork_of {
                let in_catalog = fork_cat.summary(&upstream_pkg).is_some();
                let target_id = upstream_pkg.clone();
                let mut fork_row = wrap_row(&z, 6.0).child(pix(
                    move || t!("cur.fork_of", upstream = upstream_pkg),
                    11.0,
                    TEXT_MUTED,
                    &z,
                ));
                if in_catalog {
                    fork_row = fork_row.child(button(
                        &z,
                        move || t!("common.details"),
                        true,
                        move || state.selection.open(target_id.clone()),
                    ));
                }
                header = header.child(fork_row);
            }

            let version_key = recipe.version_key();
            let action_id = pkg.id.clone();
            let action_ver = version_key.clone();
            let action_ui = preview_ui.clone();
            let action_cfg = source_cfg.clone();
            let action_cat = catalog.clone();

            let mut actions = wrap_row(&z, 6.0)
                .child(version_menu(
                    &z,
                    installed_signal,
                    pkg.id.clone(),
                    available.clone(),
                    chosen_version,
                    version_key.clone(),
                ))
                .child(dynamic(move || {
                    let busy = action_ui.mod_files_busy() || action_ui.profiles.is_busy();
                    let label_key = installed_signal
                        .with(|map| preview_label_key(map.get(&action_id), &action_ver));
                    let ui = action_ui.clone();
                    let cfg = action_cfg.clone();
                    let cat = action_cat.clone();
                    let id = action_id.clone();
                    let ver = action_ver.clone();
                    primary_button(
                        &z,
                        move || t!(label_key),
                        !busy,
                        move || {
                            ui.preview_cur_source(
                                cfg.clone(),
                                cat.clone(),
                                id.clone(),
                                ver.clone(),
                            );
                        },
                    )
                }));

            if has_manual {
                actions = actions.child(pix(move || t!("cur.cue_manual"), 10.0, WARN, &z));
            }
            if has_external {
                actions = actions.child(pix(move || t!("cur.cue_external_host"), 10.0, WARN, &z));
            }

            Some(header.child(actions))
        }))
}

fn version_menu(
    z: &Signal<u8>,
    installed_signal: Signal<std::collections::BTreeMap<String, CurInstalled>>,
    package_id: String,
    available: Arc<Vec<Recipe>>,
    chosen_version: Signal<Option<String>>,
    selected_key: String,
) -> impl IntoElement {
    let z = *z;
    let trigger_key = selected_key.clone();
    let mut menu = action_menu(&z, move || {
        format!("{} ▾", t!("browser.version", version = trigger_key))
    });
    for recipe in available.iter() {
        let key = recipe.version_key();
        let select_key = key.clone();
        let dot_key = key.clone();
        let current_key = selected_key.clone();
        let dot_selected = selected_key.clone();
        let label_key = key.clone();
        let installed_pkg = package_id.clone();
        menu = menu.child(
            action_menu_item(&z)
                .py(scaled(&z, 4.0))
                .checked(move || Some(dot_key == current_key))
                .role(Some(AccessibilityRole::MenuItemRadio))
                .on_select(move || chosen_version.set(Some(select_key.clone())))
                .child(
                    view()
                        .flex_row()
                        .items_center()
                        .gap(scaled(&z, 6.0))
                        .child(view().w(scaled(&z, 5.0)).h(scaled(&z, 5.0)).child(when(
                            move || key == dot_selected,
                            || view().size_full().bg(theme_color(ACCENT)),
                        )))
                        .child(pix(
                            move || {
                                let is_installed = installed_signal.with(|map| {
                                    map.get(&installed_pkg)
                                        .is_some_and(|item| item.version == label_key)
                                });
                                if is_installed {
                                    t!("cur.installed_tag", version = label_key)
                                } else {
                                    label_key.clone()
                                }
                            },
                            11.0,
                            TEXT,
                            &z,
                        )),
                ),
        );
    }
    menu
}

fn tab_bar(
    z: &Signal<u8>,
    chosen_recipe: Memo<Option<Recipe>>,
    active_tab: Signal<DetailTab>,
) -> View {
    let z = *z;
    let mut tabs = view()
        .flex_row()
        .flex_wrap()
        .gap(scaled(&z, 4.0))
        .overflow_hidden();

    let items = [
        (DetailTab::Description, "cur.tab_description"),
        (DetailTab::Relations, "cur.tab_relations"),
        (DetailTab::Sources, "cur.tab_sources"),
    ];
    for (index, (target, key)) in items.into_iter().enumerate() {
        let tab = choice_button(
            &z,
            move || {
                if target == DetailTab::Relations {
                    let count = chosen_recipe.with(|r| r.as_ref().map_or(0, relation_count));
                    t!(key, count = count)
                } else {
                    t!(key)
                }
            },
            move || active_tab.get() == target,
            move || active_tab.set(target),
        );
        tabs = tabs.child(view().flex_row().flex_shrink_0().child(tab).child(when(
            move || index > 0 && is_patina(),
            move || {
                view()
                    .absolute()
                    .pointer_events(PointerEvents::None)
                    .left(scaled(&z, -2.0))
                    .top(scaled(&z, 6.0))
                    .w(scaled(&z, 1.0))
                    .h(scaled(&z, 14.0))
                    .bg(theme_color(BORDER_DIM))
            },
        )));
    }
    view()
        .flex_col()
        .px(scaled(&z, 10.0))
        .py(scaled(&z, 6.0))
        .border_b(scaled(&z, 1.0))
        .border_b_color(theme_color(BORDER_DIM))
        .child(tabs)
}

fn relation_count(recipe: &Recipe) -> usize {
    let rel = &recipe.relations;
    rel.depends.len()
        + rel.optdepends.len()
        + rel.provides.len()
        + rel.conflicts.len()
        + rel.replaces.len()
}

fn short_date(raw: &str) -> String {
    raw.split('T').next().unwrap_or(raw).to_owned()
}

fn preview_label_key(installed: Option<&CurInstalled>, selected_version: &str) -> &'static str {
    match installed {
        None => "cur.preview",
        Some(entry) if entry.is_upgrade(selected_version) => "cur.preview_update",
        Some(_) => "cur.preview_version",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tabs::requirement_package_id;

    #[test]
    fn parses_dependency_package_id_and_short_date() {
        assert_eq!(
            requirement_package_id("cur:cuprum/cuprumbridge>=0.1.2,<0.2.0"),
            "cur:cuprum/cuprumbridge"
        );
        assert_eq!(
            requirement_package_id("cur:alice/demo@1.2.0-2"),
            "cur:alice/demo"
        );
        assert_eq!(requirement_package_id("bepinex>=5.4.23"), "bepinex");
        assert_eq!(short_date("2026-12-26T15:30:00Z"), "2026-12-26");
    }

    #[test]
    fn picks_contextual_preview_button_label() {
        assert_eq!(preview_label_key(None, "1.0.0"), "cur.preview");
        let installed = CurInstalled {
            version: "1.0.0".into(),
            enabled: true,
        };
        assert_eq!(
            preview_label_key(Some(&installed), "1.0.0-2"),
            "cur.preview_update"
        );
        assert_eq!(
            preview_label_key(Some(&installed), "1.0.0"),
            "cur.preview_version"
        );
    }
}

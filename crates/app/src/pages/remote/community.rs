use crate::app_state::Ui;
use crate::components::{button, choice_button, pix, scaled};
use crate::palette::{DANGER, TEXT, TEXT_MUTED};
use cuprum_core::cur::Category;
use nsh_core::prelude::*;

use super::help;

pub(super) fn catalogue(ui: &Ui) -> View {
    let z = ui.zoom;
    let load = ui.clone();
    effect(move || {
        untracked(|| {
            if load.cur_index.get().is_none() {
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
        .child(releases(ui))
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

fn releases(ui: &Ui) -> impl IntoElement {
    let ui = ui.clone();
    let z = ui.zoom;
    dynamic(move || {
        let mut list = view().flex_col().gap(scaled(&z, 6.0));
        let Some(index) = ui.cur_index.get() else {
            return list;
        };
        let query = ui.remote_query.get().trim().to_lowercase();
        let mut releases: Vec<_> = index
            .available()
            .filter(|release| {
                release.package.id.contains(&query)
                    || release.package.name.to_lowercase().contains(&query)
            })
            .collect();
        releases.sort_by(|a, b| {
            a.package.id.cmp(&b.package.id).then_with(|| {
                cuprum_core::version::HubVersion::parse(&b.package.version)
                    .cmp(&cuprum_core::version::HubVersion::parse(&a.package.version))
            })
        });
        if releases.is_empty() {
            return list.child(pix(move || t!("cur.empty"), 11.0, TEXT_MUTED, &z));
        }
        for release in releases {
            let package = &release.package;
            let title = format!("{} · {}@{}", package.name, package.id, package.version);
            let category = package.category;
            let upstream = package.fork_of.clone();
            let attribution = format!("{} · {}", package.license, package.source);
            let id = package.id.clone();
            let version = package.version.clone();
            let snapshot = index.clone();
            let preview = ui.clone();
            let enabled = !ui.mod_files_busy();
            let description = package.description.clone();
            let detail_ui = ui.clone();
            list = list.child(
                view()
                    .flex_col()
                    .child(
                        view()
                            .flex_row()
                            .flex_wrap()
                            .items_center()
                            .gap(scaled(&z, 6.0))
                            .child(
                                view()
                                    .flex_col()
                                    .flex_1()
                                    .child(pix(
                                        move || {
                                            let kind = match category {
                                                Category::Mod => t!("cur.kind_mod"),
                                                Category::Patch => t!("cur.kind_patch"),
                                                Category::Fork => t!("cur.kind_fork"),
                                            };
                                            upstream.as_ref().map_or_else(
                                                || format!("{title} · {kind}"),
                                                |id| format!("{title} · {kind} · {id}"),
                                            )
                                        },
                                        12.0,
                                        TEXT,
                                        &z,
                                    ))
                                    .child(pix(move || attribution.clone(), 10.0, TEXT_MUTED, &z)),
                            )
                            .child(button(
                                &z,
                                move || t!("cur.preview"),
                                enabled,
                                move || {
                                    preview.preview_cur(
                                        snapshot.clone(),
                                        id.clone(),
                                        version.clone(),
                                    )
                                },
                            )),
                    )
                    .child(dynamic(move || {
                        let body = description.clone()?;
                        let detail_ui = detail_ui.clone();
                        let expanded = signal(false);
                        Some(
                            view()
                                .flex_col()
                                .child(button(
                                    &z,
                                    move || t!("cur.description"),
                                    true,
                                    move || expanded.update(|v| *v = !*v),
                                ))
                                .child(when(
                                    move || expanded.get(),
                                    move || {
                                        crate::components::markdown(
                                            detail_ui.clone(),
                                            body.clone().into(),
                                        )
                                    },
                                )),
                        )
                    })),
            );
        }
        list
    })
}

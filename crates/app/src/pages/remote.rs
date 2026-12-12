//! CUR community packages and the GitHub source catalogue.

use crate::app_state::{RemoteFilter, Ui, nexus_page_count};
use crate::components::{button, choice_button, panel, pix, rise_in, scaled, text_input};
use crate::palette::*;
use crate::shell::nav;
use nsh_core::prelude::*;

mod community;
mod help;
mod row;

pub fn cur(ui: &Ui) -> impl IntoElement {
    let z = ui.zoom;
    let count = ui.clone();
    let search = ui.clone();
    let list_z = z;
    let rows_ui = ui.clone();
    let pager_ui = ui.clone();
    let rows = ui.remote_rows;
    let total = ui.remote_total;
    let empty_z = z;
    let empty_ui = ui.clone();
    let has_manifest = ui.sources_ready;
    let manifest_path = ui.sources_path();
    let body = view()
        .flex_col()
        .gap(scaled(&z, 8.0))
        .child(
            view()
                .flex_row()
                .flex_wrap()
                .items_center()
                .gap(scaled(&z, 8.0))
                .child(
                    text_input(&z)
                        .value(ui.remote_query)
                        .placeholder(move || t!("remote.search_placeholder"))
                        .flex_1()
                        .min_w(scaled(&z, 160.0))
                        .on_change(move |text: &str| search.set_remote_query(text.to_owned())),
                )
                .child(refresh_button(&z, ui)),
        )
        .child(community::catalogue(ui))
        .child(remote_filters(&z, ui))
        .child(pix(
            move || t!("remote.total", count = count.remote_total.get()),
            11.0,
            TEXT_MUTED,
            &z,
        ))
        .child(when(
            move || total.get() == 0,
            move || remote_empty(&empty_z, &empty_ui),
        ))
        .child(view().flex_col().gap(scaled(&z, 6.0)).child(each(
            rows,
            |row| row.row_key(),
            move |row, _| row::catalogue(&list_z, &row.get(), &rows_ui),
        )))
        .child(when(
            move || total.get() > 0,
            move || remote_pager(&z, &pager_ui),
        ));
    let body = body.child(when(
        move || !has_manifest.get(),
        move || remote_manifest_hint(&z, &manifest_path),
    ));
    view()
        .flex_col()
        .flex_1()
        .bind_motion(&rise_in())
        .child(panel(&z, move || nav::title(nav::CUR), body))
}

fn remote_filters(z: &Signal<u8>, ui: &Ui) -> View {
    let z = *z;
    let mut row = view()
        .flex_row()
        .items_center()
        .flex_wrap()
        .gap(scaled(&z, 6.0));
    for (filter, key) in [
        (RemoteFilter::All, "remote.filter_all"),
        (RemoteFilter::Installed, "remote.filter_installed"),
        (RemoteFilter::Missing, "remote.filter_missing"),
    ] {
        row = row.child(remote_filter_button(&z, ui, filter, key));
    }
    row
}

fn remote_filter_button(
    z: &Signal<u8>,
    ui: &Ui,
    filter: RemoteFilter,
    label_key: &'static str,
) -> Text {
    let apply = ui.clone();
    let current = ui.remote_filter;
    choice_button(
        z,
        move || t!(label_key),
        move || current.get() == filter,
        move || apply.set_remote_filter(filter),
    )
}

fn remote_pager(z: &Signal<u8>, ui: &Ui) -> View {
    let page = ui.remote_page;
    let total = ui.remote_total;
    let ui = ui.clone();
    pager(
        z,
        move || page.get(),
        move || total.get(),
        move |page| ui.set_remote_page(page),
    )
}

fn pager(
    z: &Signal<u8>,
    page: impl Fn() -> usize + Copy + 'static,
    total: impl Fn() -> usize + Copy + 'static,
    go_to: impl Fn(usize) + Clone + 'static,
) -> View {
    let z = *z;
    let prev = go_to.clone();
    let next = go_to;
    view()
        .flex_row()
        .items_center()
        .justify_between()
        .pt(scaled(&z, 4.0))
        .child(pix(
            move || {
                t!(
                    "remote.pager",
                    page = page() + 1,
                    pages = nexus_page_count(total()),
                    total = total()
                )
            },
            10.0,
            TEXT_MUTED,
            &z,
        ))
        .child(
            view()
                .flex_row()
                .items_center()
                .gap(scaled(&z, 6.0))
                .child(
                    when(
                        move || page() > 0,
                        move || {
                            let prev = prev.clone();
                            button(
                                &z,
                                move || t!("common.previous"),
                                true,
                                move || prev(page().saturating_sub(1)),
                            )
                        },
                    )
                    .otherwise(move || button(&z, move || t!("common.previous"), false, || {})),
                )
                .child(
                    when(
                        move || page() + 1 < nexus_page_count(total()),
                        move || {
                            let next = next.clone();
                            button(
                                &z,
                                move || t!("common.next"),
                                true,
                                move || next(page() + 1),
                            )
                        },
                    )
                    .otherwise(move || button(&z, move || t!("common.next"), false, || {})),
                ),
        )
}

fn remote_empty(z: &Signal<u8>, ui: &Ui) -> View {
    let z = *z;
    let all = ui.remote_all;
    view().py(scaled(&z, 10.0)).child(pix(
        move || {
            if !all.with(|rows| rows.iter().any(|row| row.github.is_some())) {
                t!("remote.empty")
            } else {
                t!("remote.empty_filtered")
            }
        },
        12.0,
        TEXT_MUTED,
        &z,
    ))
}

fn refresh_button(z: &Signal<u8>, ui: &Ui) -> impl IntoElement {
    let z = *z;
    let busy = ui.sources_refreshing;
    let ui = ui.clone();
    dynamic(move || {
        let refreshing = busy.get();
        let ui = ui.clone();
        button(
            &z,
            move || {
                if refreshing {
                    t!("remote.refreshing")
                } else {
                    t!("common.refresh")
                }
            },
            !refreshing,
            move || ui.refresh_sources_now(),
        )
    })
}

fn remote_manifest_hint(z: &Signal<u8>, path: &str) -> View {
    let z = *z;
    let path = path.to_owned();
    view()
        .flex_col()
        .gap(scaled(&z, 6.0))
        .py(scaled(&z, 10.0))
        .child(pix(
            move || t!("remote.empty_no_manifest"),
            12.0,
            TEXT_MUTED,
            &z,
        ))
        .child(pix(
            move || t!("remote.manifest_hint", path = path.clone()),
            10.0,
            TEXT_DIM,
            &z,
        ))
}

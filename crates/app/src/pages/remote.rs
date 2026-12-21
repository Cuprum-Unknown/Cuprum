//! CUR community packages.

use crate::app_state::{Ui, catalogue_page_count};
use crate::components::{button, panel, pix, rise_in, scaled, text_input};
use crate::palette::TEXT_MUTED;
use crate::shell::nav;
use nsh_core::prelude::*;

mod community;
mod help;

pub fn cur(ui: &Ui) -> impl IntoElement {
    let z = ui.zoom;
    let query = ui.remote_query;
    let body = view()
        .flex_col()
        .gap(scaled(&z, 8.0))
        .child(
            text_input(&z)
                .value(query)
                .placeholder(move || t!("remote.search_placeholder"))
                .on_change(move |text: &str| query.set(text.to_owned())),
        )
        .child(community::catalogue(ui));
    view()
        .flex_col()
        .flex_1()
        .bind_motion(&rise_in())
        .child(panel(&z, move || nav::title(nav::CUR), body))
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
                    pages = catalogue_page_count(total()),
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
                        move || page() + 1 < catalogue_page_count(total()),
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

//! The shell around the pages: sidebar, title bar and status line.

mod frame_edges;
pub(crate) mod icon_masks;
pub(crate) mod keyboard;
pub mod nav;
mod sidebar;
mod statusline;
mod task_cards;
mod task_center;
mod title_bar;

pub use frame_edges::frame_edges;
pub use sidebar::sidebar;
pub use statusline::notice_toast;
pub use task_center::task_drawer;
pub(crate) use title_bar::APP_ICON;
pub use title_bar::title_bar;

use nsh_core::prelude::*;

use crate::app_state::Ui;
use crate::components::{button, pix, scaled};
use crate::palette::*;

pub fn content(ui: &Ui) -> impl IntoElement {
    let z = ui.zoom;
    let ui = ui.clone();
    view().flex_col().flex_1().min_h(px(0.0)).child(catch_error(
        move || content_view(&ui),
        move |_, reset| {
            view()
                .flex_col()
                .p(scaled(&z, 14.0))
                .gap(scaled(&z, 8.0))
                .child(pix(move || t!("report.page_failed"), 13.0, DANGER, &z))
                .child(view().flex_row().child(button(
                    &z,
                    move || t!("common.refresh"),
                    true,
                    move || reset.reset(),
                )))
        },
    ))
}

fn content_view(ui: &Ui) -> View {
    let z = ui.zoom;
    let selected = ui.page;
    let browser = ui.clone();
    let cur = ui.clone();
    let installed = ui.clone();
    let other = ui.clone();
    view().flex_col().flex_1().bg(theme_color(BG)).child(
        when(
            move || selected.get() == nav::BROWSE,
            move || crate::pages::mod_browser(&browser).into_element(),
        )
        .otherwise(move || {
            let cur = cur.clone();
            let installed = installed.clone();
            let other = other.clone();
            when(
                move || selected.get() == nav::CUR,
                move || crate::pages::cur(&cur).into_element(),
            )
            .otherwise(move || {
                let installed = installed.clone();
                let other = other.clone();
                when(
                    move || selected.get() == nav::LOCAL,
                    move || crate::pages::local_mods(&installed),
                )
                .otherwise(move || {
                    let ui = &other;
                    let mut pages = view().flex_col().gap(scaled(&z, 12.0)).p(scaled(&z, 12.0));
                    for entry in nav::NAV.iter() {
                        if entry.id != nav::BROWSE
                            && entry.id != nav::CUR
                            && entry.id != nav::LOCAL
                            && let nav::NavKind::Page(render) = &entry.kind
                        {
                            pages = pages.child(page_region(ui, entry.id, *render));
                        }
                    }
                    scroll().flex_1().child(pages)
                })
            })
        }),
    )
}

fn page_region(ui: &Ui, id: &'static str, render: fn(&Ui) -> AnyElement) -> impl IntoElement {
    let condition = ui.clone();
    let page = ui.clone();
    when(move || condition.page.get() == id, move || render(&page))
}

//! The shell around the pages: sidebar, title bar and status line.

mod frame_edges;
pub(crate) mod icon_masks;
pub(crate) mod keyboard;
pub mod nav;
mod pacman_modal;
mod sidebar;
mod statusline;
mod task_cards;
mod task_center;
mod title_bar;

pub use frame_edges::frame_edges;
pub use pacman_modal::{batch_transaction_bar, pacman_modal};
pub use sidebar::sidebar;
pub use statusline::{console_status_bar, notice_toast};
pub use task_center::task_drawer;
pub use title_bar::title_bar;

use nsh_core::element::shaders_available;
use nsh_core::prelude::*;

use crate::app_state::Ui;
use crate::components::shaders::workspace_grid_shader;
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
    let logs = ui.clone();
    let other = ui.clone();
    let grid_failed = signal(false);
    view()
        .relative()
        .overflow_hidden()
        .flex_col()
        .flex_1()
        .bg(theme_color(BG))
        .child(when(
            move || shaders_available() && !grid_failed.get(),
            move || {
                let Some(initial) = workspace_grid_shader(current_palette().is_console()) else {
                    return view().into_element();
                };
                shader()
                    .source(move || {
                        workspace_grid_shader(current_palette().is_console())
                            .unwrap_or_else(|| initial.clone())
                    })
                    .on_error(move |_: &nsh_core::element::ShaderErrorEvent| grid_failed.set(true))
                    .absolute()
                    .inset_0()
                    .pointer_events(PointerEvents::None)
                    .into_element()
            },
        ))
        .child(
            when(
                move || selected.get() == nav::BROWSE,
                move || crate::pages::mod_browser(&browser).into_element(),
            )
            .otherwise(move || {
                let cur = cur.clone();
                let installed = installed.clone();
                let logs = logs.clone();
                let other = other.clone();
                when(
                    move || selected.get() == nav::CUR,
                    move || crate::pages::cur(&cur).into_element(),
                )
                .otherwise(move || {
                    let installed = installed.clone();
                    let logs = logs.clone();
                    let other = other.clone();
                    when(
                        move || selected.get() == nav::LOCAL,
                        move || crate::pages::local_mods(&installed),
                    )
                    .otherwise(move || {
                        let logs = logs.clone();
                        let other = other.clone();
                        when(
                            move || selected.get() == nav::LOGS,
                            move || crate::pages::logs(&logs).into_element(),
                        )
                        .otherwise(move || {
                            let ui = &other;
                            let mut pages =
                                view().flex_col().gap(scaled(&z, 12.0)).p(scaled(&z, 12.0));
                            for entry in nav::NAV.iter() {
                                if entry.id != nav::BROWSE
                                    && entry.id != nav::CUR
                                    && entry.id != nav::LOCAL
                                    && entry.id != nav::LOGS
                                    && let nav::NavKind::Page(render) = &entry.kind
                                {
                                    pages = pages.child(page_region(ui, entry.id, *render));
                                }
                            }
                            scroll().flex_1().child(pages)
                        })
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

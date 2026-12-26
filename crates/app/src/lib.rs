//! Cuprum app crate: the nsh root component and the shell it renders.

#![allow(
    clippy::items_after_test_module,
    reason = "UI modules keep helper views below their inline test modules"
)]

mod app_state;
mod components;
mod i18n;
mod pages;
mod palette;
mod setup;
mod shell;

use nsh_core::desktop::{WindowAttributes, WindowFrameStyle};
use nsh_core::element::desktop::window;
use nsh_core::prelude::*;

use crate::app_state::Ui;
use crate::palette::{BG, theme_color};

#[native_module("cuprum/native")]
fn native(registry: &mut Registry) {
    registry.assets(assets!());
    registry.register::<App>();
}

#[component]
pub fn App() -> impl IntoElement {
    let mut attrs = WindowAttributes::default();
    attrs.frame = Some(WindowFrameStyle::None);
    window()
        .id("main")
        .title("Cuprum")
        .default_size(size(px(1100.0), px(720.0)))
        .attributes(attrs)
        .content(app_content)
}

fn app_content() -> impl IntoElement {
    let ui = Ui::new();
    crate::components::install_scrollbars(ui.zoom);
    ui.start_background_tasks();
    let keyboard = shell::keyboard::Keyboard::new(&ui);
    provide_context(keyboard);
    let window_width = signal(0.0);

    let setup_open = ui.setup.open;
    let shell_ui = ui.clone();
    let setup_ui = ui.clone();
    let mut root = view()
        .flex_col()
        .size_full()
        .on_layout(move |bounds: &Bounds<Points>| {
            if window_width.get_untracked() != bounds.size.width.0 {
                window_width.set(bounds.size.width.0);
            }
        })
        .bg(theme_color(BG))
        .child(shell::title_bar(&ui, window_width))
        .child(
            when(move || setup_open.get(), move || setup::wizard(&setup_ui)).otherwise(move || {
                view()
                    .flex_row()
                    .flex_1()
                    .min_h(px(0.0))
                    .child(shell::sidebar(&shell_ui, window_width))
                    .child(view().flex_col().flex_1().child(shell::content(&shell_ui)))
                    .child(shell::notice_toast(&shell_ui))
            }),
        )
        .child(keyboard.hint(ui.zoom, false))
        .child(shell::task_drawer(&ui, window_width))
        .child(pages::delete_overlay(&ui))
        .child(pages::bepinex_overlay(&ui));
    for edge in shell::frame_edges(&ui) {
        root = root.child(edge);
    }
    root
}

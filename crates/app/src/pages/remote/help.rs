use nsh_core::prelude::*;

use crate::app_state::Ui;
use crate::components::{button, pix, rise_in, scaled, wrap_row};
use crate::i18n::FOLLOW_SYSTEM;
use crate::palette::{BORDER_DIM, SURFACE_RAISED, TEXT, TEXT_MUTED, theme_color};

const POLICIES: &str = "https://github.com/Cuprum-Unknown/Cuprum-Store/blob/main/cur/POLICIES.md";
const POLICIES_ZH: &str =
    "https://github.com/Cuprum-Unknown/Cuprum-Store/blob/main/cur/POLICIES.zh-CN.md";
const CONTRIBUTING: &str = "https://github.com/Cuprum-Unknown/Cuprum-Store/blob/main/cur/README.md";

pub(super) fn section(ui: &Ui, help_open: Signal<bool>) -> View {
    let z = ui.zoom;
    let policies_ui = ui.clone();
    let contributing_ui = ui.clone();
    view()
        .flex_col()
        .gap(scaled(&z, 10.0))
        .p(scaled(&z, 10.0))
        .bg(theme_color(SURFACE_RAISED))
        .border(scaled(&z, 1.0))
        .border_color(theme_color(BORDER_DIM))
        .bind_motion(&rise_in())
        .child(
            wrap_row(&z, 8.0)
                .justify_between()
                .child(pix(move || t!("cur.help"), 13.0, TEXT, &z).role(AccessibilityRole::Header))
                .child(button(
                    &z,
                    move || t!("common.close"),
                    true,
                    move || {
                        help_open.set(false);
                    },
                )),
        )
        .child(
            view()
                .flex_row()
                .flex_wrap()
                .gap(scaled(&z, 12.0))
                .child(topic(
                    &z,
                    "cur.help_policies",
                    "cur.help_policies_summary",
                    button(
                        &z,
                        move || t!("cur.help_open_policies"),
                        true,
                        move || {
                            let chinese = policies_ui.settings.with(|settings| {
                                settings.language == "zh-CN"
                                    || (settings.language == FOLLOW_SYSTEM
                                        && locale().language() == "zh")
                            });
                            policies_ui.open_link(if chinese { POLICIES_ZH } else { POLICIES });
                        },
                    )
                    .role(AccessibilityRole::Link),
                ))
                .child(topic(
                    &z,
                    "cur.help_contributing",
                    "cur.help_contributing_summary",
                    button(
                        &z,
                        move || t!("cur.help_open_contributing"),
                        true,
                        move || {
                            contributing_ui.open_link(CONTRIBUTING);
                        },
                    )
                    .role(AccessibilityRole::Link),
                )),
        )
}

fn topic(z: &Signal<u8>, title: &'static str, summary: &'static str, link: Text) -> View {
    view()
        .flex_col()
        .flex_1()
        .basis(scaled(z, 220.0))
        .min_w(px(0.0))
        .max_w(percentage(1.0))
        .items_start()
        .gap(scaled(z, 4.0))
        .child(pix(move || t!(title), 12.0, TEXT, z).role(AccessibilityRole::Header))
        .child(pix(move || t!(summary), 11.0, TEXT_MUTED, z))
        .child(link)
}

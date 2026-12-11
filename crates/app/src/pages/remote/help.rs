use nsh_core::prelude::*;

use crate::app_state::Ui;
use crate::components::{button, pix, rise_in, scaled};
use crate::i18n::FOLLOW_SYSTEM;
use crate::palette::{BORDER_DIM, TEXT, TEXT_MUTED, theme_color};

const POLICIES: &str = "https://github.com/Cuprum-Unknown/Cuprum-Store/blob/main/cur/POLICIES.md";
const POLICIES_ZH: &str =
    "https://github.com/Cuprum-Unknown/Cuprum-Store/blob/main/cur/POLICIES.zh-CN.md";
const CONTRIBUTING: &str = "https://github.com/Cuprum-Unknown/Cuprum-Store/blob/main/cur/README.md";

pub(super) fn section(ui: &Ui) -> View {
    let z = ui.zoom;
    let policies_ui = ui.clone();
    let contributing_ui = ui.clone();
    view()
        .flex_col()
        .gap(scaled(&z, 12.0))
        .p(scaled(&z, 12.0))
        .border(scaled(&z, 1.0))
        .border_color(theme_color(BORDER_DIM))
        .bind_motion(&rise_in())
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
                            || (settings.language == FOLLOW_SYSTEM && locale().language() == "zh")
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
        ))
}

fn topic(z: &Signal<u8>, title: &'static str, summary: &'static str, link: Text) -> View {
    view()
        .flex_col()
        .items_start()
        .gap(scaled(z, 4.0))
        .child(pix(move || t!(title), 14.0, TEXT, z).role(AccessibilityRole::Header))
        .child(pix(move || t!(summary), 12.0, TEXT_MUTED, z))
        .child(link)
}

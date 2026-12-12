//! Download or configure the EasyTier runtime used for multiplayer.

use nsh_core::prelude::*;

use crate::app_state::{Operation, Ui};
use crate::components::{button, pix, pix_c, text_input};
use crate::palette::*;

use super::{actions, section};

pub(super) fn multiplayer(ui: &Ui) -> View {
    let z = ui.zoom;
    let mp = ui.mp;
    let controls = ui.clone();
    let report = ui.clone();
    let open = ui.clone();
    section(&z)
        .child(pix(move || t!("multiplayer.setup_panel"), 14.0, TEXT, &z))
        .child(pix_c(
            move || {
                if mp.core_ready.get() {
                    t!("multiplayer.core_ready")
                } else {
                    t!("multiplayer.core_required")
                }
            },
            12.0,
            theme_color_with(move || if mp.core_ready.get() { ACCENT } else { WARN }),
            &z,
        ))
        .child(pix(
            move || t!("multiplayer.setup_note"),
            11.0,
            TEXT_MUTED,
            &z,
        ))
        .child(pix(move || t!("multiplayer.core_path"), 12.0, TEXT, &z))
        .child(
            text_input(&z)
                .value(mp.core_path)
                .placeholder(move || t!("multiplayer.core_path_placeholder"))
                .on_change(move |text: &str| mp.core_path.set(text.to_owned())),
        )
        .child(pix(
            move || t!("multiplayer.core_path_hint"),
            11.0,
            TEXT_MUTED,
            &z,
        ))
        .child(dynamic(move || {
            let can_change = !mp.is_busy() && !mp.running();
            let save = controls.clone();
            let clear = controls.clone();
            let download = controls.clone();
            actions(&z)
                .child(button(
                    &z,
                    move || t!("multiplayer.core_download"),
                    can_change && !mp.core_ready.get(),
                    move || download.mp_download_core(),
                ))
                .child(button(
                    &z,
                    move || t!("multiplayer.core_save"),
                    can_change,
                    move || save.mp_save_core(),
                ))
                .child(button(
                    &z,
                    move || t!("multiplayer.core_clear"),
                    can_change,
                    move || clear.mp_clear_core(),
                ))
        }))
        .child(when(
            move || mp.configuring_core(),
            move || pix(move || t!("multiplayer.busy_core"), 11.0, ACCENT, &z),
        ))
        .child(when(
            move || !mp.core_error.get().is_empty(),
            move || pix(move || t!(mp.core_error.get()), 11.0, WARN, &z),
        ))
        .child(when(
            move || report.has_report(Operation::EasyTier),
            move || {
                let ui = open.clone();
                actions(&z).child(button(
                    &z,
                    move || t!("report.open"),
                    true,
                    move || ui.focus_report(Operation::EasyTier),
                ))
            },
        ))
}

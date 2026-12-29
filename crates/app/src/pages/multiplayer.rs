//! Multiplayer state-machine view: conditional permission banner, Idle dual cards, Active telemetry.

mod connection;
mod game;
mod lobby;
mod room;

use cuprum_core::multiplayer::TunnelState;
use nsh_core::prelude::*;

use self::connection::status_card;
use self::game::bridge_bar;
use self::lobby::{forms, network_settings_drawer};
use self::room::room_card;
use crate::app_state::Ui;
use crate::components::{button, pix, scaled, wrap_row};
use crate::palette::*;
use crate::shell::nav;

pub fn multiplayer(ui: &Ui) -> impl IntoElement {
    let z = ui.zoom;
    let settings_open = signal(false);
    let bridge_ui = ui.clone();
    let status_mp = ui.mp;
    let status_ui = ui.clone();
    let setup_ui = ui.clone();
    let forms_ui = ui.clone();
    let permission_ui = ui.clone();
    let room_ui = ui.clone();
    let drawer_ui = ui.clone();
    let header_ui = ui.clone();
    let mp = ui.mp;

    view()
        .flex_col()
        .flex_1()
        .gap(scaled(&z, 12.0))
        .child(page_header(&header_ui, settings_open))
        .child(when(
            move || settings_open.get(),
            move || network_settings_drawer(&drawer_ui, settings_open),
        ))
        .child(when(
            move || !mp.running() && !mp.elevated.get(),
            move || permission_alert_bar(&permission_ui),
        ))
        .child(when(
            move || !mp.core_ready.get() && !mp.running(),
            move || {
                let ui = setup_ui.clone();
                wrap_row(&z, 8.0)
                    .p(scaled(&z, 10.0))
                    .bg(theme_color(SURFACE))
                    .border(scaled(&z, 1.0))
                    .border_color(theme_color(WARN))
                    .child(
                        pix(move || t!("multiplayer.core_required"), 12.0, WARN, &z)
                            .max_w(percentage(1.0)),
                    )
                    .child(button(
                        &z,
                        move || t!("multiplayer.open_settings"),
                        true,
                        move || {
                            ui.open_multiplayer_settings.set(true);
                            ui.page.set(nav::SETTINGS);
                        },
                    ))
            },
        ))
        .child(when(
            move || !mp.running() && mp.core_ready.get(),
            move || forms(&forms_ui),
        ))
        .child(when(
            move || room_ui.mp.running(),
            move || room_card(&room_ui),
        ))
        .child(when(
            move || {
                status_mp.is_busy()
                    || (!status_mp.error.get().is_empty()
                        && !matches!(
                            status_mp.error.get(),
                            "multiplayer.error_elevation" | "multiplayer.error_code"
                        ))
                    || matches!(status_mp.state.get(), TunnelState::Failed(_))
            },
            move || status_card(&status_ui),
        ))
        .child(bridge_bar(&bridge_ui))
}

fn page_header(ui: &Ui, settings_open: Signal<bool>) -> View {
    let z = ui.zoom;
    let mp = ui.mp;
    let open_settings = ui.clone();
    wrap_row(&z, 8.0)
        .justify_between()
        .pb(scaled(&z, 8.0))
        .border_b(scaled(&z, 1.0))
        .border_b_color(theme_color(BORDER))
        .child(pix(move || nav::title(nav::MULTIPLAYER), 16.0, TEXT, &z))
        .child(
            wrap_row(&z, 8.0)
                .child(when(
                    move || mp.elevated.get(),
                    move || {
                        let ui = open_settings.clone();
                        view()
                            .px(scaled(&z, 6.0))
                            .py(scaled(&z, 2.0))
                            .border(scaled(&z, 1.0))
                            .border_color(theme_color(SUCCESS))
                            .cursor(Cursor::Pointer)
                            .on_press(move || {
                                ui.open_multiplayer_settings.set(true);
                                ui.page.set(nav::SETTINGS);
                            })
                            .child(pix("TUN: OK", 10.0, SUCCESS, &z))
                    },
                ))
                .child(button(
                    &z,
                    move || t!("multiplayer.network_settings"),
                    true,
                    move || settings_open.update(|open| *open = !*open),
                )),
        )
}

fn permission_alert_bar(ui: &Ui) -> View {
    let z = ui.zoom;
    let guide_ui = ui.clone();
    wrap_row(&z, 8.0)
        .justify_between()
        .p(scaled(&z, 10.0))
        .bg(theme_color(SURFACE))
        .border(scaled(&z, 1.0))
        .border_color(theme_color(ACCENT))
        .child(
            pix(
                move || format!("! {}", t!("multiplayer.state_elevation")),
                11.0,
                ACCENT,
                &z,
            )
            .max_w(percentage(1.0)),
        )
        .child(issue_button(&guide_ui, "multiplayer-permission"))
}

fn issue_button(ui: &Ui, issue: &'static str) -> Text {
    let open = ui.task_open;
    let focus = ui.task_focus;
    button(
        &ui.zoom,
        move || t!("multiplayer.view_guide"),
        true,
        move || {
            focus.set(Some(issue));
            open.set(true);
        },
    )
}

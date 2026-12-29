//! Idle host/join cards and collapsible network settings drawer.

use cuprum_core::multiplayer::DEFAULT_GAME_PORT;
use nsh_core::prelude::*;

use crate::app_state::{Ui, host_port, port_mismatch, port_source_key};
use crate::components::{border_w, button, pix, primary_button, scaled, text_input, wrap_row};
use crate::palette::*;
use crate::shell::nav;

pub(super) fn forms(ui: &Ui) -> View {
    let z = ui.zoom;
    view()
        .flex_row()
        .flex_wrap()
        .gap(scaled(&z, 12.0))
        .child(
            host_card(ui)
                .basis(scaled(&z, 220.0))
                .max_w(percentage(1.0)),
        )
        .child(
            join_card(ui)
                .basis(scaled(&z, 220.0))
                .max_w(percentage(1.0)),
        )
}

pub(super) fn lobby_card(z: Signal<u8>, title: &'static str, accent: ColorRole) -> View {
    view()
        .flex_col()
        .flex_1()
        .min_w(px(0.0))
        .gap(scaled(&z, 10.0))
        .p(scaled(&z, 14.0))
        .bg(theme_color(SURFACE))
        .border(border_w(&z))
        .border_color(theme_color(BORDER))
        .border_t(scaled(&z, 3.0))
        .border_t_color(theme_color(accent))
        .child(pix(move || t!(title), 14.0, TEXT, &z))
}

fn host_card(ui: &Ui) -> View {
    let z = ui.zoom;
    let mp = ui.mp;
    let action = ui.clone();
    lobby_card(z, "multiplayer.host_panel", ACCENT)
        .child(pix(
            move || t!("multiplayer.host_hint"),
            11.0,
            TEXT_MUTED,
            &z,
        ))
        .child(
            view().flex_row().child(
                when(
                    move || !mp.is_busy() && mp.elevated.get(),
                    move || {
                        let action = action.clone();
                        primary_button(
                            &z,
                            move || t!("multiplayer.host"),
                            true,
                            move || action.mp_host(),
                        )
                    },
                )
                .otherwise(move || {
                    primary_button(&z, move || t!("multiplayer.host"), false, || {})
                }),
            ),
        )
}

fn join_card(ui: &Ui) -> View {
    let z = ui.zoom;
    let mp = ui.mp;
    let action = ui.clone();
    lobby_card(z, "multiplayer.join_panel", INFO)
        .child(
            view()
                .flex_row()
                .items_center()
                .gap(scaled(&z, 6.0))
                .child(pix(">", 12.0, ACCENT, &z))
                .child(code_input(&z, mp.code)),
        )
        .child(when(
            move || mp.error.get() == "multiplayer.error_code",
            move || pix(move || t!("multiplayer.error_code"), 11.0, DANGER, &z),
        ))
        .child(
            view().flex_row().child(
                when(
                    move || !mp.is_busy() && mp.elevated.get(),
                    move || {
                        let action = action.clone();
                        button(
                            &z,
                            move || t!("multiplayer.join"),
                            true,
                            move || action.mp_join(),
                        )
                        .border_color(theme_color(INFO))
                        .text_color(theme_color(INFO))
                    },
                )
                .otherwise(move || button(&z, move || t!("multiplayer.join"), false, || {})),
            ),
        )
}

pub(super) fn network_settings_drawer(ui: &Ui, open: Signal<bool>) -> View {
    let z = ui.zoom;
    let mp = ui.mp;
    let bridge = ui.bridge;
    let settings_ui = ui.clone();
    view()
        .flex_col()
        .gap(scaled(&z, 10.0))
        .p(scaled(&z, 12.0))
        .bg(theme_color(SURFACE))
        .border(scaled(&z, 1.0))
        .border_color(theme_color(BORDER_DIM))
        .child(
            wrap_row(&z, 8.0)
                .justify_between()
                .child(pix(
                    move || t!("multiplayer.network_settings"),
                    12.0,
                    TEXT,
                    &z,
                ))
                .child(
                    wrap_row(&z, 6.0)
                        .child(button(
                            &z,
                            move || t!("multiplayer.open_settings"),
                            true,
                            move || {
                                settings_ui.open_multiplayer_settings.set(true);
                                settings_ui.page.set(nav::SETTINGS);
                            },
                        ))
                        .child(button(
                            &z,
                            move || t!("common.close"),
                            true,
                            move || open.set(false),
                        )),
                ),
        )
        .child(pix(
            move || {
                let choice = host_port(&bridge.get(), &mp.port.get());
                t!(
                    "multiplayer.port_source",
                    port = choice.port,
                    source = t!(port_source_key(choice.source))
                )
            },
            11.0,
            INFO,
            &z,
        ))
        .child(
            wrap_row(&z, 16.0).child(port_field(ui)).child(
                view()
                    .flex_col()
                    .gap(scaled(&z, 6.0))
                    .child(field(
                        &z,
                        move || t!("multiplayer.guest_port"),
                        port_input(&z, mp.guest_port),
                    ))
                    .child(pix(
                        move || t!("multiplayer.guest_port_hint"),
                        10.0,
                        TEXT_MUTED,
                        &z,
                    )),
            ),
        )
}

fn field(
    z: &Signal<u8>,
    label: impl IntoReactive<SharedString>,
    control: impl IntoElement,
) -> View {
    view()
        .flex_col()
        .gap(scaled(z, 4.0))
        .child(pix(label, 10.0, TEXT_MUTED, z))
        .child(control)
}

fn port_input(z: &Signal<u8>, draft: Signal<String>) -> impl IntoElement {
    text_input(z)
        .value(draft)
        .placeholder(DEFAULT_GAME_PORT.to_string())
        .w(scaled(z, 90.0))
        .max_w(percentage(1.0))
        .on_change(move |text: &str| draft.set(text.to_owned()))
}

fn port_field(ui: &Ui) -> View {
    let z = ui.zoom;
    let mp = ui.mp;
    let bridge = ui.bridge;
    let redetect_ui = ui.clone();
    let adopt_ui = ui.clone();
    let issues = ui.clone();
    view()
        .flex_col()
        .gap(scaled(&z, 6.0))
        .child(field(
            &z,
            move || t!("multiplayer.port"),
            port_input(&z, mp.port),
        ))
        .child(
            view().flex_row().items_center().gap(scaled(&z, 8.0)).child(
                when(
                    move || !mp.is_busy(),
                    move || {
                        let redetect = redetect_ui.clone();
                        button(
                            &z,
                            move || t!("multiplayer.port_redetect"),
                            true,
                            move || redetect.mp_redetect_port(),
                        )
                    },
                )
                .otherwise(move || {
                    button(&z, move || t!("multiplayer.port_redetect"), false, || {})
                }),
            ),
        )
        .child(when(
            move || port_mismatch(&bridge.get(), &mp.port.get()).is_some(),
            move || {
                let adopt = adopt_ui.clone();
                view()
                    .flex_col()
                    .gap(scaled(&z, 6.0))
                    .child(pix(
                        move || {
                            let (manual, detected) =
                                port_mismatch(&bridge.get(), &mp.port.get()).unwrap_or_default();
                            t!(
                                "multiplayer.port_mismatch",
                                manual = manual,
                                detected = detected
                            )
                        },
                        10.0,
                        WARN,
                        &z,
                    ))
                    .child(
                        when(
                            move || !mp.is_busy(),
                            move || {
                                let adopt = adopt.clone();
                                button(
                                    &z,
                                    move || t!("multiplayer.port_adopt"),
                                    true,
                                    move || adopt.mp_adopt_detected_port(),
                                )
                            },
                        )
                        .otherwise(move || {
                            button(&z, move || t!("multiplayer.port_adopt"), false, || {})
                        }),
                    )
            },
        ))
        .child(when(
            move || !mp.port_error.get().is_empty(),
            move || super::issue_button(&issues, "multiplayer-game"),
        ))
        .child(pix(
            move || t!("multiplayer.port_hint", port = DEFAULT_GAME_PORT),
            10.0,
            TEXT_MUTED,
            &z,
        ))
}

fn code_input(z: &Signal<u8>, draft: Signal<String>) -> impl IntoElement {
    text_input(z)
        .value(draft)
        .placeholder(move || t!("multiplayer.code_placeholder"))
        .flex_1()
        .on_change(move |text: &str| draft.set(text.to_owned()))
}

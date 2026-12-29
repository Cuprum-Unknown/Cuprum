//! Active multiplayer telemetry panel: status header, peers table, and game handoff.

use cuprum_core::easytier::{EasyTierMember, PeerRoute};
use cuprum_core::multiplayer::{DEFAULT_GAME_PORT, RoomRole, TunnelState};
use nsh_core::prelude::*;

use super::game::game_section;
use crate::app_state::{MultiplayerUi, Ui};
use crate::components::{
    border_w, button, copy_button, danger_button, pix, pix_c, scaled, wrap_row,
};
use crate::palette::*;

pub(super) fn room_card(ui: &Ui) -> View {
    let z = ui.zoom;
    let mp = ui.mp;
    let leave_ui = ui.clone();
    let confirm_ui = ui.clone();
    let cancel_ui = ui.clone();
    let list_ui = ui.clone();
    let peers = each(mp.peers, peer_key, move |member, _| {
        peer_row(&list_ui, &member.get())
    });

    view()
        .flex_col()
        .gap(scaled(&z, 12.0))
        .p(scaled(&z, 14.0))
        .bg(theme_color(SURFACE))
        .border(border_w(&z))
        .border_color(theme_color(BORDER))
        .border_t(scaled(&z, 3.0))
        .border_t_color(theme_color(INFO))
        .child(
            wrap_row(&z, 10.0)
                .justify_between()
                .pb(scaled(&z, 8.0))
                .border_b(scaled(&z, 1.0))
                .border_b_color(theme_color(BORDER_DIM))
                .child(wrap_row(&z, 10.0).child(status_badge(&z, mp)).child(when(
                    move || mp.role.get() == RoomRole::Host,
                    move || room_code_row(&z, mp),
                )))
                .child(when(
                    move || !mp.leave_confirm.get(),
                    move || {
                        let leave = leave_ui.clone();
                        when(
                            move || !mp.is_busy(),
                            move || {
                                let leave = leave.clone();
                                danger_button(
                                    &z,
                                    move || t!("multiplayer.leave"),
                                    true,
                                    move || leave.mp_request_leave(),
                                )
                            },
                        )
                        .otherwise(move || {
                            danger_button(&z, move || t!("multiplayer.leave"), false, || {})
                        })
                    },
                )),
        )
        .child(when(
            move || mp.leave_confirm.get(),
            move || leave_confirm(&confirm_ui, &cancel_ui),
        ))
        .child(when(
            move || mp.role.get() == RoomRole::Host && mp.host_room_port.get().is_some(),
            move || {
                pix(
                    move || {
                        t!(
                            "multiplayer.room_port",
                            port = mp.host_room_port.get().unwrap_or(DEFAULT_GAME_PORT)
                        )
                    },
                    11.0,
                    SUCCESS,
                    &z,
                )
            },
        ))
        .child(
            view()
                .flex_col()
                .gap(scaled(&z, 4.0))
                .child(peers_header(&z))
                .child(when(
                    move || mp.peers.get().is_empty(),
                    move || {
                        view().py(scaled(&z, 6.0)).child(pix(
                            move || t!("multiplayer.peer_empty"),
                            11.0,
                            TEXT_MUTED,
                            &z,
                        ))
                    },
                ))
                .child(peers),
        )
        .child(game_section(ui))
}

fn status_badge(z: &Signal<u8>, mp: MultiplayerUi) -> View {
    let label = move || match (mp.role.get(), mp.state.get()) {
        (RoomRole::Host, TunnelState::Connected { .. }) => "HOSTING · CONNECTED",
        (RoomRole::Host, TunnelState::WaitingPeer) => "HOSTING · WAITING",
        (RoomRole::Guest, TunnelState::Connected { .. }) => "CONNECTED",
        (RoomRole::Guest, TunnelState::WaitingPeer) => "CONNECTING",
        (_, TunnelState::Failed(_)) => "FAILED",
        _ => "IDLE",
    };
    let color = move || match mp.state.get() {
        TunnelState::Connected { .. } => SUCCESS,
        TunnelState::WaitingPeer => INFO,
        TunnelState::Failed(_) => DANGER,
        TunnelState::Idle => TEXT_MUTED,
    };
    view()
        .px(scaled(z, 6.0))
        .py(scaled(z, 3.0))
        .border(scaled(z, 1.0))
        .border_color(theme_color_with(color))
        .child(pix_c(label, 10.0, theme_color_with(color), z))
}

fn room_code_row(z: &Signal<u8>, mp: MultiplayerUi) -> View {
    wrap_row(z, 8.0)
        .child(pix(move || mp.room.get(), 18.0, INFO, z).max_w(percentage(1.0)))
        .child(copy_button(z, "multiplayer.copy", move || {
            let code = mp.room.get();
            (!code.is_empty()).then_some(code)
        }))
}

fn peers_header(z: &Signal<u8>) -> View {
    view()
        .flex_row()
        .items_center()
        .gap(scaled(z, 8.0))
        .py(scaled(z, 4.0))
        .border_b(scaled(z, 1.0))
        .border_b_color(theme_color(BORDER_DIM))
        .child(pix(move || t!("multiplayer.col_peer"), 10.0, TEXT_MUTED, z).flex_1())
        .child(pix(move || t!("multiplayer.col_ip"), 10.0, TEXT_MUTED, z).w(scaled(z, 96.0)))
        .child(pix(move || t!("multiplayer.col_route"), 10.0, TEXT_MUTED, z).w(scaled(z, 80.0)))
        .child(pix(move || t!("multiplayer.col_latency"), 10.0, TEXT_MUTED, z).w(scaled(z, 54.0)))
}

fn peer_row(ui: &Ui, member: &EasyTierMember) -> View {
    let z = ui.zoom;
    let name = member.hostname.clone();
    let address = member
        .address
        .map(|address| address.to_string())
        .unwrap_or_else(|| "--".to_owned());
    let (route_label, route_color) = match member.route {
        PeerRoute::Local => (t!("multiplayer.peer_local"), INFO),
        PeerRoute::P2p => (t!("multiplayer.route_p2p"), SUCCESS),
        PeerRoute::Relay => (t!("multiplayer.route_relay"), ACCENT),
        PeerRoute::Unknown => ("--".to_owned(), TEXT_MUTED),
    };
    let latency = member
        .latency_ms
        .map(|ms| format!("{ms} ms"))
        .unwrap_or_else(|| "--".to_owned());

    view()
        .flex_row()
        .items_center()
        .gap(scaled(&z, 8.0))
        .py(scaled(&z, 5.0))
        .border_b(scaled(&z, 1.0))
        .border_b_color(theme_color(DIVIDER))
        .child(pix(name, 11.0, TEXT, &z).flex_1().min_w(px(0.0)).truncate())
        .child(pix(address, 11.0, TEXT_MUTED, &z).w(scaled(&z, 96.0)))
        .child(pix(route_label, 10.0, route_color, &z).w(scaled(&z, 80.0)))
        .child(pix(latency, 11.0, TEXT_MUTED, &z).w(scaled(&z, 54.0)))
}

fn leave_confirm(confirm_ui: &Ui, cancel_ui: &Ui) -> View {
    let z = confirm_ui.zoom;
    let confirm = confirm_ui.clone();
    let cancel = cancel_ui.clone();
    view()
        .flex_col()
        .gap(scaled(&z, 8.0))
        .p(scaled(&z, 8.0))
        .border(scaled(&z, 1.0))
        .border_color(theme_color(DANGER))
        .child(pix(move || t!("multiplayer.leave_warning"), 11.0, WARN, &z))
        .child(
            wrap_row(&z, 8.0)
                .child(danger_button(
                    &z,
                    move || t!("multiplayer.leave_confirm"),
                    true,
                    move || confirm.mp_leave(),
                ))
                .child(button(
                    &z,
                    move || t!("common.cancel"),
                    true,
                    move || cancel.mp_cancel_leave(),
                )),
        )
}

fn peer_key(member: &EasyTierMember) -> String {
    format!(
        "{}|{}|{:?}|{:?}",
        member.hostname,
        member
            .address
            .map(|address| address.to_string())
            .unwrap_or_default(),
        member.route,
        member.latency_ms
    )
}

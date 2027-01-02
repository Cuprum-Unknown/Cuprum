use std::sync::Arc;

use crate::app_state::Ui;
use crate::components::{
    border_w, button, danger_button, pix, primary_button, scaled, spinner, text_input, wrap_row,
};
use crate::palette::*;
use cuprum_core::hub::NativeRestorePlan;
use nsh_core::prelude::*;

#[derive(Clone, PartialEq, Eq)]
enum RestorePhase {
    Idle,
    Loading,
    Ready(Arc<NativeRestorePlan>),
    Applying,
    Error(String),
}

#[derive(Clone, Copy)]
pub(super) struct RestoreNativeState {
    phase: Signal<RestorePhase>,
}

impl RestoreNativeState {
    pub(super) fn new() -> Self {
        Self {
            phase: signal(RestorePhase::Idle),
        }
    }

    pub(super) fn is_open(self) -> bool {
        self.phase
            .with(|phase| !matches!(phase, RestorePhase::Idle))
    }
}

pub(super) fn open_restore_native(ui: &Ui, state: RestoreNativeState) {
    if ui.mod_files_busy() || ui.profiles.is_busy() {
        ui.notice.set(t!("notice.busy"));
        return;
    }
    state.phase.set(RestorePhase::Loading);
    let hub = ui.hub.clone();
    ui.spawn_worker(async move {
        let result = blocking(move || {
            let hub = hub.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
            hub.preview_restore_native_launch()
        })
        .await;
        match result {
            Ok(Ok(plan)) => state.phase.set(RestorePhase::Ready(Arc::new(plan))),
            Ok(Err(error)) => state.phase.set(RestorePhase::Error(error.to_string())),
            Err(error) => state.phase.set(RestorePhase::Error(error.to_string())),
        }
    });
}

fn confirm_restore_native(ui: &Ui, state: RestoreNativeState, plan: Arc<NativeRestorePlan>) {
    if ui.mod_files_busy() || ui.profiles.is_busy() {
        ui.notice.set(t!("notice.busy"));
        return;
    }
    state.phase.set(RestorePhase::Applying);
    let hub = ui.hub.clone();
    let worker_ui = ui.clone();
    ui.spawn_worker(async move {
        let result = blocking(move || {
            let mut hub = hub.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
            hub.restore_native_launch(&plan)
        })
        .await;
        match result {
            Ok(Ok(_report)) => {
                state.phase.set(RestorePhase::Idle);
                worker_ui.profiles_refresh();
                worker_ui.refresh_mods();
                worker_ui.notice.set(t!("profiles.restore_native_done"));
            }
            Ok(Err(error)) => state.phase.set(RestorePhase::Error(error.to_string())),
            Err(error) => state.phase.set(RestorePhase::Error(error.to_string())),
        }
    });
}

pub(super) fn restore_native_block(ui: &Ui, state: RestoreNativeState) -> View {
    let z = ui.zoom;
    let ui = ui.clone();
    view()
        .flex_col()
        .gap(scaled(&z, 8.0))
        .p(scaled(&z, 10.0))
        .bg(theme_color(SURFACE))
        .border(border_w(&z))
        .border_color(theme_color(WARN))
        .border_l(scaled(&z, 4.0))
        .border_l_color(theme_color(WARN))
        .child(pix(
            move || t!("profiles.restore_native_title"),
            13.0,
            WARN,
            &z,
        ))
        .child(dynamic(move || match state.phase.get() {
            RestorePhase::Idle => view(),
            RestorePhase::Loading => wrap_row(&z, 8.0).child(spinner(&z)).child(pix(
                move || t!("profiles.restore_native_loading"),
                11.0,
                TEXT_MUTED,
                &z,
            )),
            RestorePhase::Applying => wrap_row(&z, 8.0).child(spinner(&z)).child(pix(
                move || t!("profiles.restore_native_applying"),
                11.0,
                TEXT_MUTED,
                &z,
            )),
            RestorePhase::Error(error) => view()
                .flex_col()
                .gap(scaled(&z, 8.0))
                .child(pix(error, 11.0, DANGER, &z))
                .child(wrap_row(&z, 8.0).child(button(
                    &z,
                    move || t!("common.close"),
                    true,
                    move || state.phase.set(RestorePhase::Idle),
                ))),
            RestorePhase::Ready(plan) => {
                let path = plan.doorstop_path.display().to_string();
                let mode_key = if plan.has_original_backup {
                    "profiles.restore_native_mode_backup"
                } else {
                    "profiles.restore_native_mode_default"
                };
                let active_name = plan.active_profile_name.clone();
                let confirm_ui = ui.clone();
                let confirm_plan = plan.clone();
                let mut body = view()
                    .flex_col()
                    .gap(scaled(&z, 6.0))
                    .child(pix(
                        move || t!("profiles.restore_native_target", path = path.clone()),
                        11.0,
                        TEXT,
                        &z,
                    ))
                    .child(pix(move || t!(mode_key), 11.0, TEXT_MUTED, &z));
                if let Some(name) = active_name {
                    body = body.child(pix(
                        move || t!("profiles.restore_native_active", name = name.clone()),
                        11.0,
                        WARN,
                        &z,
                    ));
                }
                body.child(pix(
                    move || t!("profiles.restore_native_safe"),
                    11.0,
                    TEXT,
                    &z,
                ))
                .child(
                    wrap_row(&z, 8.0)
                        .child(danger_button(
                            &z,
                            move || t!("profiles.restore_native_confirm"),
                            true,
                            move || {
                                confirm_restore_native(&confirm_ui, state, confirm_plan.clone())
                            },
                        ))
                        .child(button(
                            &z,
                            move || t!("common.cancel"),
                            true,
                            move || state.phase.set(RestorePhase::Idle),
                        )),
                )
            }
        }))
}

fn inline_confirm_shell(
    z: &Signal<u8>,
    divider: bool,
    message: impl IntoElement,
    actions: View,
) -> View {
    let mut block = view().flex_col().gap(scaled(z, 6.0));
    if divider {
        block = block
            .pt(scaled(z, 6.0))
            .border_t(scaled(z, 1.0))
            .border_t_color(theme_color(DIVIDER));
    }
    block.child(message).child(actions)
}

fn confirm_action_block(
    z: &Signal<u8>,
    divider: bool,
    message: impl Fn() -> String + 'static,
    confirm_button: Text,
    on_cancel: impl Fn() + 'static,
) -> View {
    inline_confirm_shell(
        z,
        divider,
        pix(message, 11.0, WARN, z),
        wrap_row(z, 8.0).child(confirm_button).child(button(
            z,
            move || t!("common.cancel"),
            true,
            on_cancel,
        )),
    )
}

pub(super) fn apply_confirm_block(ui: &Ui, name: &str) -> View {
    let (z, name, count, ok, cancel) = (
        ui.zoom,
        name.to_owned(),
        ui.profiles.apply_count,
        ui.clone(),
        ui.clone(),
    );
    confirm_action_block(
        &z,
        true,
        move || {
            t!(
                "profiles.apply_warning",
                name = name.clone(),
                count = count.get()
            )
        },
        primary_button(
            &z,
            move || t!("profiles.apply"),
            true,
            move || ok.profiles_confirm_apply(),
        ),
        move || cancel.profiles_cancel_apply(),
    )
}

pub(super) fn remove_confirm_block(ui: &Ui, name: &str) -> View {
    let (z, name, ok, cancel) = (ui.zoom, name.to_owned(), ui.clone(), ui.clone());
    confirm_action_block(
        &z,
        true,
        move || t!("profiles.remove_warning", name = name.clone()),
        danger_button(
            &z,
            move || t!("common.delete"),
            true,
            move || ok.profiles_confirm_remove(),
        ),
        move || cancel.profiles_cancel_remove(),
    )
}

pub(super) fn rename_block(ui: &Ui, name: &str) -> View {
    let (z, name, draft, ok, cancel) = (
        ui.zoom,
        name.to_owned(),
        ui.profiles.rename_name,
        ui.clone(),
        ui.clone(),
    );
    inline_confirm_shell(
        &z,
        true,
        pix(
            move || t!("profiles.rename_hint", name = name.clone()),
            11.0,
            TEXT_MUTED,
            &z,
        ),
        wrap_row(&z, 8.0)
            .child(
                text_input(&z)
                    .flex_1()
                    .min_w(scaled(&z, 140.0))
                    .value(draft)
                    .on_change(move |text: &str| draft.set(text.to_owned()))
                    .placeholder(move || t!("profiles.name_placeholder")),
            )
            .child(primary_button(
                &z,
                move || t!("profiles.rename"),
                true,
                move || ok.profiles_confirm_rename(),
            ))
            .child(button(
                &z,
                move || t!("common.cancel"),
                true,
                move || cancel.profiles_cancel_rename(),
            )),
    )
}

pub(super) fn create_confirm_block(ui: &Ui) -> View {
    let (z, name, ok, cancel) = (ui.zoom, ui.profiles.create_confirm, ui.clone(), ui.clone());
    confirm_action_block(
        &z,
        false,
        move || t!("profiles.overwrite_warning", name = name.get()),
        danger_button(
            &z,
            move || t!("profiles.overwrite"),
            true,
            move || ok.profiles_confirm_create(),
        ),
        move || cancel.profiles_cancel_create(),
    )
}

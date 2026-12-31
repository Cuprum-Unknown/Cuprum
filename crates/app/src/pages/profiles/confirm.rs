use crate::app_state::Ui;
use crate::components::{button, danger_button, pix, primary_button, scaled, text_input, wrap_row};
use crate::palette::*;
use nsh_core::prelude::*;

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

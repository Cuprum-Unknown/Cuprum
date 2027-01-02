use std::path::Path;

use cuprum_core::install::Flavor;
use nsh_core::prelude::*;

use super::{game_folder_path, path_row, section};
use crate::app_state::Ui;
use crate::components::{ChoiceStyle, button, panel, pix, scaled, styled_choice};
use crate::pages::bepinex::{
    bepinex_actions, bepinex_flavor_button, bepinex_flavor_conflict, bepinex_installed_flavor,
    bepinex_progress, bepinex_status_line,
};
use crate::palette::*;

pub(super) fn game(ui: &Ui) -> View {
    let z = ui.zoom;
    let folder = ui.clone();
    let warn_folder = ui.clone();
    let detect = ui.clone();
    let browse = ui.clone();
    let rescan = ui.clone();
    let wizard = ui.clone();
    view()
        .flex_col()
        .gap(scaled(&z, 16.0))
        .child(panel(
            &z,
            move || t!("settings.game_folder"),
            section(&z)
                .child(path_row(&z, move || {
                    game_folder_path(&folder).unwrap_or_else(|| t!("common.not_set"))
                }))
                .child(when(
                    move || {
                        game_folder_path(&warn_folder).is_some_and(|path| {
                            !cuprum_core::paths::has_game_executable(Path::new(&path))
                        })
                    },
                    move || pix(move || t!("wizard.game.exe_missing"), 11.0, WARN, &z),
                ))
                .child(
                    view()
                        .flex_row()
                        .flex_wrap()
                        .gap(scaled(&z, 8.0))
                        .child(button(
                            &z,
                            move || t!("common.detect_game"),
                            true,
                            move || {
                                detect.detect_game();
                            },
                        ))
                        .child(button(
                            &z,
                            move || t!("wizard.game.browse"),
                            true,
                            move || {
                                browse.browse_game_folder();
                            },
                        ))
                        .child(button(
                            &z,
                            move || t!("common.rescan_mods"),
                            true,
                            move || {
                                rescan.refresh_mods();
                            },
                        )),
                )
                .child(pix(move || t!("settings.detect_note"), 11.0, TEXT_DIM, &z)),
        ))
        .child(bepinex(ui))
        .child(developer_mode(ui))
        .child(view().flex_row().child(button(
            &z,
            move || t!("settings.run_wizard"),
            true,
            move || crate::setup::open(&wizard),
        )))
}

fn bepinex(ui: &Ui) -> View {
    let z = ui.zoom;
    let bepinex_conflict = ui.clone();
    let bepinex_conflict_text = ui.clone();
    panel(
        &z,
        move || t!("settings.bepinex"),
        section(&z)
            .child(bepinex_status_line(&z, ui))
            .child(
                view()
                    .flex_row()
                    .flex_wrap()
                    .gap(scaled(&z, 8.0))
                    .child(bepinex_flavor_button(ui, Flavor::Lts, &z))
                    .child(bepinex_flavor_button(ui, Flavor::Experimental, &z)),
            )
            .child(when(
                move || bepinex_flavor_conflict(&bepinex_conflict),
                move || {
                    let conflict = bepinex_conflict_text.clone();
                    pix(
                        move || {
                            t!(
                                "bepinex.flavor_conflict",
                                installed = bepinex_installed_flavor(&conflict),
                                selected = conflict.bepinex_flavor.get().label()
                            )
                        },
                        10.0,
                        WARN,
                        &z,
                    )
                },
            ))
            .child(bepinex_actions(&z, ui))
            .child(bepinex_progress(&z, ui)),
    )
}

fn developer_mode(ui: &Ui) -> View {
    let z = ui.zoom;
    let enabled = ui.developer_mode;
    let on_ui = ui.clone();
    let off_ui = ui.clone();
    panel(
        &z,
        move || t!("settings.developer_mode"),
        section(&z)
            .child(
                view()
                    .flex_row()
                    .flex_wrap()
                    .gap(scaled(&z, 6.0))
                    .child(styled_choice(
                        ChoiceStyle::Setting,
                        &z,
                        move || t!("settings.developer_mode_on"),
                        move || enabled.get(),
                        move || on_ui.set_developer_mode(true),
                    ))
                    .child(styled_choice(
                        ChoiceStyle::Setting,
                        &z,
                        move || t!("settings.developer_mode_off"),
                        move || !enabled.get(),
                        move || off_ui.set_developer_mode(false),
                    )),
            )
            .child(pix(
                move || t!("settings.developer_mode_note"),
                11.0,
                TEXT_MUTED,
                &z,
            )),
    )
}

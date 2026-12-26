use nsh_core::prelude::*;

use super::{actions, section, settings_input};
use crate::app_state::Ui;
use crate::components::{button, danger_button, panel, pix, pix_c, scaled};
use crate::palette::*;

pub(super) fn services(ui: &Ui) -> View {
    view()
        .flex_col()
        .gap(scaled(&ui.zoom, 16.0))
        .child(nexus(ui))
        .child(github_proxy(ui))
        .child(cur_sources(ui))
        .child(github(ui))
}

fn nexus(ui: &Ui) -> View {
    let z = ui.zoom;
    let save = ui.clone();
    let test = ui.clone();
    let clear = ui.clone();
    let check = ui.nexus_key_check;
    let saved = ui.nexus_key_saved;
    panel(
        &z,
        move || t!("settings.nexus_key"),
        section(&z)
            .child(saved_status(&z, saved))
            .child(
                settings_input(&z, ui.nexus_key_draft, true)
                    .label(move || t!("settings.nexus_key"))
                    .placeholder(move || t!("settings.nexus_key_placeholder")),
            )
            .child(
                actions(&z)
                    .child(button(
                        &z,
                        move || t!("settings.save_key"),
                        true,
                        move || {
                            save.save_nexus_key();
                        },
                    ))
                    .child(button(
                        &z,
                        move || t!("settings.test_key"),
                        true,
                        move || test.validate_nexus_key(),
                    ))
                    .child(danger_button(
                        &z,
                        move || t!("settings.clear_key"),
                        true,
                        move || clear.clear_nexus_key(),
                    )),
            )
            .child(pix(move || check.get(), 11.0, TEXT, &z))
            .child(pix(
                move || {
                    t!(
                        "settings.nexus_key_note",
                        note = t!("settings.credential_protection")
                    )
                },
                11.0,
                TEXT_MUTED,
                &z,
            )),
    )
}

fn github_proxy(ui: &Ui) -> View {
    let z = ui.zoom;
    let proxy = ui.clone();
    let settings = ui.settings;
    panel(
        &z,
        move || t!("settings.github_proxy_title"),
        section(&z)
            .child(pix(
                move || t!("settings.github_proxy_note"),
                11.0,
                TEXT_MUTED,
                &z,
            ))
            .child(actions(&z).child(button(
                &z,
                move || {
                    if settings.get().github_proxy_fallback {
                        t!("settings.github_proxy_disable")
                    } else {
                        t!("settings.github_proxy_enable")
                    }
                },
                true,
                move || proxy.toggle_github_proxy_fallback(),
            ))),
    )
}

fn cur_sources(ui: &Ui) -> View {
    let z = ui.zoom;
    let id_draft = signal(String::new());
    let url_draft = signal(String::new());
    let add_ui = ui.clone();
    let list_ui = ui.clone();
    let settings = ui.settings;
    panel(
        &z,
        move || t!("cur.sources_title"),
        section(&z)
            .child(pix(move || t!("cur.sources_note"), 11.0, TEXT_MUTED, &z))
            .child(
                settings_input(&z, id_draft, false)
                    .placeholder(move || t!("cur.sources_id_placeholder")),
            )
            .child(
                settings_input(&z, url_draft, false)
                    .placeholder(move || t!("cur.sources_url_placeholder")),
            )
            .child(actions(&z).child(button(
                &z,
                move || t!("cur.sources_add"),
                true,
                move || {
                    if add_ui.add_cur_source(id_draft.get(), url_draft.get()) {
                        id_draft.set(String::new());
                        url_draft.set(String::new());
                    }
                },
            )))
            .child(dynamic(move || {
                let sources = settings.get().cur_sources;
                if sources.is_empty() {
                    return view().child(pix(
                        move || t!("cur.sources_empty"),
                        11.0,
                        TEXT_MUTED,
                        &z,
                    ));
                }
                let mut rows = view().flex_col().gap(scaled(&z, 6.0));
                for source in sources {
                    let toggle_ui = list_ui.clone();
                    let remove_ui = list_ui.clone();
                    let toggle_id = source.id.clone();
                    let remove_id = source.id.clone();
                    let enabled = source.enabled;
                    let label = format!("cur:{}/ · {}", source.id, source.catalog_url);
                    rows = rows.child(
                        actions(&z)
                            .justify_between()
                            .child(pix(
                                move || label.clone(),
                                11.0,
                                if enabled { TEXT } else { TEXT_MUTED },
                                &z,
                            ))
                            .child(
                                actions(&z)
                                    .child(button(
                                        &z,
                                        move || {
                                            if enabled {
                                                t!("cur.sources_disable")
                                            } else {
                                                t!("cur.sources_enable")
                                            }
                                        },
                                        true,
                                        move || {
                                            toggle_ui.toggle_cur_source(toggle_id.clone(), !enabled)
                                        },
                                    ))
                                    .child(danger_button(
                                        &z,
                                        move || t!("cur.sources_remove"),
                                        true,
                                        move || remove_ui.remove_cur_source(remove_id.clone()),
                                    )),
                            ),
                    );
                }
                rows
            })),
    )
}

fn github(ui: &Ui) -> View {
    let z = ui.zoom;
    let save = ui.clone();
    let test = ui.clone();
    let clear = ui.clone();
    let check = ui.github_token_check;
    let saved = ui.github_token_saved;
    panel(
        &z,
        move || t!("settings.github_key"),
        section(&z)
            .child(saved_status(&z, saved))
            .child(
                settings_input(&z, ui.github_token_draft, true)
                    .label(move || t!("settings.github_key"))
                    .placeholder(move || t!("settings.github_placeholder")),
            )
            .child(
                actions(&z)
                    .child(button(
                        &z,
                        move || t!("settings.save_token"),
                        true,
                        move || {
                            save.save_github_token();
                        },
                    ))
                    .child(button(
                        &z,
                        move || t!("settings.test_token"),
                        true,
                        move || test.validate_github_token(),
                    ))
                    .child(danger_button(
                        &z,
                        move || t!("settings.clear_token"),
                        true,
                        move || clear.clear_github_token(),
                    )),
            )
            .child(pix(move || check.get(), 11.0, TEXT, &z))
            .child(pix(
                move || {
                    t!(
                        "settings.github_key_note",
                        note = t!("settings.credential_protection")
                    )
                },
                11.0,
                TEXT_MUTED,
                &z,
            )),
    )
}

fn saved_status(z: &Signal<u8>, saved: Signal<bool>) -> Text {
    pix_c(
        move || {
            if saved.get() {
                t!("settings.credential_saved")
            } else {
                t!("common.not_set")
            }
        },
        11.0,
        theme_color_with(move || if saved.get() { ACCENT } else { TEXT_MUTED }),
        z,
    )
}

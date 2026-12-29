use nsh_core::prelude::*;

use super::{actions, section, settings_input};
use crate::app_state::Ui;
use crate::components::{
    button, danger_button, panel, pix, pix_c, primary_button, scaled, spinner,
};
use crate::palette::*;
use crate::shell::nav;

pub(super) fn services(ui: &Ui) -> View {
    view()
        .flex_col()
        .gap(scaled(&ui.zoom, 16.0))
        .child(github_account(ui))
        .child(github_proxy(ui))
        .child(cur_sources(ui))
}

fn github_account(ui: &Ui) -> View {
    let z = ui.zoom;
    let body_ui = ui.clone();
    panel(
        &z,
        move || t!("github.title"),
        section(&z)
            .child(pix(move || t!("github.note"), 11.0, TEXT_MUTED, &z))
            .child(dynamic(move || github_account_body(&body_ui)))
            .child(pix(
                move || t!("settings.credential_protection"),
                10.0,
                TEXT_DIM,
                &z,
            )),
    )
}

fn github_account_body(ui: &Ui) -> View {
    let z = ui.zoom;
    let error = ui.github.auth_error;
    let mut body = view().flex_col().gap(scaled(&z, 8.0));

    if ui.github.signed_in.get() {
        let login = ui.github.login.get().unwrap_or_else(|| "GitHub".to_owned());
        let gist_url = ui.github.gist_url.get();
        let profiles_ui = ui.clone();
        let open_gist_ui = ui.clone();
        let logout_ui = ui.clone();
        let mut row = actions(&z).child(button(
            &z,
            move || t!("github.open_profiles"),
            true,
            move || profiles_ui.page.set(nav::PROFILES),
        ));
        if let Some(url) = gist_url {
            row = row.child(button(
                &z,
                move || t!("github.open_gist"),
                true,
                move || open_gist_ui.open_link(&url),
            ));
        }
        row = row.child(danger_button(
            &z,
            move || t!("github.sign_out"),
            true,
            move || logout_ui.github_logout(),
        ));
        body = body
            .child(pix_c(
                move || t!("github.signed_in_as", login = login.clone()),
                12.0,
                theme_color(ACCENT),
                &z,
            ))
            .child(row);
    } else if let Some(flow) = ui.github.device_flow.get() {
        let code = flow.user_code.clone();
        let copy_ui = ui.clone();
        let cancel_ui = ui.clone();
        body = body
            .child(pix(
                move || t!("github.device_instructions"),
                11.0,
                TEXT,
                &z,
            ))
            .child(pix_c(move || code.clone(), 16.0, theme_color(ACCENT), &z))
            .child(
                actions(&z)
                    .child(primary_button(
                        &z,
                        move || t!("github.copy_and_open"),
                        true,
                        move || copy_ui.github_copy_and_open_device(),
                    ))
                    .child(button(
                        &z,
                        move || t!("common.cancel"),
                        true,
                        move || cancel_ui.github_cancel_login(),
                    ))
                    .child(spinner(&z)),
            );
    } else {
        let busy = ui.github.auth_busy.get();
        let configured = ui.github.client_id_configured.get();
        let login_ui = ui.clone();
        body = body
            .child(
                actions(&z)
                    .child(primary_button(
                        &z,
                        move || t!("github.sign_in"),
                        !busy && configured,
                        move || login_ui.github_start_login(),
                    ))
                    .child(when(move || busy, move || spinner(&z))),
            )
            .child(when(
                move || !configured,
                move || pix(move || t!("github.client_id_missing"), 11.0, WARN, &z),
            ));
    }

    body.child(when(
        move || !error.get().is_empty(),
        move || pix(move || error.get(), 11.0, DANGER, &z),
    ))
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

//! Saved deployment profiles, single-row toolbar, inline create drawer, and compact Gist backups.

use super::cupkg;
use crate::app_state::{CupkgSource, ProfileRow, Ui};
use crate::components::{
    action_menu, action_menu_item, border_w, button, danger_button, pix, pixel_icon, pixel_icon_16,
    primary_button, scaled, spinner, text_input, wrap_row,
};
use crate::palette::*;
use crate::shell::{icon_masks, nav};
use cuprum_core::github_gist::GistBackupEntry;
use nsh_core::prelude::*;

pub fn profiles(ui: &Ui) -> impl IntoElement {
    let z = ui.zoom;
    let create_open = signal(false);
    let list_ui = ui.clone();
    let gist_ui = ui.clone();
    let pack_ui = ui.clone();
    let pack = ui.profiles.cupkg;
    view().flex_col().flex_1().gap(scaled(&z, 12.0)).child(
        when(
            move || pack.source.with(Option::is_some),
            move || cupkg::editor(&pack_ui),
        )
        .otherwise(move || {
            view()
                .flex_col()
                .gap(scaled(&z, 14.0))
                .child(profile_section(&list_ui, create_open))
                .child(gist_section(&gist_ui))
        }),
    )
}

fn profile_section(ui: &Ui, create_open: Signal<bool>) -> View {
    let z = ui.zoom;
    let rows = ui.profiles.rows;
    let list_ui = ui.clone();
    let missing_active = ui.clone();
    let setup_ui = ui.clone();
    let error_watch = ui.clone();
    let error_ui = ui.clone();
    let create_ui = ui.clone();

    view()
        .flex_col()
        .gap(scaled(&z, 10.0))
        .child(top_toolbar(ui, create_open))
        .child(when(
            move || create_open.get(),
            move || inline_create_bar(&create_ui, create_open),
        ))
        .child(when(
            move || {
                !missing_active
                    .profiles
                    .rows
                    .with(|rows| rows.iter().any(|row| row.active))
            },
            move || setup_profile(&setup_ui),
        ))
        .child(when(
            move || {
                let (key, detail) = error_watch.profiles.error.get();
                !key.is_empty() || !detail.is_empty()
            },
            move || {
                let (key, detail) = error_ui.profiles.error.get();
                let text = match (key.is_empty(), detail.is_empty()) {
                    (true, _) => detail,
                    (false, true) => t!(key),
                    (false, false) => format!("{}\n{detail}", t!(key)),
                };
                pix(text, 11.0, DANGER, &z)
            },
        ))
        .child(when(
            move || rows.with(Vec::is_empty),
            move || {
                view()
                    .flex_row()
                    .items_center()
                    .gap(scaled(&z, 10.0))
                    .p(scaled(&z, 14.0))
                    .bg(theme_color(SURFACE))
                    .border(scaled(&z, 1.0))
                    .border_color(theme_color(BORDER_DIM))
                    .child(pixel_icon_16(
                        icon_masks::EMPTY_BOX_16,
                        theme_color(TEXT_MUTED),
                        &z,
                    ))
                    .child(pix(move || t!("profiles.empty"), 11.0, TEXT_MUTED, &z))
            },
        ))
        .child(view().flex_col().gap(scaled(&z, 8.0)).child(each(
            rows,
            |row| row.name.clone(),
            move |row, _| {
                let ui = list_ui.clone();
                dynamic(move || profile_row(&ui, &row.get()))
            },
        )))
}

fn top_toolbar(ui: &Ui, create_open: Signal<bool>) -> View {
    let z = ui.zoom;
    let rows = ui.profiles.rows;
    let import_ui = ui.clone();
    let index_ui = ui.clone();
    let refresh_ui = ui.clone();
    let gc_ui = ui.clone();
    let rollback_ui = ui.clone();

    wrap_row(&z, 8.0)
        .justify_between()
        .pb(scaled(&z, 8.0))
        .border_b(border_w(&z))
        .border_b_color(theme_color(BORDER))
        .child(
            wrap_row(&z, 8.0)
                .child(pix(move || nav::title(nav::PROFILES), 16.0, TEXT, &z))
                .child(pix(
                    move || t!("profiles.count", count = rows.with(Vec::len)),
                    11.0,
                    TEXT_MUTED,
                    &z,
                )),
        )
        .child(
            wrap_row(&z, 6.0)
                .child(
                    button(
                        &z,
                        move || t!("profiles.new_button"),
                        true,
                        move || create_open.update(|open| *open = !*open),
                    )
                    .border_color(theme_color(ACCENT))
                    .text_color(theme_color(ACCENT)),
                )
                .child(button(
                    &z,
                    move || t!("cupkg.import"),
                    true,
                    move || import_ui.pick_cupkg(CupkgSource::Import),
                ))
                .child(button(
                    &z,
                    move || t!("cupkg.index"),
                    true,
                    move || index_ui.pick_cupkg(CupkgSource::Index),
                ))
                .child(button(
                    &z,
                    move || t!("common.refresh"),
                    true,
                    move || refresh_ui.profiles_refresh(),
                ))
                .child(maintenance_menu(&z, gc_ui, rollback_ui)),
        )
}

fn maintenance_menu(z: &Signal<u8>, gc_ui: Ui, rollback_ui: Ui) -> impl IntoElement {
    let z = *z;
    let can_rollback = cfg!(any(target_os = "linux", windows));
    action_menu(&z, move || t!("profiles.maintenance"))
        .trigger(
            view()
                .flex_row()
                .items_center()
                .gap(scaled(&z, 5.0))
                .px(scaled(&z, 8.0))
                .py(scaled(&z, 4.0))
                .bg(theme_color(SURFACE))
                .border(border_w(&z))
                .border_color(theme_color(BORDER))
                .hover(|s| {
                    s.bg(theme_color(INVERSE_BG))
                        .border_color(theme_color(ACCENT))
                })
                .cursor(Cursor::Pointer)
                .child(pix(move || t!("profiles.maintenance"), 12.0, TEXT, &z))
                .child(pixel_icon(
                    icon_masks::CHEVRON_DOWN,
                    theme_color(TEXT_MUTED),
                    &z,
                )),
        )
        .child(
            action_menu_item(&z)
                .on_select(move || gc_ui.preview_store_gc())
                .child(pix(move || t!("remote.gc_preview"), 11.0, TEXT, &z)),
        )
        .child(
            action_menu_item(&z)
                .disabled(!can_rollback)
                .on_select(move || {
                    if can_rollback {
                        rollback_ui.preview_joint_rollback();
                    }
                })
                .child(pix(
                    move || t!("remote.joint_rollback_preview"),
                    11.0,
                    if can_rollback { DANGER } else { TEXT_DIM },
                    &z,
                )),
        )
}

fn inline_create_bar(ui: &Ui, create_open: Signal<bool>) -> View {
    let z = ui.zoom;
    let name = ui.profiles.name;
    let name_input = ui.profiles.name;
    let snapshot_ui = ui.clone();
    let blank_ui = ui.clone();
    let confirm_watch = ui.clone();
    let confirm_ui = ui.clone();
    view()
        .flex_col()
        .gap(scaled(&z, 8.0))
        .p(scaled(&z, 10.0))
        .bg(theme_color(SURFACE))
        .border(scaled(&z, 1.0))
        .border_color(theme_color(ACCENT))
        .child(
            wrap_row(&z, 8.0)
                .child(
                    text_input(&z)
                        .flex_1()
                        .min_w(scaled(&z, 150.0))
                        .value(name)
                        .on_change(move |text: &str| name_input.set(text.to_owned()))
                        .placeholder(move || t!("profiles.name_placeholder")),
                )
                .child(primary_button(
                    &z,
                    move || t!("profiles.create_snapshot"),
                    true,
                    move || snapshot_ui.profiles_request_create(true),
                ))
                .child(button(
                    &z,
                    move || t!("profiles.create_blank"),
                    true,
                    move || blank_ui.profiles_request_create(false),
                ))
                .child(button(
                    &z,
                    move || t!("common.cancel"),
                    true,
                    move || create_open.set(false),
                )),
        )
        .child(when(
            move || !confirm_watch.profiles.create_confirm.get().is_empty(),
            move || create_confirm_block(&confirm_ui),
        ))
}

fn setup_profile(ui: &Ui) -> View {
    let z = ui.zoom;
    let open = ui.clone();
    wrap_row(&z, 8.0)
        .px(scaled(&z, 10.0))
        .py(scaled(&z, 8.0))
        .bg(theme_color(SURFACE))
        .border(scaled(&z, 1.0))
        .border_color(theme_color(WARN))
        .child(pix(move || t!("wizard.profile.later"), 11.0, TEXT_MUTED, &z).max_w(percentage(1.0)))
        .child(primary_button(
            &z,
            move || t!("wizard.profile.setup"),
            true,
            move || crate::setup::open_profiles(&open),
        ))
}

fn profile_row(ui: &Ui, row: &ProfileRow) -> View {
    let z = ui.zoom;
    let name = row.name.clone();
    let active = row.active;
    let entries = row.entries;
    let orphans = row.orphans.join(", ");
    let show_orphans = !orphans.is_empty();
    let rename_ui = ui.clone();
    let apply_ui = ui.clone();
    let remove_ui = ui.clone();
    let rename_name = name.clone();
    let apply_name = name.clone();
    let remove_name = name.clone();
    let rename_watch = ui.clone();
    let rename_watch_name = name.clone();
    let rename_confirm_ui = ui.clone();
    let rename_confirm_name = name.clone();
    let apply_watch = ui.clone();
    let apply_watch_name = name.clone();
    let remove_watch = ui.clone();
    let remove_watch_name = name.clone();
    let apply_confirm_ui = ui.clone();
    let apply_confirm_name = name.clone();
    let remove_confirm_ui = ui.clone();
    let remove_confirm_name = name.clone();

    let mut card = view()
        .flex_col()
        .gap(scaled(&z, 6.0))
        .p(scaled(&z, 10.0))
        .bg(theme_color(SURFACE))
        .border(border_w(&z))
        .border_color(theme_color(if active { BORDER } else { BORDER_DIM }));
    if active {
        card = card
            .border_l(scaled(&z, 4.0))
            .border_l_color(theme_color(ACCENT));
    }

    let apply_btn = if active {
        button(&z, move || t!("profiles.activated"), false, || {})
    } else {
        button(
            &z,
            move || t!("profiles.apply"),
            true,
            move || apply_ui.profiles_request_apply(&apply_name),
        )
        .border_color(theme_color(ACCENT))
        .text_color(theme_color(ACCENT))
    };

    let overflow_menu = action_menu(&z, move || t!("profiles.more_actions"))
        .trigger(
            view()
                .flex_row()
                .items_center()
                .justify_center()
                .px(scaled(&z, 7.0))
                .py(scaled(&z, 5.0))
                .bg(theme_color(SURFACE))
                .border(border_w(&z))
                .border_color(theme_color(BORDER_DIM))
                .hover(|s| {
                    s.bg(theme_color(INVERSE_BG))
                        .border_color(theme_color(ACCENT))
                })
                .cursor(Cursor::Pointer)
                .label(move || t!("profiles.more_actions"))
                .child(pixel_icon(icon_masks::MORE, theme_color(TEXT), &z)),
        )
        .child(
            action_menu_item(&z)
                .on_select(move || rename_ui.profiles_request_rename(&rename_name))
                .child(pix(move || t!("profiles.rename"), 11.0, TEXT, &z)),
        )
        .child(
            action_menu_item(&z)
                .disabled(active)
                .on_select(move || {
                    if !active {
                        remove_ui.profiles_request_remove(&remove_name);
                    }
                })
                .child(pix(
                    move || t!("common.delete"),
                    11.0,
                    if active { TEXT_DIM } else { DANGER },
                    &z,
                )),
        );

    card.child(
        wrap_row(&z, 8.0)
            .justify_between()
            .child(
                wrap_row(&z, 8.0)
                    .child(
                        pix(name, 12.0, if active { TEXT } else { TEXT_MUTED }, &z)
                            .max_w(percentage(1.0)),
                    )
                    .child(when(
                        move || active,
                        move || {
                            view()
                                .px(scaled(&z, 5.0))
                                .py(scaled(&z, 1.0))
                                .bg(theme_color(ACCENT_SURFACE))
                                .child(pix(move || t!("profiles.active"), 10.0, ON_ACCENT, &z))
                        },
                    ))
                    .child(pix(
                        move || t!("profiles.entries", count = entries),
                        10.0,
                        TEXT_MUTED,
                        &z,
                    )),
            )
            .child(
                wrap_row(&z, 6.0)
                    .child(apply_btn)
                    .child(cupkg::export(ui, &row.name))
                    .child({
                        let backup_ui = ui.clone();
                        let backup_name = row.name.clone();
                        let signed_in = ui.github.signed_in;
                        let gist_busy = ui.github.gist_busy;
                        when(
                            move || signed_in.get(),
                            move || {
                                let backup_ui = backup_ui.clone();
                                let backup_name = backup_name.clone();
                                dynamic(move || {
                                    let backup_ui = backup_ui.clone();
                                    let backup_name = backup_name.clone();
                                    button(
                                        &z,
                                        move || t!("gist.backup_profile"),
                                        !gist_busy.get(),
                                        move || backup_ui.gist_backup_profile(backup_name.clone()),
                                    )
                                    .border_color(theme_color(INFO))
                                    .text_color(theme_color(INFO))
                                })
                            },
                        )
                    })
                    .child(overflow_menu),
            ),
    )
    .child(when(
        move || show_orphans,
        move || {
            let list = orphans.clone();
            pix(
                move || t!("profiles.orphaned", list = list.clone()),
                10.0,
                WARN,
                &z,
            )
        },
    ))
    .child(when(
        move || apply_watch.profiles.apply_name.get() == apply_watch_name,
        move || apply_confirm_block(&apply_confirm_ui, &apply_confirm_name),
    ))
    .child(when(
        move || remove_watch.profiles.remove_name.get() == remove_watch_name,
        move || remove_confirm_block(&remove_confirm_ui, &remove_confirm_name),
    ))
    .child(when(
        move || rename_watch.profiles.rename_from.get() == rename_watch_name,
        move || rename_block(&rename_confirm_ui, &rename_confirm_name),
    ))
}

fn gist_section(ui: &Ui) -> View {
    let z = ui.zoom;
    let body_ui = ui.clone();
    let header_ui = ui.clone();
    view()
        .flex_col()
        .bg(theme_color(SURFACE))
        .border(scaled(&z, 1.0))
        .border_color(theme_color(BORDER_DIM))
        .child(
            wrap_row(&z, 8.0)
                .justify_between()
                .px(scaled(&z, 10.0))
                .py(scaled(&z, 6.0))
                .border_b(scaled(&z, 1.0))
                .border_b_color(theme_color(BORDER_DIM))
                .child(
                    wrap_row(&z, 8.0)
                        .child(
                            view()
                                .w(scaled(&z, 3.0))
                                .h(scaled(&z, 10.0))
                                .bg(theme_color(INFO)),
                        )
                        .child(pix(move || t!("gist.title"), 12.0, TEXT, &z)),
                )
                .child(dynamic(move || gist_header_controls(&header_ui))),
        )
        .child(
            view()
                .flex_col()
                .gap(scaled(&z, 8.0))
                .p(scaled(&z, 10.0))
                .child(pix(move || t!("gist.hint"), 10.0, TEXT_MUTED, &z))
                .child(dynamic(move || gist_panel_body(&body_ui))),
        )
}

fn gist_header_controls(ui: &Ui) -> View {
    let z = ui.zoom;
    if !ui.github.signed_in.get() {
        let open_ui = ui.clone();
        return wrap_row(&z, 6.0).child(button(
            &z,
            move || t!("gist.go_sign_in"),
            true,
            move || open_ui.open_cur_sources_settings(),
        ));
    }
    let busy = ui.github.gist_busy.get();
    let login = ui.github.login.get().unwrap_or_else(|| "GitHub".to_owned());
    let refresh_ui = ui.clone();
    wrap_row(&z, 8.0)
        .child(pix(
            move || t!("github.signed_in_as", login = login.clone()),
            10.0,
            INFO,
            &z,
        ))
        .child(when(move || busy, move || spinner(&z)))
        .child(button(
            &z,
            move || t!("gist.refresh"),
            !busy,
            move || refresh_ui.gist_refresh_backups(),
        ))
}

fn gist_panel_body(ui: &Ui) -> View {
    let z = ui.zoom;
    if !ui.github.signed_in.get() {
        return view().child(pix(
            move || t!("gist.sign_in_required"),
            11.0,
            TEXT_MUTED,
            &z,
        ));
    }
    let busy = ui.github.gist_busy.get();
    let error = ui.github.gist_error.get();
    let blockers = ui.github.backup_blockers.get();
    let backups = ui.github.backups.get();
    let loaded = ui.github.backups_loaded.get();

    let mut body = view().flex_col().gap(scaled(&z, 6.0));
    if !error.is_empty() {
        body = body.child(pix(error, 11.0, DANGER, &z));
    }
    for blocker in blockers {
        body = body.child(pix(format!("• {blocker}"), 10.0, WARN, &z));
    }
    if backups.is_empty() {
        let empty_key = if loaded {
            "gist.empty"
        } else {
            "gist.not_loaded"
        };
        body = body.child(
            view()
                .flex_row()
                .items_center()
                .gap(scaled(&z, 8.0))
                .py(scaled(&z, 4.0))
                .child(pixel_icon_16(
                    icon_masks::EMPTY_BOX_16,
                    theme_color(TEXT_MUTED),
                    &z,
                ))
                .child(pix(move || t!(empty_key), 11.0, TEXT_MUTED, &z)),
        );
    } else {
        for entry in backups {
            body = body.child(gist_backup_row(ui, entry, busy));
        }
    }
    body
}

fn gist_backup_row(ui: &Ui, entry: GistBackupEntry, busy: bool) -> View {
    let z = ui.zoom;
    let name = entry.name.clone();
    let mod_count = entry.mod_count;
    let updated = entry
        .updated_at_utc
        .get(..10)
        .unwrap_or(&entry.updated_at_utc)
        .to_owned();
    let file = entry.file.clone();
    let confirm_file = ui.github.delete_confirm.get();
    let confirming = confirm_file.as_deref() == Some(file.as_str());
    let restore_ui = ui.clone();
    let restore_entry = entry.clone();
    let ask_delete_ui = ui.clone();
    let ask_file = file.clone();
    let do_delete_ui = ui.clone();
    let do_file = file.clone();
    let cancel_ui = ui.clone();
    let mut row = view()
        .flex_col()
        .gap(scaled(&z, 6.0))
        .py(scaled(&z, 6.0))
        .border_b(scaled(&z, 1.0))
        .border_b_color(theme_color(DIVIDER))
        .child(
            wrap_row(&z, 8.0)
                .justify_between()
                .child(
                    wrap_row(&z, 8.0)
                        .child(pix(name, 12.0, TEXT, &z))
                        .child(pix(
                            move || {
                                t!("gist.entry_meta", count = mod_count, date = updated.clone())
                            },
                            10.0,
                            TEXT_MUTED,
                            &z,
                        )),
                )
                .child(
                    wrap_row(&z, 6.0)
                        .child(
                            button(
                                &z,
                                move || t!("gist.restore"),
                                !busy,
                                move || restore_ui.gist_restore_backup(restore_entry.clone()),
                            )
                            .border_color(theme_color(ACCENT))
                            .text_color(theme_color(ACCENT)),
                        )
                        .child(danger_button(
                            &z,
                            move || t!("common.delete"),
                            !busy,
                            move || {
                                ask_delete_ui
                                    .github
                                    .delete_confirm
                                    .set(Some(ask_file.clone()))
                            },
                        )),
                ),
        );
    if confirming {
        let confirm_name = entry.name;
        row = row.child(
            wrap_row(&z, 8.0)
                .child(pix(
                    move || t!("gist.delete_confirm", name = confirm_name.clone()),
                    11.0,
                    WARN,
                    &z,
                ))
                .child(danger_button(
                    &z,
                    move || t!("common.delete"),
                    !busy,
                    move || do_delete_ui.gist_delete_backup(do_file.clone()),
                ))
                .child(button(
                    &z,
                    move || t!("common.cancel"),
                    !busy,
                    move || cancel_ui.github.delete_confirm.set(None),
                )),
        );
    }
    row
}

fn apply_confirm_block(ui: &Ui, name: &str) -> View {
    let z = ui.zoom;
    let name = name.to_owned();
    let count = ui.profiles.apply_count;
    let confirm_ui = ui.clone();
    let cancel_ui = ui.clone();
    view()
        .flex_col()
        .gap(scaled(&z, 6.0))
        .pt(scaled(&z, 6.0))
        .border_t(scaled(&z, 1.0))
        .border_t_color(theme_color(DIVIDER))
        .child(pix(
            move || {
                t!(
                    "profiles.apply_warning",
                    name = name.clone(),
                    count = count.get()
                )
            },
            11.0,
            WARN,
            &z,
        ))
        .child(
            wrap_row(&z, 8.0)
                .child(primary_button(
                    &z,
                    move || t!("profiles.apply"),
                    true,
                    move || confirm_ui.profiles_confirm_apply(),
                ))
                .child(button(
                    &z,
                    move || t!("common.cancel"),
                    true,
                    move || cancel_ui.profiles_cancel_apply(),
                )),
        )
}

fn remove_confirm_block(ui: &Ui, name: &str) -> View {
    let z = ui.zoom;
    let name = name.to_owned();
    let confirm_ui = ui.clone();
    let cancel_ui = ui.clone();
    view()
        .flex_col()
        .gap(scaled(&z, 6.0))
        .pt(scaled(&z, 6.0))
        .border_t(scaled(&z, 1.0))
        .border_t_color(theme_color(DIVIDER))
        .child(pix(
            move || t!("profiles.remove_warning", name = name.clone()),
            11.0,
            WARN,
            &z,
        ))
        .child(
            wrap_row(&z, 8.0)
                .child(danger_button(
                    &z,
                    move || t!("common.delete"),
                    true,
                    move || confirm_ui.profiles_confirm_remove(),
                ))
                .child(button(
                    &z,
                    move || t!("common.cancel"),
                    true,
                    move || cancel_ui.profiles_cancel_remove(),
                )),
        )
}

fn rename_block(ui: &Ui, name: &str) -> View {
    let z = ui.zoom;
    let name = name.to_owned();
    let draft = ui.profiles.rename_name;
    let confirm_ui = ui.clone();
    let cancel_ui = ui.clone();
    view()
        .flex_col()
        .gap(scaled(&z, 6.0))
        .pt(scaled(&z, 6.0))
        .border_t(scaled(&z, 1.0))
        .border_t_color(theme_color(DIVIDER))
        .child(pix(
            move || t!("profiles.rename_hint", name = name.clone()),
            11.0,
            TEXT_MUTED,
            &z,
        ))
        .child(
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
                    move || confirm_ui.profiles_confirm_rename(),
                ))
                .child(button(
                    &z,
                    move || t!("common.cancel"),
                    true,
                    move || cancel_ui.profiles_cancel_rename(),
                )),
        )
}

fn create_confirm_block(ui: &Ui) -> View {
    let z = ui.zoom;
    let name = ui.profiles.create_confirm;
    let confirm_ui = ui.clone();
    let cancel_ui = ui.clone();
    view()
        .flex_col()
        .gap(scaled(&z, 6.0))
        .child(pix(
            move || t!("profiles.overwrite_warning", name = name.get()),
            11.0,
            WARN,
            &z,
        ))
        .child(
            wrap_row(&z, 8.0)
                .child(danger_button(
                    &z,
                    move || t!("profiles.overwrite"),
                    true,
                    move || confirm_ui.profiles_confirm_create(),
                ))
                .child(button(
                    &z,
                    move || t!("common.cancel"),
                    true,
                    move || cancel_ui.profiles_cancel_create(),
                )),
        )
}

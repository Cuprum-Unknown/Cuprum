//! Standalone per-profile Developer Mods section on the local mods page.

use cuprum_core::hub::DevModItem;
use nsh_core::prelude::*;

use crate::app_state::Ui;
use crate::components::{button, danger_button, pix, scaled, spinner, wrap_row};
use crate::palette::*;

pub(super) fn dev_mods_section(z: &Signal<u8>, ui: &Ui) -> View {
    let z = *z;
    let items = ui.dev_mods;
    let busy = ui.dev_mods_busy;
    let confirm_remove = signal(None::<String>);
    let import_ui = ui.clone();
    let sync_ui = ui.clone();
    let open_ui = ui.clone();
    let row_ui = ui.clone();

    view()
        .flex_col()
        .gap(scaled(&z, 6.0))
        .px(scaled(&z, 9.0))
        .py(scaled(&z, 8.0))
        .bg(theme_color(SURFACE_RAISED))
        .border(scaled(&z, 1.0))
        .border_color(theme_color(BORDER))
        .border_l(scaled(&z, 3.0))
        .border_l_color(theme_color(WARN))
        .child(
            wrap_row(&z, 8.0)
                .items_center()
                .child(dev_badge(&z))
                .child(pix(move || t!("dev_mods.title"), 12.0, TEXT, &z).max_w(percentage(1.0)))
                .child(
                    pix(move || t!("dev_mods.subtitle"), 10.0, TEXT_MUTED, &z)
                        .max_w(percentage(1.0)),
                ),
        )
        .child(
            wrap_row(&z, 6.0)
                .items_center()
                .child(dynamic(move || {
                    let action = import_ui.clone();
                    button(
                        &z,
                        move || t!("dev_mods.import_overwrite"),
                        import_ui.can_manage_dev_mods(),
                        move || action.pick_and_import_dev_mod(),
                    )
                }))
                .child(dynamic(move || {
                    let action = sync_ui.clone();
                    button(
                        &z,
                        move || t!("dev_mods.sync_dir"),
                        sync_ui.can_manage_dev_mods(),
                        move || action.sync_dev_mods(),
                    )
                }))
                .child(dynamic(move || {
                    let action = open_ui.clone();
                    let has_game = !open_ui.settings.get().game_path.trim().is_empty();
                    button(
                        &z,
                        move || t!("dev_mods.open_dir"),
                        has_game,
                        move || action.open_dev_mods_dir(),
                    )
                }))
                .child(when(move || busy.get(), move || spinner(&z))),
        )
        .child(when(
            move || items.with(Vec::is_empty),
            move || pix(move || t!("dev_mods.empty"), 11.0, TEXT_MUTED, &z),
        ))
        .child(each(
            move || items.get(),
            |item| item.name.clone(),
            move |item, _| dev_mod_row(&z, &item.get(), &row_ui, confirm_remove),
        ))
}

fn dev_badge(z: &Signal<u8>) -> View {
    view()
        .px(scaled(z, 5.0))
        .py(scaled(z, 1.0))
        .bg(theme_color(SURFACE))
        .border(scaled(z, 1.0))
        .border_color(theme_color(WARN))
        .child(pix("DEV", 10.0, WARN, z))
}

fn status_badge(item: &DevModItem) -> (&'static str, ColorRole) {
    if !item.exists_on_disk {
        ("dev_mods.status_missing", DANGER)
    } else if !item.synced {
        ("dev_mods.status_pending_sync", WARN)
    } else if item.enabled {
        ("dev_mods.status_synced", ACCENT)
    } else {
        ("status.disabled", TEXT_MUTED)
    }
}

fn dev_mod_row(
    z: &Signal<u8>,
    item: &DevModItem,
    ui: &Ui,
    confirm_remove: Signal<Option<String>>,
) -> View {
    let z = *z;
    let name = item.name.clone();
    let enabled = item.enabled;
    let kind_key = if item.directory {
        "dev_mods.kind_dir"
    } else {
        "dev_mods.kind_file"
    };
    let (sync_key, sync_color) = status_badge(item);
    let shadows = item.shadows_managed;

    let toggle_ui = ui.clone();
    let toggle_name = name.clone();
    let remove_ask_ui = ui.clone();
    let remove_ask_name = name.clone();
    let confirm_check_name = name.clone();
    let confirm_ui = ui.clone();
    let confirm_name = name.clone();

    let mut meta = wrap_row(&z, 6.0)
        .items_center()
        .child(pix(move || t!(kind_key), 10.0, TEXT_MUTED, &z))
        .child(pix(move || t!(sync_key), 10.0, sync_color, &z));
    if shadows {
        meta = meta.child(pix(move || t!("dev_mods.status_shadows"), 10.0, WARN, &z));
    }

    view()
        .flex_col()
        .gap(scaled(&z, 5.0))
        .px(scaled(&z, 6.0))
        .py(scaled(&z, 5.0))
        .bg(theme_color(SURFACE))
        .border_l(scaled(&z, 2.0))
        .border_l_color(theme_color(if enabled { WARN } else { BORDER_DIM }))
        .child(
            wrap_row(&z, 8.0)
                .items_center()
                .child(
                    view()
                        .flex_col()
                        .flex_1()
                        .basis(scaled(&z, 120.0))
                        .min_w(px(0.0))
                        .gap(scaled(&z, 2.0))
                        .child(
                            pix(
                                name.clone(),
                                12.0,
                                if enabled { TEXT } else { TEXT_MUTED },
                                &z,
                            )
                            .truncate(),
                        )
                        .child(meta),
                )
                .child(
                    wrap_row(&z, 6.0)
                        .child(dynamic(move || {
                            let action = toggle_ui.clone();
                            let target = toggle_name.clone();
                            button(
                                &z,
                                move || {
                                    if enabled {
                                        t!("common.disable")
                                    } else {
                                        t!("common.enable")
                                    }
                                },
                                toggle_ui.can_manage_dev_mods(),
                                move || action.toggle_dev_mod(target.clone(), !enabled),
                            )
                        }))
                        .child(dynamic(move || {
                            let target = remove_ask_name.clone();
                            danger_button(
                                &z,
                                move || t!("common.remove"),
                                remove_ask_ui.can_manage_dev_mods(),
                                move || confirm_remove.set(Some(target.clone())),
                            )
                        })),
                ),
        )
        .child(when(
            move || confirm_remove.with(|current| current.as_deref() == Some(&confirm_check_name)),
            move || {
                let do_remove = confirm_ui.clone();
                let target = confirm_name.clone();
                let display_name = confirm_name.clone();
                view()
                    .flex_col()
                    .gap(scaled(&z, 5.0))
                    .px(scaled(&z, 7.0))
                    .py(scaled(&z, 5.0))
                    .bg(theme_color(SURFACE_RAISED))
                    .border_l(scaled(&z, 2.0))
                    .border_l_color(theme_color(DANGER))
                    .child(pix(
                        move || t!("dev_mods.remove_confirm", name = display_name.clone()),
                        11.0,
                        TEXT,
                        &z,
                    ))
                    .child(
                        wrap_row(&z, 6.0)
                            .child(danger_button(
                                &z,
                                move || t!("common.remove"),
                                true,
                                move || {
                                    confirm_remove.set(None);
                                    do_remove.remove_dev_mod(target.clone());
                                },
                            ))
                            .child(button(
                                &z,
                                move || t!("common.cancel"),
                                true,
                                move || confirm_remove.set(None),
                            )),
                    )
            },
        ))
}

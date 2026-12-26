//! Version selection, dependencies and available actions for a Thunderstore package.

use cuprum_core::thunderstore::Version;
use nsh_core::prelude::*;

use crate::app_state::{RemoteRow, Ui};
use crate::components::{action_menu, action_menu_item, pix, primary_button, scaled, wrap_row};
use crate::palette::*;

use super::super::cover::catalogue_cover;
use super::{cover_source, documentation, install_status};

pub(super) fn detail(
    ui: &Ui,
    item: ReadSignal<RemoteRow>,
    wide: Memo<bool>,
    compact: Memo<bool>,
) -> View {
    let chosen = signal(None::<String>);
    let version = computed(move || {
        item.with(|row| {
            let versions = &row.thunderstore.as_ref()?.versions;
            let wanted = chosen.get();
            versions
                .iter()
                .find(|version| wanted.as_ref() == Some(&version.version_number))
                .or_else(|| versions.first())
                .cloned()
        })
    });
    let kind = signal(Some(cuprum_core::thunderstore::DocumentKind::Readme));
    let ui = ui.clone();
    view()
        .flex_col()
        .flex_1()
        .min_h(px(0.0))
        .min_w(px(0.0))
        .child(dynamic(move || {
            let compact = compact.get();
            let (tabs, body) = documentation::release_text(&ui, item, version, kind);
            let header = view()
                .flex_col()
                .min_w(px(0.0))
                .child(summary(&ui, item, chosen, version, wide))
                .child(tabs);
            super::super::layout::reading_pane(compact, header, body)
        }))
}

fn summary(
    ui: &Ui,
    item: ReadSignal<RemoteRow>,
    chosen: Signal<Option<String>>,
    version: Memo<Option<Version>>,
    wide: Memo<bool>,
) -> View {
    let z = ui.zoom;
    let artwork = ui.clone();
    let info = view()
        .flex_col()
        .flex_1()
        .min_w(px(0.0))
        .gap(scaled(&z, 6.0))
        .child(pix(
            move || item.with(|row| row.name().to_owned()),
            15.0,
            TEXT,
            &z,
        ))
        .child(
            wrap_row(&z, 8.0)
                .child(
                    pix(
                        move || {
                            item.with(|row| {
                                row.thunderstore
                                    .as_ref()
                                    .map(|p| p.owner.clone())
                                    .unwrap_or_default()
                            })
                        },
                        11.0,
                        TEXT_MUTED,
                        &z,
                    )
                    .max_w(percentage(1.0)),
                )
                .child(install_status(&z, item))
                .child(when(
                    move || item.with(RemoteRow::deprecated),
                    move || {
                        pix(move || t!("remote.deprecated"), 11.0, WARN, &z).max_w(percentage(1.0))
                    },
                )),
        )
        .child(version_actions(ui, item, chosen, version));
    view()
        .flex_row()
        .items_center()
        .gap(scaled(&z, 8.0))
        .p(scaled(&z, 8.0))
        .bg(theme_color(SURFACE_RAISED))
        .border_b(scaled(&z, 1.0))
        .border_b_color(theme_color(BORDER_DIM))
        .child(info)
        .child(when(
            move || !wide.get(),
            move || {
                view()
                    .w(scaled(&z, 68.0))
                    .flex_shrink_0()
                    .child(catalogue_cover(
                        &z,
                        move || item.with(cover_source),
                        &artwork,
                        view().aspect_square(),
                        ResizeMode::Contain,
                    ))
            },
        ))
}

fn version_actions(
    ui: &Ui,
    item: ReadSignal<RemoteRow>,
    chosen: Signal<Option<String>>,
    version: Memo<Option<Version>>,
) -> View {
    let z = ui.zoom;
    let install_ui = ui.clone();
    view()
        .flex_row()
        .flex_wrap()
        .gap(scaled(&z, 6.0))
        .child(version_menu(&z, item, chosen, version))
        .child(when(
            move || {
                item.with(|row| {
                    row.thunderstore_version.is_none()
                        || version.with(|selected| {
                            selected
                                .as_ref()
                                .is_some_and(|v| row.is_upgrade(&v.version_number))
                        })
                })
            },
            move || {
                let ui = install_ui.clone();
                dynamic(move || {
                    let busy = ui.remote_busy.get().is_some() || ui.pending_install.get().is_some();
                    let ui = ui.clone();
                    primary_button(
                        &z,
                        move || {
                            if item.with(|row| {
                                row.installed.is_some() && row.thunderstore_version.is_none()
                            }) {
                                t!("remote.thunderstore_switch_source")
                            } else if item.with(RemoteRow::is_installed) {
                                t!("remote.update")
                            } else {
                                t!("browser.install")
                            }
                        },
                        !busy && version.with(Option::is_some),
                        move || {
                            if let Some((package, version)) =
                                item.with(|row| row.thunderstore.clone()).zip(version.get())
                            {
                                if item.with(|row| {
                                    row.installed.is_some() && row.thunderstore_version.is_none()
                                }) {
                                    ui.migrate_thunderstore(
                                        package.full_name,
                                        package.name,
                                        version.version_number,
                                    );
                                } else {
                                    ui.install_thunderstore(
                                        package.full_name,
                                        package.name,
                                        version.version_number,
                                    );
                                }
                            }
                        },
                    )
                })
            },
        ))
}

fn version_menu(
    z: &Signal<u8>,
    item: ReadSignal<RemoteRow>,
    chosen: Signal<Option<String>>,
    version: Memo<Option<Version>>,
) -> impl IntoElement {
    let z = *z;
    dynamic(move || {
        let mut menu = action_menu(&z, move || {
            version.with(|value| match value {
                Some(version) => t!("browser.version", version = &version.version_number),
                None => t!("remote.thunderstore_versions"),
            })
        });
        let versions = item.with(|row| {
            row.thunderstore
                .as_ref()
                .map(|package| {
                    package
                        .versions
                        .iter()
                        .map(|version| version.version_number.clone())
                        .collect::<Vec<_>>()
                })
                .unwrap_or_default()
        });
        for version in versions {
            let label = version.clone();
            menu = menu.child(
                action_menu_item(&z)
                    .on_select(move || chosen.set(Some(version.clone())))
                    .child(pix(label, 11.0, TEXT, &z)),
            );
        }
        menu
    })
}

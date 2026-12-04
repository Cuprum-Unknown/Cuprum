//! Version selection, dependencies and available actions for a Thunderstore package.

use cuprum_core::thunderstore::Version;
use nsh_core::prelude::*;

use crate::app_state::{RemoteRow, Ui};
use crate::components::{action_menu, action_menu_item, button, pix, scaled};
use crate::palette::*;

use super::{documentation, install_status};

pub(super) fn detail(ui: &Ui, item: ReadSignal<RemoteRow>) -> View {
    let z = ui.zoom;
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
    view()
        .flex_col()
        .flex_1()
        .min_h(px(0.0))
        .min_w(px(0.0))
        .child(
            view()
                .flex_col()
                .gap(scaled(&z, 6.0))
                .p(scaled(&z, 8.0))
                .bg(theme_color(SURFACE_RAISED))
                .border_b(scaled(&z, 1.0))
                .border_b_color(theme_color(BORDER_DIM))
                .child(pix(
                    move || item.with(|row| row.name().to_owned()),
                    15.0,
                    TEXT,
                    &z,
                ))
                .child(install_status(&z, item))
                .child(version_actions(ui, item, chosen, version))
                .child(pix(
                    move || {
                        version.with(|value| {
                            let count = value.as_ref().map_or(0, |v| v.dependencies.len());
                            t!("browser.dependencies_count", count = count)
                        })
                    },
                    10.0,
                    TEXT_MUTED,
                    &z,
                )),
        )
        .child(
            scroll()
                .flex_1()
                .min_h(px(0.0))
                .scrollbar(true)
                .child(detail_body(ui, item, version)),
        )
}

fn version_actions(
    ui: &Ui,
    item: ReadSignal<RemoteRow>,
    chosen: Signal<Option<String>>,
    version: Memo<Option<Version>>,
) -> View {
    let z = ui.zoom;
    let install_ui = ui.clone();
    let preview_ui = ui.clone();
    view()
        .flex_row()
        .flex_wrap()
        .gap(scaled(&z, 6.0))
        .child(version_menu(&z, item, chosen, version))
        .child(dynamic(move || {
            let busy = preview_ui.remote_busy.get().is_some()
                || preview_ui.pending_install.get().is_some();
            let ui = preview_ui.clone();
            button(
                &z,
                move || t!("remote.joint_preview"),
                !busy && version.with(Option::is_some),
                move || {
                    if let Some((package, release)) =
                        item.with(|row| row.thunderstore.clone()).zip(version.get())
                    {
                        ui.preview_joint_upgrade(package.full_name, release.version_number);
                    }
                },
            )
        }))
        .child(when(
            move || {
                item.with(|row| {
                    row.thunderstore_version.as_ref().is_none_or(|installed| {
                        version.with(|selected| {
                            selected.as_ref().is_some_and(|selected| {
                                cuprum_core::version::HubVersion::parse(&selected.version_number)
                                    .zip(cuprum_core::version::HubVersion::parse(installed))
                                    .is_some_and(|(new, old)| new > old)
                            })
                        })
                    })
                })
            },
            move || {
                let ui = install_ui.clone();
                dynamic(move || {
                    let busy = ui.remote_busy.get().is_some() || ui.pending_install.get().is_some();
                    let ui = ui.clone();
                    button(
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

fn detail_body(ui: &Ui, item: ReadSignal<RemoteRow>, version: Memo<Option<Version>>) -> View {
    let z = ui.zoom;
    view()
        .flex_col()
        .gap(scaled(&z, 8.0))
        .p(scaled(&z, 8.0))
        .child(pix(
            move || {
                version.with(|value| {
                    value
                        .as_ref()
                        .map(|v| v.description.clone())
                        .unwrap_or_default()
                })
            },
            12.0,
            TEXT,
            &z,
        ))
        .child(each(
            move || {
                version.with(|value| {
                    value
                        .as_ref()
                        .map(|v| v.dependencies.clone())
                        .unwrap_or_default()
                })
            },
            Clone::clone,
            move |dependency, _| pix(move || dependency.get(), 11.0, TEXT_MUTED, &z),
        ))
        .child(documentation::release_text(ui, item, version))
}

use super::super::cover::catalogue_cover;
use super::{DetailSelection, Mode};
use crate::app_state::{BatchQueueItem, BatchSource, RemoteRow, Ui};
use crate::components::{check_cell, focus_ring, pix, pix_c, pix_display, scaled};
use crate::palette::*;
use nsh_core::{EllipsizeMode, prelude::*};

pub(super) fn cover_source(row: &RemoteRow) -> Option<String> {
    row.thunderstore.as_ref()?.versions.first()?.icon.clone()
}

pub(super) fn card(
    ui: &Ui,
    item: ReadSignal<RemoteRow>,
    selection: DetailSelection,
    mode: Mode,
) -> View {
    let z = ui.zoom;
    let id = item.with(|row| row.key.clone());
    let selected = move || {
        selection
            .id
            .with(|id| item.with(|row| id.as_ref() == Some(&row.key)))
    };
    let shell = view()
        .min_w(px(0.0))
        .border(scaled(&z, 1.0))
        .border_color(theme_color_with(move || {
            if selected() { ACCENT } else { BORDER_DIM }
        }))
        .bg(theme_color_with(move || {
            if selected() { SURFACE_RAISED } else { SURFACE }
        }))
        .cursor(Cursor::Pointer)
        .hover(|style| style.border_color(theme_color(BORDER)))
        .focus_visible(focus_ring(&z))
        .role(AccessibilityRole::Button)
        .label(move || item.with(|row| format!("{} · {}", row.name(), status(row))))
        .accessibility_state(move || AccessibilityState {
            expanded: Some(item.with(|row| selection.current().as_ref() == Some(&row.key))),
            selected: selected(),
            ..Default::default()
        });
    let queue_ui = ui.clone();
    let toggle_ui = ui.clone();
    let can_queue = move || {
        item.with(|row| {
            let has_latest = row
                .thunderstore
                .as_ref()
                .and_then(|pkg| pkg.versions.first())
                .is_some();
            if !has_latest {
                return false;
            }
            match &row.thunderstore_version {
                Some(_) => row.has_update(),
                None => row.installed.is_none(),
            }
        })
    };
    let keep_spacer = mode != Mode::Grid;
    let batch_slot = dynamic(move || {
        if can_queue() {
            let queue_ui = queue_ui.clone();
            let toggle_ui = toggle_ui.clone();
            check_cell(
                &z,
                move || t!("batch.queue_toggle"),
                move || {
                    let key = item.with(|row| row.key.clone());
                    if queue_ui.in_batch_queue(&key) {
                        nsh_core::Checked::True
                    } else {
                        nsh_core::Checked::False
                    }
                },
                move |_| {
                    item.with(|row| {
                        let Some(pkg) = row.thunderstore.as_ref() else {
                            return;
                        };
                        let Some(latest) = pkg.versions.first() else {
                            return;
                        };
                        toggle_ui.toggle_batch_queue(BatchQueueItem {
                            key: row.key.clone(),
                            name: pkg.name.clone(),
                            version: latest.version_number.clone(),
                            source_label: "THUNDERSTORE",
                            source: BatchSource::Thunderstore {
                                id: pkg.full_name.clone(),
                                version: latest.version_number.clone(),
                            },
                        });
                    });
                },
            )
        } else if keep_spacer {
            view()
                .w(scaled(&z, 22.0))
                .h(scaled(&z, 22.0))
                .flex_shrink_0()
        } else {
            view()
        }
    });
    let image = catalogue_cover(
        &z,
        move || item.with(cover_source),
        ui,
        view().aspect_square(),
        ResizeMode::Contain,
    );
    let info = card_info(&z, item, mode);
    let body = if mode == Mode::Grid {
        shell.flex_col().child(image).child(
            view()
                .flex_row()
                .items_start()
                .gap(scaled(&z, 4.0))
                .p(scaled(&z, 8.0))
                .child(info.flex_1())
                .child(batch_slot),
        )
    } else {
        let side = if mode == Mode::List { 44.0 } else { 72.0 };
        shell
            .flex_row()
            .items_center()
            .gap(scaled(&z, 8.0))
            .p(scaled(&z, if mode == Mode::List { 5.0 } else { 8.0 }))
            .child(batch_slot)
            .child(view().flex_shrink_0().w(scaled(&z, side)).child(image))
            .child(info.flex_1())
    };
    selection.row(body, id)
}

fn card_info(z: &Signal<u8>, item: ReadSignal<RemoteRow>, mode: Mode) -> View {
    let z = *z;
    let mut info = view()
        .flex_col()
        .min_w(px(0.0))
        .gap(scaled(&z, 3.0))
        .child(
            pix_display(
                move || item.with(|row| row.name().to_owned()),
                12.0,
                TEXT,
                &z,
            )
            .truncate(),
        )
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
                10.0,
                TEXT_MUTED,
                &z,
            )
            .truncate(),
        );
    if mode != Mode::List {
        info = info.child(
            pix(
                move || {
                    item.with(|row| {
                        row.thunderstore
                            .as_ref()
                            .and_then(|p| p.versions.first())
                            .map(|v| {
                                v.description
                                    .split_whitespace()
                                    .collect::<Vec<_>>()
                                    .join(" ")
                            })
                            .unwrap_or_default()
                    })
                },
                11.0,
                TEXT_MUTED,
                &z,
            )
            .number_of_lines(2u32)
            .text_overflow(EllipsizeMode::Tail)
            .h(scaled(&z, 30.0)),
        );
    }
    info.child(pix_c(move || item.with(status), 10.0, status_color(item), &z).truncate())
}

fn status(row: &RemoteRow) -> String {
    let latest = row
        .thunderstore
        .as_ref()
        .and_then(|p| p.versions.first())
        .map_or("", |v| v.version_number.as_str());
    let status = match &row.thunderstore_version {
        Some(installed) if row.has_update() => {
            t!("browser.upgrade", installed = installed, version = latest)
        }
        Some(installed) => t!("nexus.installed", version = installed),
        None if row.installed.is_some() => t!("remote.thunderstore_other_source"),
        None => format!("{} · {}", latest, t!("browser.not_installed")),
    };
    if row.deprecated() {
        format!("{} · {status}", t!("remote.deprecated"))
    } else {
        status
    }
}

fn status_color(item: ReadSignal<RemoteRow>) -> impl IntoReactive<AdaptiveColor> {
    theme_color_with(move || {
        item.with(|row| {
            if row.deprecated() || row.has_update() {
                WARN
            } else if row.is_installed() {
                ACCENT
            } else {
                TEXT_MUTED
            }
        })
    })
}

pub(super) fn install_status(z: &Signal<u8>, item: ReadSignal<RemoteRow>) -> Text {
    pix_c(
        move || {
            item.with(|row| match &row.thunderstore_version {
                Some(version) => t!("nexus.installed", version = version),
                None if row.installed.is_some() => t!("remote.thunderstore_other_source"),
                None => t!("browser.not_installed"),
            })
        },
        11.0,
        theme_color_with(move || {
            if item.with(RemoteRow::is_installed) {
                ACCENT
            } else {
                TEXT_MUTED
            }
        }),
        z,
    )
}

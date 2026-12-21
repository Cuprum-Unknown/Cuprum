//! Nexus summary, download actions and display-only description.

use super::super::cover::Artwork;
use super::cards::{CoverSize, copy_link, cover, state_color};
use super::markup::description;
use crate::app_state::{NexusModRow, Ui};
use crate::components::{
    PIXEL_FONT, action_menu, action_menu_item, button, pix, pix_c, primary_button, scaled,
};
use crate::palette::*;
use nsh_base::text_view;
use nsh_core::prelude::*;

pub(super) fn detail_panel(
    ui: &Ui,
    row: ReadSignal<NexusModRow>,
    wide: Memo<bool>,
    compact: Memo<bool>,
) -> View {
    let ui = ui.clone();
    view()
        .flex_col()
        .flex_1()
        .min_h(px(0.0))
        .min_w(px(0.0))
        .child(dynamic(move || {
            super::super::layout::reading_pane(
                compact.get(),
                summary(&ui, row, wide),
                body(&ui, row, wide),
            )
        }))
}

fn summary(ui: &Ui, row: ReadSignal<NexusModRow>, wide: Memo<bool>) -> View {
    let z = ui.zoom;
    let artwork = Artwork::new(ui, move || row.with(|item| item.cover.clone()));
    let width = signal(0.0_f32);
    let show_art = computed(move || {
        !wide.get() && width.get() >= 285.0 * f32::from(z.get()) && artwork.available()
    });
    let info = view()
        .flex_col()
        .gap(scaled(&z, 4.0))
        .max_w(move || percentage(if show_art.get() { 0.62 } else { 1.0 }))
        .child(pix(
            move || row.with(|item| item.name.clone()),
            15.0,
            TEXT,
            &z,
        ))
        .child(pix(
            move || {
                row.with(|item| {
                    t!(
                        "nexus.detail_meta",
                        author = &item.author,
                        version = &item.version
                    )
                })
            },
            11.0,
            TEXT_MUTED,
            &z,
        ))
        .child(pix_c(
            move || row.with(installation_status),
            11.0,
            theme_color_with(move || state_color(row.with(|item| item.status), TEXT_MUTED)),
            &z,
        ))
        .child(actions(ui, row))
        .child(pix(
            move || {
                row.with(|item| {
                    if item.dependencies.is_empty() {
                        t!("nexus.no_dependencies")
                    } else {
                        t!(
                            "browser.dependencies_count",
                            count = item.dependencies.len()
                        )
                    }
                })
            },
            11.0,
            TEXT_MUTED,
            &z,
        ));
    view()
        .flex_col()
        .overflow_hidden()
        .on_layout(move |bounds: &Bounds<Points>| width.set(bounds.size.width.0))
        .bg(theme_color(SURFACE_RAISED))
        .border_b(scaled(&z, 1.0))
        .border_b_color(theme_color(BORDER_DIM))
        .child(when(move || show_art.get(), move || banner(artwork)))
        .child(view().p(scaled(&z, 10.0)).child(info))
}

fn banner(artwork: Artwork) -> View {
    let surface = theme_color(SURFACE_RAISED);
    view()
        .absolute()
        .right(px(0.0))
        .top(px(0.0))
        .bottom(px(0.0))
        .w(percentage(0.5))
        .pointer_events(PointerEvents::None)
        .overflow_hidden()
        .child(artwork.image(ResizeMode::Cover))
        .child(
            view()
                .absolute()
                .inset(px(0.0))
                .bg_linear_to_r()
                .gradient_from(surface.clone())
                .gradient_from_position(percentage(0.25))
                .gradient_to(move || surface().opacity(0.0))
                .gradient_to_position(percentage(0.72)),
        )
}

fn installation_status(row: &NexusModRow) -> String {
    match &row.installed_version {
        Some(version) if row.state_key() != "nexus.status_installed" => {
            format!(
                "{} · {}",
                t!(row.state_key()),
                t!("nexus.installed", version = version)
            )
        }
        Some(version) => t!("nexus.installed", version = version),
        None => t!(row.state_key()),
    }
}

fn body(ui: &Ui, row: ReadSignal<NexusModRow>, wide: Memo<bool>) -> View {
    let z = ui.zoom;
    let cover_ui = ui.clone();
    let formatted = computed(move || row.with(|item| description(&item.description_source)));
    view()
        .flex_col()
        .min_w(px(0.0))
        .gap(scaled(&z, 8.0))
        .p(scaled(&z, 10.0))
        .child(when(
            move || wide.get() && row.with(|item| item.cover.is_some()),
            move || {
                cover(
                    &z,
                    move || row.with(|item| item.cover.clone()),
                    &cover_ui,
                    CoverSize::Detail,
                )
            },
        ))
        .child(pix(
            move || {
                row.with(|item| {
                    t!(
                        "nexus.detail_stats",
                        downloads = item.downloads_count,
                        unique = item.unique_downloads,
                        endorsements = item.endorsements
                    )
                })
            },
            10.0,
            TEXT_MUTED,
            &z,
        ))
        .child(when(
            move || row.with(|item| !item.dependencies.is_empty()),
            move || {
                pix(
                    move || {
                        row.with(|item| {
                            t!("nexus.dependencies", list = item.dependencies.join(", "))
                        })
                    },
                    11.0,
                    TEXT_MUTED,
                    &z,
                )
            },
        ))
        .child(
            text_view()
                .html(move || {
                    formatted.with(|value| {
                        Some(if value.html.is_empty() {
                            t!("nexus.no_description").into()
                        } else {
                            value.html.clone().into()
                        })
                    })
                })
                .selectable(true)
                .font_family(PIXEL_FONT.family)
                .text_size(scaled(&z, 12.0))
                .line_height(scaled(&z, 19.0))
                .text_color(theme_color(TEXT))
                .gap(scaled(&z, 6.0)),
        )
        .child(when(
            move || formatted.with(|value| !value.links.is_empty()),
            move || {
                let expanded = signal(false);
                view()
                    .flex_col()
                    .gap(scaled(&z, 4.0))
                    .child(
                        view().flex_row().child(
                            button(
                                &z,
                                move || {
                                    t!(
                                        "nexus.description_links",
                                        count = formatted.with(|value| value.links.len())
                                    )
                                },
                                true,
                                move || expanded.update(|value| *value = !*value),
                            )
                            .accessibility_state(move || {
                                AccessibilityState {
                                    expanded: Some(expanded.get()),
                                    ..AccessibilityState::default()
                                }
                            }),
                        ),
                    )
                    .child(when(
                        move || expanded.get(),
                        move || {
                            text_view()
                                .html(move || {
                                    formatted.with(|value| {
                                        Some(
                                            value
                                                .links
                                                .iter()
                                                .map(|url| url.replace('&', "&amp;"))
                                                .collect::<Vec<_>>()
                                                .join("<br>")
                                                .into(),
                                        )
                                    })
                                })
                                .selectable(true)
                                .font_family(PIXEL_FONT.family)
                                .text_size(scaled(&z, 11.0))
                                .text_color(theme_color(TEXT_MUTED))
                        },
                    ))
            },
        ))
}

fn actions(ui: &Ui, row: ReadSignal<NexusModRow>) -> impl IntoElement {
    let ui = ui.clone();
    dynamic(move || {
        let direct = ui.nexus_key_saved.get() && row.with(|item| item.download_id.is_some());
        let files = row.with(|item| item.has_page && item.page_url.is_some());
        let z = ui.zoom;
        let mut controls = view().flex_row().flex_wrap().gap(scaled(&z, 6.0));
        if direct {
            let install = ui.clone();
            controls = controls.child(primary_button(
                &z,
                move || t!("remote.prepare_nexus"),
                ui.remote_busy.get().is_none() && ui.pending_install.get().is_none(),
                move || install.prepare_catalogue_nexus(row.get().id),
            ));
        } else if files {
            let browser = ui.clone();
            controls = controls.child(primary_button(
                &z,
                move || t!("nexus.open_files"),
                true,
                move || browser.open_nexus_download(row.get().id),
            ));
        }
        if row.with(|item| item.page_url.is_some()) {
            controls = controls.child(more_actions(&ui, row, direct && files));
        }
        controls
    })
}

fn more_actions(
    ui: &Ui,
    row: ReadSignal<NexusModRow>,
    include_files: bool,
) -> nsh_base::MenuElement {
    let z = ui.zoom;
    let browser = ui.clone();
    let notice = ui.notice;
    let mut menu = action_menu(&z, move || t!("local.row_actions"));
    if include_files {
        let files = ui.clone();
        menu = menu.child(
            action_menu_item(&z)
                .on_select(move || files.open_nexus_download(row.get().id))
                .child(pix(move || t!("nexus.open_files"), 11.0, TEXT, &z)),
        );
    }
    menu.child(
        action_menu_item(&z)
            .on_select(move || {
                if let Some(url) = row.get().page_url {
                    browser.open_link(&url);
                }
            })
            .child(pix(move || t!("nexus.view_mod"), 11.0, TEXT, &z)),
    )
    .child(
        action_menu_item(&z)
            .on_select(move || copy_link(row.get().page_url, notice))
            .child(pix(move || t!("nexus.copy_link"), 11.0, TEXT, &z)),
    )
}

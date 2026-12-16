//! Catalogue tile, compact list row and shared mod details.

use super::Browse;

mod detail;
use crate::app_state::{NexusModRow, Ui};
use crate::components::{focus_ring, pix, pix_c, scaled};
use crate::palette::*;
use cuprum_core::mods::ModStatus;
pub(super) use detail::detail_panel;
use nsh_base::{context_menu, menu_item};
use nsh_core::element::ImageSrc;
use nsh_core::prelude::*;

pub(super) fn catalogue_card(
    ui: &Ui,
    browse: Browse,
    row: ReadSignal<NexusModRow>,
    list: bool,
) -> View {
    let z = ui.zoom;
    let summary = if list {
        list_summary(&z, row, ui)
    } else {
        tile_summary(&z, row, ui)
    };

    let selected = move || {
        browse
            .detail
            .id
            .with(|id| row.with(|item| id.as_ref() == Some(&item.id)))
    };
    let trigger = browse
        .detail
        .row(summary, row.with(|item| item.id.clone()))
        .role(AccessibilityRole::Button)
        .label(move || row.get().name)
        .accessibility_state(move || AccessibilityState {
            expanded: Some(row.with(|item| browse.detail.current().as_ref() == Some(&item.id))),
            selected: selected(),
            ..AccessibilityState::default()
        })
        .cursor(Cursor::Pointer)
        .hover(|s| s.bg(theme_color(SURFACE_RAISED)))
        .focus_visible(focus_ring(&z));
    view()
        .flex_col()
        .min_w(px(0.0))
        .bg(theme_color_with(move || {
            if selected() { ACCENT_SURFACE } else { SURFACE }
        }))
        .border(scaled(&z, 1.0))
        .border_color(theme_color_with(move || {
            if selected() { ACCENT } else { BORDER_DIM }
        }))
        .child(card_menu(ui, browse, row).trigger(trigger))
}

fn card_menu(
    ui: &Ui,
    browse: Browse,
    row: ReadSignal<NexusModRow>,
) -> nsh_base::ContextMenuElement {
    let z = ui.zoom;
    let key = ui.nexus_key_saved;
    let downloading = ui.remote_busy;
    let download = ui.clone();
    let files = ui.clone();
    let public = ui.clone();
    let notice = ui.notice;
    context_menu()
        .popup_style(move |s| {
            s.bg(theme_color(SURFACE_RAISED))
                .border(scaled(&z, 1.0))
                .border_color(theme_color(BORDER_DIM))
        })
        .child(context_action(&z, "common.details", move || {
            browse.detail.open(row.with(|item| item.id.clone()))
        }))
        .child(
            menu_item()
                .disabled(move || {
                    !key.get() || downloading.get().is_some() || row.get().download_id.is_none()
                })
                .on_select(move || {
                    if row.get().download_id.is_some() {
                        download.prepare_catalogue_nexus(row.get().id);
                    }
                })
                .px(scaled(&z, 8.0))
                .py(scaled(&z, 5.0))
                .hover(|s| s.bg(theme_color(BORDER_DIM)))
                .focus(|s| s.bg(theme_color(BORDER_DIM)))
                .child(pix(move || t!("remote.prepare_nexus"), 11.0, TEXT, &z)),
        )
        .child(when(
            move || row.get().page_url.is_some(),
            move || {
                let files = files.clone();
                context_action(&z, "nexus.open_files", move || {
                    files.open_nexus_download(row.get().id)
                })
            },
        ))
        .child(when(
            move || row.get().page_url.is_some(),
            move || {
                let public = public.clone();
                context_action(&z, "nexus.view_mod", move || {
                    if let Some(url) = row.get().page_url {
                        public.open_link(&url);
                    }
                })
            },
        ))
        .child(when(
            move || row.get().page_url.is_some(),
            move || {
                context_action(&z, "nexus.copy_link", move || {
                    copy_link(row.get().page_url, notice)
                })
            },
        ))
}

fn context_action(
    z: &Signal<u8>,
    key: &'static str,
    action: impl Fn() + 'static,
) -> nsh_base::MenuItemElement {
    menu_item()
        .on_select(action)
        .px(scaled(z, 8.0))
        .py(scaled(z, 5.0))
        .hover(|s| s.bg(theme_color(BORDER_DIM)))
        .focus(|s| s.bg(theme_color(BORDER_DIM)))
        .child(pix(move || t!(key), 11.0, TEXT, z))
}

fn copy_link(url: Option<String>, notice: Signal<String>) {
    if let Some(url) = url {
        drop(set_clipboard_text(url));
        notice.set(t!("nexus.link_copied"));
    }
}

fn tile_summary(z: &Signal<u8>, row: ReadSignal<NexusModRow>, ui: &Ui) -> View {
    view()
        .flex_col()
        .min_w(px(0.0))
        .child(cover(z, move || row.get().cover, ui, CoverSize::Tile))
        .child(
            view()
                .flex_col()
                .gap(scaled(z, 3.0))
                .p(scaled(z, 6.0))
                .child(pix(move || row.get().name, 12.0, TEXT, z).truncate())
                .child(
                    pix(
                        move || {
                            let row = row.get();
                            format!(
                                "{} · {}",
                                row.author,
                                t!("nexus.download_count", count = row.downloads_count)
                            )
                        },
                        10.0,
                        TEXT_MUTED,
                        z,
                    )
                    .truncate(),
                )
                .child(
                    pix(
                        move || {
                            row.with(|item| {
                                item.description
                                    .trim()
                                    .lines()
                                    .next()
                                    .unwrap_or_default()
                                    .to_owned()
                            })
                        },
                        11.0,
                        TEXT_MUTED,
                        z,
                    )
                    .number_of_lines(2u32)
                    .text_overflow(nsh_core::EllipsizeMode::Tail)
                    .h(scaled(z, 30.0)),
                )
                .child(badges(z, row)),
        )
}

fn list_summary(z: &Signal<u8>, row: ReadSignal<NexusModRow>, ui: &Ui) -> View {
    view()
        .flex_row()
        .items_center()
        .gap(scaled(z, 8.0))
        .p(scaled(z, 5.0))
        .child(view().w(scaled(z, 62.0)).flex_shrink_0().child(cover(
            z,
            move || row.get().cover,
            ui,
            CoverSize::Thumb,
        )))
        .child(
            view()
                .flex_col()
                .flex_1()
                .min_w(px(0.0))
                .gap(scaled(z, 2.0))
                .child(pix(move || row.get().name, 12.0, TEXT, z).truncate())
                .child(
                    pix(
                        move || {
                            let row = row.get();
                            format!(
                                "{} · {} · {}",
                                row.author,
                                t!("nexus.download_count", count = row.downloads_count),
                                t!("nexus.endorsements", count = row.endorsements),
                            )
                        },
                        10.0,
                        TEXT_MUTED,
                        z,
                    )
                    .truncate(),
                )
                .child(
                    pix(
                        move || {
                            row.get()
                                .description
                                .lines()
                                .find(|line| !line.trim().is_empty())
                                .unwrap_or_default()
                                .to_owned()
                        },
                        10.0,
                        TEXT_MUTED,
                        z,
                    )
                    .truncate(),
                ),
        )
        .child(badges(z, row).max_w(percentage(0.4)))
}

enum CoverSize {
    Tile,
    Thumb,
    Detail,
}

fn cover(
    z: &Signal<u8>,
    source: impl Fn() -> Option<String> + 'static,
    ui: &Ui,
    size: CoverSize,
) -> View {
    let (height, fit) = match size {
        CoverSize::Tile => (101.0, ResizeMode::Cover),
        CoverSize::Thumb => (43.0, ResizeMode::Cover),
        CoverSize::Detail => (156.0, ResizeMode::Contain),
    };
    catalogue_cover(z, source, ui, view().h(scaled(z, height)), fit)
}

pub(super) fn catalogue_cover(
    z: &Signal<u8>,
    source: impl Fn() -> Option<String> + 'static,
    ui: &Ui,
    slot: View,
    fit: ResizeMode,
) -> View {
    let z = *z;
    let artwork = Artwork::new(ui, source);
    slot.w_full()
        .flex_shrink_0()
        .overflow_hidden()
        .bg(theme_color(SURFACE_RAISED))
        .child(
            when(move || artwork.available(), move || artwork.image(fit)).otherwise(move || {
                view()
                    .absolute()
                    .w_full()
                    .h_full()
                    .items_center()
                    .justify_center()
                    .child(pix(move || t!("nexus.no_cover"), 10.0, TEXT_MUTED, &z))
            }),
        )
}

#[derive(Clone, Copy)]
struct Artwork {
    path: Memo<Option<String>>,
    failed: Signal<Option<String>>,
}

impl Artwork {
    fn new(ui: &Ui, source: impl Fn() -> Option<String> + 'static) -> Self {
        let ui = ui.clone();
        Self {
            path: computed(move || source().and_then(|source| ui.catalogue_cover_path(&source))),
            failed: signal(None),
        }
    }

    fn available(self) -> bool {
        self.path
            .with(|path| path.is_some() && self.failed.with(|failed| failed != path))
    }

    fn image(self, fit: ResizeMode) -> impl IntoElement {
        image(move || ImageSrc::from(self.path.get().unwrap_or_default()))
            .absolute()
            .w_full()
            .h_full()
            .object_fit(fit)
            .on_error(move |_: &str| self.failed.set(self.path.get()))
    }
}

fn badges(z: &Signal<u8>, row: ReadSignal<NexusModRow>) -> View {
    let z = *z;
    view()
        .flex_row()
        .min_w(px(0.0))
        .gap(scaled(&z, 5.0))
        .child(
            pix_c(
                move || {
                    row.with(|item| {
                        if let (Some(ModStatus::OutOfDate), Some(installed)) =
                            (item.status, &item.installed_version)
                        {
                            t!(
                                "browser.upgrade",
                                installed = installed,
                                version = &item.version
                            )
                        } else {
                            format!("{} · {}", item.version, t!(item.state_key()))
                        }
                    })
                },
                10.0,
                theme_color_with(move || state_color(row.with(|item| item.status), TEXT_MUTED)),
                &z,
            )
            .truncate(),
        )
        .child(when(
            move || row.with(|item| item.adult),
            move || pix(move || t!("nexus.adult_badge"), 10.0, REQUEST, &z),
        ))
}

fn state_color(status: Option<ModStatus>, absent: ColorRole) -> ColorRole {
    match status {
        Some(ModStatus::Disabled) => DANGER,
        Some(ModStatus::OutOfDate) => WARN,
        Some(_) => ACCENT,
        None => absent,
    }
}

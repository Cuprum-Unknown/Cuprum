use nsh_core::{EllipsizeMode, prelude::*};

use crate::app_state::{NEXUS_PAGE_SIZE, RemoteFilter, RemoteRow, Ui};
use crate::components::{button, choice_button, focus_ring, pix, pix_c, scaled};
use crate::palette::*;

use super::{
    ListPosition, ResultsPage,
    card::catalogue_cover,
    layout::{DetailSelection, split_view},
};

mod detail;
mod documentation;

use detail::detail;

#[derive(Clone, Copy)]
pub(super) struct Browse {
    filter: Signal<RemoteFilter>,
    page: ResultsPage,
    current: Memo<usize>,
    rows: Memo<Vec<RemoteRow>>,
    total: Memo<usize>,
    scroll: ListPosition,
    detail: DetailSelection,
}

impl Browse {
    pub fn new(ui: &Ui, query: Signal<String>) -> Self {
        let filter = signal(RemoteFilter::All);
        let catalogue = ui.remote_all;
        let settings = ui.settings;
        let results = computed(move || {
            let query = query.get().trim().to_lowercase();
            let filter = filter.get();
            let adult = settings.get().dashboard_show_adult_mods;
            catalogue.with(|rows| {
                rows.iter()
                    .filter(|row| {
                        row.thunderstore.as_ref().is_some_and(|package| {
                            (adult || !package.has_nsfw_content)
                                && filter.matches(row)
                                && (query.is_empty()
                                    || package.full_name.to_lowercase().contains(&query)
                                    || package.versions.first().is_some_and(|version| {
                                        version.description.to_lowercase().contains(&query)
                                    }))
                        })
                    })
                    .cloned()
                    .collect::<Vec<_>>()
            })
        });
        let total = computed(move || results.with(Vec::len));
        let page = ResultsPage::new(total);
        let current = page.current;
        let rows = computed(move || {
            results.with(|rows| {
                rows.iter()
                    .skip(current.get() * NEXUS_PAGE_SIZE)
                    .take(NEXUS_PAGE_SIZE)
                    .cloned()
                    .collect::<Vec<_>>()
            })
        });
        Self {
            filter,
            page,
            current,
            rows,
            total,
            scroll: page.scroll,
            detail: page.detail,
        }
    }

    pub fn go_to(self, page: usize) {
        self.page.go_to(page);
    }
}

pub(super) fn catalogue(ui: &Ui, browse: Browse, wide: Memo<bool>) -> View {
    let all = ui.remote_all;
    let settings = ui.settings;
    let selected = computed(move || {
        let id = browse.detail.current()?;
        let show_adult = settings.get().dashboard_show_adult_mods;
        all.with(|rows| {
            rows.iter()
                .find(|row| row.key == id && (show_adult || !row.adult()))
                .cloned()
        })
    });
    let in_results = computed(move || {
        browse.detail.id.with(|id| {
            browse
                .rows
                .with(|rows| rows.iter().any(|row| Some(&row.key) == id.as_ref()))
        })
    });
    let list_ui = ui.clone();
    let detail_ui = ui.clone();
    split_view(
        ui.zoom,
        wide,
        browse.detail,
        in_results,
        move || selected.with(Option::is_some),
        move || catalogue_list(&list_ui, browse),
        move || {
            view().flex_col().flex_1().min_h(px(0.0)).child(each(
                move || selected.get().into_iter().collect::<Vec<_>>(),
                |row| row.key.clone(),
                {
                    let ui = detail_ui.clone();
                    move |row, _| detail(&ui, row)
                },
            ))
        },
    )
}

const CARD_GAP: f32 = 8.0;
const CARD_MIN_WIDTH: f32 = 160.0;
const CARD_MAX_WIDTH: f32 = 192.0;

fn grid_columns(width: f32, zoom: u8) -> u16 {
    let width = width / f32::from(zoom);
    (((width + CARD_GAP) / (CARD_MIN_WIDTH + CARD_GAP)) as u16).clamp(1, 6)
}

fn grid_max_width(columns: u16) -> f32 {
    let columns = f32::from(columns);
    columns * CARD_MAX_WIDTH + (columns - 1.0) * CARD_GAP
}

#[cfg(test)]
mod tests {
    use super::{grid_columns, grid_max_width};

    #[test]
    fn square_card_grid_accounts_for_gaps_and_zoom() {
        assert_eq!(grid_columns(327.0, 1), 1);
        assert_eq!(grid_columns(328.0, 1), 2);
        assert_eq!(grid_columns(655.0, 2), 1);
        assert_eq!(grid_columns(656.0, 2), 2);
        assert_eq!(grid_columns(984.0, 3), 2);
        assert_eq!(grid_columns(1600.0, 1), 6);
        assert_eq!(grid_max_width(1), 192.0);
        assert_eq!(grid_max_width(2), 392.0);
    }
}

fn catalogue_list(ui: &Ui, browse: Browse) -> View {
    let z = ui.zoom;
    let busy = ui.thunderstore_refreshing;
    let all = ui.remote_all;
    let width = signal(0.0_f32);
    let columns = computed(move || grid_columns(width.get(), z.get()));
    let artwork = ui.clone();
    effect(move || {
        let urls = if busy.get() {
            Vec::new()
        } else {
            browse
                .rows
                .with(|rows| rows.iter().filter_map(cover_source).collect())
        };
        artwork.request_catalogue_covers(urls);
    });
    let cards = ui.clone();
    view()
        .flex_col()
        .flex_1()
        .min_h(px(0.0))
        .min_w(px(0.0))
        .gap(scaled(&z, 8.0))
        .child(toolbar(ui, browse))
        .child(refresh_error(&z, ui))
        .child(
            browse.scroll.view().child(
                view()
                    .flex_col()
                    .min_w(px(0.0))
                    .on_layout(move |bounds: &Bounds<Points>| {
                        if width.get_untracked() != bounds.size.width.0 {
                            width.set(bounds.size.width.0);
                        }
                    })
                    .child(when(
                        move || browse.total.get() == 0,
                        move || {
                            pix(
                                move || {
                                    if busy.get() {
                                        t!("remote.refreshing")
                                    } else if all.with(|rows| {
                                        rows.iter().any(|row| row.thunderstore.is_some())
                                    }) {
                                        t!("remote.empty_filtered")
                                    } else {
                                        t!("browser.catalogue_empty")
                                    }
                                },
                                12.0,
                                TEXT_MUTED,
                                &z,
                            )
                        },
                    ))
                    .child(
                        view()
                            .grid()
                            .grid_cols(move || columns.get())
                            .w_full()
                            .max_w(move || px(grid_max_width(columns.get()) * f32::from(z.get())))
                            .gap(scaled(&z, CARD_GAP))
                            .child(each(
                                browse.rows,
                                |row| row.key.clone(),
                                move |item, _| card(&cards, item, browse.detail),
                            )),
                    ),
            ),
        )
        .child(when(
            move || browse.total.get() > 0,
            move || {
                super::pager(&z, browse.current, browse.total, move |page| {
                    browse.go_to(page)
                })
            },
        ))
}

fn toolbar(ui: &Ui, browse: Browse) -> View {
    let z = ui.zoom;
    let busy = ui.thunderstore_refreshing;
    let refresh = ui.clone();
    let mut bar = view()
        .flex_row()
        .flex_wrap()
        .items_center()
        .gap(scaled(&z, 6.0));
    for (filter, key) in [
        (RemoteFilter::All, "remote.filter_all"),
        (RemoteFilter::Installed, "remote.filter_installed"),
        (RemoteFilter::Missing, "remote.filter_missing"),
    ] {
        bar = bar.child(choice_button(
            &z,
            move || t!(key),
            move || browse.filter.get() == filter,
            move || {
                browse.filter.set(filter);
                browse.go_to(0);
            },
        ));
    }
    bar.child(dynamic(move || {
        let refreshing = busy.get();
        let refresh = refresh.clone();
        button(
            &z,
            move || {
                if refreshing {
                    t!("remote.refreshing")
                } else {
                    t!("common.refresh")
                }
            },
            !refreshing,
            move || refresh.refresh_thunderstore(),
        )
    }))
}

pub(super) fn refresh_error(z: &Signal<u8>, ui: &Ui) -> View {
    let z = *z;
    let error = ui.thunderstore_error;
    view().child(when(
        move || error.get().is_some(),
        move || {
            pix(
                move || {
                    t!(
                        "remote.thunderstore_refresh_failed",
                        error = error.get().unwrap_or_default()
                    )
                },
                10.0,
                WARN,
                &z,
            )
        },
    ))
}

fn cover_source(row: &RemoteRow) -> Option<String> {
    row.thunderstore.as_ref()?.versions.first()?.icon.clone()
}

fn card(ui: &Ui, item: ReadSignal<RemoteRow>, selection: DetailSelection) -> View {
    let z = ui.zoom;
    let anchor = element_ref();
    let selected = move || {
        selection
            .id
            .with(|id| item.with(|row| id.as_ref() == Some(&row.key)))
    };
    view()
        .flex_col()
        .min_w(px(0.0))
        .border(scaled(&z, 1.0))
        .border_color(theme_color_with(move || {
            if selected() { ACCENT } else { BORDER_DIM }
        }))
        .bg(theme_color(SURFACE))
        .cursor(Cursor::Pointer)
        .hover(|style| style.bg(theme_color(SURFACE_RAISED)))
        .focus_visible(focus_ring(&z))
        .focusable(true)
        .role(AccessibilityRole::Button)
        .label(move || item.with(|row| row.name().to_owned()))
        .accessibility_state(move || AccessibilityState {
            expanded: Some(item.with(|row| selection.current().as_ref() == Some(&row.key))),
            selected: selected(),
            ..Default::default()
        })
        .element_ref(&anchor)
        .on_layout(move |_: &Bounds<Points>| {
            item.with(|row| selection.restore_row(&row.key, anchor))
        })
        .on_press(move || selection.open(item.with(|row| row.key.clone()), anchor))
        .child(catalogue_cover(
            &z,
            move || item.with(cover_source),
            ui,
            view().aspect_square(),
            ResizeMode::Contain,
        ))
        .child(card_info(&z, item))
}

fn card_info(z: &Signal<u8>, item: ReadSignal<RemoteRow>) -> View {
    let z = *z;
    view()
        .flex_col()
        .min_w(px(0.0))
        .gap(scaled(&z, 4.0))
        .p(scaled(&z, 8.0))
        .child(
            pix(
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
                            .map(|package| package.owner.clone())
                            .unwrap_or_default()
                    })
                },
                10.0,
                TEXT_MUTED,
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
                            .and_then(|package| package.versions.first())
                            .map(|version| {
                                version
                                    .description
                                    .split_whitespace()
                                    .collect::<Vec<_>>()
                                    .join(" ")
                            })
                            .unwrap_or_default()
                    })
                },
                10.0,
                TEXT_MUTED,
                &z,
            )
            .number_of_lines(2u32)
            .text_overflow(EllipsizeMode::Tail),
        )
        .child(install_status(&z, item).truncate())
}

fn install_status(z: &Signal<u8>, item: ReadSignal<RemoteRow>) -> Text {
    pix_c(
        move || {
            item.with(|row| match &row.thunderstore_version {
                Some(version) => t!("nexus.installed", version = version),
                None if row.installed.is_some() => t!("remote.thunderstore_other_source"),
                None => t!("browser.not_installed"),
            })
        },
        10.0,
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

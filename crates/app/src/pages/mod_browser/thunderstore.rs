use nsh_core::prelude::*;

use crate::app_state::{CATALOGUE_PAGE_SIZE, RemoteFilter, RemoteRow, Ui};
use crate::components::scaled;

use super::{
    ResultsPage,
    layout::{DetailSelection, split_view},
    toolbar::{Controls, choice_items, choices, sort_and_view},
};

mod cards;
mod detail;
mod documentation;

use cards::{card, cover_source, install_status};
use detail::detail;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    Cards,
    Grid,
    List,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Sort {
    Catalogue,
    Name,
    Author,
}

#[derive(Clone, Copy)]
pub(super) struct Browse {
    filter: Signal<RemoteFilter>,
    show_deprecated: Signal<bool>,
    sort: Signal<Sort>,
    mode: Signal<Mode>,
    page: ResultsPage,
    rows: Memo<Vec<RemoteRow>>,
    total: Memo<usize>,
    pub(super) detail: DetailSelection,
}

impl Browse {
    pub fn new(ui: &Ui, search: super::search::Search) -> Self {
        let show_deprecated = signal(false);
        let filter = signal(RemoteFilter::All);
        let sort = signal(Sort::Catalogue);
        let catalogue = ui.remote_all;
        let settings = ui.settings;
        let results = computed(move || {
            let filter = filter.get();
            let include_deprecated = show_deprecated.get();
            let adult = settings.with(|s| s.dashboard_show_adult_mods);
            search.with(|hits| {
                catalogue.with(|rows| {
                    let mut matches = rows
                        .iter()
                        .enumerate()
                        .filter(|(_, row)| {
                            row.visible_in_store(adult, include_deprecated)
                                && filter.matches(row)
                                && hits.is_none_or(|h| h.store.contains(&row.key))
                        })
                        .map(|(i, _)| i)
                        .collect::<Vec<_>>();
                    match sort.get() {
                        Sort::Catalogue => {}
                        Sort::Name => {
                            matches.sort_by_cached_key(|&i| rows[i].name().to_lowercase())
                        }
                        Sort::Author => matches.sort_by_cached_key(|&i| {
                            rows[i]
                                .thunderstore
                                .as_ref()
                                .map(|p| p.owner.to_lowercase())
                        }),
                    }
                    matches
                })
            })
        });
        let total = computed(move || results.with(Vec::len));
        let page = ResultsPage::new(total);
        let current = page.current;
        let rows = computed(move || {
            catalogue.with(|all| {
                results.with(|rows| {
                    rows.iter()
                        .skip(current.get() * CATALOGUE_PAGE_SIZE)
                        .take(CATALOGUE_PAGE_SIZE)
                        .map(|&i| all[i].clone())
                        .collect::<Vec<_>>()
                })
            })
        });
        effect(move || {
            page.detail.focus.set_order(
                rows.with(|rows| rows.iter().map(|row| row.key.clone()).collect()),
                false,
            )
        });
        Self {
            filter,
            show_deprecated,
            mode: signal(Mode::Cards),
            sort,
            page,
            rows,
            total,
            detail: page.detail,
        }
    }

    pub fn go_to(self, page: usize) {
        self.page.go_to(page);
    }
}

pub(super) fn catalogue(ui: &Ui, controls: Controls, wide: Memo<bool>) -> View {
    let browse = controls.thunderstore;
    let all = ui.remote_all;
    let settings = ui.settings;
    let selected = computed(move || {
        let id = browse.detail.current()?;
        let show_deprecated = browse.show_deprecated.get();
        let show_adult = settings.get().dashboard_show_adult_mods;
        all.with(|rows| {
            rows.iter()
                .find(|row| row.key == id && row.visible_in_store(show_adult, show_deprecated))
                .cloned()
        })
    });
    let list_ui = ui.clone();
    let detail_ui = ui.clone();
    split_view(
        ui.zoom,
        wide,
        browse.detail,
        move || selected.with(Option::is_some),
        move || catalogue_list(&list_ui, controls),
        move || {
            view().flex_col().flex_1().min_h(px(0.0)).child(each(
                move || selected.get().into_iter().collect::<Vec<_>>(),
                |row| row.key.clone(),
                {
                    let ui = detail_ui.clone();
                    move |row, _| detail(&ui, row, wide, controls.compact)
                },
            ))
        },
    )
}

const CARD_GAP: f32 = 8.0;
const CARD_MIN_WIDTH: f32 = 160.0;
const CARD_MAX_WIDTH: f32 = 192.0;

fn info_columns(width: f32, zoom: u8) -> u16 {
    (((width / f32::from(zoom) + CARD_GAP) / (276.0 + CARD_GAP)) as u16).clamp(1, 5)
}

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
    use super::{grid_columns, grid_max_width, info_columns};

    #[test]
    fn info_cards_respect_logical_width_and_gap() {
        assert_eq!(info_columns(559.0, 1), 1);
        assert_eq!(info_columns(560.0, 1), 2);
        assert_eq!(info_columns(1120.0, 2), 2);
        assert_eq!(info_columns(2532.0, 3), 3);
        assert_eq!(info_columns(4000.0, 1), 5);
    }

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

fn catalogue_list(ui: &Ui, controls: Controls) -> View {
    let browse = controls.thunderstore;
    let z = ui.zoom;
    let busy = ui.thunderstore_refreshing;
    let all = ui.remote_all;
    let cached =
        computed(move || all.with(|rows| rows.iter().any(|row| row.thunderstore.is_some())));
    let error = ui.thunderstore_error;
    let width = signal(0.0_f32);
    let mode = computed(move || {
        if browse.detail.current().is_some() {
            Mode::List
        } else {
            browse.mode.get()
        }
    });
    let columns = computed(move || match mode.get() {
        Mode::List => 1,
        Mode::Cards => info_columns(width.get(), z.get()),
        Mode::Grid => grid_columns(width.get(), z.get()),
    });
    effect(move || browse.detail.columns.set(columns.get()));
    let artwork = ui.clone();
    effect(move || {
        let urls = browse
            .rows
            .with(|rows| rows.iter().filter_map(cover_source).collect());
        artwork.request_catalogue_covers(urls, !busy.get());
    });
    let cards = ui.clone();
    let results_view = view()
        .flex_col()
        .min_w(px(0.0))
        .on_layout(move |bounds: &Bounds<Points>| {
            if width.get_untracked() != bounds.size.width.0 {
                width.set(bounds.size.width.0);
            }
        })
        .child(when(
            move || {
                browse.total.get() == 0 && !controls.search.pending() && !controls.search.failed()
            },
            move || {
                super::feedback::empty(
                    z,
                    move || {
                        if busy.get() {
                            t!("remote.refreshing")
                        } else if cached.get() {
                            t!("remote.empty_filtered")
                        } else {
                            t!("browser.catalogue_empty")
                        }
                    },
                    move || {
                        !busy.get()
                            && cached.get()
                            && (browse.filter.get() != RemoteFilter::All || controls.has_query())
                    },
                    move || {
                        browse.filter.set(RemoteFilter::All);
                        browse.go_to(0);
                        controls.search("");
                    },
                )
            },
        ))
        .child(dynamic(move || {
            let mode = mode.get();
            let ui = cards.clone();
            let grid = view()
                .grid()
                .grid_cols(move || columns.get())
                .w_full()
                .gap(scaled(&z, if mode == Mode::List { 4.0 } else { CARD_GAP }));
            let grid = if mode == Mode::Grid {
                grid.max_w(move || px(grid_max_width(columns.get()) * f32::from(z.get())))
            } else {
                grid
            };
            grid.child(each(
                browse.rows,
                |row| row.key.clone(),
                move |item, _| card(&ui, item, browse.detail, mode),
            ))
        }));
    super::result_pane(
        ui,
        controls,
        browse.page,
        super::feedback::catalogue(
            z,
            move || error.get().unwrap_or_default(),
            move || cached.get(),
        ),
        results_view,
    )
}

pub(super) fn toolbar(ui: &Ui, browse: Browse) -> View {
    let z = ui.zoom;
    view()
        .max_w(percentage(1.0))
        .flex_row()
        .flex_wrap()
        .items_center()
        .gap(scaled(&z, 6.0))
        .child(choices(
            &z,
            move || browse.filter.get(),
            &[
                (RemoteFilter::All, "remote.filter_all"),
                (RemoteFilter::Installed, "remote.filter_installed"),
                (RemoteFilter::Missing, "remote.filter_missing"),
                (RemoteFilter::Updates, "nexus.filter_updates"),
            ],
            move |value| {
                browse.filter.set(value);
                browse.go_to(0);
            },
        ))
        .child(
            view()
                .flex_row()
                .items_center()
                .gap(scaled(&z, 4.0))
                .child(crate::components::check_cell(
                    &z,
                    move || t!("remote.show_deprecated"),
                    move || {
                        if browse.show_deprecated.get() {
                            nsh_core::Checked::True
                        } else {
                            nsh_core::Checked::False
                        }
                    },
                    move |_| {
                        browse.show_deprecated.update(|show| *show = !*show);
                        browse.go_to(0);
                    },
                ))
                .child(crate::components::pix(
                    move || t!("remote.show_deprecated"),
                    11.0,
                    crate::palette::TEXT,
                    &z,
                )),
        )
        .child(sort_and_view(
            &z,
            choice_items(
                &z,
                move || browse.sort.get(),
                &[
                    (Sort::Catalogue, "browser.catalogue_order"),
                    (Sort::Name, "nexus.sort_name"),
                    (Sort::Author, "nexus.sort_author"),
                ],
                move |value| {
                    browse.sort.set(value);
                    browse.go_to(0);
                },
            ),
            choice_items(
                &z,
                move || browse.mode.get(),
                &[
                    (Mode::Cards, "browser.cards"),
                    (Mode::Grid, "browser.grid"),
                    (Mode::List, "browser.list"),
                ],
                move |value| {
                    browse.mode.set(value);
                    browse.detail.clear();
                    browse.page.scroll.reset();
                },
            ),
        ))
}

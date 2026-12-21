//! Nexus catalogue, filters, sorting and controls.

mod cards;
mod detail;
mod markup;

use super::{
    ResultsPage, feedback,
    layout::{DetailSelection, split_view},
    result_pane,
    toolbar::{Controls, choice_items, choices, sort_and_view},
};
use crate::app_state::{CATALOGUE_PAGE_SIZE, NexusModRow, Ui};
use crate::components::{button, scaled};
use cards::catalogue_card;
use cuprum_core::mods::ModStatus;
use detail::detail_panel;
use nsh_core::prelude::*;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Filter {
    All,
    Installed,
    Missing,
    Updates,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Sort {
    Downloads,
    Endorsements,
    Name,
    Author,
}

const FILTERS: [(Filter, &str); 4] = [
    (Filter::All, "nexus.filter_all"),
    (Filter::Installed, "nexus.filter_installed"),
    (Filter::Missing, "nexus.filter_missing"),
    (Filter::Updates, "nexus.filter_updates"),
];
const SORTS: [(Sort, &str); 4] = [
    (Sort::Downloads, "nexus.sort_downloads"),
    (Sort::Endorsements, "nexus.sort_endorsements"),
    (Sort::Name, "nexus.sort_name"),
    (Sort::Author, "nexus.sort_author"),
];

#[derive(Clone, Copy)]
pub(super) struct Browse {
    filter: Signal<Filter>,
    sort: Signal<Sort>,
    pub page: ResultsPage,
    pub results: Memo<Vec<usize>>,
    pub rows: Memo<Vec<NexusModRow>>,
    pub detail: DetailSelection,
}

impl Browse {
    pub fn new(ui: &Ui, search: super::search::Search) -> Self {
        let filter = signal(Filter::All);
        let sort = signal(Sort::Downloads);
        let all = ui.nexus_rows;
        let settings = ui.settings;
        let results = computed(move || {
            search.with(|hits| {
                all.with(|rows| {
                    select_rows(
                        rows,
                        hits.map(|h| &h.nexus),
                        filter.get(),
                        sort.get(),
                        settings.with(|s| s.dashboard_show_adult_mods),
                    )
                })
            })
        });
        let page = ResultsPage::new(computed(move || results.with(Vec::len)));
        let current = page.current;
        let rows = computed(move || {
            all.with(|all| {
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
                rows.with(|rows| rows.iter().map(|row| row.id.clone()).collect()),
                false,
            )
        });
        Self {
            filter,
            sort,
            page,
            results,
            rows,
            detail: page.detail,
        }
    }

    pub fn filtered(self) -> bool {
        self.filter.get() != Filter::All
    }

    pub fn clear_filter(self) {
        self.filter.set(Filter::All);
        self.go_to(0);
    }

    pub fn go_to(self, page: usize) {
        self.page.go_to(page);
    }
}

fn select_rows(
    rows: &[NexusModRow],
    hits: Option<&std::collections::HashSet<String>>,
    filter: Filter,
    sort: Sort,
    adult: bool,
) -> Vec<usize> {
    let mut indices = rows
        .iter()
        .enumerate()
        .filter(|(_, row)| {
            (adult || !row.adult)
                && match filter {
                    Filter::All => true,
                    Filter::Installed => row.status.is_some(),
                    Filter::Missing => row.status.is_none(),
                    Filter::Updates => row.status == Some(ModStatus::OutOfDate),
                }
                && hits.is_none_or(|ids| ids.contains(&row.id))
        })
        .map(|(i, _)| i)
        .collect::<Vec<_>>();
    match sort {
        Sort::Downloads => indices.sort_by_key(|&i| std::cmp::Reverse(rows[i].downloads_count)),
        Sort::Endorsements => indices.sort_by_key(|&i| std::cmp::Reverse(rows[i].endorsements)),
        Sort::Name => indices.sort_by_cached_key(|&i| rows[i].name.to_lowercase()),
        Sort::Author => indices.sort_by_cached_key(|&i| rows[i].author.to_lowercase()),
    }
    indices
}

pub(super) fn toolbar(ui: &Ui, browse: Browse) -> View {
    let z = ui.zoom;
    let settings = ui.settings;
    let preferences = ui.clone();
    let toggle = ui.clone();
    view()
        .max_w(percentage(1.0))
        .flex_row()
        .items_center()
        .flex_wrap()
        .gap(scaled(&z, 6.0))
        .child(choices(
            &z,
            move || browse.filter.get(),
            &FILTERS,
            move |value| {
                browse.filter.set(value);
                browse.go_to(0);
            },
        ))
        .child(sort_and_view(
            &z,
            choice_items(
                &z,
                move || browse.sort.get(),
                &SORTS,
                move |value| {
                    browse.sort.set(value);
                    browse.go_to(0);
                },
            ),
            choice_items(
                &z,
                move || settings.with(|s| s.dashboard_list_view),
                &[(false, "browser.grid"), (true, "browser.list")],
                move |list| {
                    preferences.set_nexus_dashboard_preferences(
                        list,
                        settings.with(|s| s.dashboard_show_adult_mods),
                    );
                    browse.detail.clear();
                    browse.page.scroll.reset();
                },
            ),
        ))
        .child(button(
            &z,
            move || {
                t!(if settings.with(|s| s.dashboard_show_adult_mods) {
                    "nexus.adult_on"
                } else {
                    "nexus.adult_off"
                })
            },
            true,
            move || {
                let value = settings.get();
                toggle.set_nexus_dashboard_preferences(
                    value.dashboard_list_view,
                    !value.dashboard_show_adult_mods,
                );
                browse.go_to(0);
            },
        ))
}

pub(super) fn catalogue(ui: &Ui, controls: Controls, wide: Memo<bool>) -> View {
    let browse = controls.nexus;
    let all = ui.nexus_rows;
    let settings = ui.settings;
    let selected = computed(move || {
        let id = browse.detail.current()?;
        let show_adult = settings.get().dashboard_show_adult_mods;
        all.with(|rows| {
            rows.iter()
                .find(|row| row.id == id && (show_adult || !row.adult))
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
                |row| row.id.clone(),
                {
                    let ui = detail_ui.clone();
                    move |row, _| detail_panel(&ui, row, wide, controls.compact)
                },
            ))
        },
    )
}

fn catalogue_columns(width: f32, zoom: u8) -> u16 {
    ((width / (185.0 * f32::from(zoom))) as u16).clamp(1, 6)
}

fn catalogue_list(ui: &Ui, controls: Controls) -> View {
    let browse = controls.nexus;
    let z = ui.zoom;
    let width = signal(0.0_f32);
    let error = ui.nexus_error;
    let results = browse.results;
    let rows = browse.rows;
    let grid_ui = ui.clone();
    let list_ui = ui.clone();
    let settings = ui.settings;
    let list = computed(move || {
        browse.detail.current().is_some() || settings.with(|s| s.dashboard_list_view)
    });
    let columns = computed(move || {
        if list.get() {
            1
        } else {
            catalogue_columns(width.get(), z.get())
        }
    });
    effect(move || browse.detail.columns.set(columns.get()));
    let covers = ui.clone();
    let page = ui.page;
    let refreshing = ui.nexus_refreshing;
    effect(move || {
        let urls = if page.get() == crate::shell::nav::BROWSE {
            rows.with(|rows| rows.iter().filter_map(|row| row.cover.clone()).collect())
        } else {
            Vec::new()
        };
        covers.request_catalogue_covers(urls, !refreshing.get());
    });
    let total = ui.nexus_total;
    let notice = feedback::catalogue(z, move || error.get(), move || total.get() > 0);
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
                results.with(Vec::is_empty)
                    && !controls.search.pending()
                    && !controls.search.failed()
            },
            move || {
                feedback::empty(
                    z,
                    move || {
                        if refreshing.get() {
                            t!("nexus.refreshing")
                        } else if total.get() == 0 {
                            t!("nexus.empty")
                        } else {
                            t!("nexus.no_results")
                        }
                    },
                    move || {
                        !refreshing.get()
                            && total.get() > 0
                            && (browse.filtered() || controls.has_query())
                    },
                    move || {
                        browse.clear_filter();
                        controls.search("");
                    },
                )
            },
        ))
        .child(
            when(
                move || list.get(),
                move || {
                    let ui = list_ui.clone();
                    view().flex_col().gap(scaled(&z, 5.0)).child(each(
                        move || rows.get(),
                        |row| row.id.clone(),
                        move |row, _| catalogue_card(&ui, browse, row, true),
                    ))
                },
            )
            .otherwise(move || {
                let ui = grid_ui.clone();
                view()
                    .grid()
                    .grid_cols(move || columns.get())
                    .gap(scaled(&z, 8.0))
                    .child(each(
                        move || rows.get(),
                        |row| row.id.clone(),
                        move |row, _| catalogue_card(&ui, browse, row, false),
                    ))
            }),
        );
    result_pane(ui, controls, browse.page, notice, results_view)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(name: &str, adult: bool, status: Option<ModStatus>) -> NexusModRow {
        NexusModRow {
            id: name.to_owned(),
            name: name.to_owned(),
            author: "Author".into(),
            version: "1.0".into(),
            downloads_count: 10,
            endorsements: 0,
            unique_downloads: 0,
            description: "Searchable description".into(),
            description_source: "".into(),
            dependencies: Vec::new(),
            cover: None,
            page_url: None,
            adult,
            has_page: false,
            download_id: None,
            status,
            installed_version: None,
        }
    }

    #[test]
    fn filters_by_search_ids_install_state_and_adult_preference() {
        let rows = vec![
            row("Zulu", false, Some(ModStatus::Disabled)),
            row("Alpha", false, Some(ModStatus::OutOfDate)),
            row("Hidden", true, Some(ModStatus::OutOfDate)),
            row("Uninstalled", false, None),
        ];
        let ids = ["Hidden", "Alpha", "Zulu", "Uninstalled", "Removed"]
            .map(String::from)
            .into();
        assert_eq!(
            select_rows(&rows, Some(&ids), Filter::Installed, Sort::Name, false),
            [1, 0]
        );
        assert_eq!(
            select_rows(&rows, None, Filter::Updates, Sort::Name, true),
            [1, 2]
        );
        let only_zulu = ["Zulu".to_owned()].into();
        assert_eq!(
            select_rows(&rows, Some(&only_zulu), Filter::All, Sort::Name, true),
            [0]
        );
    }
}

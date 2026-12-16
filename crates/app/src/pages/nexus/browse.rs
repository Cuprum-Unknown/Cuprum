//! Catalogue filters, sorting and controls.

use super::toolbar::{choice_items, choices, sort_and_view};
use crate::app_state::{NEXUS_PAGE_SIZE, NexusModRow, Ui};
use crate::components::{button, scaled};
use cuprum_core::mods::ModStatus;

use nsh_core::prelude::*;

use super::{ResultsPage, layout::DetailSelection};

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
    pub results: Memo<Vec<NexusModRow>>,
    pub rows: Memo<Vec<NexusModRow>>,
    pub detail: DetailSelection,
}

impl Browse {
    pub fn new(ui: &Ui, query: Signal<String>) -> Self {
        let filter = signal(Filter::All);
        let sort = signal(Sort::Downloads);
        let all = ui.nexus_rows;
        let settings = ui.settings;
        let results = computed(move || {
            select_rows(
                all.get(),
                &query.get(),
                filter.get(),
                sort.get(),
                settings.get().dashboard_show_adult_mods,
            )
        });
        let page = ResultsPage::new(computed(move || results.with(Vec::len)));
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
    mut rows: Vec<NexusModRow>,
    query: &str,
    filter: Filter,
    sort: Sort,
    adult: bool,
) -> Vec<NexusModRow> {
    let query = query.trim().to_lowercase();
    rows.retain(|row| {
        (adult || !row.adult)
            && match filter {
                Filter::All => true,
                Filter::Installed => row.status.is_some(),
                Filter::Missing => row.status.is_none(),
                Filter::Updates => row.status == Some(ModStatus::OutOfDate),
            }
            && (query.is_empty()
                || [&row.name, &row.author, &row.description]
                    .iter()
                    .any(|value| value.to_lowercase().contains(&query)))
    });
    match sort {
        Sort::Downloads => rows.sort_by_key(|row| std::cmp::Reverse(row.downloads_count)),
        Sort::Endorsements => rows.sort_by_key(|row| std::cmp::Reverse(row.endorsements)),
        Sort::Name => rows.sort_by_cached_key(|row| row.name.to_lowercase()),
        Sort::Author => rows.sort_by_cached_key(|row| row.author.to_lowercase()),
    }
    rows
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
    fn filters_by_description_install_state_and_adult_preference() {
        let rows = vec![
            row("Zulu", false, Some(ModStatus::Disabled)),
            row("Alpha", false, Some(ModStatus::OutOfDate)),
            row("Hidden", true, Some(ModStatus::OutOfDate)),
            row("Uninstalled", false, None),
        ];
        let installed = select_rows(
            rows.clone(),
            " DESCRIPTION ",
            Filter::Installed,
            Sort::Name,
            false,
        );
        assert_eq!(
            installed
                .iter()
                .map(|row| row.name.as_str())
                .collect::<Vec<_>>(),
            ["Alpha", "Zulu"]
        );
        let updated = select_rows(rows, "", Filter::Updates, Sort::Name, true);
        assert_eq!(
            updated
                .iter()
                .map(|row| row.name.as_str())
                .collect::<Vec<_>>(),
            ["Alpha", "Hidden"]
        );
    }
}

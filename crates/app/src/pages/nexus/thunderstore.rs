use nsh_core::prelude::*;

use crate::app_state::{NEXUS_PAGE_SIZE, RemoteFilter, RemoteRow, Ui, nexus_page_count};
use crate::components::{button, choice_button, focus_ring, pix, pix_c, scaled};
use crate::palette::*;

use super::{
    ListPosition,
    layout::{DetailSelection, split_view},
};

mod detail;
mod documentation;

use detail::detail;

#[derive(Clone, Copy)]
pub(super) struct Browse {
    filter: Signal<RemoteFilter>,
    page: Signal<usize>,
    current: Memo<usize>,
    rows: Memo<Vec<RemoteRow>>,
    total: Memo<usize>,
    scroll: ListPosition,
    detail: DetailSelection,
}

impl Browse {
    pub fn new(ui: &Ui, query: Signal<String>) -> Self {
        let filter = signal(RemoteFilter::All);
        let page = signal(0usize);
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
        let current = computed(move || page.get().min(nexus_page_count(total.get()) - 1));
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
            scroll: ListPosition::new(),
            detail: DetailSelection::new(),
        }
    }

    pub fn go_to(self, page: usize) {
        self.detail.clear();
        self.page.set(page);
        self.scroll.reset();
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

fn catalogue_list(ui: &Ui, browse: Browse) -> View {
    let z = ui.zoom;
    let busy = ui.thunderstore_refreshing;
    let all = ui.remote_all;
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
                    .child(each(
                        browse.rows,
                        |row| row.key.clone(),
                        move |item, _| row(&z, item, browse.detail),
                    )),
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

fn row(z: &Signal<u8>, item: ReadSignal<RemoteRow>, selection: DetailSelection) -> View {
    let z = *z;
    let anchor = element_ref();
    let selected = move || {
        selection
            .id
            .with(|id| item.with(|row| id.as_ref() == Some(&row.key)))
    };
    view()
        .flex_row()
        .items_center()
        .gap(scaled(&z, 8.0))
        .p(scaled(&z, 8.0))
        .min_w(px(0.0))
        .border_b(scaled(&z, 1.0))
        .border_b_color(theme_color(BORDER_DIM))
        .border_l(scaled(&z, 2.0))
        .border_l_color(theme_color_with(
            move || if selected() { ACCENT } else { SURFACE },
        ))
        .bg(theme_color_with(move || {
            if selected() { SURFACE_RAISED } else { SURFACE }
        }))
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
        .child(
            view()
                .flex_col()
                .flex_1()
                .min_w(px(0.0))
                .gap(scaled(&z, 4.0))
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
                ),
        )
        .child(install_status(&z, item))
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

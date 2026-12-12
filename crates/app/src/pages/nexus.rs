//! Shared browsing controls and retained state for both community directories.

mod browse;
mod card;
mod layout;
mod markup;
mod thunderstore;

use crate::app_state::{Ui, nexus_page_count};
use crate::components::{button, choice_button, pix, rise_in, scaled, text_input};
use crate::palette::*;
use browse::{Browse, toolbar};
use card::{catalogue_card, detail_panel};
use layout::split_view;
use nsh_core::prelude::*;

#[derive(Clone, Copy)]
struct ListPosition {
    element: ElementRef,
    offset: Signal<f32>,
}

impl ListPosition {
    fn new() -> Self {
        Self {
            element: element_ref(),
            offset: signal(0.0),
        }
    }

    fn reset(self) {
        self.offset.set(0.0);
        self.restore();
    }

    fn restore(self) {
        self.element
            .scroll_to(point(px(0.0), px(self.offset.get_untracked())), false);
    }

    fn view(self) -> Scroll {
        let laid_out = std::cell::Cell::new(false);
        scroll()
            .flex_1()
            .min_h(px(0.0))
            .scrollbar(true)
            .element_ref(&self.element)
            .on_scroll(move |event: &ScrollEvent| self.offset.set(event.offset.y.0))
            .on_layout(move |_: &Bounds<Points>| {
                if !laid_out.replace(true) {
                    self.restore();
                }
            })
    }
}

#[derive(Clone, Copy)]
struct ResultsPage {
    requested: Signal<usize>,
    current: Memo<usize>,
    scroll: ListPosition,
    detail: layout::DetailSelection,
}

impl ResultsPage {
    fn new(total: Memo<usize>) -> Self {
        let requested = signal(0usize);
        Self {
            requested,
            current: computed(move || requested.get().min(nexus_page_count(total.get()) - 1)),
            scroll: ListPosition::new(),
            detail: layout::DetailSelection::new(),
        }
    }

    fn go_to(self, page: usize) {
        self.detail.clear();
        self.requested.set(page);
        self.scroll.reset();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[component]
    fn Probe() -> impl IntoElement {
        let page = ResultsPage::new(computed(|| 200));
        page.scroll.offset.set(320.0);
        page.detail.open("package".into(), element_ref());
        page.detail.back(false, true);
        assert_eq!(page.scroll.offset.get(), 320.0);
        page.go_to(1);
        assert_eq!(page.current.get(), 1);
        assert_eq!(page.scroll.offset.get(), 0.0);
        assert!(page.detail.id.get().is_none());
        ran();
        view()
    }

    thread_local! { static RAN: std::cell::Cell<bool> = const { std::cell::Cell::new(false) }; }

    fn ran() {
        RAN.set(true);
    }

    #[test]
    fn narrow_detail_preserves_scroll_until_the_results_page_changes() {
        let mut core = nsh_core::Core::new(nsh_core::ApproxTextEngine, size(px(320.0), px(480.0)));
        core.mount_root(&nsh_core::element::Root::of::<Probe>());
        core.commit();
        assert!(RAN.get(), "browser probe did not finish");
    }
}

pub fn mod_browser(ui: &Ui) -> impl IntoElement {
    let z = ui.zoom;
    let query = signal(String::new());
    let width = signal(0.0_f32);
    let wide = computed(move || width.get() >= 760.0 * f32::from(z.get()));
    let nexus_selected = signal(false);
    let nexus_browse = Browse::new(ui, query);
    let thunderstore_browse = thunderstore::Browse::new(ui, query);
    let nexus_ui = ui.clone();
    let thunderstore_ui = ui.clone();
    view()
        .flex_col()
        .flex_1()
        .min_h(px(0.0))
        .min_w(px(0.0))
        .on_layout(move |bounds: &Bounds<Points>| width.set(bounds.size.width.0))
        .p(scaled(&z, 12.0))
        .gap(scaled(&z, 8.0))
        .bind_motion(&rise_in())
        .child(pix(move || t!("nav.mod_browser"), 16.0, TEXT, &z))
        .child(
            view()
                .flex_row()
                .flex_wrap()
                .gap(scaled(&z, 6.0))
                .child(choice_button(
                    &z,
                    move || t!("remote.thunderstore_source"),
                    move || !nexus_selected.get(),
                    move || nexus_selected.set(false),
                ))
                .child(choice_button(
                    &z,
                    move || t!("remote.nexus_source"),
                    move || nexus_selected.get(),
                    move || nexus_selected.set(true),
                )),
        )
        .child(
            text_input(&z)
                .value(query)
                .placeholder(move || t!("nexus.search"))
                .label(move || t!("nexus.search"))
                .on_change(move |value: &str| {
                    if value != query.get_untracked() {
                        query.set(value.to_owned());
                        nexus_browse.go_to(0);
                        thunderstore_browse.go_to(0);
                    }
                }),
        )
        .child(
            when(
                move || nexus_selected.get(),
                move || nexus(&nexus_ui, nexus_browse, wide),
            )
            .otherwise(move || {
                thunderstore::catalogue(&thunderstore_ui, thunderstore_browse, wide)
            }),
        )
}

fn nexus(ui: &Ui, browse: Browse, wide: Memo<bool>) -> View {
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
    let in_results = computed(move || {
        browse.detail.id.with(|id| {
            browse
                .rows
                .with(|rows| rows.iter().any(|row| Some(&row.id) == id.as_ref()))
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
        move || nexus_list(&list_ui, browse),
        move || {
            view().flex_col().flex_1().min_h(px(0.0)).child(each(
                move || selected.get().into_iter().collect::<Vec<_>>(),
                |row| row.id.clone(),
                {
                    let ui = detail_ui.clone();
                    move |row, _| detail_panel(&ui, row)
                },
            ))
        },
    )
}

fn catalogue_columns(width: f32, zoom: u8) -> u16 {
    ((width / (185.0 * f32::from(zoom))) as u16).clamp(1, 6)
}

fn nexus_list(ui: &Ui, browse: Browse) -> View {
    let z = ui.zoom;
    let width = signal(0.0_f32);
    let error = ui.nexus_error;
    let results = browse.results;
    let rows = browse.rows;
    let grid_ui = ui.clone();
    let list_ui = ui.clone();
    let settings = ui.settings;
    let columns = move || catalogue_columns(width.get(), z.get());
    let covers = ui.clone();
    let page = ui.page;
    let refreshing = ui.nexus_refreshing;
    effect(move || {
        let urls = if page.get() == crate::shell::nav::BROWSE && !refreshing.get() {
            rows.get()
                .iter()
                .filter_map(|row| row.cover.clone())
                .collect()
        } else {
            Vec::new()
        };
        covers.request_catalogue_covers(urls);
    });
    view()
        .flex_col()
        .flex_1()
        .min_h(px(0.0))
        .min_w(px(0.0))
        .gap(scaled(&z, 8.0))
        .child(toolbar(ui, browse))
        .child(when(
            move || !error.get().is_empty(),
            move || pix(move || error.get(), 11.0, WARN, &z),
        ))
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
                    .child(when(move || results.get().is_empty(), {
                        let total = ui.nexus_total;
                        move || {
                            pix(
                                move || {
                                    if total.get() == 0 {
                                        t!("nexus.empty")
                                    } else {
                                        t!("nexus.no_results")
                                    }
                                },
                                12.0,
                                TEXT_MUTED,
                                &z,
                            )
                            .py(scaled(&z, 12.0))
                        }
                    }))
                    .child(
                        when(
                            move || settings.get().dashboard_list_view,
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
                                .grid_cols(columns)
                                .gap(scaled(&z, 8.0))
                                .child(each(
                                    move || rows.get(),
                                    |row| row.id.clone(),
                                    move |row, _| catalogue_card(&ui, browse, row, false),
                                ))
                        }),
                    ),
            ),
        )
        .child(when(
            move || !results.get().is_empty(),
            move || {
                pager(
                    &z,
                    browse.current,
                    computed(move || browse.results.with(Vec::len)),
                    move |page| browse.go_to(page),
                )
            },
        ))
}

fn pager(
    z: &Signal<u8>,
    current: Memo<usize>,
    total: Memo<usize>,
    go_to: impl Fn(usize) + Clone + 'static,
) -> View {
    let z = *z;
    let mut bar = view()
        .flex_row()
        .flex_wrap()
        .items_center()
        .justify_between()
        .gap(scaled(&z, 6.0))
        .p(scaled(&z, 6.0))
        .bg(theme_color(SURFACE_RAISED))
        .border_t(scaled(&z, 1.0))
        .border_t_color(theme_color(BORDER_DIM));
    bar = bar
        .child(pager_button(&z, current, total, go_to.clone(), false))
        .child(pix(
            move || {
                let total = total.get();
                t!(
                    "nexus.pager",
                    page = current.get() + 1,
                    pages = nexus_page_count(total),
                    total = total
                )
            },
            10.0,
            TEXT_MUTED,
            &z,
        ));
    bar.child(pager_button(&z, current, total, go_to, true))
}

fn pager_button(
    z: &Signal<u8>,
    current: Memo<usize>,
    total: Memo<usize>,
    go_to: impl Fn(usize) + Clone + 'static,
    next: bool,
) -> impl IntoElement {
    let z = *z;
    let key = if next {
        "common.next"
    } else {
        "common.previous"
    };
    when(
        move || {
            if next {
                current.get() + 1 < nexus_page_count(total.get())
            } else {
                current.get() > 0
            }
        },
        move || {
            let go_to = go_to.clone();
            button(
                &z,
                move || t!(key),
                true,
                move || {
                    let page = current.get();
                    go_to(if next {
                        page + 1
                    } else {
                        page.saturating_sub(1)
                    });
                },
            )
        },
    )
    .otherwise(move || button(&z, move || t!(key), false, || {}))
}

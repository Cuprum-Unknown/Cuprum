//! Shared browsing controls and retained state for both community directories.

mod browse;
mod card;
mod feedback;
mod layout;
mod markup;
mod thunderstore;
mod toolbar;

use crate::app_state::{Ui, nexus_page_count};
use crate::components::{button, pix, rise_in, scaled};
use crate::palette::*;
use browse::Browse;
use card::{catalogue_card, detail_panel};
use layout::split_view;
use nsh_core::prelude::*;
use toolbar::Controls;

#[derive(Clone, Copy)]
struct ListPosition {
    focus: crate::shell::keyboard::FocusList,
    offset: Signal<f32>,
}

impl ListPosition {
    fn new(focus: crate::shell::keyboard::FocusList) -> Self {
        Self {
            focus,
            offset: signal(0.0),
        }
    }

    fn reset(self) {
        self.offset.set(0.0);
        self.restore();
    }

    fn restore(self) {
        self.focus
            .scroll
            .scroll_to(point(px(0.0), px(self.offset.get_untracked())), false);
    }

    fn view(self) -> Scroll {
        let laid_out = std::cell::Cell::new(false);
        scroll()
            .flex_1()
            .min_h(px(0.0))
            .scrollbar(true)
            .element_ref(&self.focus.scroll)
            .on_scroll(move |event: &ScrollEvent| {
                self.focus.on_scroll(event);
                self.offset.set(event.offset.y.0)
            })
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
    total: Memo<usize>,
    current: Memo<usize>,
    scroll: ListPosition,
    detail: layout::DetailSelection,
}

impl ResultsPage {
    fn new(total: Memo<usize>) -> Self {
        let requested = signal(0usize);
        let detail = layout::DetailSelection::new();
        Self {
            requested,
            total,
            current: computed(move || requested.get().min(nexus_page_count(total.get()) - 1)),
            scroll: ListPosition::new(detail.focus),
            detail,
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

    #[test]
    fn pagination_only_appears_beyond_a_full_page() {
        let size = crate::app_state::NEXUS_PAGE_SIZE;
        for total in [0, 1, size] {
            assert!(!has_multiple_pages(total));
        }
        assert!(has_multiple_pages(size + 1));
    }

    #[test]
    fn compact_when_controls_would_crowd_out_results() {
        assert!(!compact_browser(919.0, 631.0, 2));
        assert!(compact_browser(743.0, 591.0, 3));
        assert!(compact_browser(280.0, 631.0, 2));
    }

    #[component]
    fn Probe() -> impl IntoElement {
        let page = ResultsPage::new(computed(|| 200));
        page.scroll.offset.set(320.0);
        page.detail.open("package".into());
        page.detail.back();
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

fn compact_browser(width: f32, height: f32, zoom: u8) -> bool {
    let scale = f32::from(zoom);
    width > 0.0 && (width < 320.0 * scale || height < 292.0 * scale)
}

pub fn mod_browser(ui: &Ui) -> impl IntoElement {
    let z = ui.zoom;
    let query = signal(String::new());
    let extent = signal((0.0_f32, 0.0_f32));
    let compact = computed(move || {
        let (w, h) = extent.get();
        compact_browser(w, h, z.get())
    });
    let wide = computed(move || !compact.get() && extent.get().0 >= 760.0 * f32::from(z.get()));
    let nexus_selected = signal(false);
    let nexus_browse = Browse::new(ui, query);
    let thunderstore_browse = thunderstore::Browse::new(ui, query);
    let controls = Controls {
        compact,
        nexus: nexus_selected,
        query,
        community: nexus_browse,
        store: thunderstore_browse,
    };
    let nexus_ui = ui.clone();
    let thunderstore_ui = ui.clone();
    view()
        .flex_col()
        .flex_1()
        .min_h(px(0.0))
        .min_w(px(0.0))
        .on_layout(move |bounds: &Bounds<Points>| {
            extent.set((bounds.size.width.0, bounds.size.height.0))
        })
        .p(scaled(&z, 12.0))
        .gap(scaled(&z, 8.0))
        .bind_motion(&rise_in())
        .child(when(
            move || {
                !compact.get()
                    && (wide.get()
                        || if nexus_selected.get() {
                            nexus_browse.detail.current().is_none()
                        } else {
                            thunderstore_browse.detail.current().is_none()
                        })
            },
            {
                let ui = ui.clone();
                move || controls.header(&ui)
            },
        ))
        .child(
            when(
                move || nexus_selected.get(),
                move || nexus(&nexus_ui, controls, wide),
            )
            .otherwise(move || thunderstore::catalogue(&thunderstore_ui, controls, wide)),
        )
}

fn nexus(ui: &Ui, controls: Controls, wide: Memo<bool>) -> View {
    let browse = controls.community;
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
        move || nexus_list(&list_ui, controls),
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

fn nexus_list(ui: &Ui, controls: Controls) -> View {
    let browse = controls.community;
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
        let urls = if page.get() == crate::shell::nav::BROWSE && !refreshing.get() {
            rows.with(|rows| rows.iter().filter_map(|row| row.cover.clone()).collect())
        } else {
            Vec::new()
        };
        covers.request_catalogue_covers(urls);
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
            move || results.with(Vec::is_empty),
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

fn has_multiple_pages(total: usize) -> bool {
    nexus_page_count(total) > 1
}

fn result_pane(ui: &Ui, controls: Controls, page: ResultsPage, notice: View, body: View) -> View {
    let z = ui.zoom;
    let ui = ui.clone();
    let multiple = move || has_multiple_pages(page.total.get());
    let pagination = move || pager(&z, page.current, page.total, move |index| page.go_to(index));
    let contents = view()
        .flex_col()
        .min_w(px(0.0))
        .gap(scaled(&z, 8.0))
        .child(when(
            move || controls.compact.get(),
            move || controls.header(&ui),
        ))
        .child(notice)
        .child(body)
        .child(when(
            move || page.total.get() > 0 && !multiple(),
            move || {
                pix(
                    move || t!("browser.result_count", count = page.total.get()),
                    11.0,
                    TEXT_MUTED,
                    &z,
                )
            },
        ))
        .child(when(
            move || controls.compact.get() && multiple(),
            pagination,
        ));
    view()
        .flex_col()
        .flex_1()
        .min_h(px(0.0))
        .min_w(px(0.0))
        .gap(scaled(&z, 8.0))
        .child(page.scroll.view().child(contents))
        .child(when(
            move || !controls.compact.get() && multiple(),
            pagination,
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

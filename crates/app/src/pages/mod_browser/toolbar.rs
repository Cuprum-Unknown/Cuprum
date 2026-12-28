//! Shared catalogue controls. The two sources keep independent choices and page positions.

use super::{nexus, thunderstore};
use crate::app_state::Ui;
use crate::components::{
    action_menu, action_menu_item, button, choice_button, pix, scaled, text_input,
};
use crate::palette::*;
use nsh_core::prelude::*;

#[derive(Clone, Copy)]
pub(super) struct Controls {
    pub compact: Memo<bool>,
    pub nexus_selected: Signal<bool>,
    pub query: Signal<String>,
    pub search: super::search::Search,
    pub nexus: nexus::Browse,
    pub thunderstore: thunderstore::Browse,
}

impl Controls {
    pub(super) fn has_query(self) -> bool {
        self.query.with(|q| !q.trim().is_empty())
    }

    pub(super) fn search(self, value: &str) {
        if value != self.query.get_untracked() {
            self.query.set(value.to_owned());
            self.nexus.go_to(0);
            self.thunderstore.go_to(0);
        }
    }

    pub fn header(self, ui: &Ui) -> View {
        let z = ui.zoom;
        let refresh_ui = ui.clone();
        let nexus = self.nexus_selected;
        let nexus_ui = ui.clone();
        let store_ui = ui.clone();
        view()
            .flex_col()
            .gap(scaled(&z, 8.0))
            .child(
                view()
                    .flex_row()
                    .items_center()
                    .flex_wrap()
                    .gap(scaled(&z, 6.0))
                    .child(when(
                        move || !self.compact.get(),
                        move || {
                            pix(move || t!("nav.mod_browser"), 16.0, TEXT, &z)
                                .max_w(percentage(1.0))
                        },
                    ))
                    .child(choice_button(
                        &z,
                        move || t!("remote.thunderstore_source"),
                        move || !nexus.get(),
                        move || nexus.set(false),
                    ))
                    .child(choice_button(
                        &z,
                        move || t!("remote.nexus_source"),
                        move || nexus.get(),
                        move || nexus.set(true),
                    ))
                    .child(view().flex_1())
                    .child(dynamic(move || {
                        let ui = refresh_ui.clone();
                        let source = nexus.get();
                        let busy = if source {
                            ui.nexus_refreshing.get()
                        } else {
                            ui.thunderstore_refreshing.get()
                        };
                        button(
                            &z,
                            move || {
                                t!(if busy {
                                    "remote.refreshing"
                                } else {
                                    "common.refresh"
                                })
                            },
                            !busy,
                            move || {
                                if source {
                                    ui.refresh_metadata(true)
                                } else {
                                    ui.refresh_thunderstore()
                                }
                            },
                        )
                    })),
            )
            .child(
                view()
                    .flex_row()
                    .flex_wrap()
                    .items_center()
                    .gap(scaled(&z, 6.0))
                    .child(
                        view()
                            .flex_row()
                            .flex_1()
                            .basis(scaled(&z, 142.0))
                            .min_w(px(0.0))
                            .max_w(percentage(1.0))
                            .items_center()
                            .gap(scaled(&z, 4.0))
                            .child(
                                text_input(&z)
                                    .flex_1()
                                    .min_w(px(0.0))
                                    .value(self.query)
                                    .placeholder(move || t!("nexus.search"))
                                    .label(move || t!("nexus.search"))
                                    .on_change(move |value: &str| self.search(value)),
                            )
                            .child(when(
                                move || self.search.pending(),
                                move || {
                                    crate::components::spinner(&z)
                                        .label(move || t!("browser.searching"))
                                },
                            ))
                            .child(when(
                                move || self.query.with(|q| !q.is_empty()),
                                move || {
                                    button(&z, "×", true, move || self.search(""))
                                        .label(move || t!("browser.clear_search"))
                                },
                            )),
                    )
                    .child(
                        when(
                            move || nexus.get(),
                            move || nexus::toolbar(&nexus_ui, self.nexus),
                        )
                        .otherwise(move || thunderstore::toolbar(&store_ui, self.thunderstore)),
                    ),
            )
    }
}

pub(in crate::pages) fn choices<T: Copy + PartialEq + 'static>(
    z: &Signal<u8>,
    value: impl Fn() -> T + Copy + 'static,
    options: &'static [(T, &'static str)],
    select: impl Fn(T) + Clone + 'static,
) -> impl IntoElement {
    action_menu(z, move || {
        let key = options
            .iter()
            .find(|(option, _)| *option == value())
            .map_or(options[0].1, |(_, key)| *key);
        format!("{} ▾", t!(key))
    })
    .child(choice_items(z, value, options, select))
}

pub(in crate::pages) fn sort_and_view(
    z: &Signal<u8>,
    sort: View,
    layout: View,
) -> impl IntoElement {
    let heading = |key: &'static str| {
        pix(move || t!(key), 10.0, TEXT_MUTED, z)
            .px(scaled(z, 8.0))
            .py(scaled(z, 3.0))
            .bg(theme_color(BG))
    };
    action_menu(z, move || format!("{} ▾", t!("browser.sort_view")))
        .child(heading("browser.sort"))
        .child(sort)
        .child(heading("browser.view"))
        .child(layout)
}

pub(in crate::pages) fn choice_items<T: Copy + PartialEq + 'static>(
    z: &Signal<u8>,
    value: impl Fn() -> T + Copy + 'static,
    options: &'static [(T, &'static str)],
    select: impl Fn(T) + Clone + 'static,
) -> View {
    let mut items = view().flex_col();
    for &(option, key) in options {
        let select = select.clone();
        items = items.child(
            action_menu_item(z)
                .py(scaled(z, 4.0))
                .checked(move || Some(value() == option))
                .role(Some(AccessibilityRole::MenuItemRadio))
                .accessibility_label(move || Some(t!(key).into()))
                .on_select(move || {
                    if value() != option {
                        select(option);
                    }
                })
                .child(
                    view()
                        .flex_row()
                        .items_center()
                        .gap(scaled(z, 6.0))
                        .child(view().w(scaled(z, 5.0)).h(scaled(z, 5.0)).child(when(
                            move || value() == option,
                            || view().size_full().bg(theme_color(ACCENT)),
                        )))
                        .child(pix(move || t!(key), 11.0, TEXT, z)),
                ),
        );
    }
    items
}

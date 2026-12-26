//! Sidebar: wide labeled tree with group headers, narrow icon rail, fold toggle and footer.

use nsh_base::tooltip;
use nsh_core::prelude::*;
use nsh_core::{LayoutAnimation, LayoutTransition};

use super::icon_masks;
use super::keyboard::{Area, FocusItem, Keyboard};
use super::nav::{self, NavEntry, NavKind};
use crate::app_state::Ui;
use crate::components::{PRESS_SHIFT, STATE_MS, focus_ring, pix, pix_c, pixel_icon, scaled};
use crate::palette::*;

const WIDE_RAIL: f32 = 176.0;
const NARROW_RAIL: f32 = 44.0;
const AUTO_COLLAPSE_WIDTH: f32 = 440.0;
const FOLD_RESPONSE_MS: f32 = 220.0;
const FOLD_DAMPING: f32 = 0.8;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct AutoFold {
    was_narrow: Option<bool>,
    auto_folded: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct FoldUpdate {
    collapsed: bool,
    animate: bool,
}

impl AutoFold {
    fn sync(&mut self, logical_width: f32, collapsed: bool) -> Option<FoldUpdate> {
        if logical_width <= 0.0 {
            return None;
        }
        let narrow = logical_width < AUTO_COLLAPSE_WIDTH;
        let previous = self.was_narrow.replace(narrow);
        if previous == Some(narrow) {
            return None;
        }
        let animate = previous.is_some();
        if narrow {
            if !collapsed {
                self.auto_folded = true;
                return Some(FoldUpdate {
                    collapsed: true,
                    animate,
                });
            }
            return None;
        }
        if std::mem::take(&mut self.auto_folded) && collapsed {
            return Some(FoldUpdate {
                collapsed: false,
                animate,
            });
        }
        None
    }

    fn manual_toggle(&mut self, collapsed: bool) -> bool {
        self.auto_folded = false;
        !collapsed
    }
}

fn rail_width(folded: bool) -> f32 {
    if folded { NARROW_RAIL } else { WIDE_RAIL }
}

fn fold_animation() -> LayoutAnimation {
    LayoutAnimation {
        update: Some(LayoutTransition::spring(
            Spring::new(FOLD_RESPONSE_MS).damping_ratio(FOLD_DAMPING),
        )),
        ..LayoutAnimation::default()
    }
}

pub fn sidebar(ui: &Ui, window_width: Signal<f32>) -> impl IntoElement {
    let z = ui.zoom;
    let keyboard = Keyboard::get();
    let area = element_ref();
    keyboard.track_area(area, Area::Sidebar);
    let auto_fold = stored(AutoFold::default());
    let collapsed = ui.nav_collapsed;
    effect(move || {
        let width = window_width.get();
        let scale = f32::from(z.get());
        let update = auto_fold.with(|state| state.sync(width / scale, collapsed.get_untracked()));
        if let Some(update) = update {
            if update.animate {
                animate_layout(fold_animation());
            }
            collapsed.set(update.collapsed);
        }
    });
    let order_ui = ui.clone();
    effect(move || {
        let narrow = order_ui.nav_collapsed.get();
        let closed = order_ui.nav_closed_group.get();
        let mut order = vec!["fold".to_owned()];
        let mut previous = None;
        for entry in &nav::NAV {
            if !narrow && let Some(group) = entry.group {
                if previous != Some(group) {
                    order.push(group.to_owned());
                }
                previous = Some(group);
                if group == closed {
                    continue;
                }
            }
            order.push(entry.id.to_owned());
        }
        order.push(nav::LAUNCH.to_owned());
        keyboard.sidebar.set_order(order, false);
    });
    let width = ui.clone();
    let wide = ui.clone();
    let narrow = ui.clone();
    view()
        .element_ref(&area)
        .flex_col()
        .w(move || scaled(&z, rail_width(width.nav_collapsed.get()))())
        .h_full()
        .min_h(px(0.0))
        .overflow_hidden()
        .child(when(
            move || !wide.nav_collapsed.get(),
            move || wide_rail(wide.clone(), auto_fold),
        ))
        .child(when(
            move || narrow.nav_collapsed.get(),
            move || narrow_rail(narrow.clone(), auto_fold),
        ))
}

fn wide_rail(ui: Ui, auto_fold: Stored<AutoFold>) -> impl IntoElement {
    let z = ui.zoom;
    let keyboard = Keyboard::get();
    let mut list = view()
        .flex_col()
        .w_full()
        .child(fold_toggle(ui.clone(), false, auto_fold));
    let mut previous: Option<&'static str> = None;
    for entry in nav::NAV.iter() {
        match entry.group {
            Some(group) => {
                if previous != Some(group) {
                    previous = Some(group);
                    list = list.child(group_header(ui.clone(), group));
                }
                let condition = ui.clone();
                let rows = ui.clone();
                list = list.child(when(
                    move || condition.nav_closed_group.get() != group,
                    move || nav_row(rows.clone(), entry, true),
                ));
            }
            None => {
                previous = None;
                list = list.child(nav_row(ui.clone(), entry, false));
            }
        }
    }
    view()
        .flex_col()
        .w_full()
        .flex_1()
        .min_h(px(0.0))
        .bg(theme_color_with(chrome))
        .border_r(scaled(&z, 1.0))
        .border_r_color(theme_color_with(control_edge))
        .child(
            scroll()
                .element_ref(&keyboard.sidebar.scroll)
                .on_scroll(move |event: &ScrollEvent| keyboard.sidebar.on_scroll(event))
                .flex_1()
                .min_h(px(0.0))
                .scrollbar(true)
                .child(list),
        )
        .child(footer(ui, false))
}

fn narrow_rail(ui: Ui, auto_fold: Stored<AutoFold>) -> impl IntoElement {
    let z = ui.zoom;
    let keyboard = Keyboard::get();
    let mut list = view()
        .flex_col()
        .w_full()
        .child(fold_toggle(ui.clone(), true, auto_fold));
    let mut previous: Option<&'static str> = None;
    for entry in nav::NAV.iter() {
        if previous != entry.group {
            list = list.child(group_boundary(ui.clone(), previous, entry.group));
        }
        previous = entry.group;
        list = list.child(icon_row(ui.clone(), entry));
    }
    view()
        .flex_col()
        .w_full()
        .flex_1()
        .min_h(px(0.0))
        .bg(theme_color_with(chrome))
        .border_r(scaled(&z, 1.0))
        .border_r_color(theme_color_with(control_edge))
        .child(
            scroll()
                .element_ref(&keyboard.sidebar.scroll)
                .on_scroll(move |event: &ScrollEvent| keyboard.sidebar.on_scroll(event))
                .flex_1()
                .min_h(px(0.0))
                .scrollbar(true)
                .child(list),
        )
        .child(footer(ui, true))
}

fn fold_toggle(ui: Ui, narrow: bool, auto_fold: Stored<AutoFold>) -> impl IntoElement {
    let z = ui.zoom;
    let press = ui.clone();
    let keyboard = Keyboard::get();
    let row = view()
        .flex_row()
        .items_center()
        .justify_center()
        .h(scaled(&z, 24.0))
        .border_b(scaled(&z, 1.0))
        .border_b_color(theme_color(BORDER_DIM))
        .hover(|s| s.bg(theme_color_with(chrome_hover)))
        .active(|s| s.bg(theme_color(BORDER_DIM)))
        .on_press(move || {
            animate_layout(fold_animation());
            let next =
                auto_fold.with(|state| state.manual_toggle(press.nav_collapsed.get_untracked()));
            press.nav_collapsed.set(next);
            after_answer(move || keyboard.sidebar.focus("fold"));
        })
        .child(pixel_icon(
            if narrow {
                icon_masks::RIGHT
            } else {
                icon_masks::LEFT
            },
            theme_color(TEXT_MUTED),
            &z,
        ))
        .label(move || {
            t!(if narrow {
                "keyboard.expand_sidebar"
            } else {
                "keyboard.collapse_sidebar"
            })
        });
    nav_focus(row, &ui, "fold", None)
}

fn group_header(ui: Ui, group: &'static str) -> impl IntoElement {
    let z = ui.zoom;
    let press = ui.clone();
    let active_child = ui.clone();
    let open = ui.clone();
    let expanded = ui.clone();
    let key = nav::GROUPS
        .iter()
        .find(|candidate| candidate.id == group)
        .map(|candidate| candidate.key)
        .unwrap_or("nav.mods");
    let row = view()
        .flex_row()
        .items_center()
        .justify_between()
        .h(scaled(&z, 28.0))
        .px(scaled(&z, 10.0))
        .bg(theme_color_with(chrome))
        .border_b(scaled(&z, 1.0))
        .border_b_color(theme_color(BORDER_DIM))
        .hover(|s| s.bg(theme_color_with(chrome_hover)))
        .active(|s| s.bg(theme_color(BORDER_DIM)))
        .cursor(Cursor::Pointer)
        .accessibility_state(move || AccessibilityState {
            expanded: Some(expanded.nav_closed_group.get() != group),
            ..AccessibilityState::default()
        })
        .on_press(move || {
            let closed = press.nav_closed_group.get() == group;
            animate_layout(fold_animation());
            press.nav_closed_group.set(if closed { "" } else { group });
        })
        .child(pix(move || t!(key), 12.0, TEXT, &z))
        .child(
            view()
                .flex_row()
                .items_center()
                .gap(scaled(&z, 7.0))
                .child(when(
                    move || {
                        active_child.nav_closed_group.get() == group
                            && nav::in_group(active_child.page.get(), group)
                    },
                    move || {
                        view()
                            .w(scaled(&z, 4.0))
                            .h(scaled(&z, 4.0))
                            .bg(theme_color(ACCENT))
                    },
                ))
                .child(
                    when(
                        move || open.nav_closed_group.get() == group,
                        move || pixel_icon(icon_masks::RIGHT, theme_color(TEXT_MUTED), &z),
                    )
                    .otherwise(move || pixel_icon(icon_masks::DOWN, theme_color(TEXT_MUTED), &z)),
                ),
        );
    nav_focus(row, &ui, group, Some(group))
}

fn nav_row(ui: Ui, entry: &'static NavEntry, child: bool) -> View {
    let z = ui.zoom;
    let page = ui.page;
    let is_page = matches!(&entry.kind, NavKind::Page(_));
    let selected = move || is_page && page.get() == entry.id;
    let glow = motion();
    effect(move || {
        if selected() {
            glow.play(MotionPreset::FadeIn);
        }
    });
    let key = entry.key;
    let press = ui.clone();
    let row = view()
        .flex_row()
        .flex_1()
        .min_w(px(0.0))
        .items_center()
        .h(scaled(&z, if child { 24.0 } else { 28.0 }))
        .bg(theme_color_with(move || {
            if selected() { ACCENT_SURFACE } else { chrome() }
        }))
        .border_l(scaled(&z, 2.0))
        .border_l_color(theme_color_with(
            move || {
                if selected() { ACCENT } else { chrome() }
            },
        ))
        .px(scaled(&z, 9.0))
        .gap(scaled(&z, 6.0))
        .transition()
        .duration(STATE_MS)
        .hover(|s| s.bg(theme_color_with(chrome_hover)))
        .active(|s| s.bg(theme_color(BORDER_DIM)).translate_y(px(PRESS_SHIFT)))
        .cursor(Cursor::Pointer)
        .accessibility_state(move || AccessibilityState {
            selected: selected(),
            ..AccessibilityState::default()
        })
        .on_press(move || run_entry(&press, entry))
        .child(pixel_icon(
            entry.icon,
            theme_color_with(move || if selected() { ACCENT } else { TEXT_MUTED }),
            &z,
        ))
        .child(
            pix_c(
                move || t!(key),
                12.0,
                theme_color_with(move || match (selected(), child) {
                    (true, false) => ACCENT,
                    (true, true) => TEXT,
                    (false, _) => TEXT_MUTED,
                }),
                &z,
            )
            .min_w(px(0.0))
            .truncate()
            .bind_motion(&glow),
        );
    let row = nav_focus(row, &ui, entry.id, entry.group);
    if child {
        view()
            .flex_row()
            .pl(scaled(&z, 17.0))
            .pr(scaled(&z, 6.0))
            .child(branch_guide(&z))
            .child(row)
    } else {
        view()
            .flex_row()
            .border_b(scaled(&z, 1.0))
            .border_b_color(theme_color(BORDER_DIM))
            .child(row)
    }
}

fn branch_guide(z: &Signal<u8>) -> View {
    view()
        .flex_row()
        .items_center()
        .border_l(scaled(z, 1.0))
        .border_l_color(theme_color(BORDER_DIM))
        .child(
            view()
                .w(scaled(z, 5.0))
                .h(scaled(z, 1.0))
                .bg(theme_color(BORDER_DIM)),
        )
}

fn icon_row(ui: Ui, entry: &'static NavEntry) -> impl IntoElement {
    let z = ui.zoom;
    let bg = ui.clone();
    let edge = ui.clone();
    let text = ui.clone();
    let press = ui.clone();
    let key = entry.key;
    let page = ui.page;
    let is_page = matches!(&entry.kind, NavKind::Page(_));
    let row = view()
        .flex_row()
        .items_center()
        .justify_center()
        .h(scaled(&z, 28.0))
        .bg(theme_color_with(move || {
            if is_page && bg.page.get() == entry.id {
                ACCENT_SURFACE
            } else {
                chrome()
            }
        }))
        .border_l(scaled(&z, 2.0))
        .border_l_color(theme_color_with(move || {
            if is_page && edge.page.get() == entry.id {
                ACCENT
            } else {
                chrome()
            }
        }))
        .transition()
        .duration(STATE_MS)
        .hover(|s| s.bg(theme_color_with(chrome_hover)))
        .active(|s| s.bg(theme_color(BORDER_DIM)).translate_y(px(PRESS_SHIFT)))
        .cursor(Cursor::Pointer)
        .label(move || t!(key))
        .accessibility_state(move || AccessibilityState {
            selected: is_page && page.get() == entry.id,
            ..AccessibilityState::default()
        })
        .tooltip(sidebar_hint(&z, key))
        .on_press(move || run_entry(&press, entry))
        .child(pixel_icon(
            entry.icon,
            theme_color_with(move || {
                if is_page && text.page.get() == entry.id {
                    ACCENT
                } else {
                    TEXT_MUTED
                }
            }),
            &z,
        ));
    nav_focus(row, &ui, entry.id, None)
}

fn sidebar_hint(z: &Signal<u8>, key: &'static str) -> impl IntoTooltip {
    tooltip().placement(Placement::Right).child(
        view()
            .px(scaled(z, 7.0))
            .py(scaled(z, 4.0))
            .bg(theme_color(SURFACE_RAISED))
            .border(scaled(z, 1.0))
            .border_color(theme_color(BORDER_DIM))
            .child(pix(move || t!(key), 11.0, TEXT, z)),
    )
}

fn group_boundary(
    ui: Ui,
    previous: Option<&'static str>,
    next: Option<&'static str>,
) -> impl IntoElement {
    let z = ui.zoom;
    if previous.is_some() || next.is_some() {
        view()
            .h(scaled(&z, 1.0))
            .w_full()
            .bg(theme_color(BORDER_DIM))
            .into_element()
    } else {
        view().h(px(0.0)).into_element()
    }
}

fn footer(ui: Ui, narrow: bool) -> impl IntoElement {
    let launch = ui.clone();
    let z = ui.zoom;
    let mut row = view()
        .flex_row()
        .items_center()
        .justify_center()
        .h(scaled(&z, 28.0))
        .border_t(scaled(&z, 1.0))
        .border_t_color(theme_color(BORDER_DIM))
        .bg(theme_color(ACCENT_SURFACE))
        .hover(|s| s.bg(theme_color(ACCENT_PRESS)))
        .active(|s| s.bg(theme_color(BORDER_DIM)))
        .cursor(Cursor::Pointer)
        .gap(scaled(&z, 6.0))
        .on_press(move || run_entry(&launch, &nav::LAUNCH_ENTRY))
        .child(pixel_icon(nav::LAUNCH_ENTRY.icon, theme_color(ACCENT), &z));
    if !narrow {
        row = row.child(pix(move || t!("topbar.launch"), 12.0, ACCENT, &z));
    }
    let mut footer = view()
        .flex_col()
        .child(nav_focus(row, &ui, nav::LAUNCH, None));
    if !narrow {
        footer = footer.child(version_row(ui));
    }
    footer
}

fn version_row(ui: Ui) -> impl IntoElement {
    let z = ui.zoom;
    view()
        .h(scaled(&z, 24.0))
        .items_center()
        .justify_center()
        .border_t(scaled(&z, 1.0))
        .border_t_color(theme_color(BORDER_DIM))
        .child(pix(
            format!("v{}", env!("CARGO_PKG_VERSION")),
            10.0,
            TEXT_DIM,
            &z,
        ))
}

fn nav_focus(view: View, ui: &Ui, id: &'static str, group: Option<&'static str>) -> View {
    let keys = Keyboard::get();
    let z = ui.zoom;
    let closed = ui.nav_closed_group;
    let action = move |key: &str| {
        let Some(group) = group else {
            return;
        };
        let next = match key {
            "h" | "ArrowLeft" if closed.get_untracked() != group => group,
            "l" | "ArrowRight" if closed.get_untracked() == group => "",
            _ => return,
        };
        animate_layout(fold_animation());
        closed.set(next);
        if id != group && next == group {
            after_answer(move || keys.sidebar.focus(group));
        }
    };
    keys.item(
        view.focus_visible(focus_ring(&z)),
        FocusItem {
            area: Area::Sidebar,
            id: id.to_owned(),
            extra: if group.is_some() {
                &["h", "l", "left", "right"]
            } else {
                &[]
            },
            action: Box::new(action),
            back: None,
        },
    )
}

fn run_entry(ui: &Ui, entry: &'static NavEntry) {
    match entry.kind {
        NavKind::Page(_) => ui.page.set(entry.id),
        NavKind::Action(run) => run(ui),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn auto_folds_on_narrow_viewport_and_restores_when_wide_again() {
        let mut fold = AutoFold::default();
        let mut collapsed = false;

        assert_eq!(fold.sync(0.0, collapsed), None);
        assert_eq!(fold.sync(550.0, collapsed), None);

        let update = fold.sync(315.5, collapsed);
        assert_eq!(
            update,
            Some(FoldUpdate {
                collapsed: true,
                animate: true,
            })
        );
        collapsed = update.unwrap().collapsed;

        assert_eq!(fold.sync(300.0, collapsed), None);

        let update = fold.sync(480.0, collapsed);
        assert_eq!(
            update,
            Some(FoldUpdate {
                collapsed: false,
                animate: true,
            })
        );
    }

    #[test]
    fn initial_narrow_layout_folds_without_animation() {
        let mut fold = AutoFold::default();
        assert_eq!(
            fold.sync(315.5, false),
            Some(FoldUpdate {
                collapsed: true,
                animate: false,
            })
        );
    }

    #[test]
    fn manual_toggle_overrides_auto_fold_until_crossing_threshold_again() {
        let mut fold = AutoFold::default();
        let mut collapsed = false;

        // Manual collapse while wide stays collapsed after a narrow -> wide round trip.
        assert_eq!(fold.sync(550.0, collapsed), None);
        collapsed = fold.manual_toggle(collapsed);
        assert!(collapsed);
        assert_eq!(fold.sync(315.5, collapsed), None);
        assert_eq!(fold.sync(550.0, collapsed), None);

        // Manual expand while narrow stays expanded while resizing inside the narrow range.
        collapsed = fold.manual_toggle(collapsed);
        assert!(!collapsed);
        let update = fold.sync(315.5, collapsed).unwrap();
        collapsed = update.collapsed;
        assert!(collapsed);
        collapsed = fold.manual_toggle(collapsed);
        assert!(!collapsed);
        assert_eq!(fold.sync(280.0, collapsed), None);
        assert_eq!(fold.sync(550.0, collapsed), None);
        assert_eq!(
            fold.sync(315.5, collapsed),
            Some(FoldUpdate {
                collapsed: true,
                animate: true,
            })
        );
    }
}

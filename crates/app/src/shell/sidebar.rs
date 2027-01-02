//! Flat console sidebar: whitespace-grouped navigation, bottom utilities and launch dock.

use nsh_base::tooltip;
use nsh_core::element::{LinkedSignal, linked_signal};
use nsh_core::prelude::*;

use super::icon_masks;
use super::keyboard::{Area, FocusItem, Keyboard};
use super::nav::{self, NavEntry, NavKind, NavSection};
use crate::app_state::Ui;
use crate::components::{PRESS_SHIFT, border_w, focus_ring, pix, pix_c, pixel_icon_16, scaled};
use crate::palette::*;

const WIDE_RAIL: f32 = 176.0;
const NARROW_RAIL: f32 = 44.0;
const AUTO_COLLAPSE_WIDTH: f32 = 440.0;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct AutoFold {
    was_narrow: Option<bool>,
    auto_folded: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct FoldUpdate {
    collapsed: bool,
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
        if narrow {
            if !collapsed {
                self.auto_folded = true;
                return Some(FoldUpdate { collapsed: true });
            }
            return None;
        }
        if std::mem::take(&mut self.auto_folded) && collapsed {
            return Some(FoldUpdate { collapsed: false });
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

fn sidebar_order(developer_mode: bool) -> Vec<String> {
    let mut order: Vec<String> = nav::NAV
        .iter()
        .filter(|entry| nav::visible_in_sidebar(entry, developer_mode))
        .map(|entry| entry.id.to_owned())
        .collect();
    order.push("fold".to_owned());
    order.push(nav::LAUNCH.to_owned());
    order
}

pub fn sidebar(ui: &Ui, window_width: Signal<f32>) -> impl IntoElement {
    let z = ui.zoom;
    let keyboard = Keyboard::get();
    let area = element_ref();
    keyboard.track_area(area, Area::Sidebar);
    let persisted = ui.nav_collapsed;
    let dev_mode = ui.developer_mode;
    let auto_fold = stored((AutoFold::default(), persisted.get_untracked()));
    let collapsed = linked_signal(move || {
        let width = window_width.get();
        let scale = f32::from(z.get());
        auto_fold.with(|(state, current)| {
            if let Some(update) = state.sync(width / scale, *current) {
                *current = update.collapsed;
            }
            *current
        })
    });
    effect(move || {
        keyboard
            .sidebar
            .set_order(sidebar_order(dev_mode.get()), false);
    });
    let wide = ui.clone();
    let narrow = ui.clone();
    view()
        .element_ref(&area)
        .flex_col()
        .w(move || scaled(&z, rail_width(collapsed.get()))())
        .h_full()
        .min_h(px(0.0))
        .overflow_hidden()
        .child(when(
            move || !collapsed.get(),
            move || wide_rail(wide.clone(), collapsed, auto_fold),
        ))
        .child(when(
            move || collapsed.get(),
            move || narrow_rail(narrow.clone(), collapsed, auto_fold),
        ))
}

fn wide_rail(
    ui: Ui,
    collapsed: LinkedSignal<bool>,
    auto_fold: Stored<(AutoFold, bool)>,
) -> impl IntoElement {
    rail(ui, false, collapsed, auto_fold)
}

fn narrow_rail(
    ui: Ui,
    collapsed: LinkedSignal<bool>,
    auto_fold: Stored<(AutoFold, bool)>,
) -> impl IntoElement {
    rail(ui, true, collapsed, auto_fold)
}

fn rail(
    ui: Ui,
    narrow: bool,
    collapsed: LinkedSignal<bool>,
    auto_fold: Stored<(AutoFold, bool)>,
) -> impl IntoElement {
    let z = ui.zoom;
    let keyboard = Keyboard::get();
    let mut main_list = view()
        .flex_col()
        .w_full()
        .pt(scaled(&z, if narrow { 6.0 } else { 8.0 }))
        .gap(scaled(&z, 2.0));
    let mut previous_section: Option<NavSection> = None;
    for entry in nav::NAV
        .iter()
        .filter(|entry| entry.section != NavSection::Footer)
    {
        if !narrow && previous_section != Some(entry.section) {
            if let Some(label_key) = entry.section.label_key() {
                main_list = main_list.child(
                    view()
                        .pt(scaled(&z, 10.0))
                        .pb(scaled(&z, 3.0))
                        .px(scaled(&z, 12.0))
                        .child(pix(move || t!(label_key), 10.0, TEXT_MUTED, &z)),
                );
            }
            previous_section = Some(entry.section);
        }
        if entry.id == nav::LOGS {
            let dev_mode = ui.developer_mode;
            let row_ui = ui.clone();
            if narrow {
                main_list = main_list.child(when(
                    move || dev_mode.get(),
                    move || icon_row(row_ui.clone(), entry),
                ));
            } else {
                main_list = main_list.child(when(
                    move || dev_mode.get(),
                    move || nav_row(row_ui.clone(), entry),
                ));
            }
        } else if narrow {
            main_list = main_list.child(icon_row(ui.clone(), entry));
        } else {
            main_list = main_list.child(nav_row(ui.clone(), entry));
        }
    }

    let mut utility_rows = view()
        .flex_col()
        .w_full()
        .pb(scaled(&z, if narrow { 4.0 } else { 6.0 }))
        .gap(scaled(&z, 2.0));
    for entry in nav::NAV
        .iter()
        .filter(|entry| entry.section == NavSection::Footer)
    {
        if narrow {
            utility_rows = utility_rows.child(icon_row(ui.clone(), entry));
        } else {
            utility_rows = utility_rows.child(nav_row(ui.clone(), entry));
        }
    }
    utility_rows = utility_rows.child(fold_row(ui.clone(), narrow, collapsed, auto_fold));

    view()
        .flex_col()
        .w_full()
        .flex_1()
        .min_h(px(0.0))
        .bg(theme_color(SURFACE))
        .border_r(border_w(&z))
        .border_r_color(theme_color(BORDER))
        .child(
            scroll()
                .element_ref(&keyboard.sidebar.scroll)
                .on_scroll(move |event: &ScrollEvent| keyboard.sidebar.on_scroll(event))
                .flex_1()
                .min_h(px(0.0))
                .scrollbar(true)
                .child(main_list),
        )
        .child(utility_rows)
        .child(launch_dock(ui, narrow))
}

fn fold_row(
    ui: Ui,
    narrow: bool,
    collapsed: LinkedSignal<bool>,
    auto_fold: Stored<(AutoFold, bool)>,
) -> impl IntoElement {
    let z = ui.zoom;
    let press = ui.clone();
    let keyboard = Keyboard::get();
    let icon = if narrow {
        icon_masks::EXPAND_16
    } else {
        icon_masks::COLLAPSE_16
    };
    let mut row = view()
        .flex_row()
        .items_center()
        .h(scaled(&z, 26.0))
        .bg(theme_color(SURFACE))
        .hover(|s| {
            s.bg(theme_color(SURFACE_RAISED))
                .text_color(theme_color(TEXT))
        })
        .active(|s| s.translate_x(px(PRESS_SHIFT)).translate_y(px(PRESS_SHIFT)))
        .cursor(Cursor::Pointer)
        .on_press(move || {
            let next = auto_fold.with(|(state, current)| {
                let next = state.manual_toggle(*current);
                *current = next;
                next
            });
            press.nav_collapsed.set(next);
            collapsed.set(next);
            after_answer(move || keyboard.sidebar.focus("fold"));
        })
        .label(move || {
            t!(if narrow {
                "keyboard.expand_sidebar"
            } else {
                "keyboard.collapse_sidebar"
            })
        });
    if narrow {
        row = row
            .justify_center()
            .tooltip(sidebar_hint(&z, "keyboard.expand_sidebar"))
            .child(pixel_icon_16(icon, theme_color(TEXT_MUTED), &z));
    } else {
        row = row
            .px(scaled(&z, 10.0))
            .gap(scaled(&z, 8.0))
            .child(pixel_icon_16(icon, theme_color(TEXT_MUTED), &z))
            .child(
                pix(move || t!("nav.collapse"), 11.0, TEXT_MUTED, &z)
                    .min_w(px(0.0))
                    .truncate(),
            );
    }
    nav_focus(row, &ui, "fold")
}

fn nav_row(ui: Ui, entry: &'static NavEntry) -> View {
    let z = ui.zoom;
    let page = ui.page;
    let is_page = matches!(&entry.kind, NavKind::Page(_));
    let selected = move || is_page && page.get() == entry.id;
    let key = entry.key;
    let press = ui.clone();
    let row = view()
        .flex_row()
        .w_full()
        .min_w(px(0.0))
        .items_center()
        .h(scaled(&z, 28.0))
        .bg(theme_color_with(move || {
            if selected() { INVERSE_BG } else { SURFACE }
        }))
        .border_l(scaled(&z, 4.0))
        .border_l_color(theme_color_with(
            move || {
                if selected() { ACCENT } else { SURFACE }
            },
        ))
        .px(scaled(&z, 9.0))
        .gap(scaled(&z, 8.0))
        .hover(|s| {
            s.bg(theme_color(SURFACE_RAISED))
                .border_l_color(theme_color(BORDER_DIM))
        })
        .active(|s| s.translate_x(px(PRESS_SHIFT)).translate_y(px(PRESS_SHIFT)))
        .cursor(Cursor::Pointer)
        .accessibility_state(move || AccessibilityState {
            selected: selected(),
            ..AccessibilityState::default()
        })
        .on_press(move || run_entry(&press, entry))
        .child(pixel_icon_16(
            entry.icon,
            theme_color_with(move || if selected() { ACCENT } else { TEXT_MUTED }),
            &z,
        ))
        .child(
            pix_c(
                move || t!(key),
                12.0,
                theme_color_with(move || if selected() { INVERSE_FG } else { TEXT }),
                &z,
            )
            .min_w(px(0.0))
            .truncate(),
        );
    nav_focus(row, &ui, entry.id)
}

fn icon_row(ui: Ui, entry: &'static NavEntry) -> impl IntoElement {
    let z = ui.zoom;
    let page = ui.page;
    let press = ui.clone();
    let key = entry.key;
    let is_page = matches!(&entry.kind, NavKind::Page(_));
    let selected = move || is_page && page.get() == entry.id;
    let row = view()
        .flex_row()
        .items_center()
        .justify_center()
        .h(scaled(&z, 28.0))
        .bg(theme_color_with(move || {
            if selected() { INVERSE_BG } else { SURFACE }
        }))
        .border_l(scaled(&z, 4.0))
        .border_l_color(theme_color_with(
            move || {
                if selected() { ACCENT } else { SURFACE }
            },
        ))
        .hover(|s| s.bg(theme_color(SURFACE_RAISED)))
        .active(|s| s.translate_x(px(PRESS_SHIFT)).translate_y(px(PRESS_SHIFT)))
        .cursor(Cursor::Pointer)
        .label(move || t!(key))
        .accessibility_state(move || AccessibilityState {
            selected: selected(),
            ..AccessibilityState::default()
        })
        .tooltip(sidebar_hint(&z, key))
        .on_press(move || run_entry(&press, entry))
        .child(pixel_icon_16(
            entry.icon,
            theme_color_with(move || if selected() { ACCENT } else { TEXT_MUTED }),
            &z,
        ));
    nav_focus(row, &ui, entry.id)
}

fn sidebar_hint(z: &Signal<u8>, key: &'static str) -> impl IntoTooltip {
    tooltip().placement(Placement::Right).child(
        view()
            .px(scaled(z, 7.0))
            .py(scaled(z, 4.0))
            .bg(theme_color(SURFACE))
            .border(scaled(z, 1.0))
            .border_color(theme_color(BORDER))
            .child(pix(move || t!(key), 11.0, TEXT, z)),
    )
}

fn active_profile_summary(ui: &Ui) -> String {
    let profile_name = ui.profiles.rows.with(|rows| {
        rows.iter()
            .find(|row| row.active)
            .map(|row| row.name.clone())
            .unwrap_or_else(|| t!("common.none"))
    });
    let mod_count = ui.mods.with(Vec::len);
    format!("{profile_name} · {mod_count} MODS")
}

fn launch_dock(ui: Ui, narrow: bool) -> impl IntoElement {
    let launch = ui.clone();
    let status_ui = ui.clone();
    let tip_ui = ui.clone();
    let z = ui.zoom;
    let mut btn = view()
        .flex_row()
        .items_center()
        .justify_center()
        .h(scaled(&z, 30.0))
        .bg(theme_color(ACCENT_SURFACE))
        .border(border_w(&z))
        .border_color(theme_color(ACCENT))
        .hover(|s| s.bg(theme_color(ACCENT)).border_color(theme_color(BORDER)))
        .active(|s| {
            s.bg(theme_color(ACCENT_PRESS))
                .translate_x(px(PRESS_SHIFT))
                .translate_y(px(PRESS_SHIFT))
        })
        .cursor(Cursor::Pointer)
        .gap(scaled(&z, 6.0))
        .label(move || t!("topbar.launch"))
        .on_press(move || run_entry(&launch, &nav::LAUNCH_ENTRY))
        .child(pixel_icon_16(
            nav::LAUNCH_ENTRY.icon,
            theme_color(ON_ACCENT),
            &z,
        ));
    if !narrow {
        btn = btn.child(pix(move || t!("topbar.launch"), 12.0, ON_ACCENT, &z));
    } else {
        btn = btn.tooltip(
            tooltip().placement(Placement::Right).child(
                view()
                    .px(scaled(&z, 7.0))
                    .py(scaled(&z, 4.0))
                    .bg(theme_color(SURFACE))
                    .border(scaled(&z, 1.0))
                    .border_color(theme_color(BORDER))
                    .child(pix(
                        move || {
                            format!(
                                "{} · {}",
                                t!("topbar.launch"),
                                active_profile_summary(&tip_ui)
                            )
                        },
                        11.0,
                        TEXT,
                        &z,
                    )),
            ),
        );
    }
    let focused_btn = nav_focus(btn, &ui, nav::LAUNCH).focus_visible(move |s| {
        s.ring(move || px(if z.get() == 3 { 3.0 } else { 2.0 }))
            .ring_color(theme_color(BORDER))
    });

    let mut dock = view()
        .flex_col()
        .w_full()
        .border_t(border_w(&z))
        .border_t_color(theme_color(BORDER))
        .p(scaled(&z, if narrow { 4.0 } else { 9.0 }))
        .gap(scaled(&z, 5.0))
        .child(focused_btn);
    if !narrow {
        let full_tip = status_ui.clone();
        dock = dock.child(
            pix(
                move || active_profile_summary(&status_ui),
                10.0,
                TEXT_MUTED,
                &z,
            )
            .min_w(px(0.0))
            .truncate()
            .tooltip(
                tooltip().placement(Placement::Right).child(
                    view()
                        .px(scaled(&z, 7.0))
                        .py(scaled(&z, 4.0))
                        .bg(theme_color(SURFACE))
                        .border(scaled(&z, 1.0))
                        .border_color(theme_color(BORDER))
                        .child(pix(
                            move || active_profile_summary(&full_tip),
                            11.0,
                            TEXT,
                            &z,
                        )),
                ),
            ),
        );
    }
    dock
}

fn nav_focus(view: View, ui: &Ui, id: &'static str) -> View {
    let keys = Keyboard::get();
    let z = ui.zoom;
    keys.item(
        view.focus_visible(focus_ring(&z)),
        FocusItem {
            area: Area::Sidebar,
            id: id.to_owned(),
            extra: &[],
            action: Box::new(|_| {}),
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
        assert_eq!(update, Some(FoldUpdate { collapsed: true }));
        collapsed = update.unwrap().collapsed;

        assert_eq!(fold.sync(300.0, collapsed), None);

        let update = fold.sync(480.0, collapsed);
        assert_eq!(update, Some(FoldUpdate { collapsed: false }));
    }

    #[test]
    fn manual_toggle_overrides_auto_fold_until_crossing_threshold_again() {
        let mut fold = AutoFold::default();
        let mut collapsed = false;

        assert_eq!(fold.sync(550.0, collapsed), None);
        collapsed = fold.manual_toggle(collapsed);
        assert!(collapsed);
        assert_eq!(fold.sync(315.5, collapsed), None);
        assert_eq!(fold.sync(550.0, collapsed), None);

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
            Some(FoldUpdate { collapsed: true })
        );
    }

    #[test]
    fn dev_mode_gates_logs_sidebar_entry() {
        let normal = sidebar_order(false);
        assert!(!normal.iter().any(|id| id == nav::LOGS));

        let dev = sidebar_order(true);
        assert!(dev.iter().any(|id| id == nav::LOGS));
        assert_eq!(dev.len(), normal.len() + 1);
    }
}

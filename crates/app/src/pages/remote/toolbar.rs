//! Top controls for CUR: source switching, refresh, local recipe, search, filters and sort.

use cuprum_core::cur::CurSourceConfig;
use nsh_core::prelude::*;

use crate::app_state::{CurSourceKey, Ui};
use crate::components::{
    action_menu, action_menu_item, button, choice_button, pix, scaled, text_input,
};
use crate::pages::mod_browser::toolbar::{choice_items, choices, sort_and_view};
use crate::palette::*;
use crate::shell::nav;

use super::{CurPageState, CurSort, CurViewMode, InstallFilter, KindFilter};

const STATUS_OPTIONS: &[(InstallFilter, &str)] = &[
    (InstallFilter::All, "remote.filter_all"),
    (InstallFilter::Installed, "remote.filter_installed"),
    (InstallFilter::Updates, "nexus.filter_updates"),
    (InstallFilter::NotInstalled, "remote.filter_missing"),
];

const KIND_OPTIONS: &[(KindFilter, &str)] = &[
    (KindFilter::All, "cur.filter_all"),
    (KindFilter::Mod, "cur.kind_mod"),
    (KindFilter::Patch, "cur.kind_patch"),
    (KindFilter::Fork, "cur.kind_fork"),
    (KindFilter::Assets, "cur.kind_assets"),
    (KindFilter::Localization, "cur.kind_localization"),
    (KindFilter::Metapack, "cur.kind_metapack"),
];

const SORT_OPTIONS: &[(CurSort, &str)] = &[
    (CurSort::Name, "cur.sort_name"),
    (CurSort::UpdatesFirst, "cur.sort_updates"),
    (CurSort::Kind, "cur.sort_kind"),
];

const VIEW_OPTIONS: &[(CurViewMode, &str)] = &[
    (CurViewMode::Cards, "browser.cards"),
    (CurViewMode::List, "browser.list"),
];

pub(super) fn header(ui: &Ui, state: CurPageState) -> View {
    let z = ui.zoom;
    let refresh_ui = ui.clone();
    let local_ui = ui.clone();
    let more_ui = ui.clone();
    let settings = ui.settings;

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
                    move || !state.compact.get(),
                    move || {
                        pix(move || nav::title(nav::CUR), 16.0, TEXT, &z).max_w(percentage(1.0))
                    },
                ))
                .child(source_switcher(&z, settings, state))
                .child(view().flex_1())
                .child(dynamic(move || {
                    let ui = refresh_ui.clone();
                    let key = state.active_key();
                    let cfg = state.active_config.get();
                    let busy = ui.cur_browser.refreshing(&key);
                    button(
                        &z,
                        move || {
                            if busy {
                                t!("cur.refreshing")
                            } else {
                                t!("common.refresh")
                            }
                        },
                        !busy,
                        move || ui.refresh_cur_source(cfg.clone()),
                    )
                    .role(AccessibilityRole::Button)
                    .accessibility_state(AccessibilityState {
                        busy,
                        disabled: busy,
                        ..AccessibilityState::default()
                    })
                }))
                .child(dynamic(move || {
                    let ui = local_ui.clone();
                    let enabled = !ui.mod_files_busy() && !ui.profiles.is_busy();
                    button(
                        &z,
                        move || t!("cur.load_local_recipe"),
                        enabled,
                        move || ui.pick_local_cur_recipe(),
                    )
                    .role(AccessibilityRole::Button)
                }))
                .child(more_menu(&z, &more_ui, state)),
        )
        .child(
            view()
                .flex_row()
                .flex_wrap()
                .items_center()
                .gap(scaled(&z, 6.0))
                .child(search_field(&z, state))
                .child(choices(
                    &z,
                    move || state.status_filter.get(),
                    STATUS_OPTIONS,
                    move |value| state.set_status(value),
                ))
                .child(choices(
                    &z,
                    move || state.kind_filter.get(),
                    KIND_OPTIONS,
                    move |value| state.set_kind(value),
                ))
                .child(sort_and_view(
                    &z,
                    choice_items(
                        &z,
                        move || state.sort.get(),
                        SORT_OPTIONS,
                        move |value| state.set_sort(value),
                    ),
                    choice_items(
                        &z,
                        move || state.view_mode.get(),
                        VIEW_OPTIONS,
                        move |value| state.set_view_mode(value),
                    ),
                )),
        )
}

fn source_switcher(
    z: &Signal<u8>,
    settings: Signal<cuprum_core::settings::Settings>,
    state: CurPageState,
) -> impl IntoElement {
    let z = *z;
    dynamic(move || {
        let sources: Vec<CurSourceConfig> = settings
            .get()
            .cur_sources
            .into_iter()
            .filter(|source| source.enabled)
            .collect();
        if sources.is_empty() {
            return view();
        }
        if sources.len() <= 2 {
            let mut row = view()
                .flex_row()
                .flex_wrap()
                .items_center()
                .gap(scaled(&z, 4.0))
                .child(choice_button(
                    &z,
                    move || t!("cur.source_official"),
                    move || state.active_key() == CurSourceKey::Official,
                    move || state.select_source(CurSourceKey::Official),
                ));
            for source in sources {
                let id = source.id.clone();
                let label = format!("cur:{id}/");
                let check_id = id.clone();
                row = row.child(choice_button(
                    &z,
                    move || label.clone(),
                    move || state.active_key() == CurSourceKey::Repo(check_id.clone()),
                    move || state.select_source(CurSourceKey::Repo(id.clone())),
                ));
            }
            return row;
        }
        let mut menu = action_menu(&z, move || {
            let current = match state.active_key() {
                CurSourceKey::Official => t!("cur.source_official"),
                CurSourceKey::Repo(id) => format!("cur:{id}/"),
            };
            format!("{} ▾", t!("cur.source_select", source = current))
        })
        .child(source_menu_item(
            &z,
            CurSourceKey::Official,
            move || t!("cur.source_official"),
            state,
        ));
        for source in sources {
            let id = source.id.clone();
            let label = format!("cur:{id}/");
            menu = menu.child(source_menu_item(
                &z,
                CurSourceKey::Repo(id),
                move || label.clone(),
                state,
            ));
        }
        view().child(menu)
    })
}

fn source_menu_item(
    z: &Signal<u8>,
    key: CurSourceKey,
    label: impl Fn() -> String + Clone + 'static,
    state: CurPageState,
) -> impl IntoElement {
    let check_key = key.clone();
    let select_key = key.clone();
    let dot_key = key;
    let a11y_label = label.clone();
    action_menu_item(z)
        .py(scaled(z, 4.0))
        .checked(move || Some(state.active_key() == check_key))
        .role(Some(AccessibilityRole::MenuItemRadio))
        .accessibility_label(move || Some(a11y_label().into()))
        .on_select(move || state.select_source(select_key.clone()))
        .child(
            view()
                .flex_row()
                .items_center()
                .gap(scaled(z, 6.0))
                .child(view().w(scaled(z, 5.0)).h(scaled(z, 5.0)).child(when(
                    move || state.active_key() == dot_key,
                    || view().size_full().bg(theme_color(ACCENT)),
                )))
                .child(pix(label, 11.0, TEXT, z)),
        )
}

fn more_menu(z: &Signal<u8>, ui: &Ui, state: CurPageState) -> impl IntoElement {
    let z = *z;
    let settings_ui = ui.clone();
    action_menu(&z, move || format!("{} ▾", t!("cur.more")))
        .child(
            action_menu_item(&z)
                .py(scaled(&z, 4.0))
                .checked(move || Some(state.help_open.get()))
                .role(Some(AccessibilityRole::MenuItemCheckbox))
                .accessibility_label(move || Some(t!("cur.help").into()))
                .on_select(move || state.help_open.update(|open| *open = !*open))
                .child(
                    view()
                        .flex_row()
                        .items_center()
                        .gap(scaled(&z, 6.0))
                        .child(view().w(scaled(&z, 5.0)).h(scaled(&z, 5.0)).child(when(
                            move || state.help_open.get(),
                            || view().size_full().bg(theme_color(ACCENT)),
                        )))
                        .child(pix(move || t!("cur.help"), 11.0, TEXT, &z)),
                ),
        )
        .child(
            action_menu_item(&z)
                .py(scaled(&z, 4.0))
                .accessibility_label(move || Some(t!("cur.manage_sources").into()))
                .on_select(move || settings_ui.open_cur_sources_settings())
                .child(pix(move || t!("cur.manage_sources"), 11.0, TEXT, &z)),
        )
}

fn search_field(z: &Signal<u8>, state: CurPageState) -> View {
    let z = *z;
    view()
        .flex_row()
        .flex_1()
        .basis(scaled(&z, 152.0))
        .min_w(px(0.0))
        .max_w(percentage(1.0))
        .items_center()
        .gap(scaled(&z, 4.0))
        .child(
            text_input(&z)
                .flex_1()
                .min_w(px(0.0))
                .value(state.query)
                .placeholder(move || t!("cur.search_placeholder"))
                .label(move || t!("cur.search_placeholder"))
                .on_change(move |value: &str| state.search(value)),
        )
        .child(when(
            move || state.query.with(|q| !q.is_empty()),
            move || {
                button(&z, "×", true, move || state.search(""))
                    .label(move || t!("browser.clear_search"))
            },
        ))
}

//! Local mods page: rows, bulk actions and empty state.

use super::bepinex::{bepinex_missing, bepinex_progress, start_bepinex};
use crate::app_state::{LocalModRow, Ui};
use crate::components::{
    ChoiceStyle, button, focus_ring, pix, primary_button, scaled, styled_choice, wrap_row,
};
use crate::i18n;
use crate::palette::*;
use crate::shell::keyboard::{Area, FocusItem, Keyboard};
use crate::shell::nav;
use selection::Selection;
mod selection;
mod tools;
use cuprum_core::mods::ModStatus;
use nsh_base::tooltip;
use nsh_core::EllipsizeMode;
use nsh_core::prelude::*;

mod actions;
mod bridge;
mod dev_mods;
use actions::{bulk_menu, row_actions};
use bridge::{bridge_section, is_bridge_row};
use dev_mods::dev_mods_section;

#[derive(Clone, Copy, PartialEq, Eq)]
enum LocalTab {
    Mods,
    DevMods,
    Components,
}

#[derive(Clone, Copy)]
struct Detail {
    key: Signal<String>,
    current: Signal<Option<String>>,
}
impl Detail {
    fn open(self) -> bool {
        self.current.with(|v| v.as_ref() == Some(&self.key.get()))
    }
    fn toggle(self) {
        self.current.set((!self.open()).then(|| self.key.get()));
    }
}

pub fn local_mods(ui: &Ui) -> impl IntoElement + use<> {
    let keys = Keyboard::get();
    let area = element_ref();
    keys.track_area(area, Area::Local);
    let z = ui.zoom;
    let width = signal(0f32);
    let height = signal(0f32);
    let wide = computed(move || width.get() >= 480. * f32::from(z.get()));
    let compact = computed(move || {
        height.get() < 255. * f32::from(z.get()) || width.get() < 300. * f32::from(z.get())
    });
    let rows = ui.local_rows;
    let bridge = ui.bridge_install;
    let all = computed(move || {
        let status = bridge.get();
        rows.get()
            .into_iter()
            .filter(|r| !is_bridge_row(r, status.as_ref()))
            .collect::<Vec<_>>()
    });
    let filters = tools::Filters::new();
    let visible = computed(move || filters.apply(all.get()));
    let selection = Selection::new(ui, visible);
    let tab = signal(LocalTab::Mods);
    let developer_mode = ui.developer_mode;
    let dev_mods = ui.dev_mods;
    effect(move || {
        if !developer_mode.get() && tab.get_untracked() == LocalTab::DevMods {
            tab.set(LocalTab::Mods);
        }
    });
    let owner = ui.clone();
    view()
        .flex_col()
        .flex_1()
        .min_h(px(0.))
        .min_w(px(0.))
        .p(scaled(&z, 7.))
        .element_ref(&area)
        .on_layout(move |b: &Bounds<Points>| {
            if width.get_untracked() != b.size.width.0 {
                width.set(b.size.width.0);
            }
            if height.get_untracked() != b.size.height.0 {
                height.set(b.size.height.0);
            }
        })
        .child(
            wrap_row(&z, 6.)
                .items_center()
                .pb(scaled(&z, 6.))
                .flex_shrink_0()
                .element_ref(&keys.local.fallback)
                .focusable(true)
                .focus_visible(focus_ring(&z))
                .label(move || t!("nav.local_mods"))
                .child(pix(move || nav::title(nav::LOCAL), 14., TEXT, &z).max_w(percentage(1.0)))
                .child(styled_choice(
                    ChoiceStyle::Category,
                    &z,
                    move || t!("local.tab_mods", count = all.with(Vec::len)),
                    move || tab.get() == LocalTab::Mods,
                    move || tab.set(LocalTab::Mods),
                ))
                .child(when(
                    move || developer_mode.get(),
                    move || {
                        styled_choice(
                            ChoiceStyle::Category,
                            &z,
                            move || t!("local.tab_dev_mods", count = dev_mods.with(Vec::len)),
                            move || tab.get() == LocalTab::DevMods,
                            move || tab.set(LocalTab::DevMods),
                        )
                    },
                ))
                .child(styled_choice(
                    ChoiceStyle::Category,
                    &z,
                    move || t!("local.tab_components"),
                    move || tab.get() == LocalTab::Components,
                    move || tab.set(LocalTab::Components),
                )),
        )
        .child(dynamic(move || {
            let ui = &owner;
            match tab.get() {
                LocalTab::DevMods => {
                    return view()
                        .flex_col()
                        .flex_1()
                        .min_h(px(0.))
                        .min_w(px(0.))
                        .child(
                            scroll()
                                .scrollbar(true)
                                .flex_1()
                                .min_h(px(0.))
                                .min_w(px(0.))
                                .child(
                                    view()
                                        .flex_col()
                                        .pb(scaled(&z, 12.))
                                        .child(dev_mods_section(&z, ui)),
                                ),
                        );
                }
                LocalTab::Components => {
                    return view()
                        .flex_col()
                        .flex_1()
                        .min_h(px(0.))
                        .min_w(px(0.))
                        .child(
                            scroll()
                                .scrollbar(true)
                                .flex_1()
                                .min_h(px(0.))
                                .min_w(px(0.))
                                .child(
                                    view()
                                        .flex_col()
                                        .pb(scaled(&z, 12.))
                                        .child(bridge_section(&z, ui)),
                                ),
                        );
                }
                LocalTab::Mods => {}
            }
            let small = compact.get();
            let desktop = wide.get() && !small;
            let toolbar = tools::toolbar(ui, filters, selection, visible);
            let row_ui = ui.clone();
            let entries = each(
                move || visible.get(),
                |r| r.row_key(),
                move |r, _| mod_row(&z, &r.get(), &row_ui, selection, desktop),
            );
            let empty = ui.clone();
            let monitor = ui.local_monitor;
            let detail = ui.local_detail;
            let mut list = view()
                .flex_col()
                .min_w(px(0.))
                .gap(scaled(&z, 2.))
                .pb(scaled(&z, 12.));
            let mut page = view().flex_col().min_h(px(0.)).flex_1();
            if small {
                list = list.child(toolbar);
            } else {
                page = page.child(toolbar);
            }
            if !desktop {
                let sidebar = ui.clone();
                list = list.child(when(
                    move || monitor.get(),
                    move || tools::monitor(&sidebar, all),
                ));
            }
            list = list
                .child(when(
                    move || all.with(Vec::is_empty),
                    move || empty_state(&z, &empty),
                ))
                .child(when(
                    move || !all.with(Vec::is_empty) && visible.with(Vec::is_empty),
                    move || pix(move || t!("local.no_matches"), 12., TEXT_MUTED, &z),
                ))
                .child(entries);
            let mut work = view()
                .flex_row()
                .flex_1()
                .min_h(px(0.))
                .gap(scaled(&z, 6.))
                .child(
                    scroll()
                        .element_ref(&keys.local.scroll)
                        .on_scroll(move |event: &ScrollEvent| keys.local.on_scroll(event))
                        .scrollbar(true)
                        .flex_1()
                        .min_h(px(0.))
                        .min_w(px(0.))
                        .child(list),
                );
            if desktop {
                let sidebar = ui.clone();
                work = work.child(when(
                    move || monitor.get() || detail.with(Option::is_some),
                    move || {
                        let state = sidebar.clone();
                        scroll()
                            .w(scaled(&z, 154.))
                            .min_h(px(0.))
                            .flex_shrink_0()
                            .scrollbar(true)
                            .child(
                                view()
                                    .flex_col()
                                    .gap(scaled(&z, 5.))
                                    .pb(scaled(&z, 12.))
                                    .child(when(
                                        move || monitor.get(),
                                        move || tools::monitor(&state, all),
                                    ))
                                    .child(dynamic(move || {
                                        let Some(id) = detail.get() else {
                                            return view();
                                        };
                                        let Some(row) = visible.with(|rows| {
                                            rows.iter().find(|r| r.focus_key() == id).cloned()
                                        }) else {
                                            return view();
                                        };
                                        row_details(&z, &row, Some(detail))
                                    })),
                            )
                    },
                ));
            }
            page.child(work)
        }))
}

fn import_button(z: &Signal<u8>, ui: &Ui) -> impl IntoElement + use<> {
    let z = *z;
    let keys = Keyboard::get();
    let busy = ui.local_import_busy;
    let watching = stored(false);
    let trigger = element_ref();
    effect(move || {
        if !busy.get() && watching.replace(false) {
            spawn(async move {
                next_frame().await;
                if keys.can_restore_local() {
                    if trigger.node().is_some() {
                        trigger.focus();
                    } else {
                        keys.local.fallback.focus();
                    }
                }
            });
        }
    });
    let watch = ui.clone();
    let import = ui.clone();
    when(
        move || watch.can_import_local(),
        move || {
            let import = import.clone();
            button(
                &z,
                move || t!("local.import"),
                true,
                move || {
                    import.pick_local_mod();
                    watching.with(|w| *w = busy.get_untracked());
                },
            )
            .element_ref(&trigger)
        },
    )
    .otherwise(move || button(&z, move || t!("local.import"), false, || {}))
}

fn empty_state(z: &Signal<u8>, ui: &Ui) -> View {
    let z = *z;
    let detect = ui.clone();
    let installable = ui.clone();
    let start = ui.clone();
    let progress = ui.clone();
    let native_count = ui.native_plugins_count;
    let migrate_ui = ui.clone();
    let profiles = ui.profiles.rows;
    view()
        .flex_col()
        .gap(scaled(&z, 8.0))
        .py(scaled(&z, 12.0))
        .child(pix(move || t!("local.empty"), 12.0, TEXT_MUTED, &z))
        .child(when(
            move || native_count.get() > 0,
            move || {
                let go_migrate = migrate_ui.clone();
                view()
                    .flex_col()
                    .gap(scaled(&z, 6.0))
                    .px(scaled(&z, 9.0))
                    .py(scaled(&z, 7.0))
                    .bg(theme_color(SURFACE_RAISED))
                    .border(scaled(&z, 1.0))
                    .border_color(theme_color(BORDER_DIM))
                    .border_l(scaled(&z, 2.0))
                    .border_l_color(theme_color(WARN))
                    .child(pix(
                        move || t!("local.native_mods_notice_title", count = native_count.get()),
                        12.0,
                        WARN,
                        &z,
                    ))
                    .child(pix(
                        move || {
                            let profile = profiles.with(|rows| {
                                rows.iter()
                                    .find(|p| p.active)
                                    .map(|p| p.name.clone())
                                    .unwrap_or_else(|| "Default".to_owned())
                            });
                            t!("local.native_mods_notice_body", profile = profile)
                        },
                        11.0,
                        TEXT_MUTED,
                        &z,
                    ))
                    .child(view().flex_row().flex_wrap().child(primary_button(
                        &z,
                        move || t!("local.native_mods_migrate_action"),
                        true,
                        move || {
                            go_migrate.native_migration_requested.set(true);
                            go_migrate.page.set(nav::PROFILES);
                        },
                    )))
            },
        ))
        .child(
            view()
                .flex_row()
                .flex_wrap()
                .items_center()
                .gap(scaled(&z, 8.0))
                .child(button(
                    &z,
                    move || t!("common.detect_game"),
                    true,
                    move || {
                        detect.detect_game();
                    },
                ))
                .child(when(
                    move || bepinex_missing(&installable),
                    move || {
                        let start = start.clone();
                        button(
                            &z,
                            move || t!("bepinex.install"),
                            true,
                            move || {
                                start_bepinex(&start);
                            },
                        )
                    },
                )),
        )
        .child(bepinex_progress(&z, &progress))
}

fn mod_row(
    z: &Signal<u8>,
    row: &LocalModRow,
    ui: &Ui,
    selection: Selection,
    desktop: bool,
) -> View {
    let details = Detail {
        key: signal(row.focus_key()),
        current: ui.local_detail,
    };
    let selected_key = row.focus_key();
    let checked = computed(move || selection.keys.with(|keys| keys.contains(&selected_key)));
    let menu_open = signal(false);
    let open_from_row = signal(false);
    let keys = Keyboard::get();
    let zoom = *z;
    let item = &row.item;
    let can_update = row.can_update();
    let status_badge = update_status(row);
    let mut identity = view()
        .flex_1()
        .basis(scaled(z, 120.0))
        .min_w(px(0.0))
        .max_w(percentage(1.0))
        .flex_row()
        .items_center()
        .gap(scaled(z, 5.0))
        .child(selection.checkbox(z, row));
    let marker = if can_update {
        WARN
    } else if item.disabled {
        TEXT_DIM
    } else {
        ACCENT
    };
    identity = identity.child(mod_marker(z, marker));
    let name_color = if item.disabled { TEXT_MUTED } else { TEXT };
    let source = tools::source(row);
    let version = visible_version(row).unwrap_or_default();
    identity = identity.child(
        view()
            .flex_col()
            .min_w(px(0.0))
            .flex_1()
            .cursor(Cursor::Pointer)
            .on_press(move || details.toggle())
            .child(pix(item.name.clone(), 12.0, name_color, z).truncate())
            .child(
                pix(
                    move || {
                        let src = t!(source);
                        if version.is_empty() {
                            src
                        } else {
                            format!("{src} · {version}")
                        }
                    },
                    10.0,
                    TEXT_MUTED,
                    z,
                )
                .truncate(),
            ),
    );
    if row.loaded {
        identity = identity.child(pix(move || t!("local.loaded"), 10.0, ACCENT, z).flex_shrink_0());
    }
    let detail_row = row.clone();
    let name = item.name.clone();
    let select_key = row.focus_key();
    let action = move |key: &str| match key {
        "Enter" => details.toggle(),
        "l" | "ArrowRight" => {
            open_from_row.set(true);
            menu_open.set(true);
        }
        "s" => selection.toggle(&select_key, false),
        _ => {}
    };

    let mut header = wrap_row(z, 8.0).items_center().child(identity);
    if let Some((status_key, color)) = status_badge {
        header = header.child(pix(move || t!(status_key), 10.0, color, z).max_w(percentage(1.0)));
    }
    header = header.child(row_actions(
        z,
        row,
        ui,
        actions::RowActionState {
            details,
            menu_open,
            open_from_row,
        },
    ));

    let view = view()
        .label(name)
        .role(AccessibilityRole::Group)
        .focus_within(|s| s.bg(theme_color(SURFACE_RAISED)))
        .focus_visible(focus_ring(z))
        .flex_col()
        .bg(theme_color_with(move || {
            if checked.get() {
                SURFACE_RAISED
            } else {
                SURFACE
            }
        }))
        .border_l(scaled(z, 2.))
        .border_l_color(theme_color_with(move || {
            if checked.get() {
                ACCENT
            } else if details.open() {
                LINK
            } else {
                BORDER_DIM
            }
        }))
        .px(scaled(z, 5.))
        .py(scaled(z, 5.))
        .hover(|s| s.bg(theme_color(SURFACE_RAISED)))
        .child(header)
        .child(row_warnings(z, row))
        .child(when(
            move || !desktop && details.open(),
            move || row_details(&zoom, &detail_row, None),
        ));
    keys.item(
        view,
        FocusItem {
            area: Area::Local,
            id: row.focus_key(),
            extra: &["enter", "l", "right", "s"],
            action: Box::new(action),
            back: None,
        },
    )
}

fn mod_marker(z: &Signal<u8>, color: ColorRole) -> View {
    view()
        .w(scaled(z, 14.0))
        .h(scaled(z, 14.0))
        .flex_shrink_0()
        .items_center()
        .justify_center()
        .bg(theme_color(SURFACE_RAISED))
        .border(scaled(z, 1.0))
        .border_color(theme_color(BORDER_DIM))
        .child(
            view()
                .w(scaled(z, 6.0))
                .h(scaled(z, 6.0))
                .border(scaled(z, 2.0))
                .border_color(theme_color(color)),
        )
}

fn visible_version(row: &LocalModRow) -> Option<String> {
    use cuprum_core::version::HubVersion;

    let installed = row.item.installed_version.as_ref()?;
    if row.can_update()
        && let Some(candidate) = row.item.expected_version.as_ref()
        && let Some(current) = HubVersion::parse_external(installed)
        && let Some(next) = HubVersion::parse_external(candidate)
        && current < next
    {
        return Some(format!("{installed} → {candidate}"));
    }
    Some(installed.clone())
}

fn update_status(row: &LocalModRow) -> Option<(&'static str, ColorRole)> {
    if row.item.disabled {
        Some(("status.disabled", TEXT_MUTED))
    } else if row.legacy_github {
        Some(("local.legacy_github_source", TEXT_MUTED))
    } else if row.can_update() {
        Some(("status.update_available", WARN))
    } else {
        None
    }
}

fn row_warnings(z: &Signal<u8>, row: &LocalModRow) -> View {
    let mut warnings = view().flex_col();
    let item = &row.item;
    if item.thunderstore_deprecated
        && let Some(id) = item.thunderstore_package.clone()
    {
        warnings = warnings.child(pix(
            move || t!("remote.deprecated_installed", package = id.clone()),
            10.0,
            WARN,
            z,
        ));
    }
    if !item.missing_dependencies.is_empty() {
        let list = item.missing_dependencies.join(", ");
        warnings = warnings.child(pix(
            move || t!("status_detail.missing", list = list),
            10.0,
            WARN,
            z,
        ));
    }
    if !item.incompatible_with.is_empty() {
        let list = item.incompatible_with.join(", ");
        warnings = warnings.child(pix(
            move || t!("status_detail.conflicts", list = list),
            10.0,
            WARN,
            z,
        ));
    }
    warnings
}

fn row_details(z: &Signal<u8>, row: &LocalModRow, close: Option<Signal<Option<String>>>) -> View {
    let status = row.item.status;
    let detail_key = i18n::status_detail_key(status);
    let author = row
        .item
        .author
        .clone()
        .filter(|name| !name.trim().is_empty());
    let path_str = row.item.source_path.display().to_string();
    let full_path = path_str.clone();
    let mut header = view()
        .flex_row()
        .items_center()
        .justify_between()
        .gap(scaled(z, 6.0))
        .child(
            pix(row.item.name.clone(), 12.0, TEXT, z)
                .flex_1()
                .min_w(px(0.0))
                .truncate(),
        );
    if let Some(detail) = close {
        header = header.child(button(
            z,
            move || t!("common.close"),
            true,
            move || detail.set(None),
        ));
    }
    let mut details = view()
        .flex_col()
        .mt(scaled(z, 5.0))
        .px(scaled(z, 8.0))
        .py(scaled(z, 6.0))
        .gap(scaled(z, 3.0))
        .bg(theme_color(SURFACE_RAISED))
        .border_l(scaled(z, 2.0))
        .border_l_color(theme_color(ACCENT))
        .child(header)
        .child(
            pix(path_str, 10.0, TEXT_MUTED, z)
                .number_of_lines(1)
                .text_overflow(EllipsizeMode::Middle)
                .tooltip(tooltip().child(pix(full_path, 11.0, TEXT, z))),
        )
        .child(pix(
            move || author.clone().unwrap_or_else(|| t!("nexus.unknown_author")),
            10.0,
            TEXT_MUTED,
            z,
        ))
        .child(pix(
            {
                let item = row.item.clone();
                move || {
                    let mut notes = Vec::new();
                    if let Some(v) = &item.bepinex_version {
                        notes.push(format!("BepInEx {v}"));
                    }
                    if let Some(v) = &item.assembly_version {
                        notes.push(t!("local.assembly_version", version = v.clone()));
                    }
                    if notes.is_empty()
                        && let Some(v) = &item.installed_version
                    {
                        notes.push(t!("browser.version", version = v.clone()));
                    }
                    if let Some(date) = item.modified_at {
                        notes.push(t!(
                            "local.modified_at",
                            date = date.format("%Y-%m-%d %H:%M").to_string()
                        ));
                    }
                    if notes.is_empty() {
                        t!("local.no_version_info")
                    } else {
                        notes.join(" · ")
                    }
                }
            },
            10.0,
            TEXT_MUTED,
            z,
        ))
        .child(pix(
            move || t!(i18n::status_key(status)),
            10.0,
            status_color(status),
            z,
        ))
        .child(pix(move || t!(detail_key), 10.0, TEXT_MUTED, z));
    if let Some(id) = &row.item.thunderstore_package {
        details = details.child(pix(format!("Thunderstore · {id}"), 10.0, TEXT_MUTED, z));
    }
    if row.managed {
        details = details.child(pix(
            move || t!("local.managed_by_profile"),
            10.0,
            TEXT_MUTED,
            z,
        ));
    }
    details
}

pub(super) fn status_color(status: ModStatus) -> ColorRole {
    match status {
        ModStatus::Disabled => DANGER,
        ModStatus::OutOfDate => WARN,
        ModStatus::UpToDate => ACCENT,
        ModStatus::Unlisted | ModStatus::Unknown => TEXT_MUTED,
    }
}

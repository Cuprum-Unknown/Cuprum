//! Local mods page: rows, bulk actions and empty state.

use super::bepinex::{bepinex_missing, bepinex_progress, start_bepinex};
use crate::app_state::{LocalModRow, Ui};
use crate::components::{button, focus_ring, pix, rise_in, scaled};
use crate::i18n;
use crate::palette::*;
use crate::shell::keyboard::{Area, FocusItem, Keyboard};
use crate::shell::nav;
use selection::Selection;
mod selection;
mod tools;
use cuprum_core::mods::ModStatus;
use nsh_core::prelude::*;

mod actions;
mod bridge;
use actions::{bulk_menu, row_actions};
use bridge::{bridge_section, is_bridge_row};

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
    let owner = ui.clone();
    view()
        .flex_col()
        .flex_1()
        .min_h(px(0.))
        .min_w(px(0.))
        .p(scaled(&z, 7.))
        .bind_motion(&rise_in())
        .element_ref(&area)
        .on_layout(move |b: &Bounds<Points>| {
            if width.get_untracked() != b.size.width.0 {
                width.set(b.size.width.0);
            }
            if height.get_untracked() != b.size.height.0 {
                height.set(b.size.height.0);
            }
        })
        .child(dynamic(move || {
            let small = compact.get();
            let desktop = wide.get() && !small;
            let ui = &owner;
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
            let mut list = view().flex_col().min_w(px(0.)).gap(scaled(&z, 2.));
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
                .child(entries)
                .child(bridge_section(&z, ui));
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
                            .flex_shrink_0()
                            .scrollbar(true)
                            .child(
                                view()
                                    .flex_col()
                                    .gap(scaled(&z, 5.))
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
                                        view()
                                            .flex_col()
                                            .child(button(
                                                &z,
                                                move || t!("local.hide_details"),
                                                true,
                                                move || detail.set(None),
                                            ))
                                            .child(row_details(&z, &row))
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
    let watching = signal(false);
    let trigger = element_ref();
    effect(move || {
        if watching.get() && !busy.get() {
            watching.set(false);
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
                    watching.set(busy.get_untracked());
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
    view()
        .flex_col()
        .gap(scaled(&z, 8.0))
        .py(scaled(&z, 12.0))
        .child(pix(move || t!("local.empty"), 12.0, TEXT_MUTED, &z))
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
    let update_ready = row.can_update();
    let (status_key, color) = update_status(row);
    let mut identity = view()
        .flex_1()
        .min_w(scaled(z, 120.0))
        .flex_row()
        .items_center()
        .gap(scaled(z, 5.0))
        .child(selection.checkbox(z, row));
    let marker = if update_ready {
        WARN
    } else if item.disabled {
        TEXT_DIM
    } else {
        ACCENT
    };
    identity = identity.child(mod_marker(z, marker));
    let name_color = if item.disabled { TEXT_MUTED } else { TEXT };
    let source = tools::source(row);
    let enabled = !item.disabled;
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
                        if enabled {
                            format!("{}  {}  {}", t!("local.enabled"), t!(source), version)
                        } else {
                            format!("{}  {}", t!(source), version)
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

    let view = view()
        .label(name)
        .role(AccessibilityRole::Group)
        .focus_within(|s| s.bg(theme_color(SURFACE_RAISED)))
        .focus_visible(focus_ring(z))
        .flex_col()
        .bg(theme_color_with(move || {
            if checked.get() {
                ACCENT_SURFACE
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
        .child(
            view()
                .flex_row()
                .flex_wrap()
                .items_center()
                .gap(scaled(z, 8.0))
                .child(identity)
                .child(pix(move || t!(status_key), 10.0, color, z))
                .child(row_actions(
                    z,
                    row,
                    ui,
                    actions::RowActionState {
                        details,
                        menu_open,
                        open_from_row,
                    },
                )),
        )
        .child(row_warnings(z, row))
        .child(when(
            move || !desktop && details.open(),
            move || row_details(&zoom, &detail_row),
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

fn update_status(row: &LocalModRow) -> (&'static str, ColorRole) {
    if row.item.disabled {
        ("status.disabled", TEXT_MUTED)
    } else if row.legacy_github {
        ("local.legacy_github_source", TEXT_MUTED)
    } else if row.can_update() {
        ("status.update_available", WARN)
    } else if row.item.status == ModStatus::UpToDate {
        ("local.no_newer_catalogue", TEXT_MUTED)
    } else {
        (
            i18n::status_key(row.item.status),
            status_color(row.item.status),
        )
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

fn row_details(z: &Signal<u8>, row: &LocalModRow) -> View {
    let detail_key = i18n::status_detail_key(row.item.status);
    let author = row
        .item
        .author
        .clone()
        .filter(|name| !name.trim().is_empty());
    let mut details = view()
        .flex_col()
        .mt(scaled(z, 5.0))
        .px(scaled(z, 8.0))
        .py(scaled(z, 5.0))
        .gap(scaled(z, 3.0))
        .bg(theme_color(SURFACE_RAISED))
        .border_l(scaled(z, 2.0))
        .border_l_color(theme_color(ACCENT))
        .child(pix(row.item.name.clone(), 12.0, TEXT, z))
        .child(pix(
            row.item.source_path.display().to_string(),
            10.0,
            TEXT_MUTED,
            z,
        ))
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

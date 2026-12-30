//! Scrollable package list, status/error banners, cards and pagination for CUR.

use std::sync::Arc;

use cuprum_core::cur::{PREFIX, RepoCatalog, RepoSummary};
use nsh_core::{EllipsizeMode, prelude::*};

use crate::app_state::{BatchQueueItem, BatchSource, CurInstalled, Ui};
use crate::components::{
    button, check_cell, focus_ring, pix, pix_c, pix_display, scaled, spinner, wrap_row,
};
use crate::pages::mod_browser::{feedback, has_multiple_pages, layout, pager};
use crate::palette::*;

use super::{CurPageState, CurViewMode, help, kind_label, toolbar};

pub(super) fn pane(ui: &Ui, state: CurPageState) -> View {
    let z = ui.zoom;
    let header_ui = ui.clone();
    let help_ui = ui.clone();
    let notice_ui = ui.clone();
    let loading_ui = ui.clone();
    let row_ui = ui.clone();
    let width = signal(0.0_f32);
    let mode = computed(move || {
        if state.selection.current().is_some() {
            CurViewMode::List
        } else {
            state.view_mode.get()
        }
    });
    let columns = computed(move || match mode.get() {
        CurViewMode::List => 1,
        CurViewMode::Cards => layout::info_columns(width.get(), z.get()),
    });
    effect(move || state.selection.set_columns(columns.get()));

    let multiple = move || has_multiple_pages(state.total.get());
    let pagination = move || {
        pager(&z, state.page, state.total, move |index| {
            state.go_to(index);
        })
    };

    let laid_out = std::cell::Cell::new(false);
    let scroll_list = scroll()
        .flex_1()
        .min_h(px(0.0))
        .scrollbar(true)
        .element_ref(&state.selection.focus.scroll)
        .on_scroll(move |event: &ScrollEvent| {
            state.selection.focus.on_scroll(event);
            state.scroll_offset.set(event.offset.y.0);
        })
        .on_layout(move |_: &Bounds<Points>| {
            if !laid_out.replace(true) {
                state.restore_scroll();
            }
        });

    let contents = view()
        .flex_col()
        .min_w(px(0.0))
        .gap(scaled(&z, 8.0))
        .on_layout(move |bounds: &Bounds<Points>| {
            if width.get_untracked() != bounds.size.width.0 {
                width.set(bounds.size.width.0);
            }
        })
        .child(when(
            move || state.compact.get(),
            move || toolbar::header(&header_ui, state),
        ))
        .child(when(
            move || state.compact.get() && state.help_open.get(),
            move || help::section(&help_ui, state.help_open),
        ))
        .child(error_banner(&notice_ui, state))
        .child(when(
            move || {
                let key = state.active_key();
                state.catalog.with(Option::is_none) && loading_ui.cur_browser.refreshing(&key)
            },
            move || {
                view()
                    .flex_row()
                    .items_center()
                    .gap(scaled(&z, 8.0))
                    .py(scaled(&z, 12.0))
                    .child(spinner(&z).label(move || t!("cur.refreshing")))
                    .child(pix(move || t!("cur.refreshing"), 12.0, TEXT_MUTED, &z))
            },
        ))
        .child(when(
            move || state.catalog.with(Option::is_some) && state.page_rows.with(Vec::is_empty),
            move || {
                let catalog_empty = state
                    .catalog
                    .with(|cat| cat.as_ref().is_some_and(|c| c.packages().is_empty()));
                feedback::empty(
                    z,
                    move || {
                        if catalog_empty {
                            t!("cur.catalog_empty")
                        } else {
                            t!("cur.empty")
                        }
                    },
                    move || !catalog_empty && state.has_filters(),
                    move || state.clear_filters(),
                )
            },
        ))
        .child(dynamic(move || {
            let current_mode = mode.get();
            let compact_row = current_mode == CurViewMode::List;
            let gap = if compact_row { 4.0 } else { layout::CARD_GAP };
            let ui = row_ui.clone();
            view()
                .grid()
                .grid_cols(move || columns.get())
                .w_full()
                .min_w(px(0.0))
                .gap(scaled(&z, gap))
                .child(each(
                    state.page_rows,
                    |(snapshot, summary)| (Arc::as_ptr(snapshot) as usize, summary.id.clone()),
                    move |item, _| {
                        let (snapshot, summary) = item.get();
                        package_card(&ui, state, snapshot, summary, compact_row)
                    },
                ))
        }))
        .child(when(
            move || state.total.get() > 0 && !multiple(),
            move || {
                pix(
                    move || t!("browser.result_count", count = state.total.get()),
                    11.0,
                    TEXT_MUTED,
                    &z,
                )
            },
        ))
        .child(when(move || state.compact.get() && multiple(), pagination));

    view()
        .flex_col()
        .flex_1()
        .min_h(px(0.0))
        .min_w(px(0.0))
        .gap(scaled(&z, 8.0))
        .child(scroll_list.child(contents))
        .child(when(move || !state.compact.get() && multiple(), pagination))
}

fn error_banner(ui: &Ui, state: CurPageState) -> impl IntoElement {
    let z = ui.zoom;
    let ui = ui.clone();
    dynamic(move || {
        let key = state.active_key();
        let error = ui.cur_browser.error(&key)?;
        let cached = ui.cur_browser.catalog(&key).is_some();
        let retry_ui = ui.clone();
        let cfg = state.active_config.get();
        let retry = button(
            &z,
            move || t!("cur.package_retry"),
            true,
            move || {
                retry_ui.refresh_cur_source(cfg.clone());
            },
        );
        Some(
            view()
                .p(scaled(&z, 8.0))
                .bg(theme_color(SURFACE_RAISED))
                .border(scaled(&z, 1.0))
                .border_color(theme_color(BORDER_DIM))
                .role(AccessibilityRole::Alert)
                .child(feedback::failure(
                    z,
                    move || {
                        t!(if cached {
                            "browser.cached"
                        } else {
                            "browser.refresh_failed"
                        })
                    },
                    move || error.clone(),
                    Some(retry),
                )),
        )
    })
}

fn package_card(
    ui: &Ui,
    state: CurPageState,
    catalog: Arc<RepoCatalog>,
    summary: RepoSummary,
    compact_row: bool,
) -> View {
    let z = ui.zoom;
    let installed_signal = ui.cur_installed;
    let id = summary.id.clone();
    let id_for_selected = id.clone();
    let id_for_expanded = id.clone();
    let id_for_status = id.clone();
    let id_for_color = id.clone();
    let id_for_label = id.clone();
    let id_for_display = id.strip_prefix(PREFIX).unwrap_or(&id).to_owned();
    let name_for_label = summary.name.clone();
    let name_text = summary.name.clone();
    let kind = summary.kind;
    let latest_for_status = summary.latest_version.clone();
    let latest_for_color = summary.latest_version.clone();
    let latest_for_label = summary.latest_version.clone();
    let desc = summary.summary.clone();
    let has_desc = desc.is_some();
    let tags = summary.tags.clone();
    let has_tags = !tags.is_empty();

    let selected = computed(move || {
        state
            .selection
            .id
            .with(|current| current.as_ref() == Some(&id_for_selected))
    });

    let queue_ui = ui.clone();
    let toggle_ui = ui.clone();
    let queue_key = format!("cur:{id}");
    let check_key = queue_key.clone();
    let batch_id = id.clone();
    let batch_name = summary.name.clone();
    let batch_version = summary.latest_version.clone();
    let id_for_queueable = id.clone();
    let latest_for_queueable = summary.latest_version.clone();
    let can_queue = move || {
        let Some(latest) = latest_for_queueable.as_deref() else {
            return false;
        };
        installed_signal.with(|map| match map.get(&id_for_queueable) {
            None => true,
            Some(installed) => installed.has_update(Some(latest)),
        })
    };
    let batch_slot = when(can_queue, move || {
        let queue_ui = queue_ui.clone();
        let toggle_ui = toggle_ui.clone();
        let check_key = check_key.clone();
        let queue_key = queue_key.clone();
        let batch_id = batch_id.clone();
        let batch_name = batch_name.clone();
        let batch_version = batch_version.clone();
        let catalog = catalog.clone();
        check_cell(
            &z,
            move || t!("batch.queue_toggle"),
            move || {
                if queue_ui.in_batch_queue(&check_key) {
                    nsh_core::Checked::True
                } else {
                    nsh_core::Checked::False
                }
            },
            move |_| {
                let Some(version) = batch_version.clone() else {
                    return;
                };
                toggle_ui.toggle_batch_queue(BatchQueueItem {
                    key: queue_key.clone(),
                    name: batch_name.clone(),
                    version: version.clone(),
                    source_label: "CUR",
                    source: BatchSource::Cur {
                        source: state.active_config.get(),
                        catalog: catalog.clone(),
                        id: batch_id.clone(),
                        version,
                    },
                });
            },
        )
    });

    let card_content = view()
        .flex_col()
        .flex_1()
        .min_w(px(0.0))
        .gap(scaled(&z, 4.0))
        .child(
            view()
                .flex_row()
                .items_center()
                .justify_between()
                .gap(scaled(&z, 6.0))
                .min_w(px(0.0))
                .child(
                    view()
                        .flex_row()
                        .items_center()
                        .flex_1()
                        .min_w(px(0.0))
                        .gap(scaled(&z, 6.0))
                        .child(batch_slot)
                        .child(pix_display(move || name_text.clone(), 12.0, TEXT, &z).truncate())
                        .child(kind_pill(&z, kind)),
                )
                .child(
                    pix_c(
                        move || {
                            installed_signal.with(|map| {
                                status_text(map.get(&id_for_status), latest_for_status.as_deref())
                            })
                        },
                        10.0,
                        theme_color_with(move || {
                            installed_signal.with(|map| {
                                status_color(map.get(&id_for_color), latest_for_color.as_deref())
                            })
                        }),
                        &z,
                    )
                    .flex_shrink_0(),
                ),
        )
        .child(pix(move || id_for_display.clone(), 10.0, TEXT_DIM, &z).truncate())
        .child(when(
            move || !compact_row && has_desc,
            move || {
                let text = desc.clone().unwrap_or_default();
                pix(move || text.clone(), 11.0, TEXT_MUTED, &z)
                    .number_of_lines(2u32)
                    .text_overflow(EllipsizeMode::Tail)
            },
        ))
        .child(when(
            move || !compact_row && has_tags,
            move || tag_strip(&z, tags.clone(), state),
        ));

    let shell = view()
        .flex_row()
        .min_w(px(0.0))
        .border(scaled(&z, 1.0))
        .border_color(theme_color_with(move || {
            if selected.get() { ACCENT } else { BORDER_DIM }
        }))
        .bg(theme_color_with(move || {
            if selected.get() {
                SURFACE_RAISED
            } else {
                SURFACE
            }
        }))
        .cursor(Cursor::Pointer)
        .hover(|style| style.bg(theme_color(SURFACE_RAISED)))
        .focus_visible(focus_ring(&z))
        .role(AccessibilityRole::Button)
        .label(move || {
            let status = installed_signal
                .with(|map| status_text(map.get(&id_for_label), latest_for_label.as_deref()));
            format!("{} · {} · {status}", name_for_label, kind_label(kind))
        })
        .accessibility_state(move || AccessibilityState {
            expanded: Some(state.selection.current().as_ref() == Some(&id_for_expanded)),
            selected: selected.get(),
            ..Default::default()
        })
        .child(
            view()
                .w(scaled(&z, 2.0))
                .flex_shrink_0()
                .bg(theme_color_with(move || {
                    if selected.get() { ACCENT } else { SURFACE }
                })),
        )
        .child(card_content.px(scaled(&z, 8.0)).py(scaled(&z, 7.0)));

    state.selection.row(shell, id)
}

pub(super) fn kind_pill(z: &Signal<u8>, kind: cuprum_core::cur::PackageKind) -> Text {
    pix(move || kind_label(kind), 10.0, TEXT_MUTED, z)
        .px(scaled(z, 4.0))
        .py(scaled(z, 1.0))
        .bg(theme_color(SURFACE_RAISED))
        .border(scaled(z, 1.0))
        .border_color(theme_color(BORDER_DIM))
        .flex_shrink_0()
}

fn tag_strip(z: &Signal<u8>, tags: Vec<String>, state: CurPageState) -> View {
    let mut row = wrap_row(z, 4.0);
    let visible = tags.len().min(3);
    for tag in tags.iter().take(visible) {
        let label = format!("#{tag}");
        let query_value = tag.clone();
        row = row.child(
            pix(move || label.clone(), 10.0, TEXT_MUTED, z)
                .px(scaled(z, 4.0))
                .py(scaled(z, 1.0))
                .bg(theme_color(BG))
                .border(scaled(z, 1.0))
                .border_color(theme_color(BORDER_DIM))
                .cursor(Cursor::Pointer)
                .hover(|s| {
                    s.border_color(theme_color(ACCENT))
                        .text_color(theme_color(TEXT))
                })
                .on_press(move || state.search(&query_value)),
        );
    }
    if tags.len() > visible {
        let rest = format!("+{}", tags.len() - visible);
        row = row.child(pix(move || rest.clone(), 10.0, TEXT_DIM, z));
    }
    row
}

pub(super) fn status_text(installed: Option<&CurInstalled>, latest: Option<&str>) -> String {
    match installed {
        Some(entry) if entry.has_update(latest) => t!(
            "browser.upgrade",
            installed = entry.version,
            version = latest.unwrap_or_default()
        ),
        Some(entry) if !entry.enabled => t!("cur.installed_disabled", version = entry.version),
        Some(entry) => t!("nexus.installed", version = entry.version),
        None => match latest {
            Some(version) => format!("{version} · {}", t!("browser.not_installed")),
            None => t!("cur.package_empty"),
        },
    }
}

pub(super) fn status_color(installed: Option<&CurInstalled>, latest: Option<&str>) -> ColorRole {
    match installed {
        Some(entry) if entry.has_update(latest) || !entry.enabled => WARN,
        Some(_) => ACCENT,
        None => TEXT_MUTED,
    }
}

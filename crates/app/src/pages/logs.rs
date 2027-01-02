//! Developer-mode live BepInEx log viewer backed by Bridge v1.1 (`logs.v1`).

mod highlight;

use std::collections::BTreeSet;

use cuprum_core::bridge::logs::{BridgeLogEntry, BridgeLogLevel, BridgeLogSnapshot};
use cuprum_core::hub::BridgeSnapshot;
use nsh_core::prelude::*;

use self::highlight::{SegmentKind, format_entries_plain, format_timestamp, highlight_message};
use crate::app_state::Ui;
use crate::components::{
    action_menu, action_menu_item, border_w, button, choice_button, pix, pix_c, pixel_icon,
    primary_button, scaled, text_input, wrap_row,
};
use crate::palette::*;
use crate::shell::{icon_masks, nav};

const INITIAL_RENDER_LIMIT: usize = 500;
const RENDER_STEP: usize = 500;

const LEVELS: [BridgeLogLevel; 6] = [
    BridgeLogLevel::Fatal,
    BridgeLogLevel::Error,
    BridgeLogLevel::Warning,
    BridgeLogLevel::Message,
    BridgeLogLevel::Info,
    BridgeLogLevel::Debug,
];

#[derive(Clone, Copy)]
struct LogFilters {
    enabled_levels: Signal<[bool; 6]>,
    source: Signal<Option<String>>,
    query: Signal<String>,
    follow: Signal<bool>,
    render_limit: Signal<usize>,
}

impl LogFilters {
    fn new() -> Self {
        Self {
            enabled_levels: signal([true; 6]),
            source: signal(None),
            query: signal(String::new()),
            follow: signal(true),
            render_limit: signal(INITIAL_RENDER_LIMIT),
        }
    }
}

fn level_index(level: BridgeLogLevel) -> usize {
    match level {
        BridgeLogLevel::Fatal => 0,
        BridgeLogLevel::Error => 1,
        BridgeLogLevel::Warning => 2,
        BridgeLogLevel::Message => 3,
        BridgeLogLevel::Info => 4,
        BridgeLogLevel::Debug => 5,
    }
}

pub fn logs(ui: &Ui) -> impl IntoElement {
    let z = ui.zoom;
    let filters = LogFilters::new();
    let log_scroll = element_ref();

    let logs_sig = ui.bridge_logs;
    effect(move || {
        let _rev = logs_sig.with(|snap| snap.revision);
        if filters.follow.get() {
            log_scroll.scroll_to(point(px(0.0), px(1_000_000.0)), false);
        }
    });

    let header_ui = ui.clone();
    let filter_ui = ui.clone();
    let banner_ui = ui.clone();
    let body_ui = ui.clone();

    view()
        .flex_col()
        .flex_1()
        .w_full()
        .min_w(px(0.0))
        .min_h(px(0.0))
        .p(scaled(&z, 12.0))
        .gap(scaled(&z, 8.0))
        .child(header_bar(&header_ui, filters))
        .child(filter_bar(&filter_ui, filters))
        .child(dynamic(move || status_banners(&banner_ui)))
        .child(
            scroll()
                .element_ref(&log_scroll)
                .flex_1()
                .w_full()
                .min_w(px(0.0))
                .min_h(px(0.0))
                .scrollbar(true)
                .bg(theme_color(SURFACE))
                .border(border_w(&z))
                .border_color(theme_color(BORDER))
                .child(dynamic(move || log_viewport(&body_ui, filters))),
        )
}

fn header_bar(ui: &Ui, filters: LogFilters) -> View {
    let z = ui.zoom;
    let bridge_sig = ui.bridge;
    let logs_sig = ui.bridge_logs;
    let clear_ui = ui.clone();
    let copy_ui = ui.clone();
    let export_ui = ui.clone();

    wrap_row(&z, 8.0)
        .justify_between()
        .pb(scaled(&z, 8.0))
        .border_b(border_w(&z))
        .border_b_color(theme_color(BORDER))
        .child(
            wrap_row(&z, 8.0)
                .child(pix(move || nav::title(nav::LOGS), 16.0, TEXT, &z))
                .child(dynamic(move || {
                    connection_pill(&z, &bridge_sig.get(), &logs_sig.get())
                }))
                .child(dynamic(move || {
                    let snap = logs_sig.get();
                    let enabled = filters.enabled_levels.get();
                    let src = filters.source.get();
                    let q = filters.query.get();
                    let total = snap.entries.len();
                    let matched = filter_entries(&snap.entries, &enabled, src.as_deref(), &q).len();
                    let mut info = wrap_row(&z, 6.0).child(pix(
                        move || t!("logs.count_summary", shown = matched, total = total),
                        11.0,
                        TEXT_MUTED,
                        &z,
                    ));
                    if snap.dropped > 0 {
                        let dropped = snap.dropped;
                        info = info.child(pix(
                            move || t!("logs.dropped", count = dropped),
                            11.0,
                            WARN,
                            &z,
                        ));
                    }
                    info
                })),
        )
        .child(
            wrap_row(&z, 6.0)
                .child(choice_button(
                    &z,
                    move || t!("logs.follow"),
                    move || filters.follow.get(),
                    move || filters.follow.update(|v| *v = !*v),
                ))
                .child(dynamic(move || {
                    let has_entries = logs_sig.with(|s| !s.entries.is_empty());
                    let ui = clear_ui.clone();
                    button(
                        &z,
                        move || t!("logs.clear"),
                        has_entries,
                        move || ui.clear_bridge_logs(),
                    )
                }))
                .child(dynamic(move || {
                    let has_entries = logs_sig.with(|s| !s.entries.is_empty());
                    let ui = copy_ui.clone();
                    button(
                        &z,
                        move || t!("logs.copy"),
                        has_entries,
                        move || {
                            let snap = ui.bridge_logs.get_untracked();
                            let enabled = filters.enabled_levels.get_untracked();
                            let src = filters.source.get_untracked();
                            let q = filters.query.get_untracked();
                            let list = filter_entries(&snap.entries, &enabled, src.as_deref(), &q);
                            ui.copy_bridge_logs(format_entries_plain(&list));
                        },
                    )
                }))
                .child(dynamic(move || {
                    let has_entries = logs_sig.with(|s| !s.entries.is_empty());
                    let ui = export_ui.clone();
                    button(
                        &z,
                        move || t!("logs.export"),
                        has_entries,
                        move || {
                            let snap = ui.bridge_logs.get_untracked();
                            let enabled = filters.enabled_levels.get_untracked();
                            let src = filters.source.get_untracked();
                            let q = filters.query.get_untracked();
                            let list = filter_entries(&snap.entries, &enabled, src.as_deref(), &q);
                            ui.export_bridge_logs(format_entries_plain(&list));
                        },
                    )
                })),
        )
}

fn connection_pill(z: &Signal<u8>, bridge: &BridgeSnapshot, logs: &BridgeLogSnapshot) -> View {
    let (color, label) = if let Some(session) = bridge.status.session.as_ref() {
        if session.supports_logs() {
            let pid = session.pid;
            let extra = match (logs.early_hook, logs.pre_hook_seeded) {
                (true, true) => format!(" · {}", t!("logs.pill_early_seeded")),
                (true, false) => format!(" · {}", t!("logs.pill_early")),
                _ => String::new(),
            };
            (
                ACCENT,
                format!("{}{extra}", t!("logs.pill_connected", pid = pid)),
            )
        } else {
            (WARN, t!("logs.pill_legacy"))
        }
    } else if bridge.game_running {
        (INFO, t!("logs.pill_waiting"))
    } else {
        (TEXT_MUTED, t!("logs.pill_stopped"))
    };

    view()
        .px(scaled(z, 6.0))
        .py(scaled(z, 2.0))
        .bg(theme_color(SURFACE))
        .border(scaled(z, 1.0))
        .border_color(theme_color(color))
        .child(pix(label, 10.0, color, z))
}

fn filter_bar(ui: &Ui, filters: LogFilters) -> View {
    let z = ui.zoom;
    let logs_sig = ui.bridge_logs;
    let query_sig = filters.query;
    let query_clear = filters.query;

    wrap_row(&z, 6.0)
        .justify_between()
        .child(dynamic(move || {
            let counts = logs_sig.with(|snap| count_by_level(&snap.entries));
            let mut row = wrap_row(&z, 4.0);
            for level in LEVELS {
                let idx = level_index(level);
                let count = counts[idx];
                let levels_sig = filters.enabled_levels;
                let color = level_color(level);
                let label = format!("{} ({count})", level.label());
                row = row.child(
                    choice_button(
                        &z,
                        label,
                        move || levels_sig.with(|flags| flags[idx]),
                        move || {
                            levels_sig.update(|flags| {
                                flags[idx] = !flags[idx];
                            });
                        },
                    )
                    .text_color(theme_color_with(move || {
                        if levels_sig.with(|flags| flags[idx]) {
                            color
                        } else {
                            TEXT_DIM
                        }
                    })),
                );
            }
            row
        }))
        .child(
            wrap_row(&z, 6.0)
                .child(dynamic(move || source_dropdown(z, logs_sig, filters)))
                .child(
                    text_input(&z)
                        .w(scaled(&z, 180.0))
                        .value(query_sig)
                        .on_change(move |text: &str| {
                            filters.render_limit.set(INITIAL_RENDER_LIMIT);
                            query_sig.set(text.to_owned());
                        })
                        .placeholder(move || t!("logs.search_placeholder")),
                )
                .child(when(
                    move || !query_clear.with(String::is_empty),
                    move || {
                        button(
                            &z,
                            move || t!("logs.search_clear"),
                            true,
                            move || query_clear.set(String::new()),
                        )
                    },
                )),
        )
}

fn source_dropdown(
    z: Signal<u8>,
    logs_sig: Signal<BridgeLogSnapshot>,
    filters: LogFilters,
) -> impl IntoElement {
    let sources: Vec<String> = logs_sig.with(|snap| {
        snap.entries
            .iter()
            .map(|entry| entry.source.clone())
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect()
    });
    let current = filters.source.get();
    let label = current.unwrap_or_else(|| t!("logs.all_sources"));
    let src_sig = filters.source;
    let mut menu = action_menu(&z, label.clone())
        .trigger(
            view()
                .flex_row()
                .items_center()
                .gap(scaled(&z, 5.0))
                .px(scaled(&z, 8.0))
                .py(scaled(&z, 4.0))
                .bg(theme_color(SURFACE))
                .border(border_w(&z))
                .border_color(theme_color(BORDER))
                .hover(|s| {
                    s.bg(theme_color(INVERSE_BG))
                        .border_color(theme_color(ACCENT))
                })
                .cursor(Cursor::Pointer)
                .child(
                    pix(label, 11.0, TEXT, &z)
                        .max_w(scaled(&z, 130.0))
                        .truncate(),
                )
                .child(pixel_icon(
                    icon_masks::CHEVRON_DOWN,
                    theme_color(TEXT_MUTED),
                    &z,
                )),
        )
        .child(
            action_menu_item(&z)
                .on_select(move || {
                    filters.render_limit.set(INITIAL_RENDER_LIMIT);
                    src_sig.set(None);
                })
                .child(pix(move || t!("logs.all_sources"), 11.0, TEXT, &z)),
        );
    for source in sources {
        let select_val = source.clone();
        menu = menu.child(
            action_menu_item(&z)
                .on_select(move || {
                    filters.render_limit.set(INITIAL_RENDER_LIMIT);
                    src_sig.set(Some(select_val.clone()));
                })
                .child(pix(source, 11.0, TEXT, &z)),
        );
    }
    menu
}

fn status_banners(ui: &Ui) -> View {
    let z = ui.zoom;
    let bridge = ui.bridge.get();
    let logs = ui.bridge_logs.get();
    let install_busy = ui.bridge_install_busy.get();
    let mut banners = view().flex_col().gap(scaled(&z, 6.0));

    if let Some(session) = bridge.status.session.as_ref()
        && !session.supports_logs()
    {
        let update_ui = ui.clone();
        banners = banners.child(
            wrap_row(&z, 8.0)
                .justify_between()
                .p(scaled(&z, 8.0))
                .bg(theme_color(SURFACE))
                .border(border_w(&z))
                .border_color(theme_color(WARN))
                .border_l(scaled(&z, 4.0))
                .border_l_color(theme_color(WARN))
                .child(pix(move || t!("logs.legacy_bridge_hint"), 11.0, WARN, &z))
                .child(primary_button(
                    &z,
                    move || t!("logs.update_bridge"),
                    !install_busy,
                    move || update_ui.start_bridge_install(),
                )),
        );
    } else if !bridge.game_running && !logs.entries.is_empty() {
        banners = banners.child(
            view()
                .px(scaled(&z, 8.0))
                .py(scaled(&z, 5.0))
                .bg(theme_color(SURFACE))
                .border(scaled(&z, 1.0))
                .border_color(theme_color(INFO))
                .border_l(scaled(&z, 3.0))
                .border_l_color(theme_color(INFO))
                .child(pix(move || t!("logs.retained_after_exit"), 11.0, INFO, &z)),
        );
    }

    banners
}

fn log_viewport(ui: &Ui, filters: LogFilters) -> View {
    let z = ui.zoom;
    let snap = ui.bridge_logs.get();
    let bridge = ui.bridge.get();
    let install = ui.bridge_install.get();
    let install_busy = ui.bridge_install_busy.get();

    if snap.entries.is_empty() {
        return empty_guidance(ui, &bridge, install.as_ref(), install_busy);
    }

    let enabled = filters.enabled_levels.get();
    let src = filters.source.get();
    let query = filters.query.get();
    let limit = filters.render_limit.get();
    let matched = filter_entries(&snap.entries, &enabled, src.as_deref(), &query);

    if matched.is_empty() {
        return view().p(scaled(&z, 14.0)).child(pix(
            move || t!("logs.empty_filtered"),
            11.0,
            TEXT_MUTED,
            &z,
        ));
    }

    let hidden = matched.len().saturating_sub(limit);
    let visible = &matched[hidden..];

    let mut list = view()
        .flex_col()
        .w_full()
        .min_w(px(0.0))
        .p(scaled(&z, 6.0))
        .pb(scaled(&z, 14.0))
        .gap(scaled(&z, 2.0));

    if hidden > 0 {
        let more_sig = filters.render_limit;
        let all_sig = filters.render_limit;
        list = list.child(
            wrap_row(&z, 8.0)
                .justify_between()
                .px(scaled(&z, 8.0))
                .py(scaled(&z, 6.0))
                .mb(scaled(&z, 4.0))
                .bg(theme_color(BG))
                .border(scaled(&z, 1.0))
                .border_color(theme_color(BORDER_DIM))
                .child(pix(
                    move || t!("logs.truncated_banner", hidden = hidden),
                    11.0,
                    TEXT_MUTED,
                    &z,
                ))
                .child(
                    wrap_row(&z, 6.0)
                        .child(button(
                            &z,
                            move || t!("logs.load_earlier", step = RENDER_STEP),
                            true,
                            move || more_sig.update(|n| *n = n.saturating_add(RENDER_STEP)),
                        ))
                        .child(button(
                            &z,
                            move || t!("logs.show_all"),
                            true,
                            move || all_sig.set(usize::MAX),
                        )),
                ),
        );
    }

    for entry in visible {
        list = list.child(log_row(&z, entry, &query));
    }
    list
}

fn empty_guidance(
    ui: &Ui,
    bridge: &BridgeSnapshot,
    install: Option<&cuprum_core::hub::BridgeInstallStatus>,
    install_busy: bool,
) -> View {
    let z = ui.zoom;
    let bridge_missing = install.is_some_and(|status| !status.installed);

    let mut box_view = view().flex_col().gap(scaled(&z, 8.0)).p(scaled(&z, 16.0));

    if bridge_missing {
        let install_ui = ui.clone();
        box_view = box_view
            .child(pix(move || t!("logs.bridge_missing_title"), 12.0, WARN, &z))
            .child(pix(
                move || t!("logs.bridge_missing_body"),
                11.0,
                TEXT_MUTED,
                &z,
            ))
            .child(wrap_row(&z, 8.0).child(primary_button(
                &z,
                move || t!("logs.install_bridge"),
                !install_busy,
                move || install_ui.start_bridge_install(),
            )));
    } else if bridge
        .status
        .session
        .as_ref()
        .is_some_and(|s| !s.supports_logs())
    {
        let update_ui = ui.clone();
        box_view = box_view
            .child(pix(move || t!("logs.legacy_bridge_hint"), 12.0, WARN, &z))
            .child(wrap_row(&z, 8.0).child(primary_button(
                &z,
                move || t!("logs.update_bridge"),
                !install_busy,
                move || update_ui.start_bridge_install(),
            )));
    } else if bridge.game_running {
        box_view = box_view.child(pix(
            move || t!("logs.waiting_for_entries"),
            11.0,
            TEXT_MUTED,
            &z,
        ));
    } else {
        let launch_ui = ui.clone();
        box_view = box_view
            .child(pix(move || t!("logs.empty_idle_title"), 12.0, TEXT, &z))
            .child(pix(
                move || t!("logs.empty_idle_body"),
                11.0,
                TEXT_MUTED,
                &z,
            ))
            .child(wrap_row(&z, 8.0).child(primary_button(
                &z,
                move || t!("topbar.launch"),
                true,
                move || launch_ui.launch_game(),
            )));
    }
    box_view
}

fn log_row(z: &Signal<u8>, entry: &BridgeLogEntry, query: &str) -> View {
    let lvl_color = level_color(entry.level);
    let border_role = match entry.level {
        BridgeLogLevel::Fatal | BridgeLogLevel::Error => DANGER,
        BridgeLogLevel::Warning => WARN,
        _ => DIVIDER,
    };
    let ts = format_timestamp(entry.ts_ms);
    let lvl = format!("[{}]", entry.level.label());
    let src = format!("[{}]", entry.source);

    let mut message_col = view().flex_col().flex_1().min_w(px(0.0));
    for raw_line in entry.message.split('\n') {
        let line = raw_line.trim_end_matches('\r');
        let segments = highlight_message(line, query);
        if segments.is_empty() {
            message_col = message_col.child(pix(" ", 11.0, TEXT, z).w_full().min_w(px(0.0)));
        } else if segments.len() == 1 {
            message_col = message_col.child(
                render_segment(z, segments[0].kind, segments[0].text)
                    .w_full()
                    .min_w(px(0.0)),
            );
        } else {
            let mut line_row = view().flex_row().flex_wrap().w_full().min_w(px(0.0));
            for seg in segments {
                line_row = line_row.child(
                    render_segment(z, seg.kind, seg.text)
                        .max_w(percentage(1.0))
                        .min_w(px(0.0)),
                );
            }
            message_col = message_col.child(line_row);
        }
    }

    view()
        .flex_row()
        .w_full()
        .min_w(px(0.0))
        .items_start()
        .gap(scaled(z, 6.0))
        .px(scaled(z, 6.0))
        .py(scaled(z, 2.0))
        .border_l(scaled(z, 3.0))
        .border_l_color(theme_color(border_role))
        .hover(|s| s.bg(theme_color(BG)))
        .child(pix(ts, 10.0, TEXT_DIM, z).flex_shrink_0())
        .child(pix(lvl, 10.0, lvl_color, z).flex_shrink_0())
        .child(
            pix(src, 10.0, LINK, z)
                .flex_shrink_0()
                .max_w(scaled(z, 180.0))
                .truncate(),
        )
        .child(message_col)
}

fn render_segment(z: &Signal<u8>, kind: SegmentKind, text_slice: &str) -> Text {
    match kind {
        SegmentKind::Normal => pix(text_slice.to_owned(), 11.0, TEXT, z),
        SegmentKind::SearchMatch => pix_c(text_slice.to_owned(), 11.0, theme_color(INVERSE_FG), z)
            .bg(theme_color(INVERSE_BG))
            .px(scaled(z, 2.0)),
        SegmentKind::Exception => pix(text_slice.to_owned(), 11.0, DANGER, z),
        SegmentKind::StackFrame => pix(text_slice.to_owned(), 11.0, WARN, z),
        SegmentKind::CodeLocation => pix(text_slice.to_owned(), 11.0, LINK, z),
    }
}

fn level_color(level: BridgeLogLevel) -> ColorRole {
    match level {
        BridgeLogLevel::Fatal | BridgeLogLevel::Error => DANGER,
        BridgeLogLevel::Warning => WARN,
        BridgeLogLevel::Message => ACCENT,
        BridgeLogLevel::Info => INFO,
        BridgeLogLevel::Debug => TEXT_MUTED,
    }
}

fn count_by_level(entries: &[BridgeLogEntry]) -> [usize; 6] {
    let mut counts = [0usize; 6];
    for entry in entries {
        counts[level_index(entry.level)] += 1;
    }
    counts
}

fn filter_entries<'a>(
    entries: &'a [BridgeLogEntry],
    enabled_levels: &[bool; 6],
    source: Option<&str>,
    query: &str,
) -> Vec<&'a BridgeLogEntry> {
    let needle = query.trim().to_lowercase();
    entries
        .iter()
        .filter(|entry| {
            if !enabled_levels[level_index(entry.level)] {
                return false;
            }
            if let Some(src) = source
                && entry.source != src
            {
                return false;
            }
            if !needle.is_empty() {
                let in_source = entry.source.to_lowercase().contains(&needle);
                let in_msg = entry.message.to_lowercase().contains(&needle);
                if !in_source && !in_msg {
                    return false;
                }
            }
            true
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(seq: u64, level: BridgeLogLevel, source: &str, message: &str) -> BridgeLogEntry {
        BridgeLogEntry {
            seq,
            ts_ms: 1_000 * seq,
            level,
            source: source.to_owned(),
            message: message.to_owned(),
        }
    }

    #[test]
    fn filters_by_level_source_and_case_insensitive_query() {
        let entries = vec![
            sample(1, BridgeLogLevel::Info, "BepInEx", "Chainloader ready"),
            sample(
                2,
                BridgeLogLevel::Error,
                "MyMod",
                "NullReferenceException in Awake",
            ),
            sample(
                3,
                BridgeLogLevel::Warning,
                "MyMod",
                "Missing optional config",
            ),
        ];
        let mut levels = [false; 6];
        levels[level_index(BridgeLogLevel::Error)] = true;
        levels[level_index(BridgeLogLevel::Warning)] = true;

        let by_level = filter_entries(&entries, &levels, None, "");
        assert_eq!(by_level.len(), 2);

        let by_query = filter_entries(&entries, &levels, Some("MyMod"), "awake");
        assert_eq!(by_query.len(), 1);
        assert_eq!(by_query[0].seq, 2);
    }
}

//! Shared retail translations: separated unofficial (managed) and official (read-only) sections,
//! overview stats, coverage meters, search, and explicit per-file confirmation.

mod cards;

use cuprum_core::hub::{LanguageInfo, Localization, LocalizationStatus};
use nsh_core::prelude::*;

use crate::{
    app_state::Ui,
    components::{button, pix, primary_button, rise_in, scaled, spinner, text_input, wrap_row},
    palette::*,
};

use cards::{attached_pack_card, confirmation, notice_card, official_section, unofficial_section};

pub fn localization(ui: &Ui) -> impl IntoElement {
    let ui = ui.clone();
    let refresh = ui.clone();
    let z = ui.zoom;
    let query = signal(String::new());
    let official_open = signal(true);

    effect(move || {
        let game = refresh.settings.with(|s| s.game_path.clone());
        untracked(|| {
            if !game.is_empty() {
                refresh.refresh_languages();
            }
        });
    });

    view()
        .flex_col()
        .flex_1()
        .min_w(px(0.0))
        .gap(scaled(&z, 14.0))
        .bind_motion(&rise_in())
        .child(page_header(&ui))
        .child(dynamic(move || content(&ui, query, official_open)))
}

fn page_header(ui: &Ui) -> View {
    let z = ui.zoom;
    let pick_ui = ui.clone();
    let refresh_ui = ui.clone();
    let state = ui.languages;
    let settings = ui.settings;

    view()
        .flex_col()
        .min_w(px(0.0))
        .gap(scaled(&z, 6.0))
        .child(
            wrap_row(&z, 8.0)
                .justify_between()
                .child(
                    pix(move || t!("nav.languages"), 18.0, TEXT, &z)
                        .role(AccessibilityRole::Header)
                        .max_w(percentage(1.0)),
                )
                .child(dynamic(move || {
                    let has_game = settings.with(|s| !s.game_path.trim().is_empty());
                    let busy = state.scanning.get() || pick_ui.profiles.is_busy();
                    let in_plan = state.plan.with(Option::is_some);
                    let can_import = has_game && !busy && !in_plan && pick_ui.can_import_local();
                    let can_refresh = has_game && !busy && !in_plan;
                    let pick = pick_ui.clone();
                    let refresh = refresh_ui.clone();
                    wrap_row(&z, 6.0)
                        .child(primary_button(
                            &z,
                            move || t!("lang.import"),
                            can_import,
                            move || pick.pick_language(None),
                        ))
                        .child(
                            button(
                                &z,
                                move || {
                                    if busy {
                                        t!("lang.working")
                                    } else {
                                        t!("common.refresh")
                                    }
                                },
                                can_refresh,
                                move || refresh.refresh_languages(),
                            )
                            .accessibility_state(AccessibilityState {
                                busy,
                                disabled: !can_refresh,
                                ..AccessibilityState::default()
                            }),
                        )
                })),
        )
        .child(pix(move || t!("lang.scope"), 11.0, TEXT_MUTED, &z))
}

fn content(ui: &Ui, query: Signal<String>, official_open: Signal<bool>) -> View {
    let state = ui.languages;
    let z = ui.zoom;

    if ui.settings.with(|s| s.game_path.trim().is_empty()) {
        return notice_card(&z, WARN, move || t!("profiles.error_no_game"));
    }

    if let Some(plan) = state.plan.get() {
        return confirmation(ui, plan);
    }

    let scanning = state.scanning.get();
    let busy = ui.profiles.is_busy();
    let all_rows = state.rows.get();
    let enabled = ui.can_import_local() && !scanning && !busy;

    let mut body = view().flex_col().min_w(px(0.0)).gap(scaled(&z, 12.0));

    let error = state.error.get();
    if !error.is_empty() {
        body = body
            .child(notice_card(&z, DANGER, move || error.clone()).role(AccessibilityRole::Alert));
    }

    if let Some(pack) = state.pack.get() {
        body = body.child(attached_pack_card(ui, pack, enabled));
    }

    if (scanning || busy) && all_rows.is_empty() {
        return body.child(
            view()
                .flex_row()
                .items_center()
                .gap(scaled(&z, 8.0))
                .p(scaled(&z, 12.0))
                .bg(theme_color(SURFACE))
                .border(scaled(&z, 1.0))
                .border_color(theme_color(BORDER_DIM))
                .child(spinner(&z).label(move || t!("lang.working")))
                .child(pix(move || t!("lang.working"), 12.0, TEXT_MUTED, &z)),
        );
    }

    let (all_unofficial, all_official) = partition_rows(all_rows);
    let baseline = baseline_version(&all_official, &all_unofficial);
    body = body.child(overview_strip(
        &z,
        all_unofficial.len(),
        all_official.len(),
        baseline,
    ));

    if !all_unofficial.is_empty() || !all_official.is_empty() {
        body = body.child(search_bar(&z, query));
    }

    let q = query.get().trim().to_lowercase();
    let has_query = !q.is_empty();
    let unofficial: Vec<Localization> = all_unofficial
        .into_iter()
        .filter(|row| matches_query(row, &q))
        .collect();
    let official: Vec<Localization> = all_official
        .into_iter()
        .filter(|row| matches_query(row, &q))
        .collect();

    if has_query && unofficial.is_empty() && official.is_empty() {
        return body.child(
            view()
                .flex_col()
                .items_start()
                .gap(scaled(&z, 8.0))
                .p(scaled(&z, 12.0))
                .bg(theme_color(SURFACE))
                .border(scaled(&z, 1.0))
                .border_color(theme_color(BORDER_DIM))
                .child(pix(move || t!("lang.no_matches"), 12.0, TEXT_MUTED, &z))
                .child(button(
                    &z,
                    move || t!("browser.clear_search"),
                    true,
                    move || query.set(String::new()),
                )),
        );
    }

    if !has_query || !unofficial.is_empty() {
        body = body.child(unofficial_section(ui, unofficial, enabled, has_query));
    }

    if !has_query || !official.is_empty() {
        body = body.child(official_section(&z, official, official_open, has_query));
    }

    body
}

fn overview_strip(
    z: &Signal<u8>,
    unofficial_count: usize,
    official_count: usize,
    baseline: String,
) -> View {
    view()
        .flex_row()
        .flex_wrap()
        .gap(scaled(z, 8.0))
        .child(stat_card(
            z,
            "lang.stat_unofficial",
            unofficial_count.to_string(),
            if unofficial_count > 0 {
                ACCENT
            } else {
                TEXT_MUTED
            },
            true,
        ))
        .child(stat_card(
            z,
            "lang.stat_official",
            official_count.to_string(),
            TEXT,
            false,
        ))
        .child(stat_card(
            z,
            "lang.stat_baseline",
            baseline,
            TEXT_MUTED,
            false,
        ))
}

fn stat_card(
    z: &Signal<u8>,
    label_key: &'static str,
    value: String,
    value_color: ColorRole,
    accent_edge: bool,
) -> View {
    view()
        .flex_col()
        .flex_1()
        .basis(scaled(z, 132.0))
        .min_w(px(0.0))
        .max_w(percentage(1.0))
        .bg(theme_color(SURFACE))
        .border(scaled(z, 1.0))
        .border_color(theme_color(BORDER_DIM))
        .border_t(scaled(z, if accent_edge { 2.0 } else { 1.0 }))
        .border_t_color(theme_color(if accent_edge { ACCENT } else { BORDER_DIM }))
        .px(scaled(z, 10.0))
        .py(scaled(z, 8.0))
        .gap(scaled(z, 2.0))
        .child(pix(move || t!(label_key), 10.0, TEXT_MUTED, z))
        .child(pix(move || value.clone(), 15.0, value_color, z))
}

fn search_bar(z: &Signal<u8>, query: Signal<String>) -> View {
    let z = *z;
    view()
        .flex_row()
        .items_center()
        .gap(scaled(&z, 6.0))
        .child(
            text_input(&z)
                .flex_1()
                .min_w(px(0.0))
                .value(query)
                .placeholder(move || t!("lang.search_placeholder"))
                .label(move || t!("lang.search_placeholder"))
                .on_change(move |value: &str| query.set(value.to_owned())),
        )
        .child(when(
            move || query.with(|q| !q.is_empty()),
            move || {
                button(&z, "×", true, move || query.set(String::new()))
                    .label(move || t!("browser.clear_search"))
            },
        ))
}

pub(super) fn is_baseline_file(file: &str) -> bool {
    file.eq_ignore_ascii_case("en.json")
}

fn partition_rows(rows: Vec<Localization>) -> (Vec<Localization>, Vec<Localization>) {
    let mut unofficial = Vec::new();
    let mut official = Vec::new();
    for row in rows {
        if row.status == LocalizationStatus::External {
            official.push(row);
        } else {
            unofficial.push(row);
        }
    }
    unofficial.sort_by(|a, b| {
        let rank = |status: &LocalizationStatus| match status {
            LocalizationStatus::Managed => 0u8,
            LocalizationStatus::Changed => 1u8,
            LocalizationStatus::Missing => 2u8,
            LocalizationStatus::External => 3u8,
        };
        rank(&a.status)
            .cmp(&rank(&b.status))
            .then_with(|| sort_label(a).cmp(&sort_label(b)))
            .then_with(|| a.file.cmp(&b.file))
    });
    official.sort_by(|a, b| {
        (!is_baseline_file(&a.file))
            .cmp(&(!is_baseline_file(&b.file)))
            .then_with(|| sort_label(a).cmp(&sort_label(b)))
            .then_with(|| a.file.cmp(&b.file))
    });
    (unofficial, official)
}

fn sort_label(row: &Localization) -> String {
    match &row.language {
        Ok(info) => display_name(&info.name).to_lowercase(),
        Err(_) => row.file.to_lowercase(),
    }
}

fn baseline_version(official: &[Localization], unofficial: &[Localization]) -> String {
    for row in official {
        if is_baseline_file(&row.file)
            && let Ok(info) = &row.language
            && !info.version.is_empty()
        {
            return info.version.clone();
        }
    }
    for row in unofficial.iter().chain(official.iter()) {
        if let Ok(info) = &row.language
            && !info.baseline.is_empty()
        {
            return info.baseline.clone();
        }
    }
    "—".into()
}

fn matches_query(row: &Localization, query: &str) -> bool {
    if query.is_empty() {
        return true;
    }
    row.file.to_lowercase().contains(query)
        || row
            .language
            .as_ref()
            .ok()
            .is_some_and(|info| display_name(&info.name).to_lowercase().contains(query))
}

pub(super) fn coverage_stats(info: &LanguageInfo) -> (f32, u32) {
    if info.total == 0 {
        return (0.0, 0);
    }
    let fraction = (info.translated as f32 / info.total as f32).clamp(0.0, 1.0);
    let percent = ((info.translated * 100) / info.total).min(100) as u32;
    (fraction, percent)
}

pub(super) fn display_name(name: &str) -> String {
    let mut text = String::with_capacity(name.len());
    for part in name.split_inclusive('>') {
        // Only drop known game styles. Angle brackets also delimit placeholders like <1>.
        if let Some((prefix, tag)) = part.strip_suffix('>').and_then(|s| s.rsplit_once('<')) {
            let tag = tag.to_ascii_lowercase();
            if matches!(
                tag.as_str(),
                "b" | "/b" | "i" | "/i" | "u" | "/u" | "s" | "/s" | "/color" | "/size"
            ) || tag.starts_with("color=")
                || tag.starts_with("size=")
            {
                text.push_str(prefix);
                continue;
            }
        }
        text.push_str(part);
    }
    if text.trim().is_empty() {
        "—".into()
    } else {
        text
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_info(
        name: &str,
        version: &str,
        baseline: &str,
        translated: usize,
        total: usize,
    ) -> LanguageInfo {
        LanguageInfo {
            name: name.into(),
            version: version.into(),
            baseline: baseline.into(),
            translated,
            total,
            placeholder_changes: 0,
        }
    }

    #[test]
    fn translation_name_keeps_text_and_version_outside_styles() {
        assert_eq!(
            display_name("<color=green>准基中文</color>v2.1.1"),
            "准基中文v2.1.1"
        );
        assert_eq!(
            display_name("<SIZE=110%><b>繁體</b></SIZE> <color=#abcdef>中文</color>"),
            "繁體 中文"
        );
        assert_eq!(display_name("<i> </i>"), "—");
    }

    #[test]
    fn translation_name_preserves_literals_and_placeholders() {
        for name in [
            "English",
            "A < B > C",
            "<社区版> <> <1>",
            "中文 <color=green",
        ] {
            assert_eq!(display_name(name), name);
        }
    }

    #[test]
    fn coverage_floor_never_rounds_incomplete_to_100() {
        assert_eq!(
            coverage_stats(&sample_info("CN", "1.0.2", "1.0.2", 2410, 2411)).1,
            99
        );
        assert_eq!(
            coverage_stats(&sample_info("CN", "1.0.2", "1.0.2", 2411, 2411)).1,
            100
        );
        assert_eq!(
            coverage_stats(&sample_info("CN", "1.0.2", "1.0.2", 0, 0)),
            (0.0, 0)
        );
    }

    #[test]
    fn detects_baseline_file_case_insensitively() {
        assert!(is_baseline_file("EN.json"));
        assert!(is_baseline_file("en.json"));
        assert!(!is_baseline_file("zh-CN.json"));
    }
}

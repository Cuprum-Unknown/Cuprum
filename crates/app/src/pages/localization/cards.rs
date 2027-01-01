//! Section lists, translation cards, coverage meters, attached pack banner and confirmation card.

use std::sync::Arc;

use cuprum_core::hub::{
    CupkgPlan, LanguageInfo, Localization, LocalizationPlan, LocalizationStatus,
};
use nsh_core::prelude::*;

use crate::{
    app_state::Ui,
    components::{
        button, danger_button, focus_ring, meter, pix, pix_c, primary_button, scaled, wrap_row,
    },
    palette::*,
};

use super::{coverage_stats, display_name, is_baseline_file};

pub(super) fn attached_pack_card(ui: &Ui, pack: Arc<CupkgPlan>, enabled: bool) -> View {
    let z = ui.zoom;
    let state = ui.languages;
    let mut items_box = view().flex_col().gap(scaled(&z, 6.0));
    for (index, item) in pack.translations().iter().enumerate() {
        let pick = ui.clone();
        let shown = pack.clone();
        let file = item.file.clone();
        let short_hash = item.sha256[..12.min(item.sha256.len())].to_owned();
        items_box = items_box.child(
            wrap_row(&z, 8.0)
                .justify_between()
                .p(scaled(&z, 8.0))
                .bg(theme_color(SURFACE))
                .border(scaled(&z, 1.0))
                .border_color(theme_color(BORDER_DIM))
                .child(
                    wrap_row(&z, 6.0)
                        .child(pix(move || file.clone(), 12.0, TEXT, &z))
                        .child(pix(move || short_hash.clone(), 10.0, TEXT_DIM, &z)),
                )
                .child(primary_button(
                    &z,
                    move || t!("lang.preview"),
                    enabled,
                    move || {
                        let pack = shown.clone();
                        pick.prepare_language(move |hub| hub.plan_cupkg_localization(&pack, index));
                    },
                )),
        );
    }

    view()
        .flex_row()
        .bg(theme_color(SURFACE_RAISED))
        .border(scaled(&z, 1.0))
        .border_color(theme_color(BORDER_DIM))
        .child(
            view()
                .w(scaled(&z, 3.0))
                .flex_shrink_0()
                .bg(theme_color(WARN)),
        )
        .child(
            view()
                .flex_col()
                .flex_1()
                .min_w(px(0.0))
                .gap(scaled(&z, 8.0))
                .p(scaled(&z, 10.0))
                .child(
                    wrap_row(&z, 8.0)
                        .justify_between()
                        .child(
                            pix(move || t!("lang.attached"), 12.0, WARN, &z).max_w(percentage(1.0)),
                        )
                        .child(button(
                            &z,
                            move || t!("lang.skip"),
                            true,
                            move || state.pack.set(None),
                        )),
                )
                .child(items_box),
        )
}

pub(super) fn unofficial_section(
    ui: &Ui,
    rows: Vec<Localization>,
    enabled: bool,
    filtered: bool,
) -> View {
    let z = ui.zoom;
    let count = rows.len();
    let pick_ui = ui.clone();

    let section = view()
        .flex_col()
        .min_w(px(0.0))
        .gap(scaled(&z, 8.0))
        .child(section_header(
            &z,
            "lang.section_unofficial",
            "lang.section_unofficial_note",
            count,
            true,
            None,
        ));

    if rows.is_empty() && !filtered {
        return section.child(
            view()
                .flex_col()
                .items_start()
                .gap(scaled(&z, 8.0))
                .p(scaled(&z, 12.0))
                .bg(theme_color(SURFACE))
                .border(scaled(&z, 1.0))
                .border_color(theme_color(BORDER_DIM))
                .child(pix(
                    move || t!("lang.empty_unofficial"),
                    12.0,
                    TEXT_MUTED,
                    &z,
                ))
                .child(button(
                    &z,
                    move || t!("lang.import"),
                    enabled,
                    move || pick_ui.pick_language(None),
                )),
        );
    }

    let mut list = view().flex_col().min_w(px(0.0)).gap(scaled(&z, 8.0));
    for row in rows {
        list = list.child(unofficial_card(ui, row, enabled));
    }
    section.child(list)
}

pub(super) fn official_section(
    z: &Signal<u8>,
    rows: Vec<Localization>,
    open: Signal<bool>,
    filtered: bool,
) -> View {
    let z = *z;
    let count = rows.len();
    let expanded = filtered || open.get();

    let toggle = (!filtered).then(|| {
        button(
            &z,
            move || {
                if open.get() {
                    t!("lang.hide_section")
                } else {
                    t!("lang.show_section")
                }
            },
            true,
            move || open.update(|v| *v = !*v),
        )
        .accessibility_state(move || AccessibilityState {
            expanded: Some(open.get()),
            ..AccessibilityState::default()
        })
    });

    let section = view()
        .flex_col()
        .min_w(px(0.0))
        .gap(scaled(&z, 8.0))
        .child(section_header(
            &z,
            "lang.section_official",
            "lang.section_official_note",
            count,
            false,
            toggle,
        ));

    if !expanded {
        return section;
    }

    if rows.is_empty() {
        return section.child(
            view()
                .p(scaled(&z, 12.0))
                .bg(theme_color(SURFACE))
                .border(scaled(&z, 1.0))
                .border_color(theme_color(BORDER_DIM))
                .child(pix(move || t!("lang.empty_official"), 12.0, TEXT_MUTED, &z)),
        );
    }

    let mut list = view().flex_col().min_w(px(0.0)).gap(scaled(&z, 6.0));
    for row in rows {
        list = list.child(official_card(&z, row));
    }
    section.child(list)
}

fn section_header(
    z: &Signal<u8>,
    title_key: &'static str,
    note_key: &'static str,
    count: usize,
    accent: bool,
    trailing: Option<Text>,
) -> View {
    let mut top = wrap_row(z, 6.0).justify_between().child(
        wrap_row(z, 6.0)
            .child(
                view()
                    .w(scaled(z, 3.0))
                    .h(scaled(z, 12.0))
                    .flex_shrink_0()
                    .bg(theme_color(if accent { ACCENT } else { BORDER })),
            )
            .child(pix(move || t!(title_key), 13.0, TEXT, z).role(AccessibilityRole::Header))
            .child(count_badge(z, count, accent)),
    );
    if let Some(action) = trailing {
        top = top.child(action);
    }
    view()
        .flex_col()
        .min_w(px(0.0))
        .gap(scaled(z, 3.0))
        .child(top)
        .child(pix(move || t!(note_key), 11.0, TEXT_MUTED, z))
}

fn count_badge(z: &Signal<u8>, count: usize, accent: bool) -> Text {
    let label = count.to_string();
    pix(
        move || label.clone(),
        10.0,
        if accent && count > 0 {
            ACCENT
        } else {
            TEXT_MUTED
        },
        z,
    )
    .px(scaled(z, 5.0))
    .py(scaled(z, 1.0))
    .bg(theme_color(if accent && count > 0 {
        SURFACE_RAISED
    } else {
        SURFACE
    }))
    .border(scaled(z, 1.0))
    .border_color(theme_color(if accent && count > 0 {
        ACCENT
    } else {
        BORDER_DIM
    }))
}

fn status_badge(z: &Signal<u8>, label_key: &'static str, fg: ColorRole, bg: ColorRole) -> Text {
    pix(move || t!(label_key), 10.0, fg, z)
        .px(scaled(z, 5.0))
        .py(scaled(z, 1.0))
        .bg(theme_color(bg))
        .border(scaled(z, 1.0))
        .border_color(theme_color(BORDER_DIM))
        .flex_shrink_0()
}

fn unofficial_card(ui: &Ui, row: Localization, enabled: bool) -> View {
    let z = ui.zoom;
    let (status_key, bar_color, badge_fg, badge_bg) = match row.status {
        LocalizationStatus::Managed => ("lang.managed", SUCCESS, SUCCESS, SURFACE_RAISED),
        LocalizationStatus::Changed => ("lang.changed", WARN, WARN, SURFACE_RAISED),
        LocalizationStatus::Missing => ("lang.missing", WARN, WARN, SURFACE_RAISED),
        LocalizationStatus::External => ("lang.external", BORDER, TEXT_MUTED, SURFACE_RAISED),
    };

    let title = match &row.language {
        Ok(info) => display_name(&info.name),
        Err(_) => row.file.clone(),
    };
    let file_label = match (&row.cur_source, &row.cur_version) {
        (Some(src), Some(ver)) => format!("{} · {src} @ {ver}", row.file),
        (Some(src), None) => format!("{} · {src}", row.file),
        _ => row.file.clone(),
    };
    let remote_cur_source = row
        .cur_source
        .as_deref()
        .filter(|src| !cuprum_core::cur::is_local_id(src))
        .map(str::to_owned);
    let checking_this = remote_cur_source.as_deref().is_some_and(|src| {
        ui.languages
            .checking_cur
            .with(|active| active.as_deref() == Some(src))
    });
    let any_checking = ui.languages.checking_cur.with(Option::is_some);
    let action_enabled = enabled && !any_checking;

    let mut top = wrap_row(&z, 8.0).justify_between().child(
        wrap_row(&z, 6.0)
            .child(pix(move || title.clone(), 13.0, TEXT, &z).max_w(percentage(1.0)))
            .child(status_badge(&z, status_key, badge_fg, badge_bg)),
    );

    if row.status == LocalizationStatus::Managed {
        let remove = ui.clone();
        let update = ui.clone();
        let old = row.clone();
        let target = row.clone();
        let update_btn = if let Some(cur_source) = remote_cur_source {
            let cur_version = row.cur_version.clone();
            button(
                &z,
                move || {
                    if checking_this {
                        t!("lang.checking_update")
                    } else {
                        t!("common.update")
                    }
                },
                action_enabled,
                move || update.check_cur_localization_update(cur_source.clone(), cur_version.clone()),
            )
        } else {
            button(
                &z,
                move || t!("common.update"),
                action_enabled,
                move || update.pick_language(Some(old.clone())),
            )
        };
        top = top.child(
            wrap_row(&z, 6.0)
                .child(update_btn)
                .child(
                    danger_button(
                        &z,
                        move || t!("lang.remove"),
                        action_enabled,
                        move || {
                            let target = target.clone();
                            remove
                                .prepare_language(move |hub| hub.plan_remove_localization(&target));
                        },
                    )
                    .focus_visible(focus_ring(&z)),
                ),
        );
    }

    let mut body = view()
        .flex_col()
        .flex_1()
        .min_w(px(0.0))
        .gap(scaled(&z, 6.0))
        .p(scaled(&z, 10.0))
        .child(top)
        .child(pix(move || file_label.clone(), 10.0, TEXT_DIM, &z).truncate());

    match &row.language {
        Ok(info) => body = body.child(language_metrics(&z, info)),
        Err(error) => {
            let err = error.clone();
            body = body.child(pix(move || err.clone(), 11.0, WARN, &z));
        }
    }

    view()
        .flex_row()
        .min_w(px(0.0))
        .bg(theme_color(SURFACE))
        .border(scaled(&z, 1.0))
        .border_color(theme_color(BORDER_DIM))
        .child(
            view()
                .w(scaled(&z, 3.0))
                .flex_shrink_0()
                .bg(theme_color(bar_color)),
        )
        .child(body)
}

fn official_card(z: &Signal<u8>, row: Localization) -> View {
    let is_en = is_baseline_file(&row.file);
    let title = match &row.language {
        Ok(info) => display_name(&info.name),
        Err(_) => row.file.clone(),
    };
    let file_label = row.file.clone();

    let mut body = view()
        .flex_col()
        .flex_1()
        .min_w(px(0.0))
        .gap(scaled(z, 5.0))
        .px(scaled(z, 10.0))
        .py(scaled(z, 8.0))
        .child(
            wrap_row(z, 6.0)
                .justify_between()
                .child(
                    wrap_row(z, 6.0)
                        .child(pix(move || title.clone(), 12.0, TEXT, z).max_w(percentage(1.0)))
                        .child(pix(move || file_label.clone(), 10.0, TEXT_DIM, z)),
                )
                .child(if is_en {
                    status_badge(z, "lang.baseline_tag", INFO, SURFACE_RAISED)
                } else {
                    status_badge(z, "lang.readonly_tag", TEXT_MUTED, SURFACE_RAISED)
                }),
        );

    match &row.language {
        Ok(info) => body = body.child(language_metrics(z, info)),
        Err(error) => {
            let err = error.clone();
            body = body.child(pix(move || err.clone(), 11.0, WARN, z));
        }
    }

    view()
        .flex_row()
        .min_w(px(0.0))
        .bg(theme_color(SURFACE))
        .border(scaled(z, 1.0))
        .border_color(theme_color(BORDER_DIM))
        .child(
            view()
                .w(scaled(z, 2.0))
                .flex_shrink_0()
                .bg(theme_color(if is_en { ACCENT } else { BORDER })),
        )
        .child(body)
}

fn language_metrics(z: &Signal<u8>, info: &LanguageInfo) -> View {
    let compat_key = if info.version.is_empty() || info.baseline.is_empty() {
        "lang.unknown"
    } else if info.version == info.baseline {
        "lang.matches"
    } else {
        "lang.differs"
    };
    let compat_color = if compat_key == "lang.matches" {
        ACCENT
    } else {
        WARN
    };
    let version = if info.version.is_empty() {
        "—".to_owned()
    } else {
        info.version.clone()
    };
    let baseline = if info.baseline.is_empty() {
        "—".to_owned()
    } else {
        info.baseline.clone()
    };

    let mut block = view().flex_col().min_w(px(0.0)).gap(scaled(z, 5.0)).child(
        wrap_row(z, 8.0)
            .child(pix(
                move || t!("lang.version_pair", version = version, baseline = baseline),
                11.0,
                TEXT_MUTED,
                z,
            ))
            .child(pix(move || t!(compat_key), 11.0, compat_color, z)),
    );

    if info.total > 0 {
        let (fraction, percent) = coverage_stats(info);
        let present = info.translated;
        let total = info.total;
        let tokens = info.placeholder_changes;
        let complete = present >= total && tokens == 0;
        let bar_color = if complete { ACCENT } else { WARN };

        let mut row = wrap_row(z, 8.0)
            .child(
                view()
                    .w(scaled(z, 96.0))
                    .flex_shrink_0()
                    .child(meter(z, fraction, bar_color)),
            )
            .child(pix_c(
                move || {
                    t!(
                        "lang.coverage_pct",
                        percent = percent,
                        present = present,
                        total = total
                    )
                },
                11.0,
                theme_color(if complete { TEXT_MUTED } else { WARN }),
                z,
            ));
        if tokens > 0 {
            row = row.child(pix(
                move || t!("lang.placeholders_diff", tokens = tokens),
                11.0,
                WARN,
                z,
            ));
        }
        block = block.child(row);
    }

    block
}

pub(super) fn confirmation(ui: &Ui, plan: Arc<LocalizationPlan>) -> View {
    let z = ui.zoom;
    let state = ui.languages;
    let removing = plan.language().is_none();
    let replacing = plan.replacing();
    let (title_key, edge_color) = if removing {
        ("lang.remove_confirm", DANGER)
    } else if replacing {
        ("lang.update_confirm", WARN)
    } else {
        ("lang.install", ACCENT)
    };
    let target_path = plan.path().display().to_string();

    let mut content = view()
        .flex_col()
        .min_w(px(0.0))
        .gap(scaled(&z, 10.0))
        .p(scaled(&z, 12.0))
        .child(
            view()
                .flex_col()
                .gap(scaled(&z, 3.0))
                .p(scaled(&z, 8.0))
                .bg(theme_color(BG))
                .border(scaled(&z, 1.0))
                .border_color(theme_color(BORDER_DIM))
                .child(pix(move || t!("lang.target_path"), 10.0, TEXT_MUTED, &z))
                .child(pix(move || target_path.clone(), 11.0, TEXT, &z)),
        );

    if let Some(info) = plan.language() {
        let name = display_name(&info.name);
        content = content.child(
            view()
                .flex_col()
                .gap(scaled(&z, 6.0))
                .p(scaled(&z, 10.0))
                .bg(theme_color(SURFACE_RAISED))
                .border(scaled(&z, 1.0))
                .border_color(theme_color(BORDER_DIM))
                .child(pix(move || name.clone(), 14.0, TEXT, &z))
                .child(language_metrics(&z, info)),
        );
    } else {
        content = content.child(notice_card(&z, WARN, move || t!("lang.leave")));
    }

    let confirm_ui = ui.clone();
    let apply = move || confirm_ui.confirm_language(plan.clone());
    let enabled = ui.can_import_local();
    let confirm_btn = if removing || replacing {
        danger_button(&z, move || t!(title_key), enabled, apply).focus_visible(focus_ring(&z))
    } else {
        primary_button(&z, move || t!(title_key), enabled, apply)
    };

    content = content.child(
        wrap_row(&z, 8.0)
            .justify_between()
            .pt(scaled(&z, 4.0))
            .child(button(
                &z,
                move || t!("common.cancel"),
                true,
                move || state.plan.set(None),
            ))
            .child(confirm_btn),
    );

    view()
        .flex_col()
        .min_w(px(0.0))
        .bg(theme_color(SURFACE))
        .border(scaled(&z, 1.0))
        .border_color(theme_color(BORDER))
        .child(
            view()
                .flex_row()
                .items_center()
                .gap(scaled(&z, 6.0))
                .px(scaled(&z, 10.0))
                .py(scaled(&z, 7.0))
                .bg(theme_color(SURFACE_RAISED))
                .border_b(scaled(&z, 1.0))
                .border_b_color(theme_color(BORDER_DIM))
                .child(
                    view()
                        .w(scaled(&z, 3.0))
                        .h(scaled(&z, 12.0))
                        .flex_shrink_0()
                        .bg(theme_color(edge_color)),
                )
                .child(pix(move || t!(title_key), 13.0, TEXT, &z).role(AccessibilityRole::Header)),
        )
        .child(content)
}

pub(super) fn notice_card(
    z: &Signal<u8>,
    color: ColorRole,
    message: impl Fn() -> String + 'static,
) -> View {
    view()
        .flex_row()
        .min_w(px(0.0))
        .bg(theme_color(SURFACE_RAISED))
        .border(scaled(z, 1.0))
        .border_color(theme_color(BORDER_DIM))
        .child(
            view()
                .w(scaled(z, 3.0))
                .flex_shrink_0()
                .bg(theme_color(color)),
        )
        .child(
            view()
                .flex_1()
                .min_w(px(0.0))
                .p(scaled(z, 10.0))
                .child(pix(message, 12.0, color, z)),
        )
}

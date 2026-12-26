//! Shared retail translations, with an explicit per-file confirmation.
use crate::{
    app_state::Ui,
    components::{button, danger_button, focus_ring, panel, pix, rise_in, scaled, wrap_row},
    palette::*,
};
use cuprum_core::hub::{LanguageInfo, Localization, LocalizationPlan, LocalizationStatus};
use nsh_core::prelude::*;
use std::sync::Arc;

pub fn localization(ui: &Ui) -> impl IntoElement {
    let ui = ui.clone();
    let refresh = ui.clone();
    let z = ui.zoom;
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
        .bind_motion(&rise_in())
        .child(panel(
            &z,
            move || t!("nav.languages"),
            dynamic(move || content(&ui)),
        ))
}

fn actions(z: &Signal<u8>) -> View {
    wrap_row(z, 8.0)
}

fn content(ui: &Ui) -> View {
    let state = ui.languages;
    let z = ui.zoom;
    let mut body = view().flex_col().gap(scaled(&z, 10.0)).child(pix(
        move || t!("lang.scope"),
        12.0,
        TEXT_MUTED,
        &z,
    ));
    if ui.settings.with(|s| s.game_path.trim().is_empty()) {
        return body.child(pix(move || t!("profiles.error_no_game"), 12.0, WARN, &z));
    }
    if state.scanning.get() || ui.profiles.is_busy() {
        return body.child(pix(move || t!("lang.working"), 12.0, TEXT_MUTED, &z));
    }
    if let Some(plan) = state.plan.get() {
        return body.child(confirmation(ui, plan));
    }
    let pick = ui.clone();
    let refresh = ui.clone();
    let enabled = ui.can_import_local();
    body = body.child(
        actions(&z)
            .child(button(
                &z,
                move || t!("lang.import"),
                enabled,
                move || pick.pick_language(None),
            ))
            .child(button(
                &z,
                move || t!("common.refresh"),
                true,
                move || refresh.refresh_languages(),
            )),
    );
    let error = state.error.get();
    if !error.is_empty() {
        body = body.child(pix(error, 12.0, DANGER, &z).role(AccessibilityRole::Alert));
    }
    if let Some(pack) = state.pack.get() {
        body = body.child(pix(move || t!("lang.attached"), 12.0, WARN, &z));
        for (index, item) in pack.translations().iter().enumerate() {
            let pick = ui.clone();
            let shown = pack.clone();
            body = body.child(
                actions(&z)
                    .child(
                        pix(
                            format!("{} · {}", item.file, &item.sha256[..12]),
                            12.0,
                            TEXT,
                            &z,
                        )
                        .max_w(percentage(1.0)),
                    )
                    .child(button(
                        &z,
                        move || t!("lang.preview"),
                        enabled,
                        move || {
                            let pack = shown.clone();
                            pick.prepare_language(move |hub| {
                                hub.plan_cupkg_localization(&pack, index)
                            });
                        },
                    )),
            );
        }
        body = body.child(actions(&z).child(button(
            &z,
            move || t!("lang.skip"),
            true,
            move || state.pack.set(None),
        )));
    }
    for row in state.rows.get() {
        body = body.child(language_row(ui, row, enabled));
    }
    body
}

fn display_name(name: &str) -> String {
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

fn details(info: &LanguageInfo, z: &Signal<u8>) -> View {
    let status = if info.version.is_empty() || info.baseline.is_empty() {
        "lang.unknown"
    } else if info.version == info.baseline {
        "lang.matches"
    } else {
        "lang.differs"
    };
    let version = if info.version.is_empty() {
        "—"
    } else {
        &info.version
    };
    let reference = if info.baseline.is_empty() {
        "—"
    } else {
        &info.baseline
    };
    let mut body = view().flex_col().gap(scaled(z, 4.0)).child(pix(
        format!(
            "{} · {} · EN {} · {}",
            display_name(&info.name),
            version,
            reference,
            t!(status)
        ),
        13.0,
        if status == "lang.matches" { TEXT } else { WARN },
        z,
    ));
    if info.total > 0 {
        let coverage = t!(
            "lang.coverage",
            present = info.translated,
            total = info.total,
            tokens = info.placeholder_changes
        );
        body = body.child(pix(
            coverage,
            12.0,
            if info.translated < info.total || info.placeholder_changes > 0 {
                WARN
            } else {
                TEXT_MUTED
            },
            z,
        ));
    }
    body
}

fn language_row(ui: &Ui, row: Localization, enabled: bool) -> View {
    let z = ui.zoom;
    let (key, color) = match row.status {
        LocalizationStatus::External => ("lang.external", TEXT_MUTED),
        LocalizationStatus::Managed => ("lang.managed", ACCENT),
        LocalizationStatus::Changed => ("lang.changed", WARN),
        LocalizationStatus::Missing => ("lang.missing", WARN),
    };
    let mut body = view()
        .flex_col()
        .gap(scaled(&z, 5.0))
        .pt(scaled(&z, 8.0))
        .border_t(scaled(&z, 1.0))
        .border_t_color(theme_color(BORDER_DIM))
        .child(pix(format!("{} · {}", row.file, t!(key)), 12.0, color, &z));
    match &row.language {
        Ok(info) => body = body.child(details(info, &z)),
        Err(e) => body = body.child(pix(e.clone(), 12.0, WARN, &z)),
    }
    if row.status == LocalizationStatus::Managed {
        let remove = ui.clone();
        let update = ui.clone();
        let old = row.clone();
        body = body.child(
            actions(&z)
                .child(button(
                    &z,
                    move || t!("common.update"),
                    enabled,
                    move || update.pick_language(Some(old.clone())),
                ))
                .child(
                    danger_button(
                        &z,
                        move || t!("lang.remove"),
                        enabled,
                        move || {
                            let target = row.clone();
                            remove
                                .prepare_language(move |hub| hub.plan_remove_localization(&target));
                        },
                    )
                    .focus_visible(focus_ring(&z)),
                ),
        );
    }
    body
}

fn confirmation(ui: &Ui, plan: Arc<LocalizationPlan>) -> View {
    let z = ui.zoom;
    let state = ui.languages;
    let key = if plan.language().is_none() {
        "lang.remove_confirm"
    } else if plan.replacing() {
        "lang.update_confirm"
    } else {
        "lang.install"
    };
    let mut body = view().flex_col().gap(scaled(&z, 8.0)).child(pix(
        plan.path().display().to_string(),
        12.0,
        WARN,
        &z,
    ));
    if let Some(info) = plan.language() {
        body = body.child(details(info, &z));
    } else {
        body = body.child(pix(move || t!("lang.leave"), 12.0, WARN, &z));
    }
    let confirm = ui.clone();
    let replace = plan.replacing();
    let apply = move || confirm.confirm_language(plan.clone());
    let enabled = ui.can_import_local();
    let action = if replace {
        danger_button(&z, move || t!(key), enabled, apply).focus_visible(focus_ring(&z))
    } else {
        button(&z, move || t!(key), enabled, apply)
    };
    body.child(
        actions(&z)
            .child(button(
                &z,
                move || t!("common.cancel"),
                true,
                move || state.plan.set(None),
            ))
            .child(action),
    )
}

#[cfg(test)]
mod tests {
    use super::display_name;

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
}

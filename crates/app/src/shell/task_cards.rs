//! Task cards, redacted diagnostics, discrete progress, and recent deployment history.

use super::keyboard::{Area, FocusItem, Keyboard};
use crate::app_state::{
    TaskAction, TaskCard, TaskKind, TaskProgress, TaskSection, Ui, bytes_label,
};
use crate::components::{
    button, choice_button, copy_button, focus_ring, meter, pix, scaled, spinner, wrap_row,
};
use crate::palette::*;
use nsh_core::prelude::*;

const SECTIONS: [TaskSection; 3] = [
    TaskSection::Attention,
    TaskSection::Progress,
    TaskSection::Failed,
];

pub(super) fn card_list(z: &Signal<u8>, ui: &Ui) -> impl IntoElement {
    let z = *z;
    let list_ui = ui.clone();
    let history_ui = ui.clone();
    let cards = computed(move || crate::app_state::cards(&list_ui));
    let history = ui.task_history;
    let keyboard = Keyboard::get();
    effect(move || {
        let cards = cards.get();
        let order = SECTIONS
            .iter()
            .flat_map(|section| {
                cards
                    .iter()
                    .filter(move |card| card.section() == *section)
                    .map(|card| card.key.clone())
            })
            .collect();
        keyboard
            .tasks
            .set_order(order, keyboard.active(Area::Tasks));
    });
    let mut view = view()
        .flex_col()
        .w_full()
        .gap(scaled(&z, 8.0))
        .p(scaled(&z, 12.0));
    for section in SECTIONS {
        view = view.child(task_group(&z, ui, cards, section));
    }
    view.child(when(
        move || cards.with(Vec::is_empty) && history.with(Vec::is_empty),
        move || pix(move || t!("task.empty"), 11.0, TEXT_MUTED, &z),
    ))
    .child(when(
        move || !history.with(Vec::is_empty),
        move || history_section(&z, &history_ui),
    ))
}

fn task_group(z: &Signal<u8>, ui: &Ui, cards: Memo<Vec<TaskCard>>, section: TaskSection) -> View {
    let z = *z;
    let row_ui = ui.clone();
    let title = match section {
        TaskSection::Attention => "task.section_attention",
        TaskSection::Progress => "task.section_progress",
        TaskSection::Failed => "task.section_failed",
    };
    view()
        .flex_col()
        .gap(scaled(&z, 8.0))
        .child(when(
            move || cards.get().iter().any(|card| card.section() == section),
            move || pix(move || t!(title), 11.0, TEXT_MUTED, &z),
        ))
        .child(each(
            move || {
                cards
                    .get()
                    .into_iter()
                    .filter(|card| card.section() == section)
                    .collect::<Vec<_>>()
            },
            |card: &TaskCard| card.key.clone(),
            move |card: ReadSignal<TaskCard>, _| {
                let ui = row_ui.clone();
                card_view(&z, &ui, card)
            },
        ))
}

fn history_section(z: &Signal<u8>, ui: &Ui) -> View {
    let z = *z;
    let history = ui.task_history;
    let rollback_ui = ui.clone();
    let diag_ui = ui.clone();
    let can_rollback_os = cfg!(any(target_os = "linux", windows));
    view()
        .flex_col()
        .gap(scaled(&z, 6.0))
        .pt(scaled(&z, 8.0))
        .border_t(scaled(&z, 1.0))
        .border_t_color(theme_color(BORDER_DIM))
        .child(pix(
            move || t!("task.section_history"),
            11.0,
            TEXT_MUTED,
            &z,
        ))
        .child(dynamic(move || {
            let mut list = view().flex_col().gap(scaled(&z, 6.0));
            for (index, item) in history.get().into_iter().enumerate() {
                let rb = rollback_ui.clone();
                let du = diag_ui.clone();
                let diag_id = item.id.clone();
                let diag_title = item.title.clone();
                let diag_summary = item.summary.clone();
                list = list.child(
                    view()
                        .flex_col()
                        .gap(scaled(&z, 4.0))
                        .p(scaled(&z, 8.0))
                        .bg(theme_color(SURFACE))
                        .border(scaled(&z, 1.0))
                        .border_color(theme_color(BORDER_DIM))
                        .border_l(scaled(&z, 3.0))
                        .border_l_color(theme_color(if item.ok { SUCCESS } else { DANGER }))
                        .child(
                            wrap_row(&z, 8.0)
                                .justify_between()
                                .child(pix(item.title, 11.0, TEXT, &z))
                                .child(pix(
                                    if item.ok { "OK" } else { "FAILED" },
                                    10.0,
                                    if item.ok { SUCCESS } else { DANGER },
                                    &z,
                                )),
                        )
                        .child(pix(item.summary, 10.0, TEXT_MUTED, &z))
                        .child(
                            wrap_row(&z, 6.0)
                                .justify_end()
                                .child(copy_button(&z, "task.copy_diagnostics", move || {
                                    Some(du.format_task_diagnostics(
                                        &diag_id,
                                        &diag_title,
                                        Some(&diag_summary),
                                    ))
                                }))
                                .child(when(
                                    move || index == 0 && item.can_rollback && can_rollback_os,
                                    move || {
                                        let rb = rb.clone();
                                        button(
                                            &z,
                                            move || t!("remote.joint_rollback_preview"),
                                            true,
                                            move || rb.preview_joint_rollback(),
                                        )
                                        .border_color(theme_color(DANGER))
                                        .text_color(theme_color(DANGER))
                                    },
                                )),
                        ),
                );
            }
            list
        }))
}

fn card_view(z: &Signal<u8>, ui: &Ui, card: ReadSignal<TaskCard>) -> View {
    let z = *z;
    let key = card.get_untracked().key;
    let first_action = element_ref();
    let actions_region = element_ref();
    let inside_actions = signal(false);
    actions_region.on_focus_in(move || inside_actions.set(true));
    actions_region.on_focus_out(move || inside_actions.set(false));
    let ui = ui.clone();
    let actions = computed(move || {
        let card = card.get();
        (card.copy_details, card.buttons)
    });
    let body = view()
        .label(move || card.get().title)
        .role(AccessibilityRole::Group)
        .flex_col()
        .w_full()
        .gap(scaled(&z, 5.0))
        .p(scaled(&z, 10.0))
        .bg(theme_color(SURFACE))
        .border(scaled(&z, 1.0))
        .border_color(theme_color(BORDER))
        .border_l(scaled(&z, 3.0))
        .border_l_color(theme_color_with(move || card_accent(card.get().kind)))
        .focus_within(|s| s.border_color(theme_color(ACCENT)))
        .focus_visible(focus_ring(&z))
        .child(dynamic(move || card_description(&z, &card.get())))
        .child(when(
            move || card.with(|card| !card.dependency_evidence.is_empty()),
            move || dependency_evidence(&z, card),
        ))
        .child(when(
            move || actions.with(|(copy, buttons)| copy.is_some() || !buttons.is_empty()),
            move || {
                let ui = ui.clone();
                view()
                    .element_ref(&actions_region)
                    .flex_col()
                    .child(dynamic(move || {
                        let (copy, buttons) = actions.get();
                        let mut actions = view()
                            .flex_row()
                            .flex_wrap()
                            .items_center()
                            .justify_end()
                            .gap(scaled(&z, 6.0));
                        let mut first = true;
                        if copy.is_some() {
                            let diag_ui = ui.clone();
                            actions = actions.child(
                                copy_button(&z, "task.copy_diagnostics", move || {
                                    let snapshot = card.get_untracked();
                                    Some(diag_ui.format_task_diagnostics(
                                        &snapshot.key,
                                        &snapshot.title,
                                        snapshot.copy_details.as_deref(),
                                    ))
                                })
                                .element_ref(&first_action),
                            );
                            first = false;
                        }
                        for item in buttons {
                            let press = ui.clone();
                            let action = item.action;
                            let mut btn = button(&z, item.label, item.enabled, move || {
                                press_action(&press, action);
                            });
                            if first && item.enabled {
                                btn = btn.element_ref(&first_action);
                                first = false;
                            }
                            actions = actions.child(btn);
                        }
                        actions
                    }))
            },
        ));
    Keyboard::get().item(
        body,
        FocusItem {
            area: Area::Tasks,
            id: key,
            extra: &["l", "right"],
            action: Box::new(move |key| {
                if matches!(key, "l" | "ArrowRight") {
                    first_action.focus();
                }
            }),
            back: Some(inside_actions),
        },
    )
}

fn card_accent(kind: TaskKind) -> ColorRole {
    match kind {
        TaskKind::Install => ACCENT,
        TaskKind::Dependency | TaskKind::Cleanup => WARN,
        TaskKind::BepInEx => INFO,
        TaskKind::Download => ACCENT,
        TaskKind::Blocker => WARN,
        TaskKind::Failure => DANGER,
    }
}

fn card_description(z: &Signal<u8>, card: &TaskCard) -> View {
    let mut body = view().flex_col().gap(scaled(z, 5.0)).child(
        view()
            .flex_row()
            .items_center()
            .justify_between()
            .gap(scaled(z, 8.0))
            .child(
                pix(card.title.clone(), 12.0, TEXT, z)
                    .flex_1()
                    .min_w(px(0.0)),
            )
            .child(pix(kind_label(card.kind), 10.0, card_accent(card.kind), z)),
    );
    if !card.subtitle.is_empty() {
        body = body.child(pix(card.subtitle.clone(), 11.0, TEXT_MUTED, z));
    }
    for (text, color) in &card.lines {
        body = body.child(pix(text.clone(), 11.0, *color, z));
    }
    if let Some(progress) = card.progress {
        body = body.child(progress_bar(z, progress));
    }
    if card.busy {
        body = body.child(
            view()
                .flex_row()
                .items_center()
                .gap(scaled(z, 5.0))
                .child(spinner(z))
                .child(
                    pix(card.status.clone(), 10.0, TEXT_MUTED, z)
                        .flex_1()
                        .min_w(px(0.0)),
                ),
        );
    } else if !card.status.is_empty() {
        body = body.child(pix(card.status.clone(), 10.0, TEXT_MUTED, z));
    }
    body
}

fn dependency_evidence(z: &Signal<u8>, card: ReadSignal<TaskCard>) -> View {
    let z = *z;
    let expanded = signal(false);
    view()
        .flex_col()
        .gap(scaled(&z, 4.0))
        .child(
            choice_button(
                &z,
                move || t!("task.verified_dependencies"),
                move || expanded.get(),
                move || expanded.update(|value| *value = !*value),
            )
            .role(AccessibilityRole::Button)
            .accessibility_state(move || AccessibilityState {
                expanded: Some(expanded.get()),
                ..AccessibilityState::default()
            }),
        )
        .child(when(
            move || expanded.get(),
            move || {
                dynamic(move || {
                    let mut details = view().flex_col().gap(scaled(&z, 4.0));
                    for line in card.with(|card| card.dependency_evidence.clone()) {
                        details = details.child(pix(line, 11.0, TEXT_MUTED, &z));
                    }
                    details
                })
            },
        ))
}

fn progress_bar(z: &Signal<u8>, progress: TaskProgress) -> View {
    let z = *z;
    let fraction = progress.fraction();
    let label = match progress.percent() {
        Some(percent) => t!(
            "task.progress",
            percent = percent,
            written = bytes_label(progress.written),
            total = bytes_label(progress.total.unwrap_or_default())
        ),
        None => t!(
            "task.progress_unknown",
            written = bytes_label(progress.written)
        ),
    };
    view()
        .flex_col()
        .gap(scaled(&z, 3.0))
        .child(if progress.total.is_some() {
            meter(&z, fraction, ACCENT)
        } else {
            spinner(&z)
        })
        .child(pix(label, 10.0, TEXT_MUTED, &z))
}

fn kind_label(kind: TaskKind) -> String {
    match kind {
        TaskKind::Install => t!("task.kind_install"),
        TaskKind::Dependency => t!("task.kind_dependency"),
        TaskKind::Cleanup => t!("task.kind_cleanup"),
        TaskKind::BepInEx => t!("task.kind_bepinex"),
        TaskKind::Download => t!("task.kind_download"),
        TaskKind::Blocker => t!("task.kind_blocked"),
        TaskKind::Failure => t!("task.kind_failed"),
    }
}

fn press_action(ui: &Ui, action: TaskAction) {
    match action {
        TaskAction::Apply => ui.apply_pending(),
        TaskAction::Discard => ui.discard_pending(),
        TaskAction::DismissDependencies => ui.dismiss_dependency_prompt(),
        TaskAction::ApplyStoreGc => ui.apply_store_gc(),
        TaskAction::DismissStoreGc => {
            ui.store_gc.set(None);
            ui.task_focus.set(None);
        }
        TaskAction::CancelJointPreparation => ui
            .joint_cancel
            .store(true, std::sync::atomic::Ordering::Relaxed),
        TaskAction::ConfirmEnable => ui.confirm_enable(),
        TaskAction::DismissEnable => {
            ui.enable_preview.set(None);
            ui.task_focus.set(None);
        }
        TaskAction::ApplyJointPreview => ui.apply_joint_upgrade(),
        TaskAction::PickCurManualSource(index) => ui.pick_cur_manual_source(index),
        TaskAction::ApplyJointRollback => ui.apply_joint_rollback(),
        TaskAction::SelectRollback(index) => ui.select_rollback(index),
        TaskAction::DismissJointPreview => {
            ui.pacman_modal_open.set(false);
            ui.joint_preview.set(None);
            ui.joint_rollback.set(None);
            ui.cur_manual_files.set(std::collections::BTreeMap::new());
            ui.task_focus.set(None);
        }
        TaskAction::ApplyBepInEx => ui.apply_bepinex(),
        TaskAction::CancelBepInEx => ui.cancel_bepinex(),
        TaskAction::OpenPage(page) => {
            ui.page.set(page);
            ui.task_open.set(false);
        }
        TaskAction::RetryGame => ui.mp_retry_game_control(),
        TaskAction::DismissFailure(operation) => ui.clear_task_failure(operation),
        TaskAction::DismissReport(operation) => ui.clear_report(operation),
        TaskAction::ToggleReportDetails(operation) => {
            let next = (ui.report_details.get() != Some(operation)).then_some(operation);
            ui.report_details.set(next);
        }
        TaskAction::OpenMultiplayerSettings => {
            ui.task_open.set(false);
            ui.open_multiplayer_settings.set(true);
            ui.page.set(crate::shell::nav::SETTINGS);
        }
        TaskAction::OpenProfileSetup => {
            ui.task_open.set(false);
            crate::setup::open_profiles(ui);
        }
        TaskAction::TryCompatibleVersion => ui.try_compatible_thunderstore(),
        TaskAction::RefreshConflictCatalogue => ui.refresh_conflict_catalogue(),
        TaskAction::RetryThunderstorePreview => ui.retry_thunderstore_preview(),
    }
}

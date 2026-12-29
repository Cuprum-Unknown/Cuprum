//! In-place pacman-style terminal transaction modal and orange bottom batch queue bar.

use cuprum_core::cur::SourceOrigin;
use cuprum_core::transactions::{PackageAction, TransactionPlan};
use nsh_core::keymap::When;
use nsh_core::prelude::*;

use crate::app_state::Ui;
use crate::components::{
    button, confirmation_dialog, danger_button, pix, primary_button, scaled, wrap_row,
};
use crate::palette::*;

/// In-flow orange-bordered bottom transaction bar shown when >= 1 package is queued.
pub fn batch_transaction_bar(ui: &Ui) -> impl IntoElement {
    let z = ui.zoom;
    let queue = ui.batch_queue;
    let clear_ui = ui.clone();
    let open_ui = ui.clone();
    when(
        move || !queue.with(Vec::is_empty),
        move || {
            let clear = clear_ui.clone();
            let open = open_ui.clone();
            wrap_row(&z, 8.0)
                .justify_between()
                .px(scaled(&z, 12.0))
                .py(scaled(&z, 6.0))
                .bg(theme_color(SURFACE))
                .border_t(scaled(&z, 1.0))
                .border_t_color(theme_color(ACCENT))
                .child(pix(
                    move || t!("batch.selected_count", count = queue.with(Vec::len)),
                    11.0,
                    ACCENT,
                    &z,
                ))
                .child(
                    wrap_row(&z, 6.0)
                        .child(button(
                            &z,
                            move || t!("batch.clear"),
                            true,
                            move || clear.clear_batch_queue(),
                        ))
                        .child(primary_button(
                            &z,
                            move || t!("batch.preview_execute"),
                            true,
                            move || open.batch_confirm_open.set(true),
                        )),
                )
        },
    )
}

/// Centered pacman-style transaction confirmation dialog supporting Enter confirm / Esc cancel.
pub fn pacman_modal(ui: &Ui) -> impl IntoElement {
    let open_joint = ui.pacman_modal_open;
    let open_batch = ui.batch_confirm_open;
    let joint_ui = ui.clone();
    let batch_ui = ui.clone();
    let joint_check = ui.clone();
    let batch_check = ui.clone();
    view()
        .child(when(
            move || open_joint.get() && joint_check.joint_preview.with(Option::is_some),
            move || joint_pacman_dialog(joint_ui.clone()),
        ))
        .child(when(
            move || open_batch.get() && !batch_check.batch_queue.with(Vec::is_empty),
            move || batch_pacman_dialog(batch_ui.clone()),
        ))
}

fn joint_pacman_dialog(ui: Ui) -> impl IntoElement {
    let z = ui.zoom;
    let esc_ui = ui.clone();
    let enter_ui = ui.clone();
    on_key_with(
        "escape",
        KeyOptions {
            when: When::NotEditing,
            ..Default::default()
        },
        move |_| dismiss_joint(&esc_ui),
    );
    on_key_with(
        "enter",
        KeyOptions {
            when: When::NotEditing,
            ..Default::default()
        },
        move |_| {
            let can = enter_ui.joint_preview.with(|res| {
                res.as_ref()
                    .and_then(|r| r.as_ref().ok())
                    .is_some_and(|plan| plan_can_apply(plan, &enter_ui))
            });
            if can && !enter_ui.mod_files_busy() && !enter_ui.profiles.is_busy() {
                enter_ui.pacman_modal_open.set(false);
                enter_ui.apply_joint_upgrade();
            }
        },
    );

    let body_ui = ui.clone();
    confirmation_dialog(
        &z,
        move || t!("pacman.title"),
        view().flex_col().child(dynamic(move || {
            let Some(result) = body_ui.joint_preview.get() else {
                return view();
            };
            match result {
                Ok(plan) => joint_plan_body(&body_ui, &plan),
                Err(err) => {
                    let close = body_ui.clone();
                    view()
                        .flex_col()
                        .gap(scaled(&z, 10.0))
                        .child(pix(err, 11.0, DANGER, &z))
                        .child(wrap_row(&z, 8.0).justify_end().child(button(
                            &z,
                            move || t!("common.close"),
                            true,
                            move || dismiss_joint(&close),
                        )))
                }
            }
        })),
    )
}

fn plan_can_apply(plan: &TransactionPlan, ui: &Ui) -> bool {
    let manual_files = ui.cur_manual_files.get();
    let missing_manual = plan
        .cur_recipes
        .iter()
        .flat_map(|r| r.manual_sources())
        .any(|s| !manual_files.contains_key(&s.id));
    plan.generation_active
        && !missing_manual
        && plan.changes.iter().any(|c| c.action != PackageAction::Keep)
}

fn joint_plan_body(ui: &Ui, plan: &TransactionPlan) -> View {
    let z = ui.zoom;
    let busy = ui.mod_files_busy() || ui.profiles.is_busy();
    let force = plan.pending_mismatches().next().is_some();
    let can_apply = plan_can_apply(plan, ui) && !busy;
    let manual_files = ui.cur_manual_files.get();

    let mut list = view().flex_col().gap(scaled(&z, 4.0));
    for change in &plan.changes {
        if change.action == PackageAction::Keep {
            continue;
        }
        let name = change
            .after
            .as_ref()
            .or(change.before.as_ref())
            .map(|e| e.mod_id.as_str())
            .unwrap_or("?");
        let old = change.before.as_ref().map(|e| e.version.as_str());
        let new = change.after.as_ref().map(|e| e.version.as_str());
        let automatic = change.after.as_ref().is_some_and(|e| e.automatic);
        let (prefix, color, detail) = match change.action {
            PackageAction::Install if automatic => (
                "+ [DEP]",
                INFO,
                format!("{name} {}", new.unwrap_or_default()),
            ),
            PackageAction::Install => (
                "+ [NEW]",
                SUCCESS,
                format!("{name} {}", new.unwrap_or_default()),
            ),
            PackageAction::Upgrade => (
                "~ [UPG]",
                ACCENT,
                format!("{name} {} -> {}", old.unwrap_or("-"), new.unwrap_or("-")),
            ),
            PackageAction::Downgrade => (
                "! [DWN]",
                WARN,
                format!("{name} {} -> {}", old.unwrap_or("-"), new.unwrap_or("-")),
            ),
            PackageAction::Replace | PackageAction::Change => (
                "~ [CHG]",
                WARN,
                format!("{name} {} -> {}", old.unwrap_or("-"), new.unwrap_or("-")),
            ),
            PackageAction::Remove => (
                "- [REM]",
                DANGER,
                format!("{name} {}", old.unwrap_or_default()),
            ),
            PackageAction::Keep => continue,
        };
        list = list.child(
            view()
                .flex_row()
                .items_center()
                .gap(scaled(&z, 8.0))
                .child(pix(prefix, 11.0, color, &z))
                .child(
                    pix(detail, 11.0, TEXT, &z)
                        .flex_1()
                        .min_w(px(0.0))
                        .truncate(),
                ),
        );
    }

    for host in &plan.cur_external_hosts {
        list = list.child(pix(
            format!("! {}", t!("cur.external_host_warning", host = host.clone())),
            11.0,
            DANGER,
            &z,
        ));
    }
    if force {
        list = list.child(pix(
            format!("! {}", t!("remote.force_warning")),
            11.0,
            DANGER,
            &z,
        ));
    }

    let mut manual_row = wrap_row(&z, 6.0);
    let mut has_manual = false;
    for (index, source) in plan
        .cur_recipes
        .iter()
        .flat_map(|r| r.manual_sources())
        .enumerate()
    {
        has_manual = true;
        let hint = match &source.origin {
            SourceOrigin::Manual { filename_hint, .. } => filename_hint.clone(),
            SourceOrigin::Https { .. } => source.id.clone(),
        };
        let pick_ui = ui.clone();
        let chosen = manual_files.contains_key(&source.id);
        manual_row = manual_row.child(
            button(
                &z,
                move || t!("cur.pick_manual_source", hint = hint.clone()),
                !busy,
                move || pick_ui.pick_cur_manual_source(index),
            )
            .border_color(theme_color(if chosen { SUCCESS } else { DANGER })),
        );
    }

    let confirm_ui = ui.clone();
    let cancel_ui = ui.clone();
    let drawer_ui = ui.clone();
    let mut body = view()
        .flex_col()
        .gap(scaled(&z, 10.0))
        .child(pix(
            t!(
                "dependency.thunderstore_profile",
                profile = plan.before.name.clone()
            ),
            11.0,
            TEXT_MUTED,
            &z,
        ))
        .child(
            scroll()
                .max_h(scaled(&z, 200.0))
                .scrollbar(true)
                .child(list),
        );
    if has_manual {
        body = body.child(manual_row);
    }
    body.child(pix(move || t!("pacman.hotkey_hint"), 10.0, TEXT_MUTED, &z))
        .child(
            wrap_row(&z, 8.0)
                .justify_end()
                .child(button(
                    &z,
                    move || t!("pacman.open_drawer"),
                    true,
                    move || {
                        drawer_ui.pacman_modal_open.set(false);
                        drawer_ui.task_focus.set(Some("joint-preview"));
                        drawer_ui.task_open.set(true);
                    },
                ))
                .child(button(
                    &z,
                    move || t!("common.cancel"),
                    !busy,
                    move || dismiss_joint(&cancel_ui),
                ))
                .child(if force {
                    danger_button(
                        &z,
                        move || t!("remote.force_install"),
                        can_apply,
                        move || {
                            confirm_ui.pacman_modal_open.set(false);
                            confirm_ui.apply_joint_upgrade();
                        },
                    )
                } else {
                    primary_button(
                        &z,
                        move || t!("remote.joint_apply"),
                        can_apply,
                        move || {
                            confirm_ui.pacman_modal_open.set(false);
                            confirm_ui.apply_joint_upgrade();
                        },
                    )
                }),
        )
}

fn batch_pacman_dialog(ui: Ui) -> impl IntoElement {
    let z = ui.zoom;
    let esc_ui = ui.clone();
    let enter_ui = ui.clone();
    on_key_with(
        "escape",
        KeyOptions {
            when: When::NotEditing,
            ..Default::default()
        },
        move |_| esc_ui.batch_confirm_open.set(false),
    );
    on_key_with(
        "enter",
        KeyOptions {
            when: When::NotEditing,
            ..Default::default()
        },
        move |_| {
            if !enter_ui.mod_files_busy() && !enter_ui.profiles.is_busy() {
                enter_ui.execute_batch_queue();
            }
        },
    );

    let queue = ui.batch_queue;
    let run_ui = ui.clone();
    let cancel_ui = ui.clone();
    let busy = ui.mod_files_busy() || ui.profiles.is_busy();
    confirmation_dialog(
        &z,
        move || t!("batch.title"),
        view()
            .flex_col()
            .gap(scaled(&z, 10.0))
            .child(pix(
                move || t!("batch.confirm_summary", count = queue.with(Vec::len)),
                11.0,
                TEXT_MUTED,
                &z,
            ))
            .child(
                scroll()
                    .max_h(scaled(&z, 200.0))
                    .scrollbar(true)
                    .child(dynamic(move || {
                        let mut list = view().flex_col().gap(scaled(&z, 4.0));
                        for item in queue.get() {
                            list = list.child(
                                view()
                                    .flex_row()
                                    .items_center()
                                    .gap(scaled(&z, 8.0))
                                    .child(pix("+ [ADD]", 11.0, SUCCESS, &z))
                                    .child(
                                        pix(
                                            format!("{} {}", item.name, item.version),
                                            11.0,
                                            TEXT,
                                            &z,
                                        )
                                        .flex_1()
                                        .min_w(px(0.0))
                                        .truncate(),
                                    )
                                    .child(pix(item.source_label, 10.0, INFO, &z)),
                            );
                        }
                        list
                    })),
            )
            .child(pix(move || t!("pacman.hotkey_hint"), 10.0, TEXT_MUTED, &z))
            .child(
                wrap_row(&z, 8.0)
                    .justify_end()
                    .child(button(
                        &z,
                        move || t!("common.cancel"),
                        true,
                        move || cancel_ui.batch_confirm_open.set(false),
                    ))
                    .child(primary_button(
                        &z,
                        move || t!("batch.confirm_execute"),
                        !busy,
                        move || run_ui.execute_batch_queue(),
                    )),
            ),
    )
}

fn dismiss_joint(ui: &Ui) {
    ui.pacman_modal_open.set(false);
    ui.joint_preview.set(None);
    ui.joint_rollback.set(None);
    ui.cur_manual_files.set(std::collections::BTreeMap::new());
    ui.task_focus.set(None);
}

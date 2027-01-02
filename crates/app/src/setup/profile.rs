//! Inspect and confirm first-time profile setup for the selected installation.

use std::sync::Arc;

use cuprum_core::hub::{Hub, HubError, ProfileSetupPlan};
use nsh_core::prelude::*;

use super::{BEPINEX_STEP, go_to, skip};
use crate::app_state::{Operation, Stage, Ui};
use crate::components::{border_w, button, pix, primary_button, scaled, wrap_row};
use crate::palette::*;
use crate::shell::nav;

#[derive(Clone, PartialEq, Eq)]
pub(super) enum ProfileStep {
    Idle,
    Inspecting,
    Applying,
    MissingGame,
    MissingLoader,
    Unsupported,
    Error(String),
    Active(String),
    Plan {
        plan: Arc<ProfileSetupPlan>,
        native_plugins_count: usize,
    },
}

impl ProfileStep {
    pub(super) fn busy(&self) -> bool {
        matches!(self, Self::Applying)
    }
}

pub(super) fn inspect(ui: &Ui) {
    let ctx = ui.hub_snapshot();
    let ui = ui.clone();
    ui.setup.error.set(String::new());
    ui.clear_report(Operation::ProfileSetup);
    let revision = ui.setup.inspection.get_untracked().wrapping_add(1);
    ui.setup.inspection.set(revision);
    ui.setup.profile.set(ProfileStep::Inspecting);
    ui.spawn_worker({
        let ui = ui.clone();
        async move {
            let result = blocking(move || inspect_installation(&ctx)).await;
            if !ui.setup.open.get_untracked() || ui.setup.inspection.get_untracked() != revision {
                return;
            }
            ui.setup.profile.set(match result {
                Ok(Ok(step)) => step,
                Ok(Err(error)) => {
                    ui.report_error(Operation::ProfileSetup, Stage::Inspect, &error);
                    ProfileStep::Error(t!("report.inspect_failed"))
                }
                Err(error) => {
                    ui.report_worker_failed(
                        Operation::ProfileSetup,
                        Stage::Inspect,
                        error.is_cancelled(),
                    );
                    ProfileStep::Error(t!("report.inspect_failed"))
                }
            });
        }
    });
}

fn inspect_installation(hub: &Hub) -> Result<ProfileStep, HubError> {
    if !cfg!(any(windows, target_os = "linux")) {
        return Ok(ProfileStep::Unsupported);
    }
    if hub.game_folder().is_none() {
        return Ok(ProfileStep::MissingGame);
    }
    let profiles = hub.desktop_profiles()?;
    if let Some(profile) = profiles.iter().find(|item| item.active) {
        return Ok(ProfileStep::Active(profile.name.clone()));
    }
    let status = hub.bepinex_status()?;
    if !status.complete || status.il2cpp {
        return Ok(ProfileStep::MissingLoader);
    }
    let native_plugins_count = hub.native_plugins_count();
    Ok(ProfileStep::Plan {
        plan: Arc::new(hub.preview_profile_setup()?),
        native_plugins_count,
    })
}

pub(super) fn content(ui: &Ui) -> View {
    let z = ui.zoom;
    let ui = ui.clone();
    view()
        .flex_col()
        .gap(scaled(&z, 8.0))
        .child(pix(move || t!("wizard.profile.title"), 14.0, ACCENT, &z))
        .child(dynamic(move || {
            let text = |key: &'static str| view().child(pix(move || t!(key), 12.0, TEXT_MUTED, &z));
            match ui.setup.profile.get() {
                ProfileStep::Idle | ProfileStep::Inspecting => text("wizard.profile.inspecting"),
                ProfileStep::Applying => text("wizard.profile.applying"),
                ProfileStep::MissingGame => text("wizard.profile.no_game"),
                ProfileStep::MissingLoader => {
                    let back_loader = ui.clone();
                    let open_settings = ui.clone();
                    view()
                        .flex_col()
                        .gap(scaled(&z, 8.0))
                        .child(pix(
                            move || t!("wizard.profile.no_loader"),
                            12.0,
                            TEXT_MUTED,
                            &z,
                        ))
                        .child(
                            wrap_row(&z, 8.0)
                                .child(primary_button(
                                    &z,
                                    move || t!("wizard.profile.back_to_loader"),
                                    true,
                                    move || go_to(&back_loader, BEPINEX_STEP),
                                ))
                                .child(button(
                                    &z,
                                    move || t!("wizard.profile.open_loader"),
                                    true,
                                    move || {
                                        skip(&open_settings);
                                        open_settings.page.set(nav::SETTINGS);
                                    },
                                )),
                        )
                }
                ProfileStep::Unsupported => text("wizard.profile.unsupported"),
                ProfileStep::Error(error) => {
                    let retry = ui.clone();
                    view()
                        .flex_col()
                        .gap(scaled(&z, 6.0))
                        .child(pix(error, 11.0, DANGER, &z))
                        .child(
                            wrap_row(&z, 8.0)
                                .child(button(
                                    &z,
                                    move || t!("common.refresh"),
                                    true,
                                    move || inspect(&retry),
                                ))
                                .child({
                                    let ui = ui.clone();
                                    button(
                                        &z,
                                        move || t!("report.open"),
                                        true,
                                        move || {
                                            let _ = ui.mark_setup_completed();
                                            ui.setup.open.set(false);
                                            ui.focus_report(Operation::ProfileSetup);
                                        },
                                    )
                                }),
                        )
                }
                ProfileStep::Active(name) => view().child(pix(
                    move || t!("wizard.profile.active", name = name),
                    12.0,
                    TEXT,
                    &z,
                )),
                ProfileStep::Plan {
                    plan,
                    native_plugins_count,
                } => preview(&ui, plan, native_plugins_count),
            }
        }))
}

fn preview(ui: &Ui, plan: Arc<ProfileSetupPlan>, native_plugins_count: usize) -> View {
    let z = ui.zoom;
    let name = plan.profile_name().to_owned();
    let game = plan.game_folder().display().to_string();
    let confirm = ui.clone();
    let mut body = view()
        .flex_col()
        .gap(scaled(&z, 8.0))
        .child(pix(
            move || t!("wizard.profile.default_hint", name = name),
            12.0,
            TEXT,
            &z,
        ))
        .child(pix(game, 11.0, TEXT_MUTED, &z));

    if native_plugins_count > 0 {
        let migrate_ui = ui.clone();
        let notice = view()
            .flex_col()
            .gap(scaled(&z, 4.0))
            .p(scaled(&z, 10.0))
            .bg(theme_color(SURFACE))
            .border(border_w(&z))
            .border_color(theme_color(WARN))
            .border_l(scaled(&z, 4.0))
            .border_l_color(theme_color(WARN))
            .child(pix(
                move || {
                    t!(
                        "wizard.profile.native_notice_title",
                        count = native_plugins_count
                    )
                },
                12.0,
                WARN,
                &z,
            ))
            .child(pix(
                move || t!("wizard.profile.native_notice_body"),
                11.0,
                TEXT,
                &z,
            ));
        body = body.child(notice).child(
            wrap_row(&z, 8.0)
                .child(primary_button(
                    &z,
                    move || t!("wizard.profile.import_and_create"),
                    true,
                    move || {
                        let _ = migrate_ui.mark_setup_completed();
                        migrate_ui.setup.open.set(false);
                        migrate_ui.native_migration_requested.set(true);
                        migrate_ui.page.set(nav::PROFILES);
                    },
                ))
                .child(button(
                    &z,
                    move || t!("wizard.profile.create_empty"),
                    true,
                    move || apply(&confirm, plan.clone()),
                )),
        );
    } else {
        body = body.child(view().flex_row().child(primary_button(
            &z,
            move || t!("wizard.profile.create"),
            true,
            move || apply(&confirm, plan.clone()),
        )));
    }
    body
}

fn apply(ui: &Ui, plan: Arc<ProfileSetupPlan>) {
    if ui.mod_files_busy() || ui.profiles.is_busy() || ui.setup.profile.with(ProfileStep::busy) {
        ui.setup.error.set(t!("notice.busy"));
        return;
    }
    ui.setup.error.set(String::new());
    ui.clear_report(Operation::ProfileSetup);
    ui.setup.profile.set(ProfileStep::Applying);
    let ctx = ui.hub_snapshot();
    let ui = ui.clone();
    ui.spawn_worker({
        let ui = ui.clone();
        async move {
            let result = blocking(move || {
                ctx.apply_profile_setup(&plan)
                    .map(|()| plan.profile_name().to_owned())
            })
            .await;
            ui.setup.profile.set(match result {
                Ok(Ok(name)) => {
                    ui.profiles_refresh();
                    ui.refresh_mods();
                    ProfileStep::Active(name)
                }
                Ok(Err(error)) => {
                    ui.report_error(Operation::ProfileSetup, Stage::Apply, &error);
                    ProfileStep::Error(t!("report.profile_failed"))
                }
                Err(error) => {
                    ui.report_worker_failed(
                        Operation::ProfileSetup,
                        Stage::Apply,
                        error.is_cancelled(),
                    );
                    ProfileStep::Error(t!("report.profile_failed"))
                }
            });
        }
    });
}

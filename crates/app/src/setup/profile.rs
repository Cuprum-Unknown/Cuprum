//! Inspect and confirm first-time profile setup for the selected installation.

use std::sync::Arc;

use cuprum_core::hub::{Hub, HubError, ProfileSetupPlan};
use nsh_core::prelude::*;

use crate::app_state::{Operation, Stage, Ui};
use crate::components::{button, pix, scaled};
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
    Existing(Vec<String>),
    Plan(Arc<ProfileSetupPlan>),
}

impl ProfileStep {
    pub(super) fn busy(&self) -> bool {
        matches!(self, Self::Inspecting | Self::Applying)
    }
}

pub(super) fn inspect(ui: &Ui) {
    let hub = ui.hub.clone();
    let ui = ui.clone();
    ui.setup.error.set(String::new());
    ui.clear_report(Operation::ProfileSetup);
    ui.setup.profile.set(ProfileStep::Inspecting);
    ui.spawn_worker({
        let ui = ui.clone();
        async move {
            let result = blocking(move || {
                let hub = hub.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
                inspect_installation(&hub)
            })
            .await;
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
    let plan = hub.preview_profile_setup()?;
    if !plan.needs_migration() && !profiles.is_empty() {
        return Ok(ProfileStep::Existing(
            profiles.into_iter().map(|profile| profile.name).collect(),
        ));
    }
    Ok(ProfileStep::Plan(Arc::new(plan)))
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
                    let home = ui.clone();
                    text("wizard.profile.no_loader").child(view().flex_row().child(button(
                        &z,
                        move || t!("wizard.profile.open_loader"),
                        true,
                        move || {
                            home.setup.open.set(false);
                            home.page.set(nav::HOME);
                        },
                    )))
                }
                ProfileStep::Unsupported => text("wizard.profile.unsupported"),
                ProfileStep::Error(error) => {
                    let retry = ui.clone();
                    view()
                        .flex_col()
                        .gap(scaled(&z, 6.0))
                        .child(pix(error, 11.0, DANGER, &z))
                        .child(view().flex_row().child(button(
                            &z,
                            move || t!("common.refresh"),
                            true,
                            move || inspect(&retry),
                        )))
                        .child(view().flex_row().child({
                            let ui = ui.clone();
                            button(
                                &z,
                                move || t!("report.open"),
                                true,
                                move || {
                                    ui.setup.open.set(false);
                                    ui.focus_report(Operation::ProfileSetup);
                                },
                            )
                        }))
                }
                ProfileStep::Active(name) => view().child(pix(
                    move || t!("wizard.profile.active", name = name),
                    12.0,
                    TEXT,
                    &z,
                )),
                ProfileStep::Existing(profiles) => saved_profiles(&ui, profiles),
                ProfileStep::Plan(plan) => preview(&ui, plan),
            }
        }))
}

fn preview(ui: &Ui, plan: Arc<ProfileSetupPlan>) -> View {
    let z = ui.zoom;
    let name = plan.profile_name().to_owned();
    let game = plan.game_folder().display().to_string();
    let count = plan.mod_count();
    let migrate = plan.needs_migration();
    let confirm = ui.clone();
    view()
        .flex_col()
        .gap(scaled(&z, 8.0))
        .child(pix(
            move || {
                if migrate {
                    t!("wizard.profile.migrate_hint", name = name, count = count)
                } else {
                    t!("wizard.profile.default_hint", name = name)
                }
            },
            12.0,
            TEXT,
            &z,
        ))
        .child(pix(game, 11.0, TEXT_MUTED, &z))
        .child(view().flex_row().child(button(
            &z,
            move || {
                if migrate {
                    t!("wizard.profile.migrate")
                } else {
                    t!("wizard.profile.create")
                }
            },
            true,
            move || apply(&confirm, SetupAction::Prepare(plan.clone())),
        )))
}

fn saved_profiles(ui: &Ui, profiles: Vec<String>) -> View {
    let z = ui.zoom;
    let mut choices = view().flex_row().flex_wrap().gap(scaled(&z, 6.0));
    for name in profiles {
        let use_profile = ui.clone();
        let label = name.clone();
        choices = choices.child(button(
            &z,
            move || label.clone(),
            true,
            move || apply(&use_profile, SetupAction::Select(name.clone())),
        ));
    }
    view()
        .flex_col()
        .gap(scaled(&z, 8.0))
        .child(pix(move || t!("wizard.profile.choose"), 12.0, TEXT, &z))
        .child(choices)
}

enum SetupAction {
    Prepare(Arc<ProfileSetupPlan>),
    Select(String),
}

impl SetupAction {
    fn run(self, hub: &mut Hub) -> Result<String, HubError> {
        match self {
            Self::Prepare(plan) => {
                hub.apply_profile_setup(&plan)?;
                Ok(plan.profile_name().to_owned())
            }
            Self::Select(name) => {
                if hub.preview_profile_setup()?.needs_migration() {
                    return Err(cuprum_core::profiles::ProfileError::PlanChanged.into());
                }
                let plan = hub.plan_profile(&name)?;
                hub.apply_confirmed_profile(&name, &plan)?;
                Ok(name)
            }
        }
    }
}

fn apply(ui: &Ui, action: SetupAction) {
    if ui.mod_files_busy() || ui.profiles.is_busy() || ui.setup.profile.with(ProfileStep::busy) {
        ui.setup.error.set(t!("notice.busy"));
        return;
    }
    ui.setup.error.set(String::new());
    ui.clear_report(Operation::ProfileSetup);
    ui.setup.profile.set(ProfileStep::Applying);
    let hub = ui.hub.clone();
    let ui = ui.clone();
    ui.spawn_worker({
        let ui = ui.clone();
        async move {
            let result = blocking(move || {
                let mut hub = hub.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
                action.run(&mut hub)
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

//! Read-only native `BepInEx/plugins` & `BepInEx/config` migration preview and apply panel.

use std::collections::BTreeMap;
use std::sync::Arc;

use cuprum_core::hub::{
    MigrationAction, MigrationIdentityMatch, MigrationRemoteTarget, NativeMigrationChoice,
    NativeMigrationItem, NativeMigrationPlan, NativeMigrationRequest, NativeMigrationResult,
};
use nsh_core::prelude::*;

use crate::app_state::{BatchQueueItem, BatchSource, CurSourceKey, Ui};
use crate::components::{
    border_w, button, check_cell, choice_button, panel, pix, primary_button, scaled, spinner,
    text_input, wrap_row,
};
use crate::palette::*;

#[derive(Clone, PartialEq, Eq)]
enum MigrationPhase {
    Closed,
    Loading,
    Ready(Arc<NativeMigrationPlan>),
    Applying,
    Done(Arc<NativeMigrationResult>),
    Error(String),
}

#[derive(Clone, Copy)]
pub(super) struct MigrationState {
    phase: Signal<MigrationPhase>,
    profile_name: Signal<String>,
    choices: Signal<BTreeMap<String, MigrationAction>>,
    copy_config: Signal<bool>,
    overwrite_config: Signal<bool>,
    queue_busy: Signal<bool>,
    queue_unresolved: Signal<Vec<String>>,
}

impl MigrationState {
    pub(super) fn new() -> Self {
        Self {
            phase: signal(MigrationPhase::Closed),
            profile_name: signal(String::new()),
            choices: signal(BTreeMap::new()),
            copy_config: signal(true),
            overwrite_config: signal(false),
            queue_busy: signal(false),
            queue_unresolved: signal(Vec::new()),
        }
    }

    pub(super) fn is_open(self) -> bool {
        self.phase
            .with(|phase| !matches!(phase, MigrationPhase::Closed))
    }

    pub(super) fn close(self) {
        self.phase.set(MigrationPhase::Closed);
        self.queue_unresolved.set(Vec::new());
    }
}

pub(super) fn open(ui: &Ui, state: MigrationState) {
    if ui.mod_files_busy() || ui.profiles.is_busy() {
        ui.notice.set(t!("notice.busy"));
        return;
    }
    state.phase.set(MigrationPhase::Loading);
    state.queue_unresolved.set(Vec::new());
    let hub = ui.hub.clone();
    ui.spawn_worker(async move {
        let result = blocking(move || {
            let hub = hub.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
            hub.preview_native_migration()
        })
        .await;
        match result {
            Ok(Ok(plan)) => {
                let mut map = BTreeMap::new();
                for item in &plan.items {
                    map.insert(item.name.clone(), item.default_action);
                }
                state.profile_name.set(plan.suggested_profile_name.clone());
                state.choices.set(map);
                state.copy_config.set(!plan.config.files.is_empty());
                state.overwrite_config.set(false);
                state.phase.set(MigrationPhase::Ready(Arc::new(plan)));
            }
            Ok(Err(error)) => state.phase.set(MigrationPhase::Error(error.to_string())),
            Err(error) => state.phase.set(MigrationPhase::Error(error.to_string())),
        }
    });
}

pub(super) fn panel_view(ui: &Ui, state: MigrationState) -> AnyElement {
    let z = ui.zoom;
    let ui = ui.clone();
    dynamic(move || {
        let body = match state.phase.get() {
            MigrationPhase::Closed => view(),
            MigrationPhase::Loading => wrap_row(&z, 8.0).child(spinner(&z)).child(pix(
                move || t!("profiles.migration_loading"),
                12.0,
                TEXT_MUTED,
                &z,
            )),
            MigrationPhase::Applying => wrap_row(&z, 8.0).child(spinner(&z)).child(pix(
                move || t!("profiles.migration_applying"),
                12.0,
                TEXT_MUTED,
                &z,
            )),
            MigrationPhase::Error(error) => {
                let retry_ui = ui.clone();
                view()
                    .flex_col()
                    .gap(scaled(&z, 8.0))
                    .child(pix(error, 11.0, DANGER, &z))
                    .child(
                        wrap_row(&z, 8.0)
                            .child(button(
                                &z,
                                move || t!("common.refresh"),
                                true,
                                move || open(&retry_ui, state),
                            ))
                            .child(button(
                                &z,
                                move || t!("common.close"),
                                true,
                                move || state.close(),
                            )),
                    )
            }
            MigrationPhase::Ready(plan) => ready_body(&ui, state, plan),
            MigrationPhase::Done(result) => done_body(&ui, state, result),
        };
        panel(&z, move || t!("profiles.migration_title"), body)
    })
}

fn ready_body(ui: &Ui, state: MigrationState, plan: Arc<NativeMigrationPlan>) -> View {
    let z = ui.zoom;
    let mut body = view().flex_col().gap(scaled(&z, 10.0)).child(
        view()
            .flex_col()
            .gap(scaled(&z, 4.0))
            .p(scaled(&z, 8.0))
            .bg(theme_color(BG))
            .border(border_w(&z))
            .border_color(theme_color(INFO))
            .border_l(scaled(&z, 4.0))
            .border_l_color(theme_color(INFO))
            .child(pix(
                move || t!("profiles.migration_readonly_note"),
                11.0,
                INFO,
                &z,
            ))
            .child(pix(
                plan.plugins_dir.display().to_string(),
                10.0,
                TEXT_MUTED,
                &z,
            )),
    );

    if let Some(active) = plan.active_profile_name.clone() {
        body = body.child(pix(
            move || t!("profiles.migration_target_active", name = active.clone()),
            12.0,
            TEXT,
            &z,
        ));
    } else {
        let name_sig = state.profile_name;
        body = body.child(
            view()
                .flex_col()
                .gap(scaled(&z, 4.0))
                .child(pix(
                    move || t!("profiles.migration_target_new"),
                    11.0,
                    TEXT_MUTED,
                    &z,
                ))
                .child(
                    text_input(&z)
                        .value(name_sig)
                        .on_change(move |text: &str| name_sig.set(text.to_owned()))
                        .placeholder(move || t!("profiles.name_placeholder")),
                ),
        );
    }

    if plan.items.is_empty() {
        body = body.child(pix(
            move || t!("profiles.migration_empty"),
            11.0,
            TEXT_MUTED,
            &z,
        ));
    } else {
        let count = plan.items.len();
        body = body.child(pix(
            move || t!("profiles.migration_items_header", count = count),
            12.0,
            TEXT,
            &z,
        ));
        let mut list = view().flex_col().gap(scaled(&z, 6.0));
        for item in &plan.items {
            list = list.child(item_row(&z, state, item));
        }
        body = body.child(list);
    }

    let config_count = plan.config.files.len();
    if config_count > 0 {
        let conflict_count = plan.config.existing_conflicts.len();
        let has_active = plan.active_profile_name.is_some();
        let copy_sig = state.copy_config;
        let overwrite_sig = state.overwrite_config;

        let mut config_box = view()
            .flex_col()
            .gap(scaled(&z, 6.0))
            .p(scaled(&z, 8.0))
            .bg(theme_color(BG))
            .border(scaled(&z, 1.0))
            .border_color(theme_color(BORDER_DIM))
            .child(
                wrap_row(&z, 8.0)
                    .child(check_cell(
                        &z,
                        move || t!("profiles.migration_copy_config", count = config_count),
                        move || {
                            if copy_sig.get() {
                                nsh_core::Checked::True
                            } else {
                                nsh_core::Checked::False
                            }
                        },
                        move |_| copy_sig.update(|v| *v = !*v),
                    ))
                    .child(pix(
                        move || t!("profiles.migration_copy_config", count = config_count),
                        11.0,
                        TEXT,
                        &z,
                    )),
            );

        if has_active && conflict_count > 0 {
            config_box = config_box.child(when(
                move || copy_sig.get(),
                move || {
                    wrap_row(&z, 8.0)
                        .child(check_cell(
                            &z,
                            move || {
                                t!(
                                    "profiles.migration_overwrite_config",
                                    count = conflict_count
                                )
                            },
                            move || {
                                if overwrite_sig.get() {
                                    nsh_core::Checked::True
                                } else {
                                    nsh_core::Checked::False
                                }
                            },
                            move |_| overwrite_sig.update(|v| *v = !*v),
                        ))
                        .child(pix(
                            move || {
                                t!(
                                    "profiles.migration_overwrite_config",
                                    count = conflict_count
                                )
                            },
                            11.0,
                            WARN,
                            &z,
                        ))
                },
            ));
        }
        body = body.child(config_box);
    }

    let apply_ui = ui.clone();
    let apply_plan = plan.clone();
    let can_apply = !plan.items.is_empty()
        || plan.active_profile_name.is_none()
        || !plan.config.files.is_empty();

    body.child(
        wrap_row(&z, 8.0)
            .child(primary_button(
                &z,
                move || t!("profiles.migration_confirm"),
                can_apply,
                move || apply(&apply_ui, state, apply_plan.clone()),
            ))
            .child(button(
                &z,
                move || t!("common.cancel"),
                true,
                move || state.close(),
            )),
    )
}

fn item_row(z: &Signal<u8>, state: MigrationState, item: &NativeMigrationItem) -> View {
    let z = *z;
    let item_key = item.name.clone();
    let display = item.display_name.clone();
    let disabled = item.disabled;
    let meta_text = format_item_meta(item);
    let remote_source_label = remote_source_name(&item.identity_match);
    let (badge_color, badge_label) = match_badge(&item.identity_match);

    let local_key = item_key.clone();
    let local_set_key = item_key.clone();
    let skip_key = item_key.clone();
    let skip_set_key = item_key.clone();
    let choices = state.choices;

    let mut actions = wrap_row(&z, 4.0).child(choice_button(
        &z,
        move || t!("profiles.migration_action_local"),
        move || {
            choices.with(|map| map.get(&local_key).copied() == Some(MigrationAction::ImportLocal))
        },
        move || {
            choices.update(|map| {
                map.insert(local_set_key.clone(), MigrationAction::ImportLocal);
            });
        },
    ));

    if let Some(source_name) = remote_source_label {
        let remote_key = item_key.clone();
        let remote_set_key = item_key.clone();
        actions = actions.child(choice_button(
            &z,
            move || t!("profiles.migration_action_remote", source = source_name),
            move || {
                choices.with(|map| {
                    map.get(&remote_key).copied() == Some(MigrationAction::MigrateRemote)
                })
            },
            move || {
                choices.update(|map| {
                    map.insert(remote_set_key.clone(), MigrationAction::MigrateRemote);
                });
            },
        ));
    }

    actions = actions.child(choice_button(
        &z,
        move || t!("profiles.migration_action_skip"),
        move || choices.with(|map| map.get(&skip_key).copied() == Some(MigrationAction::Skip)),
        move || {
            choices.update(|map| {
                map.insert(skip_set_key.clone(), MigrationAction::Skip);
            });
        },
    ));

    let mut header = wrap_row(&z, 6.0).child(pix(display, 12.0, TEXT, &z));
    if disabled {
        header = header.child(
            view()
                .px(scaled(&z, 5.0))
                .py(scaled(&z, 1.0))
                .bg(theme_color(SURFACE_RAISED))
                .border(scaled(&z, 1.0))
                .border_color(theme_color(BORDER_DIM))
                .child(pix(move || t!("status.disabled"), 10.0, TEXT_MUTED, &z)),
        );
    }
    header = header.child(
        view()
            .px(scaled(&z, 5.0))
            .py(scaled(&z, 1.0))
            .bg(theme_color(BG))
            .border(scaled(&z, 1.0))
            .border_color(theme_color(badge_color))
            .child(pix(badge_label, 10.0, badge_color, &z)),
    );

    let mut row = view()
        .flex_col()
        .gap(scaled(&z, 4.0))
        .p(scaled(&z, 8.0))
        .bg(theme_color(BG))
        .border(scaled(&z, 1.0))
        .border_color(theme_color(BORDER_DIM))
        .child(header);
    if !meta_text.is_empty() {
        row = row.child(pix(meta_text, 10.0, TEXT_MUTED, &z));
    }
    row.child(actions)
}

fn done_body(ui: &Ui, state: MigrationState, result: Arc<NativeMigrationResult>) -> View {
    let z = ui.zoom;
    let profile = result.profile_name.clone();
    let imported = result.imported_local.len();
    let skipped = result.skipped.len();
    let configs = result.copied_configs;
    let remote_count = result.remote_requests.len();
    let unresolved = state.queue_unresolved;
    let queue_busy = state.queue_busy;

    let mut body = view().flex_col().gap(scaled(&z, 8.0)).child(pix(
        move || {
            t!(
                "profiles.migration_done_summary",
                profile = profile.clone(),
                imported = imported,
                skipped = skipped,
                configs = configs
            )
        },
        12.0,
        ACCENT,
        &z,
    ));

    if remote_count > 0 {
        body = body.child(pix(
            move || t!("profiles.migration_remote_pending", count = remote_count),
            11.0,
            INFO,
            &z,
        ));
        for target in &result.remote_requests {
            let line = format!("• {}", format_remote_target(target));
            body = body.child(pix(line, 11.0, TEXT, &z));
        }
        body = body.child(when(
            move || !unresolved.with(Vec::is_empty),
            move || {
                let items = unresolved.with(|list| list.join(", "));
                pix(
                    move || t!("profiles.migration_queue_unresolved", items = items.clone()),
                    11.0,
                    WARN,
                    &z,
                )
            },
        ));
    }

    let queue_ui = ui.clone();
    let queue_targets = result.remote_requests.clone();
    let mut actions = wrap_row(&z, 8.0);
    if remote_count > 0 {
        actions = actions.child(dynamic(move || {
            let busy = queue_busy.get();
            let ui = queue_ui.clone();
            let targets = queue_targets.clone();
            primary_button(
                &z,
                move || t!("profiles.migration_queue_remote"),
                !busy,
                move || queue_remote_requests(&ui, state, targets.clone()),
            )
        }));
    }
    actions = actions.child(button(
        &z,
        move || t!("common.close"),
        true,
        move || state.close(),
    ));

    body.child(actions)
}

fn apply(ui: &Ui, state: MigrationState, plan: Arc<NativeMigrationPlan>) {
    if ui.mod_files_busy() || ui.profiles.is_busy() {
        ui.notice.set(t!("notice.busy"));
        return;
    }
    let new_profile_name = if plan.active_profile_name.is_some() {
        None
    } else {
        let trimmed = state.profile_name.get_untracked().trim().to_owned();
        if trimmed.is_empty() {
            Some(plan.suggested_profile_name.clone())
        } else {
            Some(trimmed)
        }
    };
    let choices: Vec<NativeMigrationChoice> = state
        .choices
        .get_untracked()
        .into_iter()
        .map(|(name, action)| NativeMigrationChoice { name, action })
        .collect();
    let req = NativeMigrationRequest {
        new_profile_name,
        choices,
        copy_config: state.copy_config.get_untracked(),
        overwrite_existing_config: state.overwrite_config.get_untracked(),
    };
    state.phase.set(MigrationPhase::Applying);
    let hub = ui.hub.clone();
    let worker_ui = ui.clone();
    ui.spawn_worker(async move {
        let result = blocking(move || {
            let mut hub = hub.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
            hub.apply_native_migration(req)
        })
        .await;
        match result {
            Ok(Ok(outcome)) => {
                worker_ui.profiles_refresh();
                worker_ui.refresh_mods();
                let remote_requests = outcome.remote_requests.clone();
                state.phase.set(MigrationPhase::Done(Arc::new(outcome)));
                if !remote_requests.is_empty() {
                    queue_remote_requests(&worker_ui, state, remote_requests);
                }
            }
            Ok(Err(error)) => state.phase.set(MigrationPhase::Error(error.to_string())),
            Err(error) => state.phase.set(MigrationPhase::Error(error.to_string())),
        }
    });
}

fn queue_remote_requests(ui: &Ui, state: MigrationState, targets: Vec<MigrationRemoteTarget>) {
    if targets.is_empty() || state.queue_busy.get_untracked() {
        return;
    }
    state.queue_busy.set(true);
    state.queue_unresolved.set(Vec::new());
    let needs_cur = targets
        .iter()
        .any(|target| matches!(target, MigrationRemoteTarget::Cur { .. }));
    let needs_ts = targets
        .iter()
        .any(|target| matches!(target, MigrationRemoteTarget::Thunderstore { .. }));
    let existing_cur = ui.cur_browser.catalog(&CurSourceKey::Official);
    let hub = ui.hub.clone();
    let worker_ui = ui.clone();
    ui.spawn_worker(async move {
        let resolved = blocking(move || {
            let (cur_registry, ts_packages) = {
                let hub = hub.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
                let cur_reg = needs_cur.then(|| hub.cur_registry());
                let ts = if needs_ts {
                    hub.thunderstore_catalogue().cached().unwrap_or_default()
                } else {
                    Vec::new()
                };
                (cur_reg, ts)
            };
            let cur_catalog = if !needs_cur {
                None
            } else if let Some(catalog) = existing_cur {
                Some(catalog)
            } else if let Some(registry) = cur_registry {
                registry
                    .cached_catalog()
                    .ok()
                    .flatten()
                    .or_else(|| registry.fetch_catalog().ok())
                    .map(Arc::new)
            } else {
                None
            };

            let mut queued = Vec::new();
            let mut unresolved = Vec::new();
            for target in targets {
                match target {
                    MigrationRemoteTarget::Cur { id, name, version } => {
                        let Some(catalog) = cur_catalog.clone() else {
                            unresolved.push(name);
                            continue;
                        };
                        let resolved_version = version.or_else(|| {
                            catalog
                                .summary(&id)
                                .and_then(|summary| summary.latest_version.clone())
                        });
                        let Some(version) = resolved_version else {
                            unresolved.push(name);
                            continue;
                        };
                        queued.push(BatchQueueItem {
                            key: format!("cur:official:{}", id.to_ascii_lowercase()),
                            name,
                            version: version.clone(),
                            source_label: "CUR",
                            source: BatchSource::Cur {
                                source: None,
                                catalog,
                                id,
                                version,
                            },
                        });
                    }
                    MigrationRemoteTarget::Thunderstore {
                        full_name,
                        name,
                        version,
                    } => {
                        let resolved_version = version.or_else(|| {
                            ts_packages
                                .iter()
                                .find(|pkg| pkg.full_name.eq_ignore_ascii_case(&full_name))
                                .and_then(|pkg| pkg.versions.first())
                                .map(|ver| ver.version_number.clone())
                        });
                        let Some(version) = resolved_version else {
                            unresolved.push(name);
                            continue;
                        };
                        queued.push(BatchQueueItem {
                            key: format!("thunderstore:{}", full_name.to_ascii_lowercase()),
                            name,
                            version: version.clone(),
                            source_label: "THUNDERSTORE",
                            source: BatchSource::Thunderstore {
                                id: full_name,
                                version,
                            },
                        });
                    }
                }
            }
            (queued, unresolved)
        })
        .await;

        state.queue_busy.set(false);
        if let Ok((queued, unresolved)) = resolved {
            state.queue_unresolved.set(unresolved);
            if !queued.is_empty() {
                worker_ui.batch_queue.update(|queue| {
                    for item in queued {
                        if !queue.iter().any(|existing| existing.key == item.key) {
                            queue.push(item);
                        }
                    }
                });
                worker_ui.batch_preview.set(None);
                worker_ui.preview_batch_queue();
            }
        }
    });
}

fn format_item_meta(item: &NativeMigrationItem) -> String {
    let mut parts = Vec::new();
    if item.name != item.display_name {
        parts.push(item.name.clone());
    }
    if let Some(guid) = item.guid.as_deref().filter(|s| !s.is_empty()) {
        parts.push(guid.to_owned());
    }
    if let Some(ver) = item.plugin_version.as_deref().filter(|s| !s.is_empty()) {
        parts.push(format!("v{ver}"));
    }
    parts.join(" · ")
}

fn remote_source_name(identity: &MigrationIdentityMatch) -> Option<&'static str> {
    match identity {
        MigrationIdentityMatch::Strong { target, .. }
        | MigrationIdentityMatch::Candidate { target, .. } => Some(match target {
            MigrationRemoteTarget::Cur { .. } => "CUR",
            MigrationRemoteTarget::Thunderstore { .. } => "Thunderstore",
        }),
        MigrationIdentityMatch::None => None,
    }
}

fn format_remote_target(target: &MigrationRemoteTarget) -> String {
    match target {
        MigrationRemoteTarget::Cur { name, version, .. } => match version {
            Some(ver) => format!("CUR: {name} ({ver})"),
            None => format!("CUR: {name}"),
        },
        MigrationRemoteTarget::Thunderstore { name, version, .. } => match version {
            Some(ver) => format!("Thunderstore: {name} ({ver})"),
            None => format!("Thunderstore: {name}"),
        },
    }
}

fn match_badge(identity: &MigrationIdentityMatch) -> (ColorRole, String) {
    match identity {
        MigrationIdentityMatch::Strong { target, .. } => (
            ACCENT,
            t!(
                "profiles.migration_match_strong",
                target = format_remote_target(target)
            ),
        ),
        MigrationIdentityMatch::Candidate { target, .. } => (
            INFO,
            t!(
                "profiles.migration_match_candidate",
                target = format_remote_target(target)
            ),
        ),
        MigrationIdentityMatch::None => (TEXT_MUTED, t!("profiles.migration_match_local")),
    }
}

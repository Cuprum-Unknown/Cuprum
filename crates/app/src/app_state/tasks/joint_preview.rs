use super::{TaskAction, TaskButton, TaskCard, TaskKind};
use crate::palette::*;
use cuprum_core::transactions::{DependencyState, PackageAction, TransactionPlan};
use nsh_core::prelude::*;

pub(super) fn card(
    result: Result<TransactionPlan, String>,
    busy: bool,
    rollback: bool,
) -> TaskCard {
    let cur = result.as_ref().is_ok_and(|plan| {
        plan.request
            .as_ref()
            .is_some_and(|(id, _)| id.starts_with(cuprum_core::cur::PREFIX))
    });
    let can_apply = result.as_ref().is_ok_and(|plan| {
        (rollback || plan.generation_active)
            && plan
                .changes
                .iter()
                .any(|change| change.action != PackageAction::Keep)
    });
    let mut buttons = vec![TaskButton {
        action: TaskAction::DismissJointPreview,
        label: t!("common.close"),
        enabled: !busy,
    }];
    if can_apply {
        buttons.insert(
            0,
            TaskButton {
                action: if rollback {
                    TaskAction::ApplyJointRollback
                } else {
                    TaskAction::ApplyJointPreview
                },
                label: if rollback {
                    t!("remote.joint_rollback")
                } else {
                    t!("remote.joint_apply")
                },
                enabled: !busy,
            },
        );
    }
    let (subtitle, lines) = match result {
        Ok(plan) => {
            let mut lines = Vec::new();
            for change in &plan.changes {
                if change.action == PackageAction::Keep {
                    continue;
                }
                let name = change
                    .after
                    .as_ref()
                    .or(change.before.as_ref())
                    .map(|entry| {
                        entry
                            .source
                            .as_deref()
                            .filter(|source| source.starts_with(cuprum_core::cur::PREFIX))
                            .unwrap_or(&entry.mod_id)
                    })
                    .unwrap_or("?");
                let old = change
                    .before
                    .as_ref()
                    .map(|e| e.version.as_str())
                    .unwrap_or("—");
                let new = change
                    .after
                    .as_ref()
                    .map(|e| e.version.as_str())
                    .unwrap_or("—");
                let action = match change.action {
                    PackageAction::Install => t!("remote.joint_install"),
                    PackageAction::Upgrade => t!("remote.update"),
                    PackageAction::Replace => t!("remote.joint_replace"),
                    _ => t!("remote.joint_change"),
                };
                let enabled_change = match (&change.before, &change.after) {
                    (Some(before), Some(after)) if before.enabled != after.enabled => {
                        if after.enabled {
                            t!("remote.joint_enable")
                        } else {
                            t!("remote.joint_disable")
                        }
                    }
                    _ => action,
                };
                lines.push((format!("{name}: {old} → {new} · {enabled_change}"), TEXT));
            }
            for path in &plan.unmanaged {
                let name = path
                    .file_name()
                    .map(|name| name.to_string_lossy().into_owned())
                    .unwrap_or_default();
                lines.push((format!("{} · {name}", t!("remote.joint_unmanaged")), TEXT_MUTED));
            }
            if lines.is_empty() {
                lines.push((t!("remote.joint_no_changes"), TEXT_MUTED));
            }
            for edge in plan.dependencies {
                if let Some(evidence) = match edge.state {
                    DependencyState::ExternalVerified { evidence } => Some(evidence),
                    DependencyState::Matched { provider }
                        if edge.requirement.starts_with(cuprum_core::cur::PREFIX) =>
                    {
                        Some(
                            plan.after
                                .entries
                                .iter()
                                .find(|entry| entry.mod_id == provider)
                                .and_then(|entry| entry.source.clone())
                                .unwrap_or(provider),
                        )
                    }
                    _ => None,
                } {
                    lines.push((
                        format!("{} → {} · {evidence}", edge.dependent, edge.requirement),
                        TEXT_MUTED,
                    ));
                }
            }
            (
                t!(
                    "dependency.thunderstore_profile",
                    profile = plan.before.name
                ),
                lines,
            )
        }
        Err(error) => (t!("remote.joint_unsolved"), vec![(error, DANGER)]),
    };
    let copy_details = lines
        .iter()
        .map(|(line, _)| line.as_str())
        .collect::<Vec<_>>()
        .join("\n");
    TaskCard {
        key: "joint-preview".into(),
        kind: TaskKind::Dependency,
        title: if rollback {
            t!("remote.joint_rollback")
        } else if cur {
            t!("cur.transaction")
        } else {
            t!("remote.joint_preview")
        },
        subtitle,
        lines,
        progress: None,
        status: if can_apply {
            t!("remote.joint_apply_warning")
        } else {
            t!("remote.joint_read_only")
        },
        buttons,
        busy,
        copy_details: Some(copy_details),
    }
}

pub(super) fn gc_card(
    result: Result<cuprum_core::hub::StoreGcPlan, String>,
    busy: bool,
) -> TaskCard {
    let mut buttons = vec![TaskButton {
        action: TaskAction::DismissStoreGc,
        label: t!("common.close"),
        enabled: !busy,
    }];
    let (subtitle, lines, status) = match result {
        Ok(plan) => {
            if !plan.candidates.is_empty() {
                buttons.insert(
                    0,
                    TaskButton {
                        action: TaskAction::ApplyStoreGc,
                        label: t!("remote.gc_apply"),
                        enabled: !busy,
                    },
                );
            }
            let mut lines = vec![(plan.root.display().to_string(), TEXT_MUTED)];
            lines.extend(
                plan.game_roots
                    .iter()
                    .map(|root| (root.display().to_string(), TEXT_MUTED)),
            );
            lines.extend(plan.candidates.iter().map(|candidate| {
                (
                    format!(
                        "{} @ {} · {}",
                        candidate.item.mod_id,
                        candidate.item.version,
                        super::bytes_label(candidate.item.size_bytes)
                    ),
                    TEXT,
                )
            }));
            (
                t!(
                    "remote.gc_summary",
                    count = plan.candidates.len(),
                    size = super::bytes_label(plan.reclaimable_bytes),
                    protected = plan.protected_versions
                ),
                lines,
                t!("remote.gc_warning"),
            )
        }
        Err(error) => (
            t!("remote.joint_unsolved"),
            vec![(error, DANGER)],
            String::new(),
        ),
    };
    TaskCard {
        key: "store-gc".into(),
        kind: TaskKind::Dependency,
        title: t!("remote.gc_preview"),
        subtitle,
        lines,
        progress: None,
        status,
        buttons,
        busy,
        copy_details: None,
    }
}

use super::{TaskAction, TaskButton, TaskCard, TaskKind};
use crate::palette::*;
use cuprum_core::transactions::{DependencyState, PackageAction, TransactionPlan};
use nsh_core::prelude::*;

pub(super) fn card(result: Result<TransactionPlan, String>) -> TaskCard {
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
                    .map(|entry| entry.mod_id.as_str())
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
                    _ => t!("remote.joint_change"),
                };
                lines.push((format!("{name}: {old} → {new} · {action}"), TEXT));
            }
            if lines.is_empty() {
                lines.push((t!("remote.joint_no_changes"), TEXT_MUTED));
            }
            for edge in plan.dependencies {
                if let DependencyState::ExternalVerified { evidence } = edge.state {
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
        title: t!("remote.joint_preview"),
        subtitle,
        lines,
        progress: None,
        status: t!("remote.joint_read_only"),
        buttons: vec![TaskButton {
            action: TaskAction::DismissJointPreview,
            label: t!("common.close"),
            enabled: true,
        }],
        busy: false,
        copy_details: Some(copy_details),
    }
}

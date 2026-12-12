use super::{TaskAction, TaskButton, TaskCard, TaskKind};
use crate::palette::*;
use cuprum_core::transactions::{DependencyState, PackageAction, TransactionPlan};
use nsh_core::prelude::*;

pub(super) fn card(
    result: Result<TransactionPlan, String>,
    busy: bool,
    position: Option<(usize, usize)>,
) -> TaskCard {
    let rollback = position.is_some();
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
                } else if cur {
                    t!("cur.confirm_changes")
                } else {
                    t!("remote.joint_apply")
                },
                enabled: !busy,
            },
        );
    }
    if let Some((index, total)) = position {
        if index > 0 {
            buttons.push(TaskButton {
                action: TaskAction::SelectRollback(index - 1),
                label: t!("remote.rollback_newer"),
                enabled: !busy,
            });
        }
        if index + 1 < total {
            buttons.push(TaskButton {
                action: TaskAction::SelectRollback(index + 1),
                label: t!("remote.rollback_older"),
                enabled: !busy,
            });
        }
    }
    let mut dependency_evidence = Vec::new();
    let (mut subtitle, lines) = match result {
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
                    PackageAction::Remove => t!("remote.joint_remove"),
                    PackageAction::Downgrade => t!("remote.joint_downgrade"),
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
                lines.push((
                    format!("{} · {name}", t!("remote.joint_unmanaged")),
                    TEXT_MUTED,
                ));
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
                    dependency_evidence.push(format!(
                        "{} → {} · {evidence}",
                        edge.dependent, edge.requirement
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
        Err(message) if position == Some((0, 0)) => (String::new(), vec![(message, TEXT_MUTED)]),
        Err(error) => (t!("remote.joint_unsolved"), vec![(error, DANGER)]),
    };
    if let Some((index, total)) = position
        && total > 0
    {
        subtitle = format!("{} · {}/{}", subtitle, index + 1, total);
    }
    let evidence_heading =
        (!dependency_evidence.is_empty()).then(|| t!("task.verified_dependencies"));
    let copy_details = lines
        .iter()
        .map(|(line, _)| line.as_str())
        .chain(evidence_heading.as_deref())
        .chain(dependency_evidence.iter().map(String::as_str))
        .collect::<Vec<_>>()
        .join("\n");
    TaskCard {
        key: "joint-preview".into(),
        kind: TaskKind::Dependency,
        title: if rollback {
            t!("remote.joint_rollback_preview")
        } else if cur {
            t!("cur.transaction")
        } else {
            t!("remote.joint_preview")
        },
        subtitle,
        lines,
        progress: None,
        status: if rollback && can_apply {
            t!("remote.rollback_warning")
        } else if can_apply {
            t!("remote.joint_apply_warning")
        } else {
            t!("remote.joint_read_only")
        },
        buttons,
        busy,
        dependency_evidence,
        copy_details: Some(copy_details),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cuprum_core::cur::BRIDGE_ID;
    use cuprum_core::profiles::{Profile, ProfileEntry};
    use cuprum_core::transactions::DependencyEdge;

    #[component]
    fn CardTestRoot() -> impl IntoElement {
        view()
    }

    fn with_card_environment(check: impl Fn() + Send + Sync + 'static) {
        let mut core = nsh_core::Core::new(nsh_core::ApproxTextEngine, size(px(800.0), px(600.0)));
        core.set_environment(Default::default());
        core.mount_root(&nsh_core::element::Root::new::<CardTestRoot>(move || {
            check();
            Default::default()
        }));
    }

    #[test]
    fn rollback_offers_navigation_and_requires_an_actual_change() {
        with_card_environment(|| {
            let empty = card(Err(t!("remote.rollback_empty")), false, Some((0, 0)));
            assert_eq!(empty.buttons.len(), 1);
            let before = Profile::new("A");
            let mut after = before.clone();
            after.entries.push(ProfileEntry {
                mod_id: "Example".into(),
                version: "1".into(),
                ..Default::default()
            });
            let plan = TransactionPlan::between(&before, &after);
            let middle = card(plan.clone(), false, Some((1, 3)));
            assert!(middle.subtitle.contains("2/3"));
            assert!(matches!(
                middle.buttons[0].action,
                TaskAction::ApplyJointRollback
            ));
            for index in [0, 2] {
                assert!(
                    middle
                        .buttons
                        .iter()
                        .any(|b| b.action == TaskAction::SelectRollback(index))
                );
            }
            let busy = card(plan, true, Some((0, 2)));
            assert!(busy.buttons.iter().all(|button| !button.enabled));
        });
    }

    #[test]
    fn cleanup_translations_interpolate_values() {
        use nsh_core::i18n::Translations;

        let cases = [
            (
                "remote.gc_summary",
                &["count", "size", "protected", "history"][..],
            ),
            ("remote.gc_history", &["path", "count", "size"][..]),
            ("remote.gc_done", &["count", "history"][..]),
        ];
        let locales = [
            ("en", include_str!("../../../../../locales/en.yml")),
            ("ja", include_str!("../../../../../locales/ja.yml")),
            ("zh-CN", include_str!("../../../../../locales/zh-CN.yml")),
        ];
        for (locale, source) in locales {
            let messages = cases.map(|(key, _)| {
                let prefix = format!("{key}: ");
                let template = source
                    .lines()
                    .find_map(|line| line.strip_prefix(&prefix))
                    .unwrap();
                (key.to_owned(), template.trim_matches('"').to_owned())
            });
            let translations = Translations::from_map(
                [(locale.to_owned(), messages.into_iter().collect())].into(),
            );
            for (key, parameters) in cases {
                let args: Vec<_> = parameters
                    .iter()
                    .map(|&name| (name, format!("[{name}]")))
                    .collect();
                let text = translations.translate(locale, key, &args);
                for (_, value) in args {
                    assert!(text.contains(&value), "{locale} {key}: {text}");
                }
            }
        }
    }

    #[test]
    fn empty_cleanup_has_no_destructive_action() {
        with_card_environment(|| {
            let plan = cuprum_core::hub::StoreGcPlan {
                root: "Store".into(),
                candidates: Vec::new(),
                history: Vec::new(),
                reclaimable_bytes: 0,
                protected_versions: 1,
                game_roots: Vec::new(),
            };
            let preview = gc_card(Ok(plan), false);
            assert!(matches!(preview.kind, TaskKind::Cleanup));
            assert_eq!(preview.buttons.len(), 1);
            assert!(matches!(
                preview.buttons[0].action,
                TaskAction::DismissStoreGc
            ));
        });
    }

    #[test]
    fn cur_preview_separates_changed_packages_from_verified_dependencies() {
        let mut before = Profile::new("Default");
        before.entries.push(ProfileEntry {
            mod_id: "CuprumBridge".into(),
            source: Some("cuprum:bridge".into()),
            version: "0.1.1".into(),
            enabled: true,
            ..Default::default()
        });
        let mut after = before.clone();
        after.entries[0].source = Some(BRIDGE_ID.into());
        after.entries[0].version = "0.1.2".into();
        let mut plan = TransactionPlan::between(&before, &after).unwrap();
        plan.generation_active = true;
        plan.request = Some((BRIDGE_ID.into(), "0.1.2".into()));
        plan.dependencies = vec![DependencyEdge {
            dependent: "unchanged-thunderstore-mod".into(),
            requirement: "BepInEx-BepInExPack-5.4.2305".into(),
            state: DependencyState::ExternalVerified {
                evidence: "BepInEx-BepInExPack-5.4.2305".into(),
            },
        }];

        with_card_environment(move || {
            let preview = card(Ok(plan.clone()), false, None);
            assert_eq!(preview.lines.len(), 1);
            assert!(preview.lines[0].0.contains("0.1.1 → 0.1.2"));
            assert_eq!(preview.dependency_evidence.len(), 1);
            let evidence = &preview.dependency_evidence[0];
            assert!(evidence.contains("unchanged-thunderstore-mod"));
            assert!(preview.copy_details.unwrap().contains(evidence));
            assert_eq!(preview.buttons[0].label, t!("cur.confirm_changes"));
        });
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
    let mut copy_details = None;
    let (subtitle, lines, status) = match result {
        Ok(plan) => {
            if !plan.candidates.is_empty() || !plan.history.is_empty() {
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
            let mut details = Vec::new();
            for runtime in &plan.history {
                lines.push((
                    t!(
                        "remote.gc_history",
                        path = runtime.root.display(),
                        count = runtime.files.len(),
                        size = super::bytes_label(runtime.bytes)
                    ),
                    TEXT,
                ));
                details.extend(
                    runtime
                        .files
                        .iter()
                        .map(|path| runtime.root.join(path).display().to_string()),
                );
            }
            if !details.is_empty() {
                copy_details = Some(details.join("\n"));
            }
            (
                t!(
                    "remote.gc_summary",
                    count = plan.candidates.len(),
                    size = super::bytes_label(plan.reclaimable_bytes),
                    protected = plan.protected_versions,
                    history = super::bytes_label(plan.history.iter().map(|item| item.bytes).sum())
                ),
                lines,
                t!("remote.gc_warning"),
            )
        }
        Err(error) => (
            t!("remote.gc_preview_failed"),
            vec![(error, DANGER)],
            String::new(),
        ),
    };
    TaskCard {
        key: "store-gc".into(),
        kind: TaskKind::Cleanup,
        title: t!("remote.gc_preview"),
        subtitle,
        lines,
        progress: None,
        status,
        buttons,
        busy,
        dependency_evidence: Vec::new(),
        copy_details,
    }
}

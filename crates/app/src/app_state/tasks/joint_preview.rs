use super::{TaskAction, TaskButton, TaskCard, TaskKind};
use crate::palette::*;
use cuprum_core::cur::{PackageKind, SourceOrigin};
use cuprum_core::transactions::{DependencyState, PackageAction, TransactionPlan};
use nsh_core::prelude::*;
use std::collections::BTreeMap;
use std::path::PathBuf;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Preview {
    Install,
    Enable,
    Rollback((usize, usize)),
}

pub(super) fn card(
    result: Result<TransactionPlan, String>,
    busy: bool,
    preview: Preview,
) -> TaskCard {
    card_with_manual(result, busy, preview, &BTreeMap::new())
}

pub(super) fn card_with_manual(
    result: Result<TransactionPlan, String>,
    busy: bool,
    preview: Preview,
    manual_files: &BTreeMap<String, PathBuf>,
) -> TaskCard {
    let rollback = matches!(preview, Preview::Rollback(_));
    let enable = preview == Preview::Enable;
    let force = result
        .as_ref()
        .is_ok_and(|plan| plan.pending_mismatches().next().is_some());
    let cur = result.as_ref().is_ok_and(|plan| {
        plan.request
            .as_ref()
            .is_some_and(|(id, _)| id.starts_with(cuprum_core::cur::PREFIX))
    });
    let missing_manual = result.as_ref().is_ok_and(|plan| {
        plan.cur_recipes
            .iter()
            .flat_map(|recipe| recipe.manual_sources())
            .any(|source| !manual_files.contains_key(&source.id))
    });
    let can_apply = result.as_ref().is_ok_and(|plan| {
        (rollback || plan.generation_active)
            && plan
                .changes
                .iter()
                .any(|change| change.action != PackageAction::Keep)
    });
    let mut buttons = vec![TaskButton {
        action: if enable {
            TaskAction::DismissEnable
        } else {
            TaskAction::DismissJointPreview
        },
        label: t!("common.close"),
        enabled: !busy,
    }];
    if let Ok(plan) = &result {
        for (index, source) in plan
            .cur_recipes
            .iter()
            .flat_map(|recipe| recipe.manual_sources())
            .enumerate()
        {
            let hint = match &source.origin {
                SourceOrigin::Manual { filename_hint, .. } => filename_hint.clone(),
                SourceOrigin::Https { .. } => source.id.clone(),
            };
            buttons.push(TaskButton {
                action: TaskAction::PickCurManualSource(index),
                label: t!("cur.pick_manual_source", hint = hint),
                enabled: !busy,
            });
        }
    }
    if can_apply {
        buttons.insert(
            0,
            TaskButton {
                action: match preview {
                    Preview::Rollback(_) => TaskAction::ApplyJointRollback,
                    Preview::Enable => TaskAction::ConfirmEnable,
                    Preview::Install => TaskAction::ApplyJointPreview,
                },
                label: if rollback {
                    t!("remote.joint_rollback")
                } else if enable {
                    t!("remote.force_enable")
                } else if force {
                    t!("remote.force_install")
                } else {
                    t!("remote.joint_apply")
                },
                enabled: !busy && !missing_manual,
            },
        );
    }
    if let Preview::Rollback((index, total)) = preview {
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
                let line = if enable {
                    format!("{name} @ {new}")
                } else {
                    format!("{name}: {old} → {new} · {enabled_change}")
                };
                lines.push((line, TEXT));
            }
            for host in &plan.cur_external_hosts {
                lines.push((t!("cur.external_host_warning", host = host.clone()), DANGER));
            }
            for recipe in &plan.cur_recipes {
                if recipe.package.kind == PackageKind::Metapack {
                    lines.push((t!("cur.recipe_metapack"), TEXT_MUTED));
                } else if let Some(dir) = recipe.plugin_directory() {
                    lines.push((t!("cur.recipe_directory", dir = dir.to_owned()), TEXT_MUTED));
                }
                for source in recipe.manual_sources() {
                    let hint = match &source.origin {
                        SourceOrigin::Manual { filename_hint, .. } => filename_hint.clone(),
                        SourceOrigin::Https { .. } => source.id.clone(),
                    };
                    if let Some(selected) = manual_files.get(&source.id) {
                        let name = selected
                            .file_name()
                            .map(|n| n.to_string_lossy().into_owned())
                            .unwrap_or_else(|| selected.display().to_string());
                        lines.push((t!("cur.manual_source_selected", file = name), TEXT_MUTED));
                    } else {
                        lines.push((t!("cur.manual_source_missing", hint = hint), DANGER));
                    }
                }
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
            if force {
                lines.push((t!("remote.force_warning"), DANGER));
            }
            for edge in plan.pending_mismatches() {
                if let DependencyState::VersionMismatch { installed, .. } = &edge.state {
                    lines.push((
                        t!(
                            "remote.force_mismatch",
                            name = edge.dependent.clone(),
                            required = edge.requirement.clone(),
                            installed = installed.clone()
                        ),
                        DANGER,
                    ));
                }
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
        Err(message) if preview == Preview::Rollback((0, 0)) => {
            (String::new(), vec![(message, TEXT_MUTED)])
        }
        Err(error) => (t!("remote.joint_unsolved"), vec![(error, DANGER)]),
    };
    if let Preview::Rollback((index, total)) = preview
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
        key: if enable {
            "enable-preview"
        } else {
            "joint-preview"
        }
        .into(),
        kind: TaskKind::Dependency,
        title: if enable {
            t!("remote.joint_enable")
        } else if rollback {
            t!("remote.joint_rollback_preview")
        } else if cur {
            t!("cur.transaction")
        } else {
            t!("remote.joint_preview")
        },
        subtitle,
        lines,
        progress: None,
        status: if enable {
            String::new()
        } else if rollback && can_apply {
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
            let empty = card(
                Err(t!("remote.rollback_empty")),
                false,
                Preview::Rollback((0, 0)),
            );
            assert_eq!(empty.buttons.len(), 1);
            let before = Profile::new("A");
            let mut after = before.clone();
            after.entries.push(ProfileEntry {
                mod_id: "Example".into(),
                version: "1".into(),
                ..Default::default()
            });
            let plan = TransactionPlan::between(&before, &after);
            let middle = card(plan.clone(), false, Preview::Rollback((1, 3)));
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
            let busy = card(plan, true, Preview::Rollback((0, 2)));
            assert!(busy.buttons.iter().all(|button| !button.enabled));
        });
    }

    #[test]
    fn task_translations_interpolate_values() {
        use nsh_core::i18n::Translations;

        let cases = [
            (
                "remote.force_mismatch",
                &["name", "required", "installed"][..],
            ),
            (
                "remote.gc_summary",
                &["count", "size", "protected", "history"][..],
            ),
            ("remote.gc_history", &["path", "count", "size"][..]),
            ("remote.gc_done", &["count", "history"][..]),
            ("cur.external_host_warning", &["host"][..]),
            ("cur.recipe_directory", &["dir"][..]),
            ("cur.manual_source_missing", &["hint"][..]),
            ("cur.manual_source_selected", &["file"][..]),
            ("cur.pick_manual_source", &["hint"][..]),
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
    fn mismatched_pin_requires_explicit_force_button_and_shows_both_versions() {
        let mut before = Profile::new("Default");
        before.entries.push(ProfileEntry {
            mod_id: "CUCoreLib".into(),
            source: Some("thunderstore:Jimmyking-CUCoreLib".into()),
            version: "1.2.0".into(),
            enabled: true,
            ..Default::default()
        });
        let mut after = before.clone();
        after.entries.push(ProfileEntry {
            mod_id: "Addon".into(),
            source: Some("thunderstore:Test-Addon".into()),
            dependencies: vec!["Jimmyking-CUCoreLib-1.1.0".into()],
            version: "1.0.0".into(),
            enabled: true,
            ..Default::default()
        });
        let mut plan = TransactionPlan::between(&before, &after).unwrap();
        plan.generation_active = true;
        with_card_environment(move || {
            let messages = include_str!("../../../../../locales/en.yml")
                .lines()
                .filter(|line| line.starts_with("remote.force_"))
                .filter_map(|line| line.split_once(": "))
                .map(|(key, value)| (key.to_owned(), value.trim_matches('"').to_owned()))
                .collect();
            nsh_core::i18n::add_translations([("en".into(), messages)].into());
            let preview = card(Ok(plan.clone()), false, Preview::Install);
            assert_eq!(preview.buttons[0].label, "Force install");
            let mut disabled = plan.after.clone();
            disabled.entries[1].enabled = false;
            let mut toggle = TransactionPlan::between(&disabled, &plan.after).unwrap();
            toggle.generation_active = true;
            let enable = card(Ok(toggle.clone()), false, Preview::Enable);
            assert_eq!(enable.buttons[0].label, "Force enable");
            assert!(matches!(
                enable.buttons[0].action,
                TaskAction::ConfirmEnable
            ));
            assert!(matches!(
                enable.buttons[1].action,
                TaskAction::DismissEnable
            ));
            assert!(
                card(Ok(toggle), true, Preview::Enable)
                    .buttons
                    .iter()
                    .all(|b| !b.enabled)
            );

            let mut known = plan.clone();
            known.before = plan.after.clone();
            known.after.entries[1].version = "1.1.0".into();
            known
                .before
                .accepted_mismatches
                .insert(cuprum_core::profiles::DependencyException {
                    dependent: "thunderstore:Test-Addon".into(),
                    requirement: "Jimmyking-CUCoreLib-1.1.0".into(),
                    provider: "thunderstore:Jimmyking-CUCoreLib".into(),
                    installed: "1.2.0".into(),
                });
            let mut update = TransactionPlan::between(&known.before, &known.after).unwrap();
            update.generation_active = true;
            let ordinary = card(Ok(update), false, Preview::Install);
            assert_eq!(ordinary.buttons[0].label, t!("remote.joint_apply"));
            assert!(
                !ordinary
                    .lines
                    .iter()
                    .any(|(line, _)| line.contains("Jimmyking-CUCoreLib-1.1.0"))
            );
            assert!(preview.dependency_evidence.is_empty());
            assert!(
                preview
                    .lines
                    .iter()
                    .any(|(line, _)| line.contains("Jimmyking-CUCoreLib-1.1.0")
                        && line.contains("1.2.0"))
            );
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
            let preview = card(Ok(plan.clone()), false, Preview::Install);
            assert_eq!(preview.lines.len(), 1);
            assert!(preview.lines[0].0.contains("0.1.1 → 0.1.2"));
            assert_eq!(preview.dependency_evidence.len(), 1);
            let evidence = &preview.dependency_evidence[0];
            assert!(evidence.contains("unchanged-thunderstore-mod"));
            assert!(preview.copy_details.unwrap().contains(evidence));
            assert_eq!(preview.buttons[0].label, t!("remote.joint_apply"));
        });
    }

    #[test]
    fn cur_local_recipe_preview_highlights_external_hosts_and_gates_manual_files() {
        let sha = "a".repeat(64);
        let toml = format!(
            r#"
[package]
id = "cur:local/alice/demo"
version = "1.0.0"
kind = "assets"
name = "Demo"
upstream = "https://mods.example.org/demo"
license = "MIT"

[[sources]]
id = "ext"
kind = "file"
filename = "a.png"
sha256 = "{sha}"
[sources.origin]
type = "https"
url = "https://mods.example.org/files/a.png"

[[sources]]
id = "local_zip"
kind = "archive"
format = "zip"
sha256 = "{sha}"
[sources.origin]
type = "manual"
page_url = "https://mods.example.org/download"
filename_hint = "demo.zip"

[[install]]
from = "ext"
target = "plugins"
directory = "DemoDir"

[[install]]
from = "local_zip"
target = "plugins"
directory = "DemoDir"
"#
        );
        let recipe = cuprum_core::cur::Recipe::parse_toml(&toml).unwrap();
        let before = Profile::new("Default");
        let mut after = before.clone();
        after.entries.push(ProfileEntry {
            mod_id: recipe.store_id(),
            version: recipe.version_key(),
            source: Some(recipe.package.id.clone()),
            ..Default::default()
        });
        let mut plan = TransactionPlan::between(&before, &after).unwrap();
        plan.generation_active = true;
        plan.request = Some((recipe.package.id.clone(), recipe.version_key()));
        plan.cur_external_hosts = recipe.external_hosts();
        plan.cur_recipes.push(recipe);

        with_card_environment(move || {
            let missing =
                card_with_manual(Ok(plan.clone()), false, Preview::Install, &BTreeMap::new());
            assert!(!missing.buttons[0].enabled);
            assert!(missing.lines.iter().any(|(line, color)| {
                *line == t!("cur.external_host_warning", host = "mods.example.org")
                    && *color == DANGER
            }));
            assert!(
                missing
                    .buttons
                    .iter()
                    .any(|b| b.action == TaskAction::PickCurManualSource(0))
            );
            let supplied = BTreeMap::from([("local_zip".into(), PathBuf::from("/tmp/demo.zip"))]);
            let ready = card_with_manual(Ok(plan.clone()), false, Preview::Install, &supplied);
            assert!(ready.buttons[0].enabled);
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

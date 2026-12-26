//! Pending task cards, live download progress and the poller behind the task drawer.

use super::batch::{BatchPhase, selected_count, updatable_count};
use super::install::{DependencyPrompt, PendingInstall};
use super::reports::{self, Operation};
use super::state::Ui;
use super::task_issues::{blocker_cards, failure_cards};
use crate::palette::*;
use cuprum_core::hub::BepInExInstall;
use cuprum_core::install::FileAction;
use cuprum_core::mods::IssueKind;
use cuprum_core::network::DownloadProgress;
use nsh_core::prelude::*;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard, OnceLock};
use std::time::Duration;

mod joint_preview;

const POLL_MS: u64 = 120;
const BYTE_UNITS: [&str; 4] = ["B", "KiB", "MiB", "GiB"];

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum TaskKind {
    Install,
    Dependency,
    Cleanup,
    BepInEx,
    Batch,
    Download,
    Blocker,
    Failure,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum TaskSection {
    Attention,
    Progress,
    Failed,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum TaskAction {
    Apply,
    Discard,
    DismissDependencies,
    DismissJointPreview,
    ConfirmEnable,
    DismissEnable,
    ApplyStoreGc,
    DismissStoreGc,
    ApplyJointPreview,
    PickCurManualSource(usize),
    CancelJointPreparation,
    ApplyJointRollback,
    SelectRollback(usize),
    ApplyBepInEx,
    CancelBepInEx,
    UpdateSelected,
    UpdateAll,
    OpenPage(&'static str),
    RetryGame,
    DismissFailure(&'static str),
    DismissReport(Operation),
    ToggleReportDetails(Operation),
    OpenMultiplayerSettings,
    OpenProfileSetup,
    TryCompatibleVersion,
    RefreshConflictCatalogue,
    RetryThunderstorePreview,
}

#[derive(Clone, PartialEq, Eq)]
pub struct TaskButton {
    pub action: TaskAction,
    pub label: String,
    pub enabled: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct TaskProgress {
    pub written: u64,
    pub total: Option<u64>,
}

impl TaskProgress {
    pub fn fraction(&self) -> f32 {
        match self.total {
            Some(total) if total > 0 => (self.written as f32 / total as f32).clamp(0.02, 1.0),
            _ => 1.0,
        }
    }

    pub fn percent(&self) -> Option<u32> {
        match self.total {
            Some(total) if total > 0 => {
                let percent = self.written.saturating_mul(100) / total;
                Some(percent.min(100) as u32)
            }
            _ => None,
        }
    }
}

#[derive(Clone, PartialEq, Eq)]
pub struct TaskCard {
    pub key: String,
    pub kind: TaskKind,
    pub title: String,
    pub subtitle: String,
    pub lines: Vec<(String, ColorRole)>,
    pub progress: Option<TaskProgress>,
    pub status: String,
    pub buttons: Vec<TaskButton>,
    pub busy: bool,
    pub dependency_evidence: Vec<String>,
    pub copy_details: Option<String>,
}

impl TaskCard {
    pub fn section(&self) -> TaskSection {
        match self.kind {
            TaskKind::Failure => TaskSection::Failed,
            TaskKind::Download => TaskSection::Progress,
            _ if self.busy => TaskSection::Progress,
            _ => TaskSection::Attention,
        }
    }
}

#[derive(Clone, PartialEq, Eq)]
pub struct DownloadTrack {
    pub id: u64,
    pub label: String,
    pub written: u64,
    pub total: Option<u64>,
}

static DOWNLOADS: OnceLock<Mutex<Vec<DownloadTrack>>> = OnceLock::new();
static NEXT_ID: AtomicU64 = AtomicU64::new(1);

fn downloads() -> MutexGuard<'static, Vec<DownloadTrack>> {
    DOWNLOADS
        .get_or_init(|| Mutex::new(Vec::new()))
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn download_snapshot() -> Vec<DownloadTrack> {
    downloads().clone()
}

pub struct DownloadTracker {
    id: u64,
}

impl DownloadTracker {
    pub fn start(label: impl Into<String>) -> Self {
        let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
        downloads().push(DownloadTrack {
            id,
            label: label.into(),
            written: 0,
            total: None,
        });
        Self { id }
    }

    pub fn report(&mut self, progress: DownloadProgress) {
        if let Some(track) = downloads().iter_mut().find(|item| item.id == self.id) {
            track.written = progress.written;
            track.total = progress.total;
        }
    }
}

impl Drop for DownloadTracker {
    fn drop(&mut self) {
        downloads().retain(|item| item.id != self.id);
    }
}

pub fn bytes_label(bytes: u64) -> String {
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit < BYTE_UNITS.len() - 1 {
        value /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{} {}", bytes, BYTE_UNITS[unit])
    } else {
        format!("{:.1} {}", value, BYTE_UNITS[unit])
    }
}

pub fn attention_count(ui: &Ui) -> usize {
    let mut count = blocker_cards(ui).len() + ui.task_failures.get().len() + ui.reports.get().len();
    count += usize::from(ui.enable_preview.with(Option::is_some));
    count += usize::from(ui.joint_preview.get().is_some());
    count += usize::from(ui.store_gc.get().is_some());
    count += usize::from(ui.dependency_prompt.get().is_some() && ui.remote_busy.get().is_none());
    count += usize::from(ui.pending_install.get().is_some() && !ui.apply_running.get());
    count += usize::from(ui.bepinex_pending.get().is_some() && !ui.bepinex_busy.get());
    count
}

pub fn cards(ui: &Ui) -> Vec<TaskCard> {
    let mut cards = blocker_cards(ui);
    if let Some(result) = ui.store_gc.get() {
        cards.push(joint_preview::gc_card(
            result,
            ui.mod_files_busy() || ui.profiles.is_busy(),
        ));
    }
    if let Some(plan) = ui.enable_preview.get() {
        cards.push(joint_preview::card(
            Ok(plan),
            ui.mod_files_busy() || ui.profiles.is_busy() || ui.dependency_prompt.get().is_some(),
            joint_preview::Preview::Enable,
        ));
    }
    if let Some(result) = ui.joint_preview.get() {
        let manual_files = ui.cur_manual_files.get();
        let mut card = joint_preview::card_with_manual(
            result,
            ui.mod_files_busy() || ui.profiles.is_busy(),
            ui.joint_rollback.with(|value| {
                value.as_ref().map_or(joint_preview::Preview::Install, |r| {
                    joint_preview::Preview::Rollback(r.position())
                })
            }),
            &manual_files,
        );
        if ui.remote_busy.get() == Some(super::state::RemoteWork::JointApply) {
            card.buttons.push(TaskButton {
                action: TaskAction::CancelJointPreparation,
                label: t!("remote.joint_cancel"),
                enabled: true,
            });
        }
        cards.push(card);
    }
    if let Some(prompt) = ui.dependency_prompt.get() {
        cards.push(dependency_card(&prompt));
    }
    if let Some(pending) = ui.pending_install.get() {
        cards.push(install_card(ui, &pending));
    }
    if let Some(install) = ui.bepinex_pending.get() {
        cards.push(bepinex_card(ui, &install));
    }
    if let Some(card) = batch_card(ui) {
        cards.push(card);
    }
    for track in ui.downloads.get() {
        cards.push(download_card(&track));
    }
    cards.extend(failure_cards(ui));
    cards.extend(reports::cards(ui));
    if let Some(focus) = ui.task_focus.get()
        && let Some(index) = cards.iter().position(|card| card.key == focus)
    {
        cards[..=index].rotate_right(1);
    }
    cards
}

fn file_summary(replaced: usize, created: usize) -> String {
    let files = replaced + created;
    t!(
        "task.files_summary",
        files = files,
        replaced = replaced,
        created = created
    )
}

fn dependency_card(prompt: &DependencyPrompt) -> TaskCard {
    let mut lines = Vec::new();
    for issue in &prompt.issues {
        let line = match issue.kind {
            IssueKind::Missing => match issue.minimum_version.as_deref() {
                Some(version) => (
                    t!(
                        "dependency.missing_version",
                        name = issue.name.clone(),
                        version = version.to_owned()
                    ),
                    DANGER,
                ),
                None => (t!("dependency.missing", name = issue.name.clone()), DANGER),
            },
            IssueKind::Outdated => (
                t!(
                    "dependency.outdated",
                    name = issue.name.clone(),
                    required = issue.minimum_version.clone().unwrap_or_default(),
                    installed = issue
                        .installed_version
                        .clone()
                        .unwrap_or_else(|| t!("common.none"))
                ),
                WARN,
            ),
        };
        lines.push(line);
    }
    lines.push((t!("dependency.manual"), TEXT_MUTED));
    TaskCard {
        key: String::from("dependency"),
        kind: TaskKind::Dependency,
        title: t!("task.dependency_title"),
        subtitle: t!("task.dependency_meta", count = prompt.issues.len()),
        lines,
        progress: None,
        status: String::new(),
        buttons: vec![TaskButton {
            action: TaskAction::DismissDependencies,
            label: t!("common.cancel"),
            enabled: true,
        }],
        busy: false,
        dependency_evidence: Vec::new(),
        copy_details: Some(format!(
            "{}\n{}",
            t!("task.dependency_title"),
            t!("task.reason_dependencies")
        )),
    }
}

fn install_card(ui: &Ui, pending: &PendingInstall) -> TaskCard {
    let plan = pending.package.preview();
    let can_apply = plan.can_apply();
    let replaced = plan
        .files
        .iter()
        .filter(|file| file.action == FileAction::Replace)
        .count();
    let created = plan.files.len().saturating_sub(replaced);
    let files = file_summary(replaced, created);
    let source = if pending.is_local() {
        t!("local.import_source")
    } else {
        pending.package.source.clone()
    };
    let target = &pending.package.target;
    let display_target = target
        .parent()
        .filter(|path| {
            path.file_name()
                .is_some_and(|name| name.eq_ignore_ascii_case("plugins"))
        })
        .and_then(|plugins| plugins.parent())
        .filter(|path| {
            path.file_name()
                .is_some_and(|name| name.eq_ignore_ascii_case("BepInEx"))
        })
        .and_then(|loader| loader.parent())
        .and_then(|game| target.strip_prefix(game).ok())
        .unwrap_or(target);
    let mut lines = vec![
        (
            t!(
                "pending.from",
                source = source.clone(),
                target = display_target.display().to_string()
            ),
            TEXT_MUTED,
        ),
        (files, TEXT_MUTED),
    ];
    let notes = plan.warnings;
    if !notes.is_empty() {
        lines.push((notes.join(" "), WARN));
    }
    if !plan.conflicts.is_empty() {
        let list = plan
            .conflicts
            .iter()
            .map(|path| path.display().to_string())
            .collect::<Vec<_>>()
            .join(", ");
        lines.push((t!("pending.conflicts", list = list), DANGER));
    }
    let game_running = ui.bridge.get().game_running;
    if game_running {
        lines.push((t!("task.game_running"), WARN));
    }
    let running = ui.apply_running.get();
    TaskCard {
        key: String::from("install"),
        kind: TaskKind::Install,
        title: pending.mod_name.clone(),
        subtitle: t!("task.version", version = pending.package.version.clone()),
        lines,
        progress: None,
        status: ui.apply_status.get(),
        buttons: vec![
            TaskButton {
                action: TaskAction::Apply,
                label: if pending.is_local() {
                    t!("local.import_apply")
                } else {
                    t!("common.apply")
                },
                enabled: !running && !game_running && can_apply,
            },
            TaskButton {
                action: TaskAction::Discard,
                label: t!("common.cancel"),
                enabled: true,
            },
        ],
        busy: running,
        dependency_evidence: Vec::new(),
        copy_details: if game_running {
            Some(format!(
                "{}\n{}",
                t!("task.issue_install"),
                t!("task.game_running")
            ))
        } else if !plan.conflicts.is_empty() {
            Some(format!(
                "{}\n{}",
                t!("task.issue_install"),
                t!("task.reason_conflict")
            ))
        } else {
            Some(t!(
                "pending.from",
                source = source,
                target = target.display().to_string()
            ))
        },
    }
}

fn bepinex_card(ui: &Ui, install: &BepInExInstall) -> TaskCard {
    let blocked = !install.plan.conflicts.is_empty();
    let game_running = ui.bridge.get().game_running;
    let replace = install
        .plan
        .files
        .iter()
        .any(|file| file.action == FileAction::Replace);
    let replaced = install
        .plan
        .files
        .iter()
        .filter(|file| file.action == FileAction::Replace)
        .count();
    let created = install.plan.files.len().saturating_sub(replaced);
    let files = file_summary(replaced, created);
    let mut lines = vec![(files, TEXT_MUTED)];
    if blocked {
        lines.push((t!("bepinex.plan_conflicts"), DANGER));
    }
    if game_running {
        lines.push((t!("task.game_running"), WARN));
    }
    let busy = ui.bepinex_busy.get();
    TaskCard {
        key: String::from("bepinex"),
        kind: TaskKind::BepInEx,
        title: t!("task.bepinex_title"),
        subtitle: t!("bepinex.plan_summary", version = install.release.version),
        lines,
        progress: None,
        status: ui.bepinex_status_text.get(),
        buttons: vec![
            TaskButton {
                action: TaskAction::ApplyBepInEx,
                label: if replace {
                    t!("bepinex.replace")
                } else {
                    t!("bepinex.install")
                },
                enabled: !blocked && !busy && !game_running,
            },
            TaskButton {
                action: TaskAction::CancelBepInEx,
                label: t!("common.cancel"),
                enabled: !busy,
            },
        ],
        busy,
        dependency_evidence: Vec::new(),
        copy_details: if game_running {
            Some(format!(
                "{}\n{}",
                t!("task.bepinex_title"),
                t!("task.game_running")
            ))
        } else {
            blocked.then(|| {
                format!(
                    "{}\n{}",
                    t!("task.bepinex_title"),
                    t!("bepinex.plan_conflicts")
                )
            })
        },
    }
}

fn batch_card(ui: &Ui) -> Option<TaskCard> {
    let progress = ui.batch_progress.get();
    let updatable = updatable_count(ui);
    let selected = selected_count(ui);
    if progress.is_none() && updatable == 0 && selected == 0 {
        return None;
    }
    let busy = progress.is_some();
    let mut status = String::new();
    if let Some(progress) = progress.as_ref() {
        status = match progress.phase {
            BatchPhase::Preflight => t!(
                "task.batch_preflight",
                index = progress.index,
                total = progress.total
            ),
            BatchPhase::Applying => t!(
                "task.batch_current",
                index = progress.index,
                total = progress.total,
                name = progress.name.clone()
            ),
        };
    }
    Some(TaskCard {
        key: String::from("batch"),
        kind: TaskKind::Batch,
        title: t!("task.batch_title"),
        subtitle: t!(
            "task.batch_meta",
            selected = selected,
            updatable = updatable
        ),
        lines: Vec::new(),
        progress: None,
        status,
        buttons: vec![
            TaskButton {
                action: TaskAction::UpdateSelected,
                label: t!("local.batch_selected", count = selected),
                enabled: selected > 0 && !busy,
            },
            TaskButton {
                action: TaskAction::UpdateAll,
                label: t!("local.batch_all", count = updatable),
                enabled: updatable > 0 && !busy,
            },
        ],
        busy,
        dependency_evidence: Vec::new(),
        copy_details: None,
    })
}

fn download_card(track: &DownloadTrack) -> TaskCard {
    TaskCard {
        key: format!("download-{}", track.id),
        kind: TaskKind::Download,
        title: track.label.clone(),
        subtitle: t!("task.downloading"),
        lines: Vec::new(),
        progress: Some(TaskProgress {
            written: track.written,
            total: track.total,
        }),
        status: String::new(),
        buttons: Vec::new(),
        busy: false,
        dependency_evidence: Vec::new(),
        copy_details: None,
    }
}

impl Ui {
    pub(crate) fn watch_downloads(&self) {
        let ui = self.clone();
        self.spawn_worker(async move {
            let mut last = Vec::new();
            loop {
                let tracks = download_snapshot();
                if tracks != last {
                    last = tracks.clone();
                    ui.downloads.set(tracks);
                }
                timer(Duration::from_millis(POLL_MS)).await;
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_missing_total_never_invents_a_percentage() {
        let unknown = TaskProgress {
            written: 1024,
            total: None,
        };
        assert_eq!(unknown.percent(), None);
        assert_eq!(unknown.fraction(), 1.0);
    }

    #[test]
    fn percent_follows_written_bytes() {
        let half = TaskProgress {
            written: 512,
            total: Some(1024),
        };
        assert_eq!(half.percent(), Some(50));
        assert!((half.fraction() - 0.5).abs() < 0.001);
        let over = TaskProgress {
            written: 4096,
            total: Some(1024),
        };
        assert_eq!(over.percent(), Some(100));
        assert_eq!(over.fraction(), 1.0);
    }

    #[test]
    fn byte_labels_switch_units() {
        assert_eq!(bytes_label(0), "0 B");
        assert_eq!(bytes_label(999), "999 B");
        assert_eq!(bytes_label(1024), "1.0 KiB");
        assert_eq!(bytes_label(1024 * 1024 * 3 / 2), "1.5 MiB");
    }
}

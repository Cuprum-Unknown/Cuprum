//! One actionable report per operation, with an ID shared by UI and local logs.

mod conflict;

use std::error::Error;
use std::sync::atomic::{AtomicU64, Ordering};

use cuprum_core::hub::HubError;
use cuprum_core::network::NetworkError;
use cuprum_core::profiles::ProfileError;
use cuprum_core::transactions::solver::{ConflictReport, SolveError};
use nsh_core::t;

use super::Ui;
use super::tasks::{TaskAction, TaskButton, TaskCard, TaskKind};
use crate::palette::{DANGER, TEXT_MUTED, WARN};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Operation {
    EasyTier,
    ProfileSetup,
    Thunderstore,
}

impl Operation {
    pub(crate) fn key(self) -> &'static str {
        match self {
            Self::EasyTier => "report.easytier",
            Self::ProfileSetup => "report.profile",
            Self::Thunderstore => "task.issue_thunderstore_install",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Stage {
    Download,
    Inspect,
    Prepare,
    Apply,
    CheckVersions,
    Refresh,
}

impl Stage {
    fn key(self) -> &'static str {
        match self {
            Self::Download => "report.stage_download",
            Self::Inspect => "report.stage_inspect",
            Self::Prepare => "report.stage_prepare",
            Self::Apply => "report.stage_apply",
            Self::CheckVersions => "report.stage_alternatives",
            Self::Refresh => "report.stage_refresh",
        }
    }
}

#[derive(Clone, PartialEq, Eq)]
pub(super) struct InstallRequest {
    pub id: String,
    pub name: String,
    pub version: String,
}

#[derive(Clone, PartialEq, Eq)]
enum Reason {
    Message(&'static str),
    Conflict(Box<ConflictReport>),
    Duplicate { first: String, second: String },
}

#[derive(Clone, PartialEq, Eq)]
pub(super) struct Report {
    event_id: String,
    stage: Stage,
    reason: Reason,
    facts: Vec<String>,
    technical: Option<String>,
    pub(super) request: Option<InstallRequest>,
    alternatives_checked: bool,
}

impl Ui {
    pub(crate) fn report_error(&self, operation: Operation, stage: Stage, error: &HubError) {
        self.record_error(operation, stage, error, None);
    }

    pub(super) fn record_error(
        &self,
        operation: Operation,
        stage: Stage,
        error: &HubError,
        request: Option<InstallRequest>,
    ) {
        let reason = match error {
            HubError::Cancelled | HubError::DependencyResolution(SolveError::Cancelled) => {
                self.report_cancelled(operation);
                return;
            }
            HubError::DependencyResolution(SolveError::Conflict(report)) => {
                Reason::Conflict(report.clone())
            }
            HubError::Profile(ProfileError::DuplicatePlugin { first, second, .. }) => {
                Reason::Duplicate {
                    first: first.clone(),
                    second: second.clone(),
                }
            }
            HubError::Profile(ProfileError::PlanChanged) => Reason::Message("report.plan_changed"),
            HubError::GameRunning => Reason::Message("task.game_running"),
            HubError::NoGameFolder => Reason::Message("notice.no_game_folder"),
            HubError::Network(_) | HubError::NetworkUnavailable => {
                Reason::Message("task.reason_network")
            }
            HubError::EasyTier(_) => Reason::Message("multiplayer.error_download"),
            HubError::Io(_) | HubError::Settings(_) => Reason::Message("task.reason_io"),
            HubError::Profile(_) => Reason::Message("profiles.error_profile"),
            HubError::Plan(_) => Reason::Message("task.reason_conflict"),
            _ => Reason::Message("task.reason_failed"),
        };
        let mut facts = error_facts(error);
        if let HubError::Profile(ProfileError::DuplicatePlugin { guid, .. }) = error
            && let Some(guid) = conflict::identifier(guid)
        {
            facts.push(format!("Plugin GUID: {guid}"));
        }
        let technical = match error {
            HubError::Plan(_)
            | HubError::Profile(_)
            | HubError::Package(_)
            | HubError::Install(_) => Some(error.to_string()),
            _ => None,
        };
        self.publish_report(operation, stage, reason, facts, technical, request);
    }

    pub(crate) fn report_worker_failed(&self, operation: Operation, stage: Stage, cancelled: bool) {
        if cancelled {
            self.report_cancelled(operation);
            return;
        }
        self.publish_report(
            operation,
            stage,
            Reason::Message("report.worker_failed"),
            Vec::new(),
            None,
            None,
        );
    }

    fn publish_report(
        &self,
        operation: Operation,
        stage: Stage,
        reason: Reason,
        facts: Vec<String>,
        technical: Option<String>,
        request: Option<InstallRequest>,
    ) {
        let id = next_id();
        let code = match &reason {
            Reason::Message(key) => key,
            Reason::Conflict(_) => "report.conflict",
            Reason::Duplicate { .. } => "report.duplicate",
        };
        // Raw error text can contain local paths, credentials and signed URLs.
        let line = format!(
            "[{id}] {} {} {code} {}",
            operation.key(),
            stage.key(),
            facts.join(" | ")
        );
        if nsh_core::element::log_file().is_some() {
            log::warn!(target: "cuprum::operation", "{line}");
        } else {
            self.hub().logs().activity("Operation", &line);
            log::warn!(target: "cuprum::operation", "{line}");
        }
        self.report_details.set(None);
        self.reports.update(|reports| {
            reports.insert(
                operation,
                Report {
                    event_id: id.clone(),
                    stage,
                    reason,
                    facts,
                    technical,
                    request,
                    alternatives_checked: false,
                },
            );
        });
        let notice = t!("report.notice", operation = t!(operation.key()), id = id);
        self.report_notice.set(Some((notice.clone(), operation)));
        self.notice.set(notice);
    }

    pub(crate) fn clear_report(&self, operation: Operation) {
        self.reports.update(|reports| {
            reports.remove(&operation);
        });
        if self.report_details.get() == Some(operation) {
            self.report_details.set(None);
        }
        if self
            .report_notice
            .with(|notice| notice.as_ref().is_some_and(|(_, op)| *op == operation))
        {
            self.report_notice.set(None);
        }
    }

    pub(crate) fn report_cancelled(&self, operation: Operation) {
        self.clear_report(operation);
        self.notice.set(t!("report.cancelled"));
    }

    pub(super) fn catalogue_refresh_failed(
        &self,
        request: Option<InstallRequest>,
        error: &std::io::Error,
    ) {
        self.publish_report(
            Operation::Thunderstore,
            Stage::Refresh,
            Reason::Message("report.catalogue_failed"),
            error_facts(error),
            None,
            request,
        );
    }

    pub(super) fn no_compatible_version(&self) {
        self.reports.update(|reports| {
            if let Some(report) = reports.get_mut(&Operation::Thunderstore) {
                report.alternatives_checked = true;
            }
        });
    }

    pub(super) fn clear_game_reports(&self) {
        let blocked = self.reports.with(|reports| {
            reports
                .iter()
                .filter_map(|(operation, report)| {
                    matches!(&report.reason, Reason::Message("task.game_running"))
                        .then_some(*operation)
                })
                .collect::<Vec<_>>()
        });
        for operation in blocked {
            self.clear_report(operation);
        }
    }

    pub(crate) fn has_report(&self, operation: Operation) -> bool {
        self.reports
            .with(|reports| reports.contains_key(&operation))
    }

    pub(crate) fn focus_report(&self, operation: Operation) {
        self.task_focus.set(Some(operation.key()));
        self.task_open.set(true);
    }
}

pub(super) fn cards(ui: &Ui) -> Vec<TaskCard> {
    ui.reports
        .get()
        .into_iter()
        .map(|(operation, report)| card(ui, operation, report))
        .collect()
}

fn card(ui: &Ui, operation: Operation, report: Report) -> TaskCard {
    let busy = operation == Operation::Thunderstore
        && (ui.remote_busy.get().is_some() || ui.apply_running.get());
    let expanded = ui.report_details.get() == Some(operation);
    let (title, mut lines, blocked) = ui
        .thunderstore_packages
        .with(|packages| conflict::summary(packages, operation, &report));
    if report.alternatives_checked {
        lines.push((t!("report.no_alternative"), TEXT_MUTED));
    }
    let reference = t!("report.reference", id = report.event_id.clone());
    let copy_details = std::iter::once(title.as_str())
        .chain(lines.iter().map(|(line, _)| line.as_str()))
        .chain(std::iter::once(reference.as_str()))
        .collect::<Vec<_>>()
        .join("\n");
    let mut buttons = buttons(
        ui,
        operation,
        &report,
        ui.mod_files_busy() || ui.profiles.is_busy(),
    );
    if !report.facts.is_empty()
        || report.technical.is_some()
        || matches!(&report.reason, Reason::Conflict(_))
    {
        buttons.push(TaskButton {
            action: TaskAction::ToggleReportDetails(operation),
            label: if expanded {
                t!("report.hide_details")
            } else {
                t!("report.details")
            },
            enabled: true,
        });
    }
    buttons.push(TaskButton {
        action: TaskAction::DismissReport(operation),
        label: t!("common.close"),
        enabled: !busy,
    });
    if expanded {
        lines.extend(report.facts.into_iter().map(|fact| (fact, TEXT_MUTED)));
        if let Some(technical) = report.technical {
            lines.push((technical, TEXT_MUTED));
        }
        if let Reason::Conflict(conflict) = report.reason {
            ui.thunderstore_packages.with(|packages| {
                lines.extend(conflict::details(packages, &conflict));
            });
        }
    }
    TaskCard {
        key: operation.key().into(),
        kind: if blocked {
            TaskKind::Blocker
        } else {
            TaskKind::Failure
        },
        title,
        subtitle: t!(report.stage.key()),
        lines,
        progress: None,
        status: reference,
        buttons,
        busy,
        dependency_evidence: Vec::new(),
        copy_details: Some(copy_details),
    }
}

fn buttons(ui: &Ui, operation: Operation, report: &Report, busy: bool) -> Vec<TaskButton> {
    let open = |page, label: &str| TaskButton {
        action: TaskAction::OpenPage(page),
        label: t!(label),
        enabled: true,
    };
    match operation {
        Operation::EasyTier => vec![TaskButton {
            action: TaskAction::OpenMultiplayerSettings,
            label: t!("multiplayer.open_settings"),
            enabled: true,
        }],
        Operation::ProfileSetup => vec![TaskButton {
            action: TaskAction::OpenProfileSetup,
            label: t!("wizard.profile.setup"),
            enabled: !ui.setup.open.get(),
        }],
        Operation::Thunderstore => {
            if let Reason::Conflict(conflict) = &report.reason
                && report.request.is_some()
            {
                if conflict::host_conflict(conflict).is_some() {
                    return vec![open(crate::shell::nav::LOCAL, "report.open_installed")];
                }
                let mut options = vec![TaskButton {
                    action: TaskAction::TryCompatibleVersion,
                    label: t!("report.find_compatible"),
                    enabled: !busy && !report.alternatives_checked,
                }];
                if conflict.requirements.iter().any(|edge| edge.missing) {
                    options.push(TaskButton {
                        action: TaskAction::RefreshConflictCatalogue,
                        label: t!("report.refresh_catalogue"),
                        enabled: !busy && !ui.thunderstore_refreshing.get(),
                    });
                }
                options
            } else if matches!(report.reason, Reason::Message("report.catalogue_failed"))
                && report.request.is_some()
            {
                vec![TaskButton {
                    action: TaskAction::RefreshConflictCatalogue,
                    label: t!("report.refresh_catalogue"),
                    enabled: !busy && !ui.thunderstore_refreshing.get(),
                }]
            } else if matches!(report.reason, Reason::Message("report.plan_changed"))
                && report.request.is_some()
            {
                vec![TaskButton {
                    action: TaskAction::RetryThunderstorePreview,
                    label: t!("report.review_again"),
                    enabled: !busy,
                }]
            } else {
                vec![open(crate::shell::nav::BROWSE, "report.open_browser")]
            }
        }
    }
}

fn next_id() -> String {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    let elapsed = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis();
    format!(
        "{elapsed:x}-{:x}-{:x}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    )
}

fn error_facts(error: &(dyn Error + 'static)) -> Vec<String> {
    let mut facts = Vec::new();
    let mut source = Some(error);
    for _ in 0..12 {
        let Some(error) = source else { break };
        if let Some(io) = error.downcast_ref::<std::io::Error>() {
            facts.push(format!(
                "I/O: {:?}, OS code {:?}",
                io.kind(),
                io.raw_os_error()
            ));
            if let Some(inner) = io.get_ref() {
                source = Some(inner);
                continue;
            }
        } else if let Some(network) = error.downcast_ref::<NetworkError>() {
            match network {
                NetworkError::HttpStatus { status, .. } => facts.push(format!("HTTP {status}")),
                NetworkError::Request(error) => facts.push(format!(
                    "Network request: timeout={}, connection={}",
                    error.is_timeout(),
                    error.is_connect()
                )),
                NetworkError::TooLarge { limit, .. } => {
                    facts.push(format!("Download limit: {limit} bytes"))
                }
                _ => {}
            }
        }
        source = error.source();
    }
    facts
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn network_facts_keep_status_without_sharing_the_url() {
        let error = NetworkError::HttpStatus {
            url: "https://example.test/download?token=secret".into(),
            status: 403,
        };
        assert_eq!(error_facts(&error), ["HTTP 403"]);
    }
}

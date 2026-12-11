//! Localized explanation based on conflict evidence.

use cuprum_core::thunderstore::{Package, SOURCE_PREFIX};
use cuprum_core::transactions::solver::{
    ConflictCause, ConflictPackage, ConflictReport, ConflictRequirement,
};
use nsh_core::t;

use super::{DANGER, Operation, Reason, Report, TEXT_MUTED, WARN};
use crate::palette::{ColorRole, TEXT};

pub(super) fn summary(
    packages: &[Package],
    operation: Operation,
    report: &Report,
) -> (String, Vec<(String, ColorRole)>, bool) {
    let title = report.request.as_ref().map_or_else(
        || t!(operation.key()),
        |request| {
            t!(
                "report.install_failed",
                name = public_label(&request.name),
                version = public_label(&request.version)
            )
        },
    );
    match &report.reason {
        Reason::Message(key) => {
            let blocked = matches!(
                *key,
                "task.game_running" | "report.plan_changed" | "notice.no_game_folder"
            );
            (
                title,
                vec![(t!(*key), if blocked { WARN } else { DANGER })],
                blocked,
            )
        }
        Reason::Duplicate { first, second } => (
            title,
            vec![(
                point(t!(
                    "report.duplicate",
                    first = payload_label(packages, first),
                    second = payload_label(packages, second),
                )),
                WARN,
            )],
            true,
        ),
        Reason::Conflict(conflict) => (title, conflict_lines(packages, conflict), true),
    }
}

pub(super) fn details(packages: &[Package], report: &ConflictReport) -> Vec<(String, ColorRole)> {
    let mut lines = vec![(t!("report.requirements"), TEXT)];
    lines.extend(
        report
            .requirements
            .iter()
            .map(|edge| (requirement(packages, edge), TEXT_MUTED)),
    );
    lines.push((t!("report.solver_output"), TEXT));
    lines.extend(
        report
            .diagnostic
            .lines()
            .map(|line| (line.to_owned(), TEXT_MUTED)),
    );
    lines
}

fn conflict_lines(packages: &[Package], report: &ConflictReport) -> Vec<(String, ColorRole)> {
    let mut lines = Vec::new();
    let version_conflict = report.causes.iter().find_map(|cause| {
        let ConflictCause::SamePackage(left, right) = cause else {
            return None;
        };
        let required = |package, other| {
            report
                .requirements
                .iter()
                .find(|edge| matches_version(edge, package) && !matches_version(edge, other))
        };
        Some((left, required(left, right)?, required(right, left)?))
    });
    let reason = if let Some((package, first, second)) = version_conflict {
        let mut requirements = [first, second];
        requirements
            .sort_by_key(|edge| !edge.from.as_ref().is_some_and(|package| package.installed));
        lines.extend(requirements.map(|edge| (requirement(packages, edge), TEXT)));
        t!(
            "report.version_conflict",
            name = package_name(packages, &package.id)
        )
    } else if let Some(edge) = report.requirements.iter().find(|edge| edge.missing) {
        lines.push((requirement(packages, edge), TEXT));
        t!(
            "report.missing_version",
            name = package_name(packages, edge.needs.package()),
            version = public_label(edge.needs.version_label())
        )
    } else if let Some((first, second)) = report.causes.iter().find_map(|cause| match cause {
        ConflictCause::Incompatible(left, right) => Some((left, right)),
        _ => None,
    }) {
        t!(
            "report.incompatible",
            first = package_label(packages, first),
            second = package_label(packages, second)
        )
    } else {
        t!("report.no_combination")
    };
    if lines.is_empty() {
        lines.extend(
            report
                .requirements
                .iter()
                .filter(|edge| edge.from.is_some())
                .take(3)
                .map(|edge| (requirement(packages, edge), TEXT)),
        );
    }
    lines.push((point(reason), WARN));
    lines
}

fn matches_version(edge: &ConflictRequirement, package: &ConflictPackage) -> bool {
    package.source.as_deref().is_some_and(|source| {
        let id = source.strip_prefix(SOURCE_PREFIX).unwrap_or(source);
        edge.needs
            .matches(&id.to_ascii_lowercase(), &package.version)
    })
}

fn requirement(packages: &[Package], edge: &ConflictRequirement) -> String {
    let name = package_name(packages, edge.needs.package());
    let version = public_label(edge.needs.version_label());
    match &edge.from {
        Some(from) => {
            let key = if from.installed {
                "report.installed_requires"
            } else {
                "report.requires"
            };
            t!(
                key,
                name = package_name(packages, &from.id),
                version = public_label(&from.version),
                dependency = name,
                required = version
            )
        }
        None => t!("report.requested", name = name, version = version),
    }
}

fn package_name<'a>(packages: &'a [Package], id: &'a str) -> &'a str {
    let id = id.strip_prefix("thunderstore.").unwrap_or(id);
    let name = packages
        .iter()
        .find(|item| item.full_name.eq_ignore_ascii_case(id))
        .map_or(id, |item| &item.name);
    public_label(name)
}

fn package_label(packages: &[Package], package: &ConflictPackage) -> String {
    format!(
        "{} {}",
        package_name(packages, &package.id),
        public_label(&package.version)
    )
}

fn payload_label(packages: &[Package], value: &str) -> String {
    let (id, version) = value.rsplit_once('@').unwrap_or((value, ""));
    format!("{} {}", package_name(packages, id), public_label(version))
}

fn point(reason: String) -> String {
    t!("report.conflict_point", reason = reason)
}

pub(super) fn identifier(value: &str) -> Option<&str> {
    (!value.is_empty()
        && value.len() <= 120
        && value
            .chars()
            .all(|ch| ch.is_alphanumeric() || matches!(ch, ' ' | '-' | '_' | '.' | '@' | '+')))
    .then_some(value)
}

fn public_label(value: &str) -> &str {
    identifier(value).unwrap_or("—")
}

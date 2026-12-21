//! Match declared dependencies against installed mods.

use std::collections::BTreeSet;

use crate::catalogs::DependencyRequirement;
use crate::version::HubVersion;

use super::InstalledMod;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IssueKind {
    Missing,
    Outdated,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DependencyIssue {
    pub name: String,
    pub minimum_version: Option<String>,
    pub installed_version: Option<String>,
    pub kind: IssueKind,
}

pub(crate) fn check_requirements(
    requirements: &[DependencyRequirement],
    installed: &[InstalledMod],
) -> Vec<DependencyIssue> {
    let mut issues = Vec::new();
    let mut seen = BTreeSet::new();
    for requirement in requirements {
        if requirement.optional {
            continue;
        }
        let found = installed
            .iter()
            .find(|item| !item.disabled && requirement.matches(&item.name, item.guid.as_deref()));
        let (kind, installed_version) = match found {
            None => (IssueKind::Missing, None),
            Some(item) => {
                let version = installed_version(item);
                let outdated = requirement
                    .minimum_version
                    .as_deref()
                    .map(str::trim)
                    .filter(|value| !value.is_empty())
                    .and_then(|minimum| version_less(version?, minimum))
                    .unwrap_or(false);
                if outdated {
                    (IssueKind::Outdated, version.map(str::to_owned))
                } else {
                    continue;
                }
            }
        };
        let key = format!(
            "{}|{}|{}",
            issue_name(requirement),
            requirement.minimum_version.as_deref().unwrap_or(""),
            matches!(kind, IssueKind::Missing)
        );
        if !seen.insert(key) {
            continue;
        }
        issues.push(DependencyIssue {
            name: issue_name(requirement),
            minimum_version: requirement.minimum_version.clone(),
            installed_version,
            kind,
        });
    }
    issues
}

pub(crate) fn missing_labels(
    requirements: &[DependencyRequirement],
    active: &[InstalledMod],
    ignored: &[String],
) -> Vec<String> {
    let mut labels = Vec::new();
    for issue in check_requirements(requirements, active) {
        if ignored
            .iter()
            .any(|name| crate::catalogs::names_match(name, &issue.name))
        {
            continue;
        }
        let label = format_label(&issue.name, issue.minimum_version.as_deref());
        if !labels.contains(&label) {
            labels.push(label);
        }
    }
    labels
}

fn installed_version(item: &InstalledMod) -> Option<&str> {
    if item.thunderstore_package.is_some() {
        return item
            .bepinex_version
            .as_deref()
            .or(item.assembly_version.as_deref())
            .filter(|value| !value.trim().is_empty());
    }
    item.installed_version
        .as_deref()
        .or(item.bepinex_version.as_deref())
        .or(item.assembly_version.as_deref())
        .filter(|value| !value.trim().is_empty())
}

fn issue_name(requirement: &DependencyRequirement) -> String {
    if requirement.name.trim().is_empty() {
        requirement.guid.clone().unwrap_or_default()
    } else {
        requirement.name.clone()
    }
}

fn format_label(name: &str, minimum: Option<&str>) -> String {
    match minimum.map(str::trim).filter(|value| !value.is_empty()) {
        Some(minimum) => format!("{name} {minimum}+"),
        None => name.to_owned(),
    }
}

fn version_less(installed: &str, minimum: &str) -> Option<bool> {
    let installed = parse_version(installed)?;
    let minimum = parse_version(minimum)?;
    Some(installed < minimum)
}

fn parse_version(value: &str) -> Option<HubVersion> {
    if let Some(version) = HubVersion::parse(value) {
        return Some(version);
    }
    if let Some(version) = HubVersion::parse_external(value) {
        return Some(version);
    }
    let clean = value.split('+').next()?.trim();
    let (numeric, prerelease) = match clean.split_once('-') {
        Some((numeric, prerelease)) => (numeric, Some(prerelease)),
        None => (clean, None),
    };
    let parts: Vec<&str> = numeric.split('.').collect();
    if parts.len() < 4 {
        return None;
    }
    let mut normalized = format!("{}.{}.{}", parts[0], parts[1], parts[2]);
    if let Some(prerelease) = prerelease {
        normalized.push('-');
        normalized.push_str(prerelease);
    }
    HubVersion::parse(&normalized)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mods::ModStatus;
    use std::path::PathBuf;

    fn requirement(name: &str, minimum: Option<&str>) -> DependencyRequirement {
        DependencyRequirement {
            name: name.to_owned(),
            minimum_version: minimum.map(str::to_owned),
            ..DependencyRequirement::default()
        }
    }

    fn installed(name: &str, version: Option<&str>, guid: Option<&str>) -> InstalledMod {
        InstalledMod {
            thunderstore_package: None,
            thunderstore_deprecated: false,
            name: name.to_owned(),
            installed_version: version.map(str::to_owned),
            assembly_version: None,
            bepinex_version: None,
            expected_version: None,
            author: None,
            description: None,
            guid: guid.map(str::to_owned),
            nexus_url: None,
            metadata_id: None,
            source_path: PathBuf::from(name),
            dll_paths: Vec::new(),
            modified_at: None,
            expected_modified_at: None,
            disabled: false,
            status: ModStatus::UpToDate,
            declared_dependencies: Vec::new(),
            missing_dependencies: Vec::new(),
            incompatible_with: Vec::new(),
        }
    }

    #[test]
    fn optional_and_satisfied_requirements_are_ignored() {
        let mut optional = requirement("MissingOptional", None);
        optional.optional = true;
        let present = installed("ScavLib", Some("1.0.0"), None);
        let issues = check_requirements(
            &[optional, requirement("ScavLib", Some("1.0.0"))],
            &[present],
        );
        assert!(issues.is_empty());
    }

    #[test]
    fn version_below_minimum_is_outdated() {
        let issues = check_requirements(
            &[requirement("ScavLib", Some("1.2.0"))],
            &[installed("ScavLib", Some("1.0.0"), None)],
        );
        assert_eq!(issues.len(), 1);
        assert_eq!(issues[0].kind, IssueKind::Outdated);
        assert_eq!(issues[0].installed_version.as_deref(), Some("1.0.0"));
        assert_eq!(issues[0].minimum_version.as_deref(), Some("1.2.0"));
    }

    #[test]
    fn disabled_dependency_counts_as_missing() {
        let mut disabled = installed("ScavLib", Some("1.0.0"), None);
        disabled.disabled = true;
        let issues = check_requirements(&[requirement("ScavLib", None)], &[disabled]);
        assert_eq!(
            issues.first().map(|issue| issue.kind),
            Some(IssueKind::Missing)
        );
    }

    #[test]
    fn guid_requirement_matches_the_installed_guid() {
        let requirement = DependencyRequirement {
            name: String::new(),
            guid: Some("Starfi5h.ScavLib".to_owned()),
            ..DependencyRequirement::default()
        };
        let installed = installed("Renamed ScavLib", Some("1.0.0"), Some("{starfi5h.scavlib}"));
        assert!(check_requirements(&[requirement], &[installed]).is_empty());
    }

    #[test]
    fn guid_mismatch_does_not_fall_back_to_name() {
        let requirement = DependencyRequirement {
            name: "ScavLib".to_owned(),
            guid: Some("Starfi5h.ScavLib".to_owned()),
            ..DependencyRequirement::default()
        };
        let other = installed("ScavLib", Some("1.0.0"), Some("Someone.Else"));
        assert_eq!(
            check_requirements(std::slice::from_ref(&requirement), &[other])
                .first()
                .map(|issue| issue.kind),
            Some(IssueKind::Missing)
        );
        let no_guid = installed("ScavLib", Some("1.0.0"), None);
        assert!(check_requirements(&[requirement], &[no_guid]).is_empty());
    }

    #[test]
    fn four_part_versions_are_compared_by_their_first_three_parts() {
        assert_eq!(version_less("1.2.3.9", "1.3.0"), Some(true));
        assert_eq!(version_less("1.2.4.0", "1.2.3"), Some(false));
        assert_eq!(version_less("1.2.3.4-beta", "1.2.3"), Some(true));
        assert_eq!(version_less("not a version", "1.0.0"), None);
    }
}

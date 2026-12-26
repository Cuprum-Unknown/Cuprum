//! Profile changes and dependency edges; no deployment or version selection.
use crate::profiles::{Profile, ProfileEntry};
use crate::thunderstore::{self, SOURCE_PREFIX};
use crate::version::HubVersion;
use std::collections::BTreeMap;

mod exceptions;
mod requirement;
pub mod solver;
pub mod universe;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PackageAction {
    Install,
    Upgrade,
    Downgrade,
    Remove,
    Replace,
    Change,
    Keep,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PackageChange {
    pub action: PackageAction,
    pub before: Option<ProfileEntry>,
    pub after: Option<ProfileEntry>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DependencyState {
    Matched { provider: String },
    VersionMismatch { provider: String, installed: String },
    NoManagedProvider,
    ExternalVerified { evidence: String },
    Invalid,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DependencyEdge {
    pub dependent: String,
    pub requirement: String,
    pub state: DependencyState,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TransactionPlan {
    pub request: Option<(String, String)>,
    pub deployment_context: Option<(std::path::PathBuf, std::path::PathBuf)>,
    pub generation_active: bool,
    pub before: Profile,
    pub after: Profile,
    pub changes: Vec<PackageChange>,
    pub dependencies: Vec<DependencyEdge>,
    pub cur_recipes: Vec<crate::cur::Recipe>,
    pub cur_external_hosts: std::collections::BTreeSet<String>,
    pub cur_local_recipe_path: Option<std::path::PathBuf>,
    pub cur_selected_optdepends: Vec<String>,
    pub unmanaged: Vec<std::path::PathBuf>,
}

impl TransactionPlan {
    pub fn between(before: &Profile, after: &Profile) -> Result<Self, String> {
        if before.name != after.name || before.id != after.id {
            return Err("Transaction must describe the same profile".into());
        }
        let from = entries(before)?;
        let to = entries(after)?;
        let mut changes = Vec::new();
        let ids: std::collections::BTreeSet<_> = from.keys().chain(to.keys()).collect();
        for id in ids {
            let old = from.get(id).copied();
            let new = to.get(id).copied();
            changes.push(PackageChange {
                action: classify(old, new),
                before: old.cloned(),
                after: new.cloned(),
            });
        }
        Ok(Self {
            request: None,
            deployment_context: None,
            generation_active: false,
            before: before.clone(),
            after: after.clone(),
            changes,
            dependencies: dependency_edges(after),
            cur_recipes: Vec::new(),
            cur_external_hosts: std::collections::BTreeSet::new(),
            cur_local_recipe_path: None,
            cur_selected_optdepends: Vec::new(),
            unmanaged: Vec::new(),
        })
    }

    pub fn dependencies_of<'a>(&'a self, id: &'a str) -> impl Iterator<Item = &'a DependencyEdge> {
        self.dependencies
            .iter()
            .filter(move |edge| edge.dependent.eq_ignore_ascii_case(id))
    }

    pub fn dependents_of<'a>(&'a self, id: &'a str) -> impl Iterator<Item = &'a DependencyEdge> {
        self.dependencies
            .iter()
            .filter(move |edge| match &edge.state {
                DependencyState::Matched { provider }
                | DependencyState::VersionMismatch { provider, .. } => {
                    provider.eq_ignore_ascii_case(id)
                }
                _ => false,
            })
    }
}

fn entries(profile: &Profile) -> Result<BTreeMap<String, &ProfileEntry>, String> {
    let mut entries = BTreeMap::new();
    let mut sources = std::collections::BTreeSet::new();
    for entry in &profile.entries {
        if entry.mod_id.is_empty()
            || entries
                .insert(entry.mod_id.to_ascii_lowercase(), entry)
                .is_some()
        {
            return Err(format!("Empty or duplicate package ID: {}", entry.mod_id));
        }
        if let Some(source) = entry.source.as_deref().filter(|source| {
            source.starts_with(SOURCE_PREFIX) || source.starts_with(crate::cur::PREFIX)
        }) && !sources.insert(source.to_ascii_lowercase())
        {
            return Err(format!("Duplicate package source: {source}"));
        }
    }
    Ok(entries)
}

fn classify(before: Option<&ProfileEntry>, after: Option<&ProfileEntry>) -> PackageAction {
    match (before, after) {
        (None, Some(_)) => PackageAction::Install,
        (Some(_), None) => PackageAction::Remove,
        (Some(old), Some(new)) if old == new => PackageAction::Keep,
        (Some(old), Some(new)) if old.source != new.source || old.mod_id != new.mod_id => {
            PackageAction::Replace
        }
        (Some(old), Some(new)) if old.version != new.version && old.source.is_some() => {
            if old.source.as_deref().is_some_and(crate::cur::valid_id) {
                return match crate::cur::compare_versions(&old.version, &new.version) {
                    Some(std::cmp::Ordering::Less) => PackageAction::Upgrade,
                    Some(std::cmp::Ordering::Greater) => PackageAction::Downgrade,
                    _ => PackageAction::Change,
                };
            }
            match HubVersion::parse_external(&old.version)
                .zip(HubVersion::parse_external(&new.version))
            {
                Some((old, new)) if old < new => PackageAction::Upgrade,
                Some((old, new)) if old > new => PackageAction::Downgrade,
                _ => PackageAction::Change,
            }
        }
        _ => PackageAction::Change,
    }
}

fn dependency_edges(profile: &Profile) -> Vec<DependencyEdge> {
    let providers: BTreeMap<_, _> = profile
        .entries
        .iter()
        .filter(|entry| entry.enabled)
        .filter_map(|entry| {
            let package = entry.source.as_deref()?.strip_prefix(SOURCE_PREFIX)?;
            Some((package.to_ascii_lowercase(), entry))
        })
        .collect();
    profile
        .entries
        .iter()
        .filter(|entry| {
            entry.enabled
                && entry
                    .source
                    .as_deref()
                    .is_some_and(|source| source.starts_with(SOURCE_PREFIX))
        })
        .flat_map(|entry| {
            entry.dependencies.iter().map(|requirement| {
                let state = match thunderstore::dependency(requirement) {
                    None => DependencyState::Invalid,
                    Some((package, version)) => {
                        match providers.get(&package.to_ascii_lowercase()) {
                            Some(provider) if provider.version == version => {
                                DependencyState::Matched {
                                    provider: provider.mod_id.clone(),
                                }
                            }
                            Some(provider) => DependencyState::VersionMismatch {
                                provider: provider.mod_id.clone(),
                                installed: provider.version.clone(),
                            },
                            None => DependencyState::NoManagedProvider,
                        }
                    }
                };
                DependencyEdge {
                    dependent: entry.mod_id.clone(),
                    requirement: requirement.clone(),
                    state,
                }
            })
        })
        .chain(cur_edges(profile))
        .collect()
}

type CurProviders<'a> = BTreeMap<&'a str, Vec<(&'a str, &'a str)>>;

pub(crate) fn cur_edges(profile: &Profile) -> Vec<DependencyEdge> {
    let cur_entries = profile.entries.iter().filter_map(|entry| {
        let source = entry.source.as_deref()?;
        (entry.enabled && crate::cur::valid_id(source)).then_some((source, entry))
    });
    let mut providers = CurProviders::new();
    for entry in profile.entries.iter().filter(|entry| entry.enabled) {
        if let Some(source) = entry.source.as_deref()
            && (crate::cur::valid_id(source) || source.starts_with(SOURCE_PREFIX))
        {
            providers
                .entry(source)
                .or_default()
                .push((&entry.version, &entry.mod_id));
        }
    }
    for (source, entry) in cur_entries.clone().filter(|(_, entry)| !entry.automatic) {
        for (alias, version) in entry
            .cur
            .iter()
            .flat_map(|relations| &relations.provides)
            .filter_map(|value| crate::cur::exact(value))
        {
            if alias != source {
                providers
                    .entry(alias)
                    .or_default()
                    .push((version, &entry.mod_id));
            }
        }
    }
    cur_entries
        .flat_map(|(_, entry)| {
            let providers = &providers;
            entry
                .dependencies
                .iter()
                .map(move |requirement| DependencyEdge {
                    dependent: entry.mod_id.clone(),
                    requirement: requirement.clone(),
                    state: cur_dependency_state(requirement, providers),
                })
        })
        .collect()
}

fn cur_dependency_state(raw: &str, providers: &CurProviders<'_>) -> DependencyState {
    let Some(requirement) = crate::cur::Dependency::parse(raw) else {
        return DependencyState::Invalid;
    };
    let name = requirement.package();
    if let Some((matches, version)) = requirement.system_match() {
        return if matches {
            DependencyState::ExternalVerified {
                evidence: format!("{name}@{version}"),
            }
        } else {
            DependencyState::VersionMismatch {
                provider: name.to_owned(),
                installed: version,
            }
        };
    }
    if requirement.is_bepinex() {
        return DependencyState::NoManagedProvider;
    }
    let candidates: Vec<(&str, &str)> = if requirement.thunderstore_package().is_some() {
        providers
            .iter()
            .filter(|(src, _)| src.eq_ignore_ascii_case(name))
            .flat_map(|(_, list)| list.iter().copied())
            .collect()
    } else {
        providers.get(name).cloned().unwrap_or_default()
    };
    if candidates.is_empty() {
        return DependencyState::NoManagedProvider;
    }
    if let Some(&(_, provider)) = candidates
        .iter()
        .find(|(version, _)| requirement.matches(name, version))
    {
        return DependencyState::Matched {
            provider: provider.to_owned(),
        };
    }
    candidates.first().map_or(
        DependencyState::NoManagedProvider,
        |&(version, provider)| DependencyState::VersionMismatch {
            provider: provider.to_owned(),
            installed: version.to_owned(),
        },
    )
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod solver_tests;

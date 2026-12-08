//! Pure profile changes and exact dependency edges; no deployment or version selection.
use crate::profiles::{Profile, ProfileEntry};
use crate::thunderstore::{self, SOURCE_PREFIX};
use crate::version::HubVersion;
use std::collections::BTreeMap;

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
    pub cur_releases: Vec<crate::cur::Release>,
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
            cur_releases: Vec::new(),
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

pub(crate) fn cur_edges(profile: &Profile) -> Vec<DependencyEdge> {
    let entries = profile
        .entries
        .iter()
        .filter(|entry| entry.enabled && entry.source.as_deref().is_some_and(crate::cur::valid_id));
    let mut providers = BTreeMap::new();
    for entry in entries.clone().filter(|entry| !entry.automatic) {
        if let Some(relations) = &entry.cur {
            for exact in &relations.provides {
                providers
                    .entry(exact.clone())
                    .or_insert(entry.mod_id.clone());
            }
        }
    }
    for entry in entries.clone() {
        if let Some(source) = &entry.source {
            providers.insert(format!("{source}@{}", entry.version), entry.mod_id.clone());
        }
    }
    entries
        .flat_map(|entry| {
            let providers = &providers;
            entry
                .dependencies
                .iter()
                .map(move |requirement| DependencyEdge {
                    dependent: entry.mod_id.clone(),
                    requirement: requirement.clone(),
                    state: if crate::cur::exact(requirement).is_none() {
                        DependencyState::Invalid
                    } else if let Some(provider) = providers.get(requirement) {
                        DependencyState::Matched {
                            provider: provider.clone(),
                        }
                    } else {
                        DependencyState::NoManagedProvider
                    },
                })
        })
        .collect()
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod solver_tests;

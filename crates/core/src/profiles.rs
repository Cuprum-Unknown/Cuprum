//! Profiles and deployment types used by the v2 catalog.
use crate::links::LinkError;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::io;
use std::path::PathBuf;

pub mod catalog;
pub(crate) mod cupkg;
pub(crate) mod cupkg_archive;
mod deployment;
pub mod generations;
pub(crate) use deployment::{
    Deployment, deployment_from_paths, entry_target, manifest_deployment,
    verified_deployment_source,
};
const SCHEMA_VERSION: u32 = 1;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Profile {
    #[serde(default = "default_schema_version")]
    pub schema_version: u32,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    #[serde(default)]
    pub active: bool,
    #[serde(default)]
    pub entries: Vec<ProfileEntry>,
    #[serde(default)]
    pub config_overrides: Vec<String>,
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub accepted_mismatches: BTreeSet<DependencyException>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub dev_mods: Vec<DevModEntry>,
}

/// An isolated developer mod entry managed outside the Store and Resolvo solver.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DevModEntry {
    pub name: String,
    pub enabled: bool,
    pub directory: bool,
}

/// A direct package requirement, independent of the requesting release and its ancestors.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DependencyException {
    pub dependent: String,
    pub requirement: String,
    pub provider: String,
    pub installed: String,
}

impl DependencyException {
    pub(crate) fn endpoints<'a>(
        &self,
        entries: &'a [ProfileEntry],
    ) -> Option<(&'a ProfileEntry, &'a ProfileEntry)> {
        let find = |source: &str| entries.iter().find(|e| e.source.as_deref() == Some(source));
        let dependent = find(&self.dependent)?;
        let provider = find(&self.provider)?;
        (dependent.dependencies.contains(&self.requirement) && provider.version == self.installed)
            .then_some((dependent, provider))
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProfileEntry {
    pub mod_id: String,
    pub version: String,
    #[serde(default = "default_enabled")]
    pub enabled: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub automatic: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub dependencies: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cur: Option<crate::cur::Relations>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub metapack: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub no_plugin_unit: bool,
}

impl ProfileEntry {
    pub(crate) fn has_plugin_unit(&self) -> bool {
        !self.metapack && !self.no_plugin_unit
    }
}

impl Default for Profile {
    fn default() -> Self {
        Self {
            schema_version: SCHEMA_VERSION,
            name: String::new(),
            id: None,
            active: false,
            entries: Vec::new(),
            config_overrides: Vec::new(),
            accepted_mismatches: BTreeSet::new(),
            dev_mods: Vec::new(),
        }
    }
}

impl Profile {
    pub fn orphaned_dependencies(&self) -> Vec<String> {
        let by_source: std::collections::BTreeMap<_, _> = self
            .entries
            .iter()
            .filter_map(|entry| {
                let package = entry
                    .source
                    .as_deref()?
                    .strip_prefix(crate::thunderstore::SOURCE_PREFIX)?;
                Some((
                    format!("{package}-{}", entry.version).to_ascii_lowercase(),
                    entry,
                ))
            })
            .collect();
        let mut pending: Vec<_> = self
            .entries
            .iter()
            .filter(|entry| !entry.automatic)
            .collect();
        let by_id: std::collections::BTreeMap<_, _> = self
            .entries
            .iter()
            .map(|entry| (&entry.mod_id, entry))
            .collect();
        let mut providers_by_dependent = std::collections::BTreeMap::<_, Vec<_>>::new();
        for edge in crate::transactions::cur_edges(self) {
            if let crate::transactions::DependencyState::Matched { provider } = edge.state
                && let Some(entry) = by_id.get(&provider)
            {
                providers_by_dependent
                    .entry(edge.dependent)
                    .or_default()
                    .push(*entry);
            }
        }
        for accepted in &self.accepted_mismatches {
            if let Some((dependent, provider)) = accepted.endpoints(&self.entries) {
                providers_by_dependent
                    .entry(dependent.mod_id.clone())
                    .or_default()
                    .push(provider);
            }
        }
        let mut required = BTreeSet::new();
        while let Some(entry) = pending.pop() {
            if required.insert(&entry.mod_id) {
                if let Some(providers) = providers_by_dependent.get(&entry.mod_id) {
                    pending.extend(providers);
                }
                pending.extend(
                    entry
                        .dependencies
                        .iter()
                        .filter_map(|id| by_source.get(&id.to_ascii_lowercase()).copied()),
                );
            }
        }
        self.entries
            .iter()
            .filter(|entry| entry.automatic && !required.contains(&entry.mod_id))
            .map(|entry| {
                entry
                    .source
                    .as_deref()
                    .and_then(|s| {
                        s.strip_prefix(crate::thunderstore::SOURCE_PREFIX)
                            .or_else(|| crate::cur::valid_id(s).then_some(s))
                    })
                    .unwrap_or(&entry.mod_id)
                    .to_owned()
            })
            .collect()
    }

    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            ..Self::default()
        }
    }
}

impl Default for ProfileEntry {
    fn default() -> Self {
        Self {
            mod_id: String::new(),
            version: String::new(),
            enabled: true,
            source: None,
            automatic: false,
            dependencies: Vec::new(),
            cur: None,
            metapack: false,
            no_plugin_unit: false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ApplyOp {
    Deploy {
        target: PathBuf,
        mod_id: String,
        version: String,
    },
    Remove {
        target: PathBuf,
    },
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ApplyReport {
    pub applied: Vec<ApplyOp>,
    pub remaining: Vec<ApplyOp>,
}

#[derive(Debug)]
pub enum ProfileError {
    InvalidName(String),
    InvalidEntry {
        mod_id: String,
        version: String,
    },
    MissingVersion {
        mod_id: String,
        version: String,
    },
    DuplicateMod(String),
    DuplicateTarget(PathBuf),
    DuplicatePlugin {
        guid: String,
        first: String,
        second: String,
    },
    OccupiedTarget(PathBuf),
    PlanChanged,
    Link(LinkError),
    Io {
        path: PathBuf,
        source: io::Error,
    },
}

impl std::fmt::Display for ProfileError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidName(value) => {
                write!(formatter, "\"{value}\" is not a valid profile name")
            }
            Self::InvalidEntry { mod_id, version } => {
                write!(
                    formatter,
                    "\"{mod_id}\" or \"{version}\" is not a valid entry"
                )
            }
            Self::MissingVersion { mod_id, version } => {
                write!(formatter, "{mod_id}@{version} is missing from the store")
            }
            Self::DuplicateMod(mod_id) => {
                write!(formatter, "{mod_id} is enabled more than once")
            }
            Self::DuplicateTarget(path) => {
                write!(
                    formatter,
                    "{} is claimed by more than one entry",
                    path.display()
                )
            }
            Self::DuplicatePlugin {
                guid,
                first,
                second,
            } => {
                write!(
                    formatter,
                    "duplicate plugin GUID {guid} in {first} and {second}"
                )
            }
            Self::OccupiedTarget(path) => {
                write!(
                    formatter,
                    "{} is occupied by an unmanaged file or directory",
                    path.display()
                )
            }
            Self::PlanChanged => write!(formatter, "deployment changed; review the plan again"),
            Self::Link(error) => error.fmt(formatter),
            Self::Io { path, source } => write!(formatter, "{}: {source}", path.display()),
        }
    }
}

impl std::error::Error for ProfileError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Link(error) => Some(error),
            Self::Io { source, .. } => Some(source),
            _ => None,
        }
    }
}

impl From<LinkError> for ProfileError {
    fn from(error: LinkError) -> Self {
        Self::Link(error)
    }
}

fn is_valid_name(value: &str) -> bool {
    !value.is_empty()
        && value != "."
        && value != ".."
        && value.bytes().all(
            |byte| matches!(byte, b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'.' | b'-' | b'_'),
        )
}

fn default_schema_version() -> u32 {
    SCHEMA_VERSION
}

fn default_enabled() -> bool {
    true
}

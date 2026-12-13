//! Named sets of Store versions and the active profile marker.

use std::collections::BTreeSet;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::links::{LinkError, LinkIndex, LinkKind};
use crate::logs::Logs;

pub mod catalog;
pub(crate) mod cupkg;
pub(crate) mod cupkg_archive;
mod deployment;
pub mod generations;
#[doc(hidden)]
pub use catalog as v2;

pub(crate) use deployment::{
    Deployment, check_deployment_targets, deployment, deployment_from_paths, deployment_target,
    entry_target, verified_deployment_source,
};
pub use deployment::{apply_plan, plan_apply};

const PROFILES_DIR: &str = "Profiles";
const ACTIVE_FILE: &str = "active.txt";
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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub link: Option<LinkKind>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub automatic: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub dependencies: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cur: Option<crate::cur::Relations>,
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
        let mut cur_providers = std::collections::BTreeMap::<_, Vec<_>>::new();
        for edge in crate::transactions::cur_edges(self) {
            if let crate::transactions::DependencyState::Matched { provider } = edge.state
                && let Some(entry) = by_id.get(&provider)
            {
                cur_providers
                    .entry(edge.dependent)
                    .or_default()
                    .push(*entry);
            }
        }
        let mut required = BTreeSet::new();
        while let Some(entry) = pending.pop() {
            if required.insert(&entry.mod_id) {
                if let Some(providers) = cur_providers.get(&entry.mod_id) {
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
            link: None,
            automatic: false,
            dependencies: Vec::new(),
            cur: None,
        }
    }
}

#[derive(Clone)]
pub struct ProfileStore {
    root: PathBuf,
    logs: Option<Arc<Logs>>,
}

impl std::fmt::Debug for ProfileStore {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("ProfileStore")
            .field("root", &self.root)
            .finish()
    }
}

impl ProfileStore {
    pub fn new(app_data: impl Into<PathBuf>) -> Self {
        Self {
            root: app_data.into(),
            logs: None,
        }
    }

    pub(crate) fn with_logs(mut self, logs: Arc<Logs>) -> Self {
        self.logs = Some(logs);
        self
    }

    pub fn list(&self) -> Vec<String> {
        let mut names = Vec::new();
        let Ok(entries) = fs::read_dir(self.directory()) else {
            return names;
        };
        for entry in entries.flatten() {
            if !entry
                .file_type()
                .map(|kind| kind.is_file())
                .unwrap_or(false)
            {
                continue;
            }
            let path = entry.path();
            if path.extension().and_then(|extension| extension.to_str()) != Some("json") {
                continue;
            }
            let Some(name) = path.file_stem().and_then(|stem| stem.to_str()) else {
                continue;
            };
            if is_valid_name(name) {
                names.push(name.to_owned());
            }
        }
        names.sort();
        names
    }

    pub fn load(&self, name: &str) -> Option<Profile> {
        let mut profile = self.load_file(name)?;
        profile.active = self.active().as_deref() == Some(name);
        Some(profile)
    }

    fn load_file(&self, name: &str) -> Option<Profile> {
        if !is_valid_name(name) {
            return None;
        }
        let raw = fs::read_to_string(self.profile_file(name)).ok()?;
        let mut profile: Profile = serde_json::from_str(&raw).ok()?;
        profile.name = name.to_owned();
        Some(profile)
    }

    pub fn save(&self, profile: &Profile) -> io::Result<()> {
        self.write_file(profile)?;
        if profile.active {
            self.write_active(Some(&profile.name))?;
            self.rewrite_flags(Some(&profile.name), Some(&profile.name));
        } else if self.active_marker().as_deref() == Some(profile.name.as_str()) {
            self.write_active(None)?;
        }
        Ok(())
    }

    pub(crate) fn save_deployed(&self, profile: &Profile) -> Result<(), ProfileError> {
        let saved = if self.active().as_deref() == Some(&profile.name) {
            self.write_file(profile)
        } else {
            self.save(profile)
        };
        saved.map_err(|source| ProfileError::Commit {
            name: profile.name.clone(),
            source,
        })
    }

    pub fn prepare_generation_profile(&self, name: &str) -> io::Result<Profile> {
        let mut profile = self.load(name).ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::NotFound,
                format!("profile {name:?} does not exist"),
            )
        })?;
        if profile.id.is_none() {
            validate_name(name)?;
            let lock = generations::lock_file(&self.directory().join("identities.lock"))?;
            profile = self.load(name).ok_or_else(|| {
                io::Error::new(
                    io::ErrorKind::NotFound,
                    format!("profile {name:?} does not exist"),
                )
            })?;
            if profile.id.is_none() {
                profile.id = Some(generations::new_id("profile"));
                self.write_file(&profile)?;
            }
            drop(lock);
        }
        Ok(profile)
    }

    fn write_file(&self, profile: &Profile) -> io::Result<()> {
        validate_name(&profile.name)?;
        for entry in &profile.entries {
            if !is_valid_name(&entry.mod_id) || !is_valid_name(&entry.version) {
                return Err(invalid_input(format!(
                    "{}/{} is not a valid mod id and version",
                    entry.mod_id, entry.version
                )));
            }
        }
        let mut profile = profile.clone();
        if profile.id.is_none() {
            profile.id = self.load_file(&profile.name).and_then(|saved| saved.id);
        }
        let json = serde_json::to_string_pretty(&profile).map_err(io::Error::other)?;
        crate::atomic::replace(
            &self.profile_file(&profile.name),
            format!("{json}\n").as_bytes(),
        )
    }

    fn rewrite_flags(&self, active: Option<&str>, skip: Option<&str>) {
        for name in self.list() {
            if skip == Some(name.as_str()) {
                continue;
            }
            let Some(mut profile) = self.load_file(&name) else {
                continue;
            };
            let is_active = active == Some(name.as_str());
            if profile.active != is_active {
                profile.active = is_active;
                if let Err(error) = self.write_file(&profile)
                    && let Some(logs) = &self.logs
                {
                    logs.error(
                        &format!("Profiles: sync active flag in {name}.json"),
                        &error,
                    );
                }
            }
        }
    }

    pub fn remove(&self, name: &str) -> io::Result<()> {
        validate_name(name)?;
        match fs::remove_file(self.profile_file(name)) {
            Ok(()) => {}
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(error),
        }
        if self.active_marker().as_deref() == Some(name) {
            self.write_active(None)?;
        }
        Ok(())
    }

    pub fn rename(&self, from: &str, to: &str) -> io::Result<()> {
        validate_name(from)?;
        validate_name(to)?;
        if from == to {
            return Ok(());
        }
        let Some(mut profile) = self.load(from) else {
            return Err(io::Error::new(
                io::ErrorKind::NotFound,
                format!("profile \"{from}\" does not exist"),
            ));
        };
        if self.profile_file(to).is_file() {
            return Err(io::Error::new(
                io::ErrorKind::AlreadyExists,
                format!("profile \"{to}\" already exists"),
            ));
        }
        profile.name = to.to_owned();
        self.save(&profile)?;
        self.remove(from)?;
        Ok(())
    }

    pub fn active(&self) -> Option<String> {
        let name = self.active_marker()?;
        self.profile_file(&name).is_file().then_some(name)
    }

    pub fn set_active(&self, name: Option<&str>) -> io::Result<()> {
        if let Some(name) = name {
            validate_name(name)?;
            if !self.profile_file(name).is_file() {
                return Err(io::Error::new(
                    io::ErrorKind::NotFound,
                    format!("profile \"{name}\" does not exist"),
                ));
            }
        }
        self.write_active(name)?;
        self.rewrite_flags(name, None);
        Ok(())
    }

    fn directory(&self) -> PathBuf {
        self.root.join(PROFILES_DIR)
    }

    fn profile_file(&self, name: &str) -> PathBuf {
        self.directory().join(format!("{name}.json"))
    }

    fn active_marker(&self) -> Option<String> {
        let raw = fs::read_to_string(self.directory().join(ACTIVE_FILE)).ok()?;
        let name = raw.trim();
        is_valid_name(name).then(|| name.to_owned())
    }

    fn write_active(&self, name: Option<&str>) -> io::Result<()> {
        let path = self.directory().join(ACTIVE_FILE);
        match name {
            Some(name) => crate::atomic::replace(&path, format!("{name}\n").as_bytes()),
            None => match fs::remove_file(&path) {
                Ok(()) => Ok(()),
                Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
                Err(error) => Err(error),
            },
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

impl ApplyOp {
    pub(crate) fn target(&self) -> &Path {
        match self {
            Self::Deploy { target, .. } | Self::Remove { target } => target,
        }
    }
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
    AdditionalTarget(PathBuf),
    PlanChanged,
    Commit {
        name: String,
        source: io::Error,
    },
    OutsideGame(PathBuf),
    Link(LinkError),
    Apply {
        report: Box<ApplyReport>,
        source: Box<ProfileError>,
        index_error: Option<io::Error>,
    },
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
            Self::AdditionalTarget(path) => write!(
                formatter,
                "the deployment would also change {}; review and apply the profile before retrying",
                path.display()
            ),
            Self::Commit { name, source } => {
                write!(
                    formatter,
                    "deployment completed, but profile \"{name}\" could not be saved or activated: {source}"
                )
            }
            Self::OutsideGame(path) => {
                write!(formatter, "{} is outside the game folder", path.display())
            }
            Self::Link(error) => error.fmt(formatter),
            Self::Apply {
                report,
                source,
                index_error,
            } => {
                write!(
                    formatter,
                    "deployment failed after {} of {} operations: {source}",
                    report.applied.len(),
                    report.applied.len() + report.remaining.len()
                )?;
                if let Some(error) = index_error {
                    write!(formatter, "; could not save Links.json: {error}")?;
                }
                Ok(())
            }
            Self::Io { path, source } => write!(formatter, "{}: {source}", path.display()),
        }
    }
}

impl std::error::Error for ProfileError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Link(error) => Some(error),
            Self::Apply { source, .. } => Some(source.as_ref()),
            Self::Io { source, .. } | Self::Commit { source, .. } => Some(source),
            _ => None,
        }
    }
}

impl From<LinkError> for ProfileError {
    fn from(error: LinkError) -> Self {
        Self::Link(error)
    }
}

#[cfg_attr(not(test), allow(dead_code))]
pub(crate) fn checkpoint(
    name: String,
    base: Option<&Profile>,
    index: &LinkIndex,
    adopted: Vec<ProfileEntry>,
) -> Profile {
    let mut profile = base.cloned().unwrap_or_else(|| Profile::new(name.clone()));
    profile.name = name;
    profile.active = true;
    profile
        .entries
        .retain(|entry| !adopted.iter().any(|item| item.mod_id == entry.mod_id));
    profile.entries.extend(adopted);
    for (_, link) in index.entries() {
        if profile
            .entries
            .iter()
            .any(|entry| entry.mod_id == link.mod_id)
        {
            continue;
        }
        profile.entries.push(ProfileEntry {
            mod_id: link.mod_id.clone(),
            version: link.version.clone(),
            enabled: true,
            source: None,
            link: Some(link.kind),
            ..ProfileEntry::default()
        });
    }
    profile
}

// These names become single path components, so the store's allow-list keeps ids, versions and profile names contained.
fn is_valid_name(value: &str) -> bool {
    !value.is_empty()
        && value != "."
        && value != ".."
        && value.bytes().all(
            |byte| matches!(byte, b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'.' | b'-' | b'_'),
        )
}

fn validate_name(value: &str) -> io::Result<()> {
    if is_valid_name(value) {
        Ok(())
    } else {
        Err(invalid_input(format!(
            "\"{value}\" is not a valid profile name"
        )))
    }
}

fn invalid_input(message: String) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, message)
}

fn default_schema_version() -> u32 {
    SCHEMA_VERSION
}

fn default_enabled() -> bool {
    true
}

#[cfg(test)]
mod tests;

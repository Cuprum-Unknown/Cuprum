//! Scan BepInEx plugins, match them against the cached community catalogue, and toggle or delete them.

use std::io;
use std::path::{Path, PathBuf};

use chrono::{DateTime, Utc};

use crate::catalogs::DependencyRequirement;

mod dependencies;
mod dotnet;
mod mutations;
mod scan;

pub use dependencies::{DependencyIssue, IssueKind};
pub(crate) use dependencies::{check_requirements, requirements_for};
pub(crate) use dotnet::bridge_protocol;
pub(crate) use dotnet::read_dll as read_dll_evidence;
pub use mutations::{
    DeleteScope, delete_all, delete_all_scope, delete_mod, delete_scope, set_all_enabled,
    set_enabled,
};
pub(crate) use mutations::{delete_all_except, set_all_enabled_except};
pub(crate) use scan::{
    annotate, build_mod, build_mod_with_preferred, collect_dlls, is_disabled_path,
};
pub use scan::{find_plugins_dir, plugins_dir, scan};

pub(crate) fn read_assembly_version(path: &Path) -> Option<String> {
    dotnet::read_dll(path).and_then(|evidence| evidence.assembly_version)
}

pub(crate) fn read_mod_version(path: &Path) -> Option<String> {
    let evidence = dotnet::read_dll(path)?;
    evidence.plugin_version.or(evidence.assembly_version)
}

pub(crate) fn read_dependencies(path: &Path) -> Vec<DependencyRequirement> {
    dotnet::read_dll(path)
        .map(|evidence| evidence.dependencies)
        .unwrap_or_default()
}

pub(crate) fn read_identity(path: &Path) -> Option<(String, Option<String>)> {
    let evidence = dotnet::read_dll(path)?;
    let name = path.file_stem()?.to_string_lossy().into_owned();
    Some((name, evidence.plugin_guid))
}

const DLL_SUFFIX: &str = ".dll";
const DISABLED_SUFFIX: &str = ".disabled";

#[derive(Debug)]
pub enum ModsError {
    Missing(PathBuf),
    Read {
        path: PathBuf,
        source: io::Error,
    },
    OutsidePlugins(PathBuf),
    NotAFile(PathBuf),
    ToggleTargetExists {
        from: PathBuf,
        to: PathBuf,
    },
    Toggle {
        from: PathBuf,
        to: PathBuf,
        source: io::Error,
    },
    Delete {
        path: PathBuf,
        source: io::Error,
    },
}

impl std::fmt::Display for ModsError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Missing(path) => write!(formatter, "{} was not found.", path.display()),
            Self::Read { path, source } => {
                write!(formatter, "Could not read {}: {source}", path.display())
            }
            Self::OutsidePlugins(path) => {
                write!(
                    formatter,
                    "{} is outside the Plugins folder.",
                    path.display()
                )
            }
            Self::NotAFile(path) => {
                write!(formatter, "{} is not a regular file.", path.display())
            }
            Self::ToggleTargetExists { from, to } => write!(
                formatter,
                "Cannot rename '{}' because '{}' already exists.",
                file_name(from),
                file_name(to)
            ),
            Self::Toggle { from, to, source } => write!(
                formatter,
                "Could not rename '{}' to '{}': {source}",
                file_name(from),
                file_name(to)
            ),
            Self::Delete { path, source } => {
                write!(formatter, "Could not delete {}: {source}", path.display())
            }
        }
    }
}

impl std::error::Error for ModsError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Missing(_) | Self::OutsidePlugins(_) | Self::NotAFile(_) => None,
            Self::ToggleTargetExists { .. } => None,
            Self::Read { source, .. }
            | Self::Toggle { source, .. }
            | Self::Delete { source, .. } => Some(source),
        }
    }
}

fn file_name(path: &Path) -> String {
    path.file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.display().to_string())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModStatus {
    Disabled,
    Unlisted,
    UpToDate,
    OutOfDate,
    Unknown,
}

impl ModStatus {
    pub fn label(self) -> &'static str {
        match self {
            Self::Disabled => "Disabled",
            Self::Unlisted => "Not listed",
            Self::UpToDate => "Up to date",
            Self::OutOfDate => "Update available",
            Self::Unknown => "Update unknown",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstalledMod {
    pub name: String,
    pub installed_version: Option<String>,
    pub thunderstore_package: Option<String>,
    pub assembly_version: Option<String>,
    pub bepinex_version: Option<String>,
    pub expected_version: Option<String>,
    pub author: Option<String>,
    pub description: Option<String>,
    pub guid: Option<String>,
    pub nexus_url: Option<String>,
    pub metadata_id: Option<String>,
    pub source_path: PathBuf,
    pub dll_paths: Vec<PathBuf>,
    pub modified_at: Option<DateTime<Utc>>,
    pub expected_modified_at: Option<DateTime<Utc>>,
    pub disabled: bool,
    pub status: ModStatus,
    pub declared_dependencies: Vec<DependencyRequirement>,
    pub missing_dependencies: Vec<String>,
    pub incompatible_with: Vec<String>,
}

impl InstalledMod {
    pub fn row_key(&self) -> String {
        format!(
            "{}|{}|{}|{}|{}|{}",
            self.name,
            self.status.label(),
            self.version_label(),
            self.evidence_label(),
            self.disabled,
            self.source_path.display()
        )
    }

    pub fn version_label(&self) -> String {
        match (&self.installed_version, &self.expected_version) {
            (Some(installed), Some(expected)) if installed != expected => {
                format!("{installed} → {expected}")
            }
            (Some(installed), _) => installed.clone(),
            (None, Some(expected)) => format!("{expected} (catalogue)"),
            _ => String::from("No version"),
        }
    }

    pub fn author_label(&self) -> String {
        self.author
            .clone()
            .filter(|value| !value.trim().is_empty())
            .unwrap_or_else(|| String::from("Unknown author"))
    }

    pub fn evidence_label(&self) -> String {
        let mut evidence = Vec::new();
        if let Some(version) = &self.bepinex_version {
            evidence.push(format!("BepInEx {version}"));
        }
        if let Some(version) = &self.assembly_version {
            evidence.push(format!("Assembly {version}"));
        }
        if let Some(modified) = self.modified_at {
            evidence.push(format!("Modified {}", modified.format("%Y-%m-%d %H:%M")));
        }
        if evidence.is_empty() {
            String::from("No version evidence found")
        } else {
            evidence.join(" · ")
        }
    }

    pub fn status_label(&self) -> &'static str {
        self.status.label()
    }

    pub fn status_detail(&self) -> String {
        match self.status {
            ModStatus::Disabled => String::from("Disabled — re-enable to manage updates."),
            ModStatus::Unlisted => String::from(
                "Not listed in the community catalogue; release checks can still find updates.",
            ),
            ModStatus::UpToDate => String::from(
                "Up to date: the available version or file-time evidence is not older than the catalogue.",
            ),
            ModStatus::OutOfDate => String::from(
                "Out of date: the installed version is older than the catalogue version.",
            ),
            ModStatus::Unknown => String::from("No comparable version or modified time was found."),
        }
    }

    pub fn description_label(&self) -> String {
        self.description
            .clone()
            .filter(|value| !value.trim().is_empty())
            .unwrap_or_else(|| String::from("No description was supplied by the mod author."))
    }
}

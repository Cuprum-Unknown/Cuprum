//! Plans staged package payloads and verifies their import into the Store.

use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::{Component, Path, PathBuf};

use crate::install::{FileAction, Layout, PackageFile, PlannedFile, UpgradePlan};
use crate::links::LinkError;
use crate::profiles::{ApplyReport, ProfileEntry, ProfileError};
use crate::store::{Store, StoreEntry, StoreError, StoredMod, hash_file, verify_payload};

pub use crate::legacy_package_deployment::{PackageContext, apply};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PackagePlan {
    pub mod_id: String,
    pub version: String,
    pub source: String,
    pub target: PathBuf,
    pub(crate) target_existed: bool,
    pub previous: Option<PathBuf>,
    pub managed_previous: Option<PathBuf>,
    pub replacement: Option<ProfileEntry>,
    pub staging: PathBuf,
    pub files: Vec<PackageFile>,
    pub single: bool,
    pub warnings: Vec<String>,
    pub dependencies: Vec<String>,
}

impl PackagePlan {
    pub fn preview(&self) -> UpgradePlan {
        let replacing = self.previous.is_some() || self.target_existed;
        let action = if replacing {
            FileAction::Replace
        } else {
            FileAction::Create
        };
        let (target_root, files) = if self.single {
            let root = self
                .target
                .parent()
                .map(Path::to_path_buf)
                .unwrap_or_else(|| self.target.clone());
            let file = &self.files[0];
            (
                root,
                vec![PlannedFile {
                    staged: file.staged.clone(),
                    target: self.target.clone(),
                    action,
                    size: file.size,
                }],
            )
        } else {
            (
                self.target.clone(),
                self.files
                    .iter()
                    .map(|file| PlannedFile {
                        staged: file.staged.clone(),
                        target: self.target.join(&file.relative),
                        action,
                        size: file.size,
                    })
                    .collect(),
            )
        };
        UpgradePlan {
            layout: if self.single {
                Layout::Dll
            } else {
                Layout::Mod
            },
            target_root,
            files,
            conflicts: Vec::new(),
            warnings: self.warnings.clone(),
        }
    }
}

#[derive(Debug, Clone)]
pub struct PackageReport {
    pub stored: StoredMod,
    pub files: usize,
    pub backup: Option<PathBuf>,
    pub profile: String,
    pub applied: ApplyReport,
}

#[derive(Debug)]
pub enum PackageError {
    Store(StoreError),
    Profile(ProfileError),
    Link(LinkError),
    MissingPayload(PathBuf),
    PayloadConflict {
        mod_id: String,
        version: String,
        file: String,
    },
    InvalidRelative(PathBuf),
    ProfileMissing(String),
    StoreChanged(PathBuf),
    AfterBackup {
        backup: PathBuf,
        source: Box<PackageError>,
        recovery: Option<Result<(), Box<PackageError>>>,
    },
    Io {
        path: PathBuf,
        source: io::Error,
    },
}

impl From<StoreError> for PackageError {
    fn from(error: StoreError) -> Self {
        Self::Store(error)
    }
}

impl From<ProfileError> for PackageError {
    fn from(error: ProfileError) -> Self {
        Self::Profile(error)
    }
}

impl From<LinkError> for PackageError {
    fn from(error: LinkError) -> Self {
        Self::Link(error)
    }
}

impl std::fmt::Display for PackageError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Store(error) => write!(formatter, "store: {error}"),
            Self::Profile(error) => write!(formatter, "profile: {error}"),
            Self::Link(error) => write!(formatter, "link: {error}"),
            Self::MissingPayload(path) => {
                write!(
                    formatter,
                    "package payload is missing at {}",
                    path.display()
                )
            }
            Self::PayloadConflict {
                mod_id,
                version,
                file,
            } => write!(
                formatter,
                "Store already contains different content for {mod_id}@{version} ({file})."
            ),
            Self::InvalidRelative(path) => {
                write!(formatter, "package path is not safe: {}", path.display())
            }
            Self::ProfileMissing(name) => {
                write!(formatter, "profile \"{name}\" is missing")
            }
            Self::StoreChanged(path) => {
                write!(formatter, "stored payload has changed: {}", path.display())
            }
            Self::AfterBackup {
                backup,
                source,
                recovery,
            } => {
                write!(formatter, "{source}; backup: {}", backup.display())?;
                match recovery {
                    Some(Ok(())) => write!(formatter, "; previous files were restored")?,
                    Some(Err(error)) => write!(formatter, "; recovery failed: {error}")?,
                    None => {}
                }
                Ok(())
            }
            Self::Io { path, source } => write!(formatter, "{}: {source}", path.display()),
        }
    }
}

impl std::error::Error for PackageError {}

pub(crate) fn import_package(plan: &PackagePlan, store: &Store) -> Result<StoredMod, PackageError> {
    let temporary = plan.staging.join("package-payload");
    if temporary.symlink_metadata().is_ok() {
        fs::remove_dir_all(&temporary).map_err(|source| PackageError::Io {
            path: temporary.clone(),
            source,
        })?;
    }
    fs::create_dir_all(&temporary).map_err(|source| PackageError::Io {
        path: temporary.clone(),
        source,
    })?;
    let copied = copy_payload(plan, &temporary);
    if let Err(error) = copied {
        let _ = fs::remove_dir_all(&temporary);
        return Err(error);
    }
    let imported = store.import_dir(&temporary, &plan.mod_id, &plan.version, &plan.source);
    let _ = fs::remove_dir_all(&temporary);
    match imported {
        Ok(stored) => Ok(stored),
        Err(StoreError::AlreadyExists(_)) => {
            let path = store
                .resolve(&plan.mod_id, &plan.version)
                .ok_or_else(|| PackageError::MissingPayload(plan.target.clone()))?;
            let entry = store
                .read_entry(&plan.mod_id, &plan.version)
                .ok_or_else(|| PackageError::MissingPayload(path.clone()))?;
            verify_payload(&path, &entry).map_err(PackageError::StoreChanged)?;
            if let Some(file) = payload_difference(plan, &entry)? {
                return Err(PackageError::PayloadConflict {
                    mod_id: plan.mod_id.clone(),
                    version: plan.version.clone(),
                    file,
                });
            }
            Ok(StoredMod {
                mod_id: plan.mod_id.clone(),
                version: plan.version.clone(),
                path,
                size_bytes: entry.files.iter().map(|file| file.len).sum(),
            })
        }
        Err(error) => Err(PackageError::Store(error)),
    }
}

fn payload_difference(
    plan: &PackagePlan,
    entry: &StoreEntry,
) -> Result<Option<String>, PackageError> {
    let mut expected = BTreeMap::new();
    for file in &plan.files {
        let path = file.relative.to_string_lossy().replace('\\', "/");
        let hash = hash_file(&file.staged).map_err(|source| PackageError::Io {
            path: file.staged.clone(),
            source,
        })?;
        expected.insert(path, (file.size, hash));
    }
    for stored in &entry.files {
        let Some((size, hash)) = expected.remove(&stored.path) else {
            return Ok(Some(stored.path.clone()));
        };
        if size != stored.len || hash != stored.sha256 {
            return Ok(Some(stored.path.clone()));
        }
    }
    Ok(expected.into_keys().next())
}

fn copy_payload(plan: &PackagePlan, root: &Path) -> Result<(), PackageError> {
    for file in &plan.files {
        if !is_plain_relative(&file.relative) {
            return Err(PackageError::InvalidRelative(file.relative.clone()));
        }
        let target = root.join(&file.relative);
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent).map_err(|source| PackageError::Io {
                path: parent.to_path_buf(),
                source,
            })?;
        }
        fs::copy(&file.staged, &target).map_err(|source| PackageError::Io {
            path: target.clone(),
            source,
        })?;
    }
    Ok(())
}

fn is_plain_relative(path: &Path) -> bool {
    !path.as_os_str().is_empty()
        && path
            .components()
            .all(|component| matches!(component, Component::Normal(_)))
}

#[cfg(test)]
mod tests;

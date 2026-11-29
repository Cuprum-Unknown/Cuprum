//! Builds a safe file plan from a staged archive. No writes.

use std::collections::BTreeSet;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use crate::paths;

use super::archive::{StagedArchive, StagedFile};
use super::layout::{
    common_root, detect_layout, has_plugins_prefix, is_single_dll, relative_for, usable_files,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Layout {
    BepInEx,
    Mod,
    Dll,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileAction {
    Create,
    Replace,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlannedFile {
    pub staged: PathBuf,
    pub target: PathBuf,
    pub action: FileAction,
    pub size: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UpgradePlan {
    pub layout: Layout,
    pub target_root: PathBuf,
    pub files: Vec<PlannedFile>,
    pub conflicts: Vec<PathBuf>,
    pub warnings: Vec<String>,
}

impl UpgradePlan {
    pub fn can_apply(&self) -> bool {
        self.conflicts.is_empty() && !self.files.is_empty()
    }
}

pub struct PlanTarget<'a> {
    pub root: &'a Path,
    pub plugins: &'a Path,
    pub owned_root: &'a Path,
    pub owned_files: &'a [PathBuf],
}

#[derive(Debug)]
pub enum PlanError {
    NoPayload,
    SingleDllOnly,
    NotDll(String),
    NoMatchingDll(String),
    AmbiguousDll(String),
    UnsafePath(String),
    Outside(PathBuf),
    Duplicate(PathBuf),
    NotADirectory(PathBuf),
    Unsupported(String),
    Io { path: PathBuf, source: io::Error },
}

impl std::fmt::Display for PlanError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NoPayload => formatter.write_str("archive has no installable files"),
            Self::SingleDllOnly => {
                formatter.write_str("a bare DLL update must contain exactly one file")
            }
            Self::NotDll(name) => write!(formatter, "{name} is not a DLL"),
            Self::NoMatchingDll(name) => {
                write!(
                    formatter,
                    "release DLL {name} does not match an installed DLL"
                )
            }
            Self::AmbiguousDll(name) => {
                write!(
                    formatter,
                    "release DLL {name} matches more than one installed DLL"
                )
            }
            Self::UnsafePath(path) => write!(formatter, "archive path is not safe: {path}"),
            Self::Outside(path) => write!(
                formatter,
                "{} would be written outside the target",
                path.display()
            ),
            Self::Duplicate(path) => {
                write!(formatter, "archive has duplicate path {}", path.display())
            }
            Self::NotADirectory(path) => {
                write!(formatter, "{} is not a directory", path.display())
            }
            Self::Unsupported(message) => formatter.write_str(message),
            Self::Io { path, source } => write!(formatter, "{}: {source}", path.display()),
        }
    }
}

impl std::error::Error for PlanError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io { source, .. } => Some(source),
            _ => None,
        }
    }
}

pub fn plan_upgrade(
    staged: &StagedArchive,
    target: PlanTarget<'_>,
) -> Result<UpgradePlan, PlanError> {
    let usable = usable_files(staged);
    if usable.is_empty() {
        return Err(PlanError::NoPayload);
    }
    let layout = detect_layout(&usable);
    let plugins_layout = layout == Layout::Mod && has_plugins_prefix(&usable);
    let target_root = if layout == Layout::BepInEx || plugins_layout {
        target.plugins.to_path_buf()
    } else {
        target.root.to_path_buf()
    };
    let wrapper = if layout == Layout::Mod && !plugins_layout {
        common_root(&usable)
    } else {
        None
    };
    let mut files = Vec::new();
    let mut conflicts = BTreeSet::new();
    let mut seen = BTreeSet::new();
    let mut ignored = 0;
    for file in &usable {
        let Some(relative) = relative_for(file, layout, wrapper.as_deref(), plugins_layout) else {
            ignored += 1;
            continue;
        };
        if relative.as_os_str().is_empty() {
            ignored += 1;
            continue;
        }
        let target_path = target_root.join(&relative);
        if !paths::is_inside(&target_path, &target_root) {
            return Err(PlanError::Outside(target_path));
        }
        let key = target_path.to_string_lossy().to_lowercase();
        if !seen.insert(key) {
            return Err(PlanError::Duplicate(target_path));
        }
        let action = match fs::symlink_metadata(&target_path) {
            Ok(metadata) => {
                if metadata.file_type().is_symlink()
                    || metadata.is_dir()
                    || !is_owned(&target_path, &target)
                {
                    conflicts.insert(target_path.clone());
                }
                FileAction::Replace
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                if parent_is_blocked(&target_path, &target_root)? {
                    conflicts.insert(target_path.clone());
                }
                FileAction::Create
            }
            Err(source) => {
                return Err(PlanError::Io {
                    path: target_path,
                    source,
                });
            }
        };
        files.push(PlannedFile {
            staged: file.path.clone(),
            target: target_path,
            action,
            size: file.size,
        });
    }
    if files.is_empty() {
        return Err(PlanError::NoPayload);
    }
    let mut warnings = Vec::new();
    if ignored > 0 {
        warnings.push(format!(
            "{ignored} archive file(s) outside the install root were ignored."
        ));
    }
    if !conflicts.is_empty() {
        warnings.push(format!(
            "{} existing file(s) belong to another mod or BepInEx and will not be overwritten.",
            conflicts.len()
        ));
    }
    Ok(UpgradePlan {
        layout,
        target_root,
        files,
        conflicts: conflicts.into_iter().collect(),
        warnings,
    })
}

pub fn plan_payload(
    staged: &StagedArchive,
    target: PlanTarget<'_>,
) -> Result<UpgradePlan, PlanError> {
    let usable = usable_files(staged);
    if is_single_dll(&usable) {
        plan_bare_dll(&usable, target)
    } else {
        plan_upgrade(staged, target)
    }
}

fn plan_bare_dll(files: &[&StagedFile], target: PlanTarget<'_>) -> Result<UpgradePlan, PlanError> {
    let [file] = files else {
        return Err(PlanError::SingleDllOnly);
    };
    let name = file
        .relative
        .file_name()
        .and_then(|value| value.to_str())
        .ok_or_else(|| PlanError::UnsafePath(file.relative.display().to_string()))?;
    if !name.to_ascii_lowercase().ends_with(".dll") {
        return Err(PlanError::NotDll(name.to_string()));
    }
    let mut matches = target.owned_files.iter().filter(|owned| {
        owned
            .file_name()
            .and_then(|value| value.to_str())
            .is_some_and(|owned| owned.eq_ignore_ascii_case(name))
    });
    let (owned, renamed) = match (matches.next(), matches.next()) {
        (Some(owned), None) => (owned.clone(), false),
        (None, _) if target.owned_files.len() == 1 => (target.owned_files[0].clone(), true),
        (Some(_), Some(_)) => return Err(PlanError::AmbiguousDll(name.to_string())),
        (None, _) => return Err(PlanError::NoMatchingDll(name.to_string())),
    };
    if !paths::is_inside(&owned, target.root) {
        return Err(PlanError::Outside(owned));
    }
    let mut warnings = Vec::new();
    if renamed {
        warnings.push(format!(
            "release DLL {name} differs from the installed {}; replacing it because the mod has a single DLL.",
            owned.display()
        ));
    }
    let mut conflicts = Vec::new();
    let action = match fs::symlink_metadata(&owned) {
        Ok(metadata) if metadata.is_file() && !metadata.file_type().is_symlink() => {
            FileAction::Replace
        }
        Ok(_) => {
            conflicts.push(owned.clone());
            FileAction::Replace
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => FileAction::Create,
        Err(source) => {
            return Err(PlanError::Io {
                path: owned,
                source,
            });
        }
    };
    let target_root = owned
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_else(|| target.root.to_path_buf());
    Ok(UpgradePlan {
        layout: Layout::Dll,
        target_root,
        files: vec![PlannedFile {
            staged: file.path.clone(),
            target: owned,
            action,
            size: file.size,
        }],
        conflicts,
        warnings,
    })
}

const RESERVED_NAMES: [&str; 22] = [
    "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8",
    "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
];

pub fn normalize_install_name(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .map(|character| {
            if character.is_ascii_alphanumeric() || matches!(character, '.' | '_' | '-') {
                character
            } else {
                '-'
            }
        })
        .collect();
    let trimmed = cleaned
        .trim_matches(|character| matches!(character, '.' | '-' | ' '))
        .to_string();
    if trimmed.is_empty() {
        return String::from("mod");
    }
    let mut normalized = trimmed;
    let stem = normalized
        .split('.')
        .next()
        .unwrap_or_default()
        .to_ascii_uppercase();
    if RESERVED_NAMES.contains(&stem.as_str()) {
        normalized.push('-');
    }
    normalized
}

fn is_owned(target: &Path, plan_target: &PlanTarget<'_>) -> bool {
    if plan_target
        .owned_files
        .iter()
        .any(|file| paths::is_inside(target, file))
    {
        return true;
    }
    plan_target.owned_root.is_dir() && paths::is_inside(target, plan_target.owned_root)
}

fn parent_is_blocked(target: &Path, root: &Path) -> Result<bool, PlanError> {
    let mut current = target.parent();
    while let Some(directory) = current {
        if !paths::is_inside(directory, root) {
            return Ok(true);
        }
        match fs::symlink_metadata(directory) {
            Ok(metadata) if metadata.is_dir() => return Ok(false),
            Ok(_) => return Ok(true),
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                if directory == root {
                    return Ok(false);
                }
                current = directory.parent();
            }
            Err(source) => {
                return Err(PlanError::Io {
                    path: directory.to_path_buf(),
                    source,
                });
            }
        }
    }
    Ok(true)
}

#[cfg(test)]
mod tests;

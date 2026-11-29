//! Toggle or delete unmanaged Plugins entries and preview deletion scope.

use std::fs;
use std::path::{Component, Path, PathBuf};

use super::{
    DISABLED_SUFFIX, InstalledMod, ModsError, collect_dlls, is_disabled_path, scan::all_entries,
};
use crate::paths;

pub fn set_enabled(plugins: &Path, item: &InstalledMod, enabled: bool) -> Result<usize, ModsError> {
    rename_dlls(plugins, &item.dll_paths, enabled)
}

pub fn set_all_enabled(plugins: &Path, enabled: bool) -> Result<usize, ModsError> {
    set_all_enabled_except(plugins, enabled, &[])
}

pub(crate) fn set_all_enabled_except(
    plugins: &Path,
    enabled: bool,
    skip: &[PathBuf],
) -> Result<usize, ModsError> {
    let dlls = collect_dlls(plugins)
        .into_iter()
        .filter(|dll| !is_skipped(dll, skip))
        .collect::<Vec<_>>();
    rename_dlls(plugins, &dlls, enabled)
}

fn is_skipped(path: &Path, skip: &[PathBuf]) -> bool {
    skip.iter().any(|root| path.starts_with(root))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeleteScope {
    pub roots: Vec<PathBuf>,
    pub files: usize,
}

pub fn delete_scope(plugins: &Path, item: &InstalledMod) -> Result<DeleteScope, ModsError> {
    scope_of(plugins, vec![item.source_path.clone()])
}

pub fn delete_all_scope(plugins: &Path) -> Result<DeleteScope, ModsError> {
    delete_all_scope_except(plugins, &[])
}

fn delete_all_scope_except(plugins: &Path, skip: &[PathBuf]) -> Result<DeleteScope, ModsError> {
    let roots = all_entries(plugins)?
        .into_iter()
        .filter(|root| !is_skipped(root, skip))
        .collect();
    scope_of(plugins, roots)
}

pub fn delete_mod(plugins: &Path, item: &InstalledMod) -> Result<usize, ModsError> {
    delete_roots(plugins, vec![item.source_path.clone()])
}

pub fn delete_all(plugins: &Path) -> Result<usize, ModsError> {
    delete_all_except(plugins, &[])
}

pub(crate) fn delete_all_except(plugins: &Path, skip: &[PathBuf]) -> Result<usize, ModsError> {
    let roots = all_entries(plugins)?
        .into_iter()
        .filter(|root| !is_skipped(root, skip))
        .collect();
    delete_roots(plugins, roots)
}

fn scope_of(plugins: &Path, roots: Vec<PathBuf>) -> Result<DeleteScope, ModsError> {
    for root in &roots {
        ensure_direct_child(plugins, root)?;
    }
    let files = roots.iter().map(|root| count_files(root)).sum();
    Ok(DeleteScope { roots, files })
}

fn delete_roots(plugins: &Path, roots: Vec<PathBuf>) -> Result<usize, ModsError> {
    for root in &roots {
        ensure_direct_child(plugins, root)?;
    }
    let mut removed = 0;
    for root in &roots {
        let metadata = fs::symlink_metadata(root).map_err(|source| ModsError::Read {
            path: root.clone(),
            source,
        })?;
        let files = count_files(root);
        let result = if metadata.is_dir() {
            fs::remove_dir_all(root)
        } else {
            fs::remove_file(root)
        };
        result.map_err(|source| ModsError::Delete {
            path: root.clone(),
            source,
        })?;
        removed += files;
    }
    Ok(removed)
}

fn ensure_direct_child(plugins: &Path, path: &Path) -> Result<(), ModsError> {
    let relative = path
        .strip_prefix(plugins)
        .map_err(|_| ModsError::OutsidePlugins(path.to_path_buf()))?;
    let mut parts = relative.components();
    match (parts.next(), parts.next()) {
        (Some(Component::Normal(_)), None) => Ok(()),
        _ => Err(ModsError::OutsidePlugins(path.to_path_buf())),
    }
}

fn count_files(path: &Path) -> usize {
    let Ok(metadata) = fs::symlink_metadata(path) else {
        return 0;
    };
    if !metadata.is_dir() {
        return 1;
    }
    let Ok(entries) = fs::read_dir(path) else {
        return 0;
    };
    entries
        .flatten()
        .map(|entry| count_files(&entry.path()))
        .sum()
}

fn rename_dlls(plugins: &Path, dlls: &[PathBuf], enabled: bool) -> Result<usize, ModsError> {
    let mut renames = Vec::new();
    for dll in dlls {
        if is_disabled_path(dll) != enabled {
            continue;
        }
        if !paths::is_inside(dll, plugins) {
            return Err(ModsError::OutsidePlugins(dll.clone()));
        }
        renames.push((dll.clone(), toggled_path(dll, enabled)?));
    }

    for (from, to) in &renames {
        let metadata = fs::symlink_metadata(from).map_err(|source| ModsError::Read {
            path: from.clone(),
            source,
        })?;
        if !metadata.file_type().is_file() {
            return Err(ModsError::NotAFile(from.clone()));
        }
        if fs::symlink_metadata(to).is_ok() {
            return Err(ModsError::ToggleTargetExists {
                from: from.clone(),
                to: to.clone(),
            });
        }
    }

    let mut done = Vec::new();
    for (from, to) in &renames {
        if let Err(source) = fs::rename(from, to) {
            for (done_from, done_to) in done.iter().rev() {
                let _ = fs::rename(done_to, done_from);
            }
            return Err(ModsError::Toggle {
                from: from.clone(),
                to: to.clone(),
                source,
            });
        }
        done.push((from.clone(), to.clone()));
    }
    Ok(done.len())
}

fn toggled_path(path: &Path, enabled: bool) -> Result<PathBuf, ModsError> {
    let name = path
        .file_name()
        .and_then(|value| value.to_str())
        .ok_or_else(|| ModsError::NotAFile(path.to_path_buf()))?;
    if enabled {
        let lower = name.to_ascii_lowercase();
        let stripped = if lower.ends_with(DISABLED_SUFFIX) {
            &name[..name.len() - DISABLED_SUFFIX.len()]
        } else {
            name
        };
        Ok(path.with_file_name(stripped))
    } else {
        Ok(path.with_file_name(format!("{name}{DISABLED_SUFFIX}")))
    }
}

#[cfg(test)]
mod tests;

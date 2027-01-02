//! Read-only filesystem scanning and config copying for native BepInEx migration.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use super::super::profile_catalog::is_native_plugin_file_name;
use super::{HubError, NativeConfigSummary};
use crate::install;
use crate::links;
use crate::mods;
use crate::paths;
use crate::store;

pub(super) struct ScannedNativeUnit {
    pub(super) name: String,
    pub(super) display_name: String,
    pub(super) directory: bool,
    pub(super) disabled: bool,
    pub(super) guid: Option<String>,
    pub(super) plugin_version: Option<String>,
    pub(super) sha256: Option<String>,
    pub(super) dlls: Vec<(String, Option<String>, Option<String>)>,
}

pub(super) fn scan_native_plugins(plugins_dir: &Path) -> Result<Vec<ScannedNativeUnit>, HubError> {
    let meta = match fs::symlink_metadata(plugins_dir) {
        Ok(meta) => meta,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(HubError::Io(error)),
    };
    if paths::is_link(&meta) || !meta.is_dir() {
        return Err(HubError::Io(io::Error::new(
            io::ErrorKind::InvalidData,
            format!("{} is not an ordinary directory", plugins_dir.display()),
        )));
    }
    let mut units = Vec::new();
    for entry in fs::read_dir(plugins_dir).map_err(HubError::Io)? {
        let entry = entry.map_err(HubError::Io)?;
        let path = entry.path();
        let meta = match fs::symlink_metadata(&path) {
            Ok(meta) => meta,
            Err(_) => continue,
        };
        if paths::is_link(&meta) {
            continue;
        }
        let Some(name) = entry.file_name().to_str().map(str::to_owned) else {
            continue;
        };
        if !is_safe_name(&name) {
            continue;
        }
        if meta.is_file() && is_native_plugin_file_name(&name) {
            let disabled = name.to_ascii_lowercase().ends_with(".dll.disabled");
            let clean_dll = name
                .strip_suffix(".disabled")
                .or_else(|| name.strip_suffix(".DISABLED"))
                .unwrap_or(&name)
                .to_owned();
            let (plugin_name, guid) = mods::read_identity(&path)
                .map(|(n, g)| (Some(n), g))
                .unwrap_or((None, None));
            let plugin_version = mods::read_mod_version(&path);
            let sha256 = store::hash_file(&path).ok();
            let display_name = plugin_name
                .filter(|n| !n.trim().is_empty())
                .unwrap_or_else(|| strip_plugin_suffix(&name).to_owned());
            units.push(ScannedNativeUnit {
                name,
                display_name,
                directory: false,
                disabled,
                guid: guid.clone(),
                plugin_version,
                sha256: sha256.clone(),
                dlls: vec![(clean_dll, guid, sha256)],
            });
        } else if meta.is_dir() {
            let dll_paths = collect_regular_dlls(&path);
            let mut dlls = Vec::new();
            let mut primary_name = None;
            let mut primary_guid = None;
            let mut primary_ver = None;
            let mut primary_sha = None;
            for dll_path in dll_paths {
                let Some(dll_name) = dll_path
                    .file_name()
                    .and_then(|n| n.to_str())
                    .map(str::to_owned)
                else {
                    continue;
                };
                let (pn, g) = mods::read_identity(&dll_path)
                    .map(|(n, g)| (Some(n), g))
                    .unwrap_or((None, None));
                let ver = mods::read_mod_version(&dll_path);
                let sha = store::hash_file(&dll_path).ok();
                if primary_guid.is_none() && g.is_some() {
                    primary_name = pn;
                    primary_guid = g.clone();
                    primary_ver = ver;
                    primary_sha = sha.clone();
                } else if primary_sha.is_none() {
                    primary_name = pn;
                    primary_ver = ver;
                    primary_sha = sha.clone();
                }
                dlls.push((dll_name, g, sha));
            }
            let display_name = primary_name
                .filter(|n| !n.trim().is_empty())
                .unwrap_or_else(|| name.clone());
            units.push(ScannedNativeUnit {
                name,
                display_name,
                directory: true,
                disabled: false,
                guid: primary_guid,
                plugin_version: primary_ver,
                sha256: primary_sha,
                dlls,
            });
        }
    }
    units.sort_by_key(|a| a.name.to_ascii_lowercase());
    Ok(units)
}

fn collect_regular_dlls(root: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let Ok(meta) = fs::symlink_metadata(&path) else {
                continue;
            };
            if paths::is_link(&meta) {
                continue;
            }
            let Some(name) = entry.file_name().to_str().map(str::to_owned) else {
                continue;
            };
            if !is_safe_name(&name) {
                continue;
            }
            if meta.is_dir() {
                stack.push(path);
            } else if meta.is_file() && install::is_dll_file(&path) {
                found.push(path);
            }
        }
    }
    found.sort();
    found
}

pub(super) fn scan_native_config(
    config_dir: &Path,
    active_config_dir: Option<&Path>,
) -> Result<NativeConfigSummary, HubError> {
    let mut files = Vec::new();
    let mut has_bepinex_cfg = false;
    let meta = match fs::symlink_metadata(config_dir) {
        Ok(meta) => meta,
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            return Ok(NativeConfigSummary {
                files,
                has_bepinex_cfg,
                existing_conflicts: Vec::new(),
            });
        }
        Err(error) => return Err(HubError::Io(error)),
    };
    if paths::is_link(&meta) || !meta.is_dir() {
        return Ok(NativeConfigSummary {
            files,
            has_bepinex_cfg,
            existing_conflicts: Vec::new(),
        });
    }
    let mut stack = vec![(config_dir.to_path_buf(), String::new())];
    while let Some((dir, prefix)) = stack.pop() {
        for entry in fs::read_dir(&dir).map_err(HubError::Io)? {
            let entry = entry.map_err(HubError::Io)?;
            let path = entry.path();
            let meta = match fs::symlink_metadata(&path) {
                Ok(meta) => meta,
                Err(_) => continue,
            };
            if paths::is_link(&meta) {
                continue;
            }
            let Some(name) = entry.file_name().to_str().map(str::to_owned) else {
                continue;
            };
            if !is_safe_name(&name) {
                continue;
            }
            let rel = if prefix.is_empty() {
                name.clone()
            } else {
                format!("{prefix}/{name}")
            };
            if meta.is_dir() {
                stack.push((path, rel));
            } else if meta.is_file() {
                if rel.eq_ignore_ascii_case("BepInEx.cfg") {
                    has_bepinex_cfg = true;
                } else {
                    files.push(rel);
                }
            }
        }
    }
    files.sort();
    let existing_conflicts = active_config_dir
        .map(|active| {
            files
                .iter()
                .filter(|rel| active.join(rel).exists())
                .cloned()
                .collect()
        })
        .unwrap_or_default();
    Ok(NativeConfigSummary {
        files,
        has_bepinex_cfg,
        existing_conflicts,
    })
}

pub(super) fn copy_native_configs(
    src_root: &Path,
    dst_root: &Path,
    files: &[String],
    overwrite: bool,
) -> Result<(usize, usize), HubError> {
    fs::create_dir_all(dst_root).map_err(HubError::Io)?;
    let mut copied = 0usize;
    let mut skipped = 0usize;
    for rel in files {
        if rel.eq_ignore_ascii_case("BepInEx.cfg") {
            continue;
        }
        let src = src_root.join(rel);
        let Ok(meta) = fs::symlink_metadata(&src) else {
            continue;
        };
        if !meta.is_file() || paths::is_link(&meta) {
            continue;
        }
        let dst = dst_root.join(rel);
        if !paths::is_inside(&dst, dst_root) {
            continue;
        }
        if let Ok(dst_meta) = fs::symlink_metadata(&dst) {
            if paths::is_link(&dst_meta) {
                return Err(HubError::Io(io::Error::new(
                    io::ErrorKind::InvalidData,
                    format!("refusing to overwrite symlink {}", dst.display()),
                )));
            }
            if !overwrite {
                skipped += 1;
                continue;
            }
            links::remove_file(&dst).map_err(HubError::Io)?;
        }
        if let Some(parent) = dst.parent() {
            fs::create_dir_all(parent).map_err(HubError::Io)?;
        }
        links::copy_file(&src, &dst).map_err(|e| HubError::Io(io::Error::other(e)))?;
        copied += 1;
    }
    Ok((copied, skipped))
}

pub(super) fn copy_regular_tree_readonly(src: &Path, dst: &Path) -> Result<(), HubError> {
    fs::create_dir_all(dst).map_err(HubError::Io)?;
    for entry in fs::read_dir(src).map_err(HubError::Io)? {
        let entry = entry.map_err(HubError::Io)?;
        let path = entry.path();
        let meta = fs::symlink_metadata(&path).map_err(HubError::Io)?;
        if paths::is_link(&meta) {
            continue;
        }
        let Some(name) = entry.file_name().to_str().map(str::to_owned) else {
            continue;
        };
        if !is_safe_name(&name) {
            continue;
        }
        let out = dst.join(&name);
        if meta.is_dir() {
            copy_regular_tree_readonly(&path, &out)?;
        } else if meta.is_file() {
            links::copy_file(&path, &out).map_err(|e| HubError::Io(io::Error::other(e)))?;
        }
    }
    Ok(())
}

pub(super) fn is_safe_name(name: &str) -> bool {
    install::is_safe_component(name)
        && !name.contains(['\\', '/'])
        && !name.chars().any(char::is_control)
}

pub(super) fn strip_plugin_suffix(name: &str) -> &str {
    let lower = name.to_ascii_lowercase();
    if lower.ends_with(".dll.disabled") {
        &name[..name.len() - ".dll.disabled".len()]
    } else if lower.ends_with(".dll") {
        &name[..name.len() - ".dll".len()]
    } else {
        name
    }
}

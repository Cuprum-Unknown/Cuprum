//! Discover plugin files and derive installed-mod metadata from disk and the catalogue.

use std::fs;
use std::path::{Path, PathBuf};

use chrono::{DateTime, Utc};

use super::{
    DISABLED_SUFFIX, DLL_SUFFIX, InstalledMod, ModStatus, ModsError, dependencies, dotnet,
};
use crate::catalogs::Catalogs;
use crate::metadata::MetadataMod;
use crate::paths;

const MAX_SCAN_DEPTH: usize = 16;

pub fn plugins_dir(game_root: &Path) -> Result<PathBuf, ModsError> {
    let bepinex = paths::find_child(game_root, "BepInEx")
        .ok_or_else(|| ModsError::Missing(game_root.join("BepInEx")))?;
    let plugins = paths::find_child(&bepinex, "Plugins")
        .ok_or_else(|| ModsError::Missing(bepinex.join("Plugins")))?;
    if !plugins.is_dir() {
        return Err(ModsError::Missing(plugins));
    }
    Ok(plugins)
}

pub fn find_plugins_dir(game_root: &Path) -> Option<PathBuf> {
    plugins_dir(game_root).ok()
}

pub fn scan(
    plugins: &Path,
    metadata: &[MetadataMod],
    catalogs: &Catalogs,
    ignored_dependencies: &[String],
) -> Result<Vec<InstalledMod>, ModsError> {
    let entries = mod_entries(plugins)?;
    let workers = if entries.len() >= 4 {
        std::thread::available_parallelism()
            .map(|count| count.get())
            .unwrap_or(1)
            .clamp(1, 8)
            .min(entries.len())
    } else {
        1
    };
    let mut mods = if workers <= 1 {
        entries
            .iter()
            .filter_map(|path| build_mod(path, metadata))
            .collect::<Vec<_>>()
    } else {
        let chunk_size = entries.len().div_ceil(workers);
        std::thread::scope(|scope| {
            let handles: Vec<_> = entries
                .chunks(chunk_size)
                .map(|chunk| {
                    scope.spawn(move || {
                        chunk
                            .iter()
                            .filter_map(|path| build_mod(path, metadata))
                            .collect::<Vec<_>>()
                    })
                })
                .collect();
            let mut out = Vec::with_capacity(entries.len());
            for handle in handles {
                if let Ok(part) = handle.join() {
                    out.extend(part);
                }
            }
            out
        })
    };
    annotate(&mut mods, catalogs, ignored_dependencies);
    Ok(mods)
}

fn mod_entries(plugins: &Path) -> Result<Vec<PathBuf>, ModsError> {
    Ok(all_entries(plugins)?
        .into_iter()
        .filter(|path| is_mod_entry(path))
        .collect())
}

pub(super) fn all_entries(plugins: &Path) -> Result<Vec<PathBuf>, ModsError> {
    let listing = fs::read_dir(plugins).map_err(|source| ModsError::Read {
        path: plugins.to_path_buf(),
        source,
    })?;
    let mut entries = listing
        .flatten()
        .map(|entry| entry.path())
        .collect::<Vec<_>>();
    entries.sort_by_key(|path| path.to_string_lossy().to_lowercase());
    Ok(entries)
}

fn is_mod_entry(path: &Path) -> bool {
    if path.is_dir() {
        return true;
    }
    let Some(name) = path.file_name().and_then(|value| value.to_str()) else {
        return false;
    };
    is_dll_name(name)
}

fn is_dll_name(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower.ends_with(DLL_SUFFIX) || lower.ends_with(&format!("{DLL_SUFFIX}{DISABLED_SUFFIX}"))
}

pub(crate) fn is_disabled_path(path: &Path) -> bool {
    path.file_name()
        .and_then(|value| value.to_str())
        .is_some_and(|name| {
            name.to_ascii_lowercase()
                .ends_with(&format!("{DLL_SUFFIX}{DISABLED_SUFFIX}"))
        })
}

fn dll_stem(path: &Path) -> Option<String> {
    let name = path.file_name()?.to_str()?;
    let lower = name.to_ascii_lowercase();
    let without_disabled = if lower.ends_with(&format!("{DLL_SUFFIX}{DISABLED_SUFFIX}")) {
        &name[..name.len() - DISABLED_SUFFIX.len()]
    } else {
        name
    };
    let lower = without_disabled.to_ascii_lowercase();
    let stem_len = lower.strip_suffix(DLL_SUFFIX)?.len();
    Some(without_disabled[..stem_len].to_string())
}

pub(crate) fn collect_dlls(path: &Path) -> Vec<PathBuf> {
    let mut dlls = Vec::new();
    if path.is_file() {
        if is_dll_name(
            path.file_name()
                .and_then(|value| value.to_str())
                .unwrap_or_default(),
        ) {
            dlls.push(path.to_path_buf());
        }
        return dlls;
    }
    walk_directory(path, 0, &mut dlls);
    dlls.sort_by_key(|item| item.to_string_lossy().to_lowercase());
    dlls
}

fn walk_directory(directory: &Path, depth: usize, dlls: &mut Vec<PathBuf>) {
    if depth > MAX_SCAN_DEPTH {
        return;
    }
    let Ok(entries) = fs::read_dir(directory) else {
        return;
    };
    for entry in entries.flatten() {
        let Ok(file_type) = entry.file_type() else {
            continue;
        };
        if file_type.is_symlink() {
            continue;
        }
        let path = entry.path();
        if file_type.is_dir() {
            walk_directory(&path, depth + 1, dlls);
        } else if is_dll_name(
            path.file_name()
                .and_then(|value| value.to_str())
                .unwrap_or_default(),
        ) {
            dlls.push(path);
        }
    }
}

pub(crate) fn build_mod(path: &Path, metadata: &[MetadataMod]) -> Option<InstalledMod> {
    build_mod_with_preferred(path, metadata, &[], None)
}

pub(crate) fn build_mod_with_preferred(
    path: &Path,
    metadata: &[MetadataMod],
    preferred_stems: &[String],
    preferred_name: Option<&str>,
) -> Option<InstalledMod> {
    let dlls = collect_dlls(path);
    if dlls.is_empty() {
        return None;
    }
    let disabled = dlls.iter().all(|dll| is_disabled_path(dll));
    let primary = preferred_stems
        .iter()
        .find_map(|preferred| {
            let wanted = normalize(preferred);
            dlls.iter()
                .find(|dll| dll_stem(dll).is_some_and(|stem| normalize(&stem) == wanted))
        })
        .or_else(|| dlls.iter().find(|dll| !is_disabled_path(dll)))
        .or_else(|| dlls.first());
    let primary_stem = primary.and_then(|dll| dll_stem(dll));
    let first_stem = primary_stem
        .clone()
        .or_else(|| dlls.iter().find_map(|dll| dll_stem(dll)));
    let matched = preferred_name
        .and_then(|name| metadata_for_name(name, metadata))
        .filter(|item| {
            primary_stem.as_deref().is_none_or(|stem| {
                let wanted = normalize(stem);
                item.dll_names
                    .iter()
                    .any(|name| normalize_dll_name(name) == wanted)
            })
        })
        .or_else(|| {
            primary_stem
                .as_deref()
                .and_then(|stem| metadata_for(stem, metadata))
        })
        .or_else(|| {
            dlls.iter().find_map(|dll| {
                let stem = dll_stem(dll)?;
                metadata_for(&stem, metadata)
            })
        });

    let name = matched
        .map(|item| item.name.clone())
        .or_else(|| primary_stem.clone())
        .or_else(|| {
            dlls.iter()
                .find(|dll| !is_disabled_path(dll))
                .and_then(|dll| dll_stem(dll))
        })
        .or(first_stem)
        .unwrap_or_else(|| {
            path.file_name()
                .and_then(|value| value.to_str())
                .unwrap_or("Unknown mod")
                .to_string()
        });

    let modified_at = dlls.iter().filter_map(|dll| modified_utc(dll)).max();
    let expected_modified_at = matched.and_then(|item| item.latest_file_modified_utc());
    let expected_version = matched
        .map(|item| item.version.clone())
        .filter(|value| !value.trim().is_empty());
    let evidence = dll_evidence(&dlls, primary);
    let installed_version = evidence
        .plugin_version
        .clone()
        .or_else(|| evidence.assembly_version.clone())
        .filter(|value| !value.trim().is_empty());
    let status = if disabled {
        ModStatus::Disabled
    } else if matched.is_none() {
        ModStatus::Unlisted
    } else {
        compare_update(
            installed_version.as_deref(),
            expected_version.as_deref(),
            modified_at,
            expected_modified_at,
        )
    };

    Some(InstalledMod {
        thunderstore_package: None,
        thunderstore_deprecated: false,
        name,
        installed_version,
        assembly_version: evidence.assembly_version,
        bepinex_version: evidence.plugin_version,
        expected_version,
        author: matched.map(|item| item.author.clone()),
        description: matched.map(|item| item.description.clone()),
        guid: evidence
            .plugin_guid
            .or_else(|| matched.and_then(|item| item.plugin_guid().map(str::to_owned))),
        nexus_url: matched.and_then(|item| item.nexus_url().map(str::to_owned)),
        metadata_id: matched
            .map(|item| item.id.clone())
            .filter(|value| !value.is_empty()),
        source_path: path.to_path_buf(),
        dll_paths: dlls,
        modified_at,
        expected_modified_at,
        disabled,
        status,
        declared_dependencies: evidence.dependencies,
        missing_dependencies: Vec::new(),
        incompatible_with: Vec::new(),
    })
}

fn dll_evidence(dlls: &[PathBuf], primary: Option<&PathBuf>) -> dotnet::DllEvidence {
    let primary_index = primary.and_then(|primary| dlls.iter().position(|dll| dll == primary));
    let mut order = Vec::with_capacity(dlls.len());
    if let Some(index) = primary_index {
        order.push(index);
    }
    order.extend(
        dlls.iter()
            .enumerate()
            .filter(|(index, dll)| Some(*index) != primary_index && !is_disabled_path(dll))
            .map(|(index, _)| index),
    );
    order.extend(
        dlls.iter()
            .enumerate()
            .filter(|(index, dll)| Some(*index) != primary_index && is_disabled_path(dll))
            .map(|(index, _)| index),
    );
    let mut evidence = dotnet::DllEvidence::default();
    for index in order {
        let dll = &dlls[index];
        let Some(found) = dotnet::read_dll(dll) else {
            continue;
        };
        if evidence.assembly_version.is_none() {
            evidence.assembly_version = found.assembly_version;
        }
        if evidence.plugin_guid.is_none() {
            evidence.plugin_guid = found.plugin_guid;
        }
        if evidence.plugin_version.is_none() {
            evidence.plugin_version = found.plugin_version;
        }
        for dependency in found.dependencies {
            if !evidence
                .dependencies
                .iter()
                .any(|existing| existing.matches(&dependency.name, dependency.guid.as_deref()))
            {
                evidence.dependencies.push(dependency);
            }
        }
    }
    evidence
}

fn compare_update(
    installed: Option<&str>,
    expected: Option<&str>,
    modified: Option<DateTime<Utc>>,
    expected_modified: Option<DateTime<Utc>>,
) -> ModStatus {
    if let (Some(installed), Some(expected)) = (installed, expected) {
        let installed = VersionKey::parse(installed).filter(|version| !version.is_zero());
        let expected = VersionKey::parse(expected).filter(|version| !version.is_zero());
        if let (Some(installed), Some(expected)) = (installed, expected) {
            return if installed < expected {
                ModStatus::OutOfDate
            } else {
                ModStatus::UpToDate
            };
        }
    }
    match (modified, expected_modified) {
        (Some(modified), Some(expected)) if modified >= expected => ModStatus::UpToDate,
        _ => ModStatus::Unknown,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct VersionKey([u16; 4]);

impl VersionKey {
    fn parse(value: &str) -> Option<Self> {
        let value = value.trim();
        let value = value
            .strip_prefix('v')
            .or_else(|| value.strip_prefix('V'))
            .unwrap_or(value);
        let mut parts = [0_u16; 4];
        let mut count = 0;
        for part in value.split('.') {
            if count == parts.len() {
                return None;
            }
            parts[count] = part.parse().ok()?;
            count += 1;
        }
        if count == 0 { None } else { Some(Self(parts)) }
    }

    fn is_zero(self) -> bool {
        self.0 == [0; 4]
    }
}

fn modified_utc(path: &Path) -> Option<DateTime<Utc>> {
    fs::metadata(path)
        .ok()?
        .modified()
        .ok()
        .map(DateTime::<Utc>::from)
}

fn metadata_for<'a>(stem: &str, metadata: &'a [MetadataMod]) -> Option<&'a MetadataMod> {
    let normalized = normalize(stem);
    let mut best: Option<(usize, &MetadataMod)> = None;
    for item in metadata {
        let name_match = normalize(&item.name) == normalized;
        let dll_match = item
            .dll_names
            .iter()
            .any(|name| normalize_dll_name(name) == normalized);
        if !name_match && !dll_match {
            continue;
        }
        let score = if name_match {
            0
        } else if item.dll_names.len() == 1 {
            1
        } else {
            item.dll_names.len()
        };
        if best.is_none_or(|(best_score, _)| score < best_score) {
            best = Some((score, item));
        }
    }
    best.map(|(_, item)| item)
}

fn metadata_for_name<'a>(name: &str, metadata: &'a [MetadataMod]) -> Option<&'a MetadataMod> {
    let normalized = normalize(name);
    metadata
        .iter()
        .find(|item| normalize(&item.name) == normalized)
}

fn normalize_dll_name(value: &str) -> String {
    let mut stem = value.trim();
    for suffix in [DISABLED_SUFFIX, DLL_SUFFIX] {
        let lower = stem.to_ascii_lowercase();
        if !lower.ends_with(suffix) {
            continue;
        }
        if let Some(prefix) = stem.get(..stem.len() - suffix.len()) {
            stem = prefix;
        }
    }
    normalize(stem)
}

fn normalize(value: &str) -> String {
    value
        .chars()
        .filter(|character| character.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

pub(crate) fn annotate(
    mods: &mut [InstalledMod],
    catalogs: &Catalogs,
    ignored_dependencies: &[String],
) {
    annotate_dependencies(mods, catalogs, ignored_dependencies);
    mods.sort_by_key(|item| item.name.to_lowercase());
}

fn annotate_dependencies(
    mods: &mut [InstalledMod],
    catalogs: &Catalogs,
    ignored_dependencies: &[String],
) {
    let active_names = mods
        .iter()
        .filter(|item| !item.disabled)
        .map(|item| item.name.clone())
        .collect::<Vec<_>>();
    let active_mods = mods
        .iter()
        .filter(|item| !item.disabled)
        .cloned()
        .collect::<Vec<_>>();

    for item in mods.iter_mut() {
        item.missing_dependencies.clear();
        item.incompatible_with.clear();
        if item.disabled {
            continue;
        }
        let mut requirements = item.declared_dependencies.clone();
        requirements.extend(
            catalogs
                .dependencies
                .requirements_for(&[item.name.as_str()]),
        );
        item.missing_dependencies =
            dependencies::missing_labels(&requirements, &active_mods, ignored_dependencies);
        item.incompatible_with = catalogs
            .incompatibilities
            .conflicts(&item.name, &active_names);
    }
}

#[cfg(test)]
mod tests;

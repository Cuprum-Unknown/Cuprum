//! Multi-target CUR v3 runtime materialization (`patchers`, `config` with `.cur-new`, `sprites`).

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::{at, invalid, read_json, require_directory};
use crate::install::is_safe_component;
use crate::profiles::{Profile, ProfileError};
use crate::store::{self, Store, StoreEntry, StoreFile};
use crate::{links, paths};

const TARGETS_MANIFEST: &str = "cur-targets.json";
const VERSION: u32 = 1;

#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct CurRuntimeTargets {
    pub schema_version: u32,
    #[serde(default)]
    pub patcher_units: Vec<String>,
    #[serde(default)]
    pub config_baselines: BTreeMap<String, String>,
    #[serde(default)]
    pub sprite_files: Vec<String>,
}

impl CurRuntimeTargets {
    fn read(root: &Path) -> Result<Self, ProfileError> {
        let path = root.join(TARGETS_MANIFEST);
        match path.symlink_metadata() {
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Self {
                schema_version: VERSION,
                ..Self::default()
            }),
            Err(error) => at(&path, Err(error)),
            Ok(_) => {
                let record: Self = read_json(&path)?;
                if record.schema_version != VERSION {
                    return Err(invalid(&path, "unsupported cur-targets schema_version"));
                }
                Ok(record)
            }
        }
    }

    fn write(&self, root: &Path) -> Result<(), ProfileError> {
        let path = root.join(TARGETS_MANIFEST);
        let bytes = at(
            &path,
            serde_json::to_vec_pretty(self).map_err(io::Error::other),
        )?;
        at(&path, crate::atomic::replace(&path, &bytes))
    }
}

/// Applies managed `patchers`, `config` (`.cur-new` preservation), and `sprites`
/// from `layout_version == 2` Store entries into the staged Profile v2 runtime directory.
pub(crate) fn apply_targets(
    staging: &Path,
    previous_root: Option<&Path>,
    profile: &Profile,
    store: &Store,
) -> Result<(), ProfileError> {
    let previous = match previous_root {
        Some(prev) => CurRuntimeTargets::read(prev)?,
        None => CurRuntimeTargets {
            schema_version: VERSION,
            ..CurRuntimeTargets::default()
        },
    };
    let loader = staging.join("game/BepInEx");
    let patchers_root = loader.join("patchers");
    let config_root = loader.join("config");
    let sprites_root = loader.join("plugins/CustomSprites");
    require_directory(&patchers_root)?;
    require_directory(&config_root)?;

    // 1. Clean previously managed patcher units & sprite files inherited from previous_root
    //    before laying down the new enabled set (unmanaged files remain untouched).
    for unit in &previous.patcher_units {
        if !is_safe_component(unit) {
            return Err(invalid(&patchers_root, "unsafe recorded patcher unit"));
        }
        let target = patchers_root.join(unit);
        if target.symlink_metadata().is_ok() {
            at(&target, links::remove_dir_all(&target))?;
        }
    }
    for rel in &previous.sprite_files {
        if !valid_rel_path(rel) {
            return Err(invalid(&sprites_root, "unsafe recorded sprite path"));
        }
        let target = sprites_root.join(rel);
        if target.symlink_metadata().is_ok() {
            at(&target, links::remove_file(&target))?;
        }
    }

    let mut next = CurRuntimeTargets {
        schema_version: VERSION,
        patcher_units: Vec::new(),
        config_baselines: previous.config_baselines.clone(),
        sprite_files: Vec::new(),
    };
    let mut patcher_folded = BTreeSet::new();
    let mut config_folded = BTreeSet::new();
    let mut sprite_folded = BTreeSet::new();

    for entry in profile.entries.iter().filter(|e| e.enabled && !e.metapack) {
        let Some(manifest) = store.read_entry(&entry.mod_id, &entry.version) else {
            continue;
        };
        if !manifest.is_v2_layout() {
            continue;
        }
        let payload = store
            .resolve(&entry.mod_id, &entry.version)
            .ok_or_else(|| ProfileError::MissingVersion {
                mod_id: entry.mod_id.clone(),
                version: entry.version.clone(),
            })?;
        store::verify_payload(&payload, &manifest)
            .map_err(|path| invalid(&path, "Store payload failed verification"))?;

        deploy_patchers(
            &entry.mod_id,
            &payload,
            &manifest,
            &patchers_root,
            &mut patcher_folded,
            &mut next.patcher_units,
        )?;
        deploy_configs(
            &payload,
            &manifest,
            &config_root,
            &previous.config_baselines,
            &mut config_folded,
            &mut next.config_baselines,
        )?;
        deploy_sprites(
            &payload,
            &manifest,
            &sprites_root,
            &mut sprite_folded,
            &mut next.sprite_files,
        )?;
    }

    if !next.patcher_units.is_empty()
        || !next.config_baselines.is_empty()
        || !next.sprite_files.is_empty()
        || !previous.patcher_units.is_empty()
        || !previous.sprite_files.is_empty()
    {
        next.patcher_units.sort();
        next.sprite_files.sort();
        next.write(staging)?;
    }
    Ok(())
}

/// Verifies whether `runtime_root` already matches every enabled `layout_version == 2`
/// CUR multi-target payload (`patchers`, `config`, `sprites`) in `profile`.
pub(crate) fn verify_reusable(
    runtime_root: &Path,
    profile: &Profile,
    store: &Store,
) -> Result<bool, ProfileError> {
    let loader = runtime_root.join("game/BepInEx");
    let patchers_root = loader.join("patchers");
    let config_root = loader.join("config");
    let sprites_root = loader.join("plugins/CustomSprites");
    require_directory(&patchers_root)?;
    require_directory(&config_root)?;

    let mut expected_patchers: BTreeMap<String, Vec<(String, StoreFile)>> = BTreeMap::new();
    let mut expected_sprites: BTreeMap<String, StoreFile> = BTreeMap::new();
    let mut expected_configs: BTreeSet<String> = BTreeSet::new();

    for entry in profile.entries.iter().filter(|e| e.enabled && !e.metapack) {
        let Some(manifest) = store.read_entry(&entry.mod_id, &entry.version) else {
            continue;
        };
        if !manifest.is_v2_layout() {
            continue;
        }
        let payload = store
            .resolve(&entry.mod_id, &entry.version)
            .ok_or_else(|| ProfileError::MissingVersion {
                mod_id: entry.mod_id.clone(),
                version: entry.version.clone(),
            })?;
        store::verify_payload(&payload, &manifest)
            .map_err(|path| invalid(&path, "Store payload failed verification"))?;
        for file in &manifest.files {
            if let Some(rel) = file.path.strip_prefix("patchers/") {
                if !is_safe_component(&entry.mod_id) || !valid_rel_path(rel) {
                    return Err(invalid(&patchers_root, "unsafe patcher relative path"));
                }
                expected_patchers
                    .entry(entry.mod_id.clone())
                    .or_default()
                    .push((rel.to_owned(), file.clone()));
            } else if let Some(rel) = file.path.strip_prefix("sprites/") {
                if !valid_rel_path(rel) {
                    return Err(invalid(&sprites_root, "unsafe sprite relative path"));
                }
                expected_sprites.insert(rel.to_owned(), file.clone());
            } else if let Some(rel) = file.path.strip_prefix("config/") {
                if !valid_rel_path(rel) {
                    return Err(invalid(&config_root, "unsafe config relative path"));
                }
                expected_configs.insert(rel.to_owned());
            }
        }
    }

    let manifest_path = runtime_root.join(TARGETS_MANIFEST);
    let has_manifest = match manifest_path.symlink_metadata() {
        Ok(meta) if meta.is_file() && !paths::is_link(&meta) => true,
        Ok(_) => {
            return Err(invalid(
                &manifest_path,
                "expected an ordinary manifest file",
            ));
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => false,
        Err(error) => return at(&manifest_path, Err(error)),
    };
    if expected_patchers.is_empty() && expected_sprites.is_empty() && expected_configs.is_empty() {
        return Ok(!has_manifest || {
            let recorded = CurRuntimeTargets::read(runtime_root)?;
            recorded.patcher_units.is_empty() && recorded.sprite_files.is_empty()
        });
    }
    if !has_manifest {
        return Ok(false);
    }
    let recorded = CurRuntimeTargets::read(runtime_root)?;
    let expected_unit_ids: Vec<String> = expected_patchers.keys().cloned().collect();
    let expected_sprite_paths: Vec<String> = expected_sprites.keys().cloned().collect();
    if recorded.patcher_units != expected_unit_ids || recorded.sprite_files != expected_sprite_paths
    {
        return Ok(false);
    }
    for (mod_id, files) in &expected_patchers {
        for (rel, expected) in files {
            let path = patchers_root.join(mod_id).join(rel);
            if !matches_expected_file(&path, expected)? {
                return Ok(false);
            }
        }
    }
    for (rel, expected) in &expected_sprites {
        let path = sprites_root.join(rel);
        if !matches_expected_file(&path, expected)? {
            return Ok(false);
        }
    }
    for rel in &expected_configs {
        let path = config_root.join(rel);
        match path.symlink_metadata() {
            Ok(meta) if meta.is_file() && !paths::is_link(&meta) => {}
            Ok(_) => return Err(invalid(&path, "config target is not a regular file")),
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(false),
            Err(error) => return at(&path, Err(error)),
        }
    }
    Ok(true)
}

fn matches_expected_file(path: &Path, expected: &StoreFile) -> Result<bool, ProfileError> {
    match path.symlink_metadata() {
        Ok(meta) if paths::is_link(&meta) => Err(invalid(path, "unexpected runtime link")),
        Ok(meta) => Ok(meta.is_file()
            && meta.len() == expected.len
            && at(path, store::hash_file(path))? == expected.sha256),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(error) => at(path, Err(error)),
    }
}

fn deploy_patchers(
    mod_id: &str,
    payload: &Path,
    manifest: &StoreEntry,
    patchers_root: &Path,
    folded: &mut BTreeSet<String>,
    recorded: &mut Vec<String>,
) -> Result<(), ProfileError> {
    let files: Vec<&StoreFile> = manifest
        .files
        .iter()
        .filter(|file| file.path.starts_with("patchers/"))
        .collect();
    if files.is_empty() {
        return Ok(());
    }
    if !is_safe_component(mod_id) {
        return Err(invalid(patchers_root, "unsafe patcher unit ID"));
    }
    if !folded.insert(mod_id.to_ascii_lowercase()) {
        return Err(ProfileError::DuplicateTarget(patchers_root.join(mod_id)));
    }
    let dest_root = patchers_root.join(mod_id);
    if dest_root.symlink_metadata().is_ok() {
        return Err(ProfileError::OccupiedTarget(dest_root));
    }
    at(&dest_root, fs::create_dir_all(&dest_root))?;
    for file in files {
        let Some(rel) = file.path.strip_prefix("patchers/") else {
            continue;
        };
        if !valid_rel_path(rel) {
            return Err(invalid(&dest_root, "unsafe patcher relative path"));
        }
        let src = payload.join(&file.path);
        let dst = dest_root.join(rel);
        if let Some(parent) = dst.parent() {
            at(parent, fs::create_dir_all(parent))?;
        }
        links::materialize_file(&src, &dst)?;
    }
    recorded.push(mod_id.to_owned());
    Ok(())
}

fn deploy_configs(
    payload: &Path,
    manifest: &StoreEntry,
    config_root: &Path,
    previous_baselines: &BTreeMap<String, String>,
    folded: &mut BTreeSet<String>,
    next_baselines: &mut BTreeMap<String, String>,
) -> Result<(), ProfileError> {
    for file in manifest
        .files
        .iter()
        .filter(|file| file.path.starts_with("config/"))
    {
        let Some(rel) = file.path.strip_prefix("config/") else {
            continue;
        };
        if !valid_rel_path(rel) {
            return Err(invalid(config_root, "unsafe config relative path"));
        }
        if !folded.insert(rel.to_ascii_lowercase()) {
            return Err(ProfileError::DuplicateTarget(config_root.join(rel)));
        }
        let src = payload.join(&file.path);
        let dest = config_root.join(rel);
        if let Some(parent) = dest.parent() {
            at(parent, fs::create_dir_all(parent))?;
        }
        match dest.symlink_metadata() {
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                links::copy_file(&src, &dest)?;
                next_baselines.insert(rel.to_owned(), file.sha256.clone());
            }
            Err(error) => return at(&dest, Err(error)),
            Ok(meta) => {
                if paths::is_link(&meta) || !meta.is_file() {
                    return Err(invalid(&dest, "config target is not a regular file"));
                }
                let current_hash = at(&dest, store::hash_file(&dest))?;
                if current_hash == file.sha256 {
                    next_baselines.insert(rel.to_owned(), file.sha256.clone());
                } else if previous_baselines.get(rel).map(String::as_str)
                    == Some(current_hash.as_str())
                {
                    // Untouched baseline from an earlier version: safe to update to new default.
                    let bytes = at(&src, fs::read(&src))?;
                    at(&dest, crate::atomic::replace(&dest, &bytes))?;
                    next_baselines.insert(rel.to_owned(), file.sha256.clone());
                } else {
                    // User modified or unmanaged config: preserve original, write `.cur-new`.
                    let sidecar = cur_new_path(&dest);
                    let bytes = at(&src, fs::read(&src))?;
                    at(&sidecar, crate::atomic::replace(&sidecar, &bytes))?;
                }
            }
        }
    }
    Ok(())
}

fn deploy_sprites(
    payload: &Path,
    manifest: &StoreEntry,
    sprites_root: &Path,
    folded: &mut BTreeSet<String>,
    recorded: &mut Vec<String>,
) -> Result<(), ProfileError> {
    let files: Vec<&StoreFile> = manifest
        .files
        .iter()
        .filter(|file| file.path.starts_with("sprites/"))
        .collect();
    if files.is_empty() {
        return Ok(());
    }
    at(sprites_root, fs::create_dir_all(sprites_root))?;
    for file in files {
        let Some(rel) = file.path.strip_prefix("sprites/") else {
            continue;
        };
        if !valid_rel_path(rel) {
            return Err(invalid(sprites_root, "unsafe sprite relative path"));
        }
        if !folded.insert(rel.to_ascii_lowercase()) {
            return Err(ProfileError::DuplicateTarget(sprites_root.join(rel)));
        }
        let src = payload.join(&file.path);
        let dest = sprites_root.join(rel);
        if dest.symlink_metadata().is_ok() {
            return Err(ProfileError::OccupiedTarget(dest));
        }
        if let Some(parent) = dest.parent() {
            at(parent, fs::create_dir_all(parent))?;
        }
        links::materialize_file(&src, &dest)?;
        recorded.push(rel.to_owned());
    }
    Ok(())
}

fn cur_new_path(dest: &Path) -> PathBuf {
    let mut name = dest.as_os_str().to_os_string();
    name.push(".cur-new");
    PathBuf::from(name)
}

fn valid_rel_path(rel: &str) -> bool {
    !rel.is_empty()
        && !rel.starts_with('/')
        && !rel.ends_with('/')
        && !rel.contains('\\')
        && rel.split('/').all(is_safe_component)
}

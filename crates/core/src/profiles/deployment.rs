//! Plan and apply changes to managed deployments under Plugins.

use std::collections::BTreeSet;
use std::io;
use std::path::{Path, PathBuf};

use super::{ApplyOp, ApplyReport, Profile, ProfileEntry, ProfileError, is_valid_name};
use crate::links::LinkIndex;
use crate::store::{Store, StoreEntry, StoreFile};

pub(crate) fn deployment_target(files: &[StoreFile], mod_id: &str, plugins_root: &Path) -> PathBuf {
    deployment(files).target(mod_id, plugins_root)
}

pub(crate) fn entry_target(
    entry: &ProfileEntry,
    store: &Store,
    plugins_root: &Path,
) -> Option<PathBuf> {
    let manifest = store.read_entry(&entry.mod_id, &entry.version)?;
    Some(manifest_deployment(&manifest).target(&entry.mod_id, plugins_root))
}

pub fn plan_apply(
    profile: &Profile,
    index: &LinkIndex,
    store: &Store,
    game_root: &Path,
    plugins_root: &Path,
) -> Result<Vec<ApplyOp>, ProfileError> {
    if !is_below(plugins_root, game_root) {
        return Err(ProfileError::OutsideGame(plugins_root.to_path_buf()));
    }
    index.check_loaded().map_err(|source| ProfileError::Io {
        path: index.path().to_path_buf(),
        source,
    })?;
    let mut desired: Vec<(PathBuf, String, String)> = Vec::new();
    let mut targets = BTreeSet::new();
    let mut mods = BTreeSet::new();
    for entry in profile.entries.iter().filter(|entry| entry.enabled) {
        if !is_valid_name(&entry.mod_id) || !is_valid_name(&entry.version) {
            return Err(ProfileError::InvalidEntry {
                mod_id: entry.mod_id.clone(),
                version: entry.version.clone(),
            });
        }
        if !mods.insert(entry.mod_id.as_str()) {
            return Err(ProfileError::DuplicateMod(entry.mod_id.clone()));
        }
        store
            .resolve(&entry.mod_id, &entry.version)
            .ok_or_else(|| missing_version(&entry.mod_id, &entry.version))?;
        let manifest = store
            .read_entry(&entry.mod_id, &entry.version)
            .ok_or_else(|| missing_version(&entry.mod_id, &entry.version))?;
        let target = deployment_target(&manifest.files, &entry.mod_id, plugins_root);
        index.check_target(game_root, &target)?;
        let target_key = target
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .to_lowercase();
        if !targets.insert(target_key) {
            return Err(ProfileError::DuplicateTarget(target));
        }
        desired.push((target, entry.mod_id.clone(), entry.version.clone()));
    }
    let mut ops = Vec::new();
    for (path, _) in index.entries() {
        let target = Path::new(path);
        if target
            .parent()
            .is_some_and(|parent| crate::paths::same_directory(parent, plugins_root))
            && target.file_name().is_some()
            && !desired
                .iter()
                .any(|(desired_target, _, _)| crate::paths::same_target(desired_target, target))
        {
            index.check_target(game_root, target)?;
            index.target_current(target)?;
            ops.push(ApplyOp::Remove {
                target: target.to_path_buf(),
            });
        }
    }
    for (target, mod_id, version) in desired {
        let current = match index.get(&target) {
            Some(entry) => {
                index.target_current(&target)? && entry.mod_id == mod_id && entry.version == version
            }
            None => false,
        };
        if !current {
            ops.push(ApplyOp::Deploy {
                target,
                mod_id,
                version,
            });
        }
    }
    Ok(ops)
}

pub(crate) fn check_deployment_targets(
    index: &LinkIndex,
    ops: &[ApplyOp],
    backed_up_target: Option<&Path>,
) -> Result<(), ProfileError> {
    for op in ops {
        let ApplyOp::Deploy { target, .. } = op else {
            continue;
        };
        if index.get(target).is_some()
            || backed_up_target.is_some_and(|previous| crate::paths::same_target(previous, target))
        {
            continue;
        }
        match target.symlink_metadata() {
            Ok(_) => return Err(ProfileError::OccupiedTarget(target.clone())),
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(source) => {
                return Err(ProfileError::Io {
                    path: target.clone(),
                    source,
                });
            }
        }
    }
    Ok(())
}

pub fn apply_plan(
    index: &mut LinkIndex,
    store: &Store,
    game_root: &Path,
    ops: &[ApplyOp],
) -> Result<ApplyReport, ProfileError> {
    index.save_if_changed().map_err(|source| ProfileError::Io {
        path: index.path().to_path_buf(),
        source,
    })?;
    let mut report = ApplyReport::default();
    let mut stopped = None;
    for (position, op) in ops.iter().enumerate() {
        if let Err(error) = apply_one(index, store, game_root, op) {
            report.remaining = ops[position..].to_vec();
            stopped = Some(error);
            break;
        }
        report.applied.push(op.clone());
    }
    let index_error = index.save_if_changed().err();
    let (source, index_error) = match (stopped, index_error) {
        (None, None) => return Ok(report),
        (Some(source), index_error) => (source, index_error),
        (None, Some(source)) => (
            ProfileError::Io {
                path: index.path().to_path_buf(),
                source,
            },
            None,
        ),
    };
    Err(ProfileError::Apply {
        report: Box::new(report),
        source: Box::new(source),
        index_error,
    })
}

fn apply_one(
    index: &mut LinkIndex,
    store: &Store,
    game_root: &Path,
    op: &ApplyOp,
) -> Result<(), ProfileError> {
    match op {
        ApplyOp::Remove { target } => index.remove(game_root, target)?,
        ApplyOp::Deploy {
            target,
            mod_id,
            version,
        } => {
            let payload = store
                .resolve(mod_id, version)
                .ok_or_else(|| missing_version(mod_id, version))?;
            let manifest = store
                .read_entry(mod_id, version)
                .ok_or_else(|| missing_version(mod_id, version))?;
            let (_, source) = verified_deployment_source(payload, &manifest).map_err(|path| {
                ProfileError::Io {
                    path,
                    source: io::Error::new(
                        io::ErrorKind::InvalidData,
                        "stored payload has changed",
                    ),
                }
            })?;
            index.deploy(game_root, target, &source, mod_id, version)?;
        }
    }
    Ok(())
}

pub(crate) enum Deployment {
    File(String),
    Directory,
}

impl Deployment {
    pub(crate) fn target(&self, mod_id: &str, plugins_root: &Path) -> PathBuf {
        match self {
            Self::File(name) => plugins_root.join(name),
            Self::Directory => plugins_root.join(mod_id),
        }
    }
}

pub(crate) fn deployment(files: &[StoreFile]) -> Deployment {
    deployment_from_paths(files.iter().map(|file| file.path.as_str()))
}

pub(crate) fn manifest_deployment(manifest: &StoreEntry) -> Deployment {
    match manifest.source.as_str() {
        "legacy:directory" | "legacy:preserved-directory" | "cuprum:bridge" => {
            Deployment::Directory
        }
        "legacy:file" if manifest.files.len() == 1 && is_valid_name(&manifest.files[0].path) => {
            Deployment::File(manifest.files[0].path.clone())
        }
        _ => deployment(&manifest.files),
    }
}

pub(crate) fn verified_deployment_source(
    payload: PathBuf,
    manifest: &StoreEntry,
) -> Result<(Deployment, PathBuf), PathBuf> {
    crate::store::verify_payload(&payload, manifest)?;
    let layout = manifest_deployment(manifest);
    let source = match &layout {
        Deployment::File(name) => payload.join(name),
        Deployment::Directory => payload,
    };
    Ok((layout, source))
}

pub(crate) fn deployment_from_paths<'a>(paths: impl IntoIterator<Item = &'a str>) -> Deployment {
    let mut paths = paths.into_iter();
    let Some(name) = paths.next() else {
        return Deployment::Directory;
    };
    if paths.next().is_some() {
        return Deployment::Directory;
    }
    // A single DLL is its own unit at the top of Plugins, so its target keeps the file name.
    if is_valid_name(name) && name.to_ascii_lowercase().ends_with(".dll") {
        return Deployment::File(name.to_owned());
    }
    Deployment::Directory
}

fn missing_version(mod_id: &str, version: &str) -> ProfileError {
    ProfileError::MissingVersion {
        mod_id: mod_id.to_owned(),
        version: version.to_owned(),
    }
}

fn is_below(candidate: &Path, container: &Path) -> bool {
    candidate.starts_with(container)
        && candidate.components().count() > container.components().count()
}

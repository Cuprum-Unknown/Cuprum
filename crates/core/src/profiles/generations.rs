//! Verified, independently materialized plugin deployments for one game installation.

use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File, OpenOptions};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use super::deployment::{directory_name, manifest_directory_name};
use super::{Deployment, Profile, ProfileError, is_valid_name, verified_deployment_source};
use crate::store::{self, Store, StoreEntry, StoreFile};
use crate::{links, mods, paths};

pub(crate) mod cur_targets;
mod delete_drift;
pub(crate) use delete_drift::FileDrift;
pub(crate) mod history;
mod mutable;
pub(crate) use mutable::is_resource;
mod runtime_data;
pub mod runtime_image;
#[cfg(test)]
mod tests;
pub(crate) mod toggle;

const MANIFEST: &str = "generation.json";
const PLUGINS: &str = "plugins";
const VERSION: u32 = 1;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Generation {
    format_version: u32,
    id: String,
    profile: Box<Profile>,
    units: Vec<Unit>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    dev_targets: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Unit {
    mod_id: String,
    version: String,
    target: String,
    directory: bool,
    files: Vec<StoreFile>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    directories: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    mutable_link: bool,
}

impl Generation {
    fn write_manifest(&self, path: &Path) -> Result<(), ProfileError> {
        let data = at(
            path,
            serde_json::to_vec_pretty(self).map_err(io::Error::other),
        )?;
        at(path, crate::atomic::replace(path, &data))
    }

    pub fn id(&self) -> &str {
        &self.id
    }

    pub fn profile(&self) -> &Profile {
        &self.profile
    }

    pub fn dev_targets(&self) -> &[String] {
        &self.dev_targets
    }

    pub(crate) fn is_dev_target(&self, name: &str) -> bool {
        self.dev_targets
            .iter()
            .any(|target| target.eq_ignore_ascii_case(name))
    }
}

pub(crate) fn preview_plugins<'a>(
    profile: &Profile,
    store_for: impl Fn(&crate::profiles::ProfileEntry) -> &'a Store,
    plugins: &Path,
) -> Result<(), ProfileError> {
    let generation = stage_plugins(profile, store_for, &new_id("generation"), plugins)?;
    verify_plugins(plugins, &generation.units, profile)?;
    Ok(())
}

fn stage_plugins<'a>(
    profile: &Profile,
    store_for: impl Fn(&crate::profiles::ProfileEntry) -> &'a Store,
    id: &str,
    plugins: &Path,
) -> Result<Generation, ProfileError> {
    stage_plugins_with_skip(profile, store_for, id, plugins, &BTreeSet::new(), None)
}

fn stage_plugins_with_skip<'a>(
    profile: &Profile,
    store_for: impl Fn(&crate::profiles::ProfileEntry) -> &'a Store,
    id: &str,
    plugins: &Path,
    skip_resources: &BTreeSet<String>,
    dev_mods_dir: Option<&Path>,
) -> Result<Generation, ProfileError> {
    at(plugins, fs::create_dir(plugins))?;
    let mut targets = BTreeSet::new();
    let mut mods = BTreeSet::new();
    let mut units = Vec::new();
    for entry in profile.entries.iter().filter(|entry| entry.enabled) {
        if !mods.insert(entry.mod_id.to_ascii_lowercase()) {
            return Err(ProfileError::DuplicateMod(entry.mod_id.clone()));
        }
        if !entry.has_plugin_unit() {
            continue;
        }
        let store = store_for(entry);
        if let Some(source) = &entry.source
            && !store
                .read_entry(&entry.mod_id, &entry.version)
                .is_some_and(|manifest| &manifest.source == source)
        {
            return Err(invalid(
                store.root(),
                "profile source differs from Store manifest",
            ));
        }
        let skip_resource =
            mutable::is_resource(entry) && skip_resources.contains(&runtime_data::key(entry));
        let (unit, source) = if skip_resource {
            (
                unit_from_manifest(store, &entry.mod_id, &entry.version)?,
                None,
            )
        } else {
            let (unit, source) = deployment_unit(store, &entry.mod_id, &entry.version)?;
            (unit, Some(source))
        };
        let target = plugins.join(&unit.target);
        if !targets.insert(unit.target.to_lowercase()) {
            return Err(ProfileError::DuplicateTarget(target));
        }
        if let Some(source) = source {
            if mutable::is_resource(entry) {
                if unit.directory {
                    links::copy_tree(&source, &target)?;
                } else {
                    links::copy_file(&source, &target)?;
                }
            } else if unit.directory {
                links::materialize_tree(&source, &target)?;
            } else {
                links::materialize_file(&source, &target)?;
            }
        }
        units.push(unit);
    }

    let mut dev_targets = Vec::new();
    let mut dev_seen = BTreeSet::new();
    if let Some(dev_dir) = dev_mods_dir {
        for dev in profile.dev_mods.iter().filter(|entry| entry.enabled) {
            if !is_safe_dev_name(&dev.name) {
                return Err(invalid(
                    &dev_dir.join(&dev.name),
                    "unsafe dev mod target name",
                ));
            }
            if !dev_seen.insert(dev.name.to_ascii_lowercase()) {
                return Err(ProfileError::DuplicateTarget(plugins.join(&dev.name)));
            }
            let source = dev_dir.join(&dev.name);
            let meta = match fs::symlink_metadata(&source) {
                Ok(meta) => meta,
                Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
                Err(error) => return at(&source, Err(error)),
            };
            if paths::is_link(&meta) || (!meta.is_file() && !meta.is_dir()) {
                return Err(invalid(
                    &source,
                    "dev mod must be a regular file or directory",
                ));
            }
            if let Some(existing) = paths::find_child(plugins, &dev.name) {
                let existing_meta = at(&existing, fs::symlink_metadata(&existing))?;
                if existing_meta.is_dir() && !paths::is_link(&existing_meta) {
                    at(&existing, links::remove_dir_all(&existing))?;
                } else {
                    at(&existing, links::remove_file(&existing))?;
                }
            }
            let target = plugins.join(&dev.name);
            if meta.is_dir() {
                links::copy_tree(&source, &target)?;
                make_writable_tree(&target)?;
            } else {
                links::copy_file(&source, &target)?;
                make_writable_file(&target)?;
            }
            dev_targets.push(dev.name.clone());
        }
    }

    let mut profile = profile.clone();
    profile.active = false;
    Ok(Generation {
        format_version: VERSION,
        id: id.to_owned(),
        profile: Box::new(profile),
        units,
        dev_targets,
    })
}

pub(super) fn is_safe_dev_name(name: &str) -> bool {
    crate::install::is_safe_component(name)
        && !name.contains(['\\', '/'])
        && !name.chars().any(char::is_control)
}

fn make_writable_file(path: &Path) -> Result<(), ProfileError> {
    let meta = at(path, fs::symlink_metadata(path))?;
    if !paths::is_link(&meta) && meta.permissions().readonly() {
        let mut permissions = meta.permissions();
        links::ensure_writable(&mut permissions);
        at(path, fs::set_permissions(path, permissions))?;
    }
    Ok(())
}

fn make_writable_tree(root: &Path) -> Result<(), ProfileError> {
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        make_writable_file(&dir)?;
        for entry in at(&dir, fs::read_dir(&dir))? {
            let entry = at(&dir, entry)?;
            let path = entry.path();
            let meta = at(&path, fs::symlink_metadata(&path))?;
            if paths::is_link(&meta) {
                return Err(invalid(&path, "dev mod cannot contain a symlink"));
            }
            if meta.is_dir() {
                stack.push(path);
            } else {
                make_writable_file(&path)?;
            }
        }
    }
    Ok(())
}

pub(super) fn verify_dev_target_safe(path: &Path) -> Result<(), ProfileError> {
    let meta = match fs::symlink_metadata(path) {
        Ok(meta) => meta,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return at(path, Err(error)),
    };
    if paths::is_link(&meta) {
        return Err(invalid(path, "dev mod target cannot be a symlink"));
    }
    if meta.is_file() {
        return Ok(());
    }
    if !meta.is_dir() {
        return Err(invalid(path, "unexpected dev mod target type"));
    }
    let mut stack = vec![path.to_path_buf()];
    while let Some(dir) = stack.pop() {
        for entry in at(&dir, fs::read_dir(&dir))? {
            let entry = at(&dir, entry)?;
            let child = entry.path();
            let Some(name) = entry.file_name().to_str().map(str::to_owned) else {
                return Err(invalid(&child, "invalid dev mod filename"));
            };
            if !is_safe_dev_name(&name) {
                return Err(invalid(&child, "unsafe dev mod filename"));
            }
            let child_meta = at(&child, fs::symlink_metadata(&child))?;
            if paths::is_link(&child_meta) {
                return Err(invalid(&child, "dev mod target cannot contain a symlink"));
            }
            if child_meta.is_dir() {
                stack.push(child);
            } else if !child_meta.is_file() {
                return Err(invalid(&child, "unexpected dev mod entry type"));
            }
        }
    }
    Ok(())
}

fn is_dev_shadowed(target: &str, dev_targets: &[String]) -> bool {
    dev_targets
        .iter()
        .any(|dev| dev.eq_ignore_ascii_case(target))
}

fn unit_from_manifest(store: &Store, id: &str, version: &str) -> Result<Unit, ProfileError> {
    build_unit(store, id, version, false).map(|(unit, _)| unit)
}

fn deployment_unit(
    store: &Store,
    id: &str,
    version: &str,
) -> Result<(Unit, PathBuf), ProfileError> {
    build_unit(store, id, version, true)
}

fn build_unit(
    store: &Store,
    id: &str,
    version: &str,
    verify_source: bool,
) -> Result<(Unit, PathBuf), ProfileError> {
    let missing = || ProfileError::MissingVersion {
        mod_id: id.to_owned(),
        version: version.to_owned(),
    };
    let manifest = store.read_entry(id, version).ok_or_else(missing)?;
    let payload = store.resolve(id, version).ok_or_else(missing)?;
    if !paths::is_inside(&payload, store.root()) {
        return Err(invalid(
            &payload,
            "Store payload has escaped the content library",
        ));
    }
    validate_file_paths(&payload, &manifest.files, manifest.directories.as_deref())?;
    let (layout, source) = if verify_source {
        verified_deployment_source(payload, &manifest)
            .map_err(|path| invalid(&path, "Store payload failed verification"))?
    } else {
        (
            crate::profiles::deployment::manifest_deployment(&manifest),
            payload,
        )
    };
    let (target, directory) = match layout {
        Deployment::File(name) => (name, false),
        Deployment::Directory => (manifest_directory_name(id, &manifest).to_owned(), true),
    };
    if !crate::install::is_safe_component(&target) {
        return Err(invalid(&source, "unsafe deployment target"));
    }
    let (files, directories) = if manifest.is_v2_layout() {
        let files = manifest
            .files
            .into_iter()
            .filter_map(|mut file| {
                let rel = file.path.strip_prefix("plugins/")?.to_owned();
                file.path = rel;
                Some(file)
            })
            .collect();
        let directories = manifest.directories.map(|dirs| {
            dirs.into_iter()
                .filter_map(|dir| dir.strip_prefix("plugins/").map(str::to_owned))
                .collect()
        });
        (files, directories)
    } else {
        (manifest.files, manifest.directories)
    };
    Ok((
        Unit {
            mod_id: id.to_owned(),
            version: version.to_owned(),
            target,
            directory,
            files,
            directories,
            mutable_link: false,
        },
        source,
    ))
}

fn validate_file_paths(
    root: &Path,
    files: &[StoreFile],
    directories: Option<&[String]>,
) -> Result<(), ProfileError> {
    let mut entries = BTreeMap::new();
    let mut leaves = BTreeSet::new();
    for path in files.iter().map(|file| (file.path.as_str(), true)).chain(
        directories
            .into_iter()
            .flatten()
            .map(|dir| (dir.as_str(), false)),
    ) {
        let mut relative = String::new();
        for part in path.0.split('/') {
            if !crate::install::is_safe_component(part)
                || part.contains('\\')
                || part.chars().any(char::is_control)
            {
                return Err(invalid(root, "unsafe path in deployment manifest"));
            }
            if !relative.is_empty() {
                relative.push('/');
            }
            relative.push_str(part);
            if let Some(old) = entries.insert(relative.to_lowercase(), relative.clone())
                && old != relative
            {
                return Err(ProfileError::DuplicateTarget(root.join(&relative)));
            }
        }
        if path.1 && !leaves.insert(path.0) {
            return Err(ProfileError::DuplicateTarget(root.join(path.0)));
        }
    }
    Ok(())
}

fn verify_plugins(
    root: &Path,
    units: &[Unit],
    profile: &Profile,
) -> Result<Vec<PathBuf>, ProfileError> {
    verify_plugins_parallel(root, units, profile, &[], true, &verify_unit)
}

type PlannedUnit<'a> = (&'a Unit, PathBuf, bool);

fn plan_plugin_units<'a>(
    root: &Path,
    units: &'a [Unit],
    profile: &Profile,
    dev_targets: &[String],
) -> Result<(BTreeSet<std::ffi::OsString>, Vec<PlannedUnit<'a>>), ProfileError> {
    require_directory(root)?;
    let mut expected = BTreeSet::new();
    let mut folded = BTreeSet::new();
    let mut planned = Vec::with_capacity(units.len());
    for unit in units {
        if !is_valid_name(&unit.target)
            || !crate::install::is_safe_component(&unit.target)
            || !folded.insert(unit.target.to_lowercase())
        {
            return Err(ProfileError::DuplicateTarget(root.join(&unit.target)));
        }
        expected.insert(std::ffi::OsString::from(&unit.target));
        let target = root.join(&unit.target);
        validate_file_paths(&target, &unit.files, unit.directories.as_deref())?;
        let resource = profile
            .entries
            .iter()
            .find(|entry| entry.mod_id == unit.mod_id && entry.version == unit.version)
            .is_some_and(mutable::is_resource);
        if resource {
            if unit.mutable_link || !unit.directory || unit.target != unit.mod_id {
                return Err(invalid(&target, "invalid runtime resource layout"));
            }
        } else if unit.mutable_link {
            return Err(invalid(&target, "unexpected mutable link"));
        }
        planned.push((unit, target, resource));
    }
    let mut dev_folded = BTreeSet::new();
    for dev in dev_targets {
        if !is_safe_dev_name(dev) || !dev_folded.insert(dev.to_lowercase()) {
            return Err(ProfileError::DuplicateTarget(root.join(dev)));
        }
        expected.insert(std::ffi::OsString::from(dev));
    }
    Ok((expected, planned))
}

fn collect_unit_guids(target: &Path, unit: &Unit) -> Vec<(String, String)> {
    let mut found = Vec::new();
    for file in &unit.files {
        let path = if unit.directory {
            target.join(&file.path)
        } else {
            target.to_path_buf()
        };
        if path
            .extension()
            .is_some_and(|suffix| suffix.eq_ignore_ascii_case("dll"))
            && let Some(evidence) = mods::read_dll_evidence(&path)
        {
            let label = format!("{}@{}", unit.mod_id, unit.version);
            for guid in evidence.plugin_guids {
                found.push((guid, label.clone()));
            }
        }
    }
    found
}

fn insert_unit_guids(
    guids: &mut BTreeMap<String, String>,
    found: Vec<(String, String)>,
) -> Result<(), ProfileError> {
    for (guid, label) in found {
        if let Some(first) = guids.insert(guid.to_ascii_lowercase(), label.clone()) {
            return Err(ProfileError::DuplicatePlugin {
                guid,
                first,
                second: label,
            });
        }
    }
    Ok(())
}

fn collect_unmanaged_entries(
    root: &Path,
    expected: &BTreeSet<std::ffi::OsString>,
) -> Result<Vec<PathBuf>, ProfileError> {
    // Mods write into the plugins directory at runtime, so entries nobody deployed are left
    // alone instead of failing the check; only a collision with a planned target is a conflict.
    let mut unmanaged = Vec::new();
    for entry in at(root, fs::read_dir(root))? {
        let entry = at(root, entry)?;
        if !expected.contains(&entry.file_name()) {
            unmanaged.push(entry.path());
        }
    }
    unmanaged.sort();
    Ok(unmanaged)
}

fn verify_plugins_parallel(
    root: &Path,
    units: &[Unit],
    profile: &Profile,
    dev_targets: &[String],
    check_guids: bool,
    verify: &(impl Fn(&Path, &Unit) -> Result<(), ProfileError> + Sync),
) -> Result<Vec<PathBuf>, ProfileError> {
    let (expected, planned) = plan_plugin_units(root, units, profile, dev_targets)?;

    let check_one =
        |(unit, target, resource): &PlannedUnit<'_>| -> Result<Vec<(String, String)>, ProfileError> {
            if is_dev_shadowed(&unit.target, dev_targets) {
                verify_dev_target_safe(target)?;
                return Ok(Vec::new());
            }
            if *resource {
                if check_guids {
                    mutable::resource_inventory(target)?;
                } else {
                    require_directory(target)?;
                }
                return Ok(Vec::new());
            }
            verify(target, unit)?;
            Ok(if check_guids {
                collect_unit_guids(target, unit)
            } else {
                Vec::new()
            })
        };

    let workers = if planned.len() >= 4 {
        std::thread::available_parallelism()
            .map(|count| count.get())
            .unwrap_or(1)
            .clamp(1, 8)
            .min(planned.len())
    } else {
        1
    };

    let per_unit: Vec<Result<Vec<(String, String)>, ProfileError>> = if workers <= 1 {
        planned.iter().map(check_one).collect()
    } else {
        let chunk_size = planned.len().div_ceil(workers);
        std::thread::scope(|scope| {
            let handles: Vec<_> = planned
                .chunks(chunk_size)
                .map(|chunk| {
                    scope.spawn(move || {
                        chunk
                            .iter()
                            .map(check_one)
                            .collect::<Vec<Result<Vec<(String, String)>, ProfileError>>>()
                    })
                })
                .collect();
            let mut out = Vec::with_capacity(planned.len());
            for handle in handles {
                match handle.join() {
                    Ok(part) => out.extend(part),
                    Err(_) => {
                        out.push(Err(invalid(root, "plugin verification worker failed")));
                    }
                }
            }
            out
        })
    };

    let mut guids = BTreeMap::new();
    for result in per_unit {
        insert_unit_guids(&mut guids, result?)?;
    }
    for dev in dev_targets {
        verify_dev_target_safe(&root.join(dev))?;
    }
    collect_unmanaged_entries(root, &expected)
}

fn verify_plugins_with(
    root: &Path,
    units: &[Unit],
    profile: &Profile,
    dev_targets: &[String],
    mut verify: impl FnMut(&Path, &Unit) -> Result<(), ProfileError>,
) -> Result<Vec<PathBuf>, ProfileError> {
    let (expected, planned) = plan_plugin_units(root, units, profile, dev_targets)?;
    let mut guids = BTreeMap::new();
    for (unit, target, resource) in planned {
        if is_dev_shadowed(&unit.target, dev_targets) {
            verify_dev_target_safe(&target)?;
            continue;
        }
        if resource {
            mutable::resource_inventory(&target)?;
            continue;
        }
        verify(&target, unit)?;
        insert_unit_guids(&mut guids, collect_unit_guids(&target, unit))?;
    }
    for dev in dev_targets {
        verify_dev_target_safe(&root.join(dev))?;
    }
    collect_unmanaged_entries(root, &expected)
}

fn verify_unit(target: &Path, unit: &Unit) -> Result<(), ProfileError> {
    if unit.directory {
        return store::verify_payload(
            target,
            &StoreEntry {
                source: String::new(),
                installed_at: String::new(),
                files: unit.files.clone(),
                directories: unit.directories.clone(),
                plugin_directory: None,
                layout_version: None,
            },
        )
        .map_err(|path| invalid(&path, "deployment has changed"));
    }
    let [file] = unit.files.as_slice() else {
        return Err(invalid(target, "invalid file deployment manifest"));
    };
    let metadata = at(target, fs::symlink_metadata(target))?;
    if paths::is_link(&metadata)
        || !metadata.is_file()
        || metadata.len() != file.len
        || at(target, store::hash_file(target))? != file.sha256
    {
        return Err(invalid(target, "deployment has changed"));
    }
    Ok(())
}

pub(super) fn new_id(kind: &str) -> String {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let time = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let serial = COUNTER.fetch_add(1, Ordering::Relaxed);
    if let Some(prefix) = short_prefix(kind) {
        use sha2::{Digest, Sha256};
        let seed = format!("{kind}-{time}-{}-{serial}", std::process::id());
        let hash = Sha256::digest(seed.as_bytes());
        let mut head = [0u8; 8];
        head.copy_from_slice(&hash[..8]);
        let suffix = u64::from_be_bytes(head);
        return format!("{prefix}-{suffix:016x}");
    }
    format!(
        "{kind}-{time:032x}-{:08x}-{serial:016x}",
        std::process::id()
    )
}

fn short_prefix(kind: &str) -> Option<char> {
    match kind {
        "installation" => Some('i'),
        "runtime" => Some('r'),
        _ => None,
    }
}

pub(super) fn valid_id(id: &str, kind: &str) -> bool {
    if let Some(prefix) = short_prefix(kind)
        && let Some(suffix) = id
            .strip_prefix(prefix)
            .and_then(|suffix| suffix.strip_prefix('-'))
    {
        return suffix.len() == 16
            && suffix
                .bytes()
                .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte));
    }
    id.len() < 96
        && id.strip_prefix(kind).is_some_and(|suffix| {
            let parts: Vec<_> = suffix
                .strip_prefix('-')
                .unwrap_or_default()
                .split('-')
                .collect();
            parts.len() == 3
                && parts
                    .iter()
                    .all(|part| !part.is_empty() && part.bytes().all(|b| b.is_ascii_hexdigit()))
        })
}

fn require_identity(profile: &Profile) -> Result<(), ProfileError> {
    if !profile
        .id
        .as_deref()
        .is_some_and(|id| valid_id(id, "profile"))
    {
        return Err(invalid(
            Path::new(&profile.name),
            "profile has no stable deployment ID",
        ));
    }
    Ok(())
}

pub(crate) fn require_directory(path: &Path) -> Result<(), ProfileError> {
    let metadata = at(path, fs::symlink_metadata(path))?;
    if paths::is_link(&metadata) || !metadata.is_dir() {
        return Err(invalid(path, "expected an ordinary directory"));
    }
    Ok(())
}

fn require_absent(path: &Path) -> Result<(), ProfileError> {
    match fs::symlink_metadata(path) {
        Ok(_) => Err(ProfileError::OccupiedTarget(path.to_owned())),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(error) => at(path, Err(error)),
    }
}

pub(crate) fn read_json<T: serde::de::DeserializeOwned>(path: &Path) -> Result<T, ProfileError> {
    let metadata = at(path, fs::symlink_metadata(path))?;
    if paths::is_link(&metadata) || !metadata.is_file() {
        return Err(invalid(path, "expected an ordinary manifest file"));
    }
    let data = at(path, fs::read(path))?;
    at(
        path,
        serde_json::from_slice(&data).map_err(io::Error::other),
    )
}

#[derive(Debug)]
pub(crate) struct FileLockGuard(File);

impl Drop for FileLockGuard {
    fn drop(&mut self) {
        let _ = self.0.unlock();
    }
}

pub(super) fn lock_file(path: &Path) -> io::Result<FileLockGuard> {
    if let Ok(metadata) = fs::symlink_metadata(path)
        && (paths::is_link(&metadata) || !metadata.is_file())
    {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "deployment lock is not a regular file",
        ));
    }
    let file = OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(path)?;
    file.try_lock()?;
    Ok(FileLockGuard(file))
}

pub(super) fn invalid(path: &Path, message: &str) -> ProfileError {
    ProfileError::Io {
        path: path.to_owned(),
        source: io::Error::new(io::ErrorKind::InvalidData, message),
    }
}

pub(super) fn at<T>(path: &Path, result: io::Result<T>) -> Result<T, ProfileError> {
    result.map_err(|source| ProfileError::Io {
        path: path.to_owned(),
        source,
    })
}

fn sync_directory(path: &Path) {
    #[cfg(unix)]
    let _ = File::open(path).and_then(|file| file.sync_all());
    #[cfg(not(unix))]
    let _ = path;
}

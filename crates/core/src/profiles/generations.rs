//! Verified, independently materialized plugin deployments for one game installation.

use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File, OpenOptions};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use super::{Deployment, Profile, ProfileError, is_valid_name, verified_deployment_source};
use crate::store::{self, Store, StoreEntry, StoreFile};
use crate::{links, mods, paths};

mod activation;
mod delete_drift;
pub(crate) use delete_drift::FileDrift;
pub(crate) mod history;
#[cfg(windows)]
mod junction;
mod mutable;
pub(crate) use mutable::is_resource;
mod runtime_data;
pub mod runtime_image;
pub(crate) mod toggle;
pub use activation::MigrationPreview;
pub(crate) use activation::{OriginalEntry, collect_original};

#[cfg(test)]
mod tests;

const DIRECTORY: &str = ".cuprum-deployments";
const PLUGINS: &str = "plugins";
const MANIFEST: &str = "generation.json";
const VERSION: u32 = 1;

#[derive(Debug)]
pub struct GenerationStore {
    game: PathBuf,
    loader: PathBuf,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Generation {
    format_version: u32,
    id: String,
    profile: Profile,
    units: Vec<Unit>,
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
}

impl GenerationStore {
    pub fn open(game: &Path) -> Result<Self, ProfileError> {
        let game = at(game, game.canonicalize())?;
        let loader = paths::resolve_child(&game, "BepInEx");
        require_directory(&loader)?;
        Ok(Self { game, loader })
    }

    pub fn build(&self, profile: &Profile, store: &Store) -> Result<Generation, ProfileError> {
        require_identity(profile)?;
        let _lock = self.lock()?;
        let active = self.active_id()?;
        if let Some(id) = &active {
            self.ensure_mutable_saved(id)?;
        }
        let id = new_id("generation");
        let staging = self.root().join(format!(".{id}.staging"));
        at(&staging, fs::create_dir(&staging))?;
        let result = self
            .build_into(profile, store, &id, &staging, active.is_some())
            .and_then(|generation| {
                if let Some(active) = &active {
                    self.reject_occupied_targets(active, &generation)?;
                }
                Ok(generation)
            });
        if result.is_err() {
            let _ = fs::remove_dir_all(&staging);
        }
        result
    }

    /// A file the current deployment does not deploy may sit anywhere in Plugins, but it may
    /// not occupy a target the new generation would take over.
    fn reject_occupied_targets(&self, active: &str, next: &Generation) -> Result<(), ProfileError> {
        let plugins = self.generation_path(active)?.join(PLUGINS);
        let current = self.read_generation(active)?;
        let ours: BTreeSet<String> = current
            .units
            .iter()
            .map(|unit| unit.target.to_lowercase())
            .collect();
        for unit in &next.units {
            let target = plugins.join(&unit.target);
            if !ours.contains(&unit.target.to_lowercase()) && fs::symlink_metadata(&target).is_ok()
            {
                return Err(ProfileError::OccupiedTarget(target));
            }
        }
        Ok(())
    }

    fn build_into(
        &self,
        profile: &Profile,
        store: &Store,
        id: &str,
        staging: &Path,
        shared_resources: bool,
    ) -> Result<Generation, ProfileError> {
        let plugins = staging.join(PLUGINS);
        let generation = self.stage_plugins(profile, |_| store, id, &plugins, shared_resources)?;
        verify_plugins(&plugins, &generation.units, &generation.profile)?;
        generation.write_manifest(&staging.join(MANIFEST))?;
        let ready = self.generation_path(id)?;
        require_absent(&ready)?;
        at(&ready, fs::rename(staging, &ready))?;
        sync_directory(&self.root());
        Ok(generation)
    }

    pub(crate) fn preview_plugins<'a>(
        &self,
        profile: &Profile,
        store_for: impl Fn(&crate::profiles::ProfileEntry) -> &'a Store,
        plugins: &Path,
    ) -> Result<(), ProfileError> {
        let generation =
            self.stage_plugins(profile, store_for, &new_id("generation"), plugins, false)?;
        verify_plugins(plugins, &generation.units, profile)?;
        Ok(())
    }

    fn stage_plugins<'a>(
        &self,
        profile: &Profile,
        store_for: impl Fn(&crate::profiles::ProfileEntry) -> &'a Store,
        id: &str,
        plugins: &Path,
        shared_resources: bool,
    ) -> Result<Generation, ProfileError> {
        at(plugins, fs::create_dir(plugins))?;
        let mut targets = BTreeSet::new();
        let mut mods = BTreeSet::new();
        let mut units = Vec::new();
        for entry in profile.entries.iter().filter(|entry| entry.enabled) {
            if !mods.insert(entry.mod_id.to_ascii_lowercase()) {
                return Err(ProfileError::DuplicateMod(entry.mod_id.clone()));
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
            let (mut unit, source) = deployment_unit(store, &entry.mod_id, &entry.version)?;
            let target = plugins.join(&unit.target);
            if !targets.insert(unit.target.to_lowercase()) {
                return Err(ProfileError::DuplicateTarget(target));
            }
            if mutable::is_resource(entry) && shared_resources {
                self.link_mutable(profile, &mut unit, &source, &target)?;
            } else if unit.directory {
                links::copy_tree(&source, &target)?;
            } else {
                links::copy_file(&source, &target)?;
            }
            units.push(unit);
        }

        let mut profile = profile.clone();
        profile.active = false;
        Ok(Generation {
            format_version: VERSION,
            id: id.to_owned(),
            profile,
            units,
        })
    }

    pub fn verify(&self, id: &str) -> Result<Generation, ProfileError> {
        let value = self.read_generation(id)?;
        verify_plugins(
            &self.generation_path(id)?.join(PLUGINS),
            &value.units,
            &value.profile,
        )?;
        Ok(value)
    }

    pub(crate) fn verified_plugins(&self, id: &str) -> Result<PathBuf, ProfileError> {
        self.verify(id)?;
        Ok(self.generation_path(id)?.join(PLUGINS))
    }

    pub fn history(&self, profile: &Profile) -> Result<Vec<Generation>, ProfileError> {
        require_identity(profile)?;
        Ok(self
            .all_generations()?
            .into_iter()
            .filter(|generation| generation.profile.id == profile.id)
            .collect())
    }

    pub(crate) fn all_generations(&self) -> Result<Vec<Generation>, ProfileError> {
        let root = self.root();
        match fs::symlink_metadata(&root) {
            Ok(_) => require_directory(&root)?,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(error) => return at(&root, Err(error)),
        }
        let mut generations = Vec::new();
        for entry in at(&root, fs::read_dir(&root))? {
            let entry = at(&root, entry)?;
            if let Ok(id) = entry.file_name().into_string()
                && valid_id(&id, "generation")
            {
                let generation = self.read_generation(&id)?;
                generations.push(generation);
            }
        }
        generations.sort_by(|left, right| right.id.cmp(&left.id));
        Ok(generations)
    }

    fn read_generation(&self, id: &str) -> Result<Generation, ProfileError> {
        require_directory(&self.root())?;
        let directory = self.generation_path(id)?;
        require_directory(&directory)?;
        let manifest = directory.join(MANIFEST);
        let value: Generation = read_json(&manifest)?;
        if value.format_version != VERSION || value.id != id {
            return Err(invalid(
                &manifest,
                "unsupported or mismatched deployment manifest",
            ));
        }
        require_identity(&value.profile)?;
        if !value
            .profile
            .entries
            .iter()
            .filter(|entry| entry.enabled)
            .map(|entry| (&entry.mod_id, &entry.version))
            .eq(value.units.iter().map(|unit| (&unit.mod_id, &unit.version)))
        {
            return Err(invalid(
                &manifest,
                "deployment units do not match the profile",
            ));
        }
        Ok(value)
    }

    fn root(&self) -> PathBuf {
        self.loader.join(DIRECTORY)
    }

    fn generation_path(&self, id: &str) -> Result<PathBuf, ProfileError> {
        if !valid_id(id, "generation") {
            return Err(invalid(&self.root(), "invalid generation ID"));
        }
        Ok(self.root().join(id))
    }

    fn lock(&self) -> Result<File, ProfileError> {
        require_directory(&self.loader)?;
        let root = self.root();
        match fs::create_dir(&root) {
            Ok(()) => (),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => (),
            result => at(&root, result)?,
        }
        require_directory(&root)?;
        let lock = root.join("deploy.lock");
        at(&lock, lock_file(&lock))
    }
}

fn deployment_unit(
    store: &Store,
    id: &str,
    version: &str,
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
    let (layout, source) = verified_deployment_source(payload, &manifest)
        .map_err(|path| invalid(&path, "Store payload failed verification"))?;
    let (target, directory) = match layout {
        Deployment::File(name) => (name, false),
        Deployment::Directory => (id.to_owned(), true),
    };
    if !crate::install::is_safe_component(&target) {
        return Err(invalid(&source, "unsafe deployment target"));
    }
    Ok((
        Unit {
            mod_id: id.to_owned(),
            version: version.to_owned(),
            target,
            directory,
            files: manifest.files,
            directories: manifest.directories,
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
    verify_plugins_with(root, units, profile, verify_unit)
}

fn verify_plugins_with(
    root: &Path,
    units: &[Unit],
    profile: &Profile,
    mut verify: impl FnMut(&Path, &Unit) -> Result<(), ProfileError>,
) -> Result<Vec<PathBuf>, ProfileError> {
    require_directory(root)?;
    let mut expected = BTreeSet::new();
    let mut folded = BTreeSet::new();
    let mut guids = std::collections::BTreeMap::new();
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
            mutable::verify_resource(root, profile, unit, &target)?;
            continue;
        }
        if unit.mutable_link {
            return Err(invalid(&target, "unexpected mutable link"));
        }
        verify(&target, unit)?;
        for file in &unit.files {
            let path = if unit.directory {
                target.join(&file.path)
            } else {
                target.clone()
            };
            if path
                .extension()
                .is_some_and(|suffix| suffix.eq_ignore_ascii_case("dll"))
                && let Some(evidence) = mods::read_dll_evidence(&path)
            {
                for guid in evidence.plugin_guids {
                    let label = format!("{}@{}", unit.mod_id, unit.version);
                    if let Some(first) = guids.insert(guid.to_ascii_lowercase(), label.clone()) {
                        return Err(ProfileError::DuplicatePlugin {
                            guid,
                            first,
                            second: label,
                        });
                    }
                }
            }
        }
    }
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

fn verify_unit(target: &Path, unit: &Unit) -> Result<(), ProfileError> {
    if unit.directory {
        return store::verify_payload(
            target,
            &StoreEntry {
                source: String::new(),
                installed_at: String::new(),
                files: unit.files.clone(),
                directories: unit.directories.clone(),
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

pub(super) fn require_directory(path: &Path) -> Result<(), ProfileError> {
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

pub(super) fn lock_file(path: &Path) -> io::Result<File> {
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
    Ok(file)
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

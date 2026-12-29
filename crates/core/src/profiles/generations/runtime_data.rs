//! Runtime-only data is scoped to one installation and profile, outside the Store.
use super::*;
use crate::profiles::ProfileEntry;
use sha2::{Digest, Sha256};

pub(super) fn key(entry: &ProfileEntry) -> String {
    let mut digest = Sha256::new();
    digest.update(entry.mod_id.as_bytes());
    digest.update([0]);
    digest.update(entry.source.as_deref().unwrap_or_default().as_bytes());
    format!("{:x}", digest.finalize())
}

pub(super) fn exists(path: &Path) -> Result<bool, ProfileError> {
    match fs::symlink_metadata(path) {
        Ok(meta) if paths::is_link(&meta) => Err(invalid(path, "unexpected runtime link")),
        Ok(_) => Ok(true),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(e) => at(path, Err(e)),
    }
}

pub(super) fn directory(path: &Path) -> Result<(), ProfileError> {
    match fs::create_dir(path) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => require_directory(path),
        Err(e) => at(path, Err(e)),
    }
}

fn safe(path: &Path) -> Result<(), ProfileError> {
    for part in path.components() {
        let Some(name) = part.as_os_str().to_str() else {
            return Err(invalid(path, "invalid runtime filename"));
        };
        if !crate::install::is_safe_component(name)
            || name.contains(['\\', '/', '<', '>', '"', '|', '?', '*'])
            || name.chars().any(char::is_control)
        {
            return Err(invalid(path, "unsafe runtime filename"));
        }
    }
    Ok(())
}

fn executable(path: &Path) -> bool {
    let lower = path.to_string_lossy().to_ascii_lowercase();
    [".dll", ".dll.disabled", ".exe", ".so", ".dylib"]
        .iter()
        .any(|suffix| lower.ends_with(suffix))
}

#[derive(Default)]
struct Extras {
    dirs: Vec<String>,
    files: Vec<String>,
}

fn extras(root: &Path, unit: Option<&Unit>) -> Result<Extras, ProfileError> {
    let (files, dirs) = at(
        root,
        store::payload_inventory(root).map_err(io::Error::other),
    )?;
    let mut expected = BTreeSet::new();
    let mut folders = BTreeSet::new();
    if let Some(unit) = unit {
        for file in &unit.files {
            expected.insert(file.path.as_str());
            folders.extend(file.path.match_indices('/').map(|(i, _)| &file.path[..i]));
        }
        folders.extend(unit.directories.iter().flatten().map(String::as_str));
    }
    let mut extra = Extras::default();
    let mut seen = BTreeSet::new();
    for (paths, mut required, out, file) in [
        (dirs, folders, &mut extra.dirs, false),
        (files, expected, &mut extra.files, true),
    ] {
        for name in paths {
            if !seen.insert(name.to_lowercase()) {
                return Err(ProfileError::DuplicateTarget(root.join(name)));
            }
            if !required.remove(name.as_str()) {
                safe(Path::new(&name))?;
                if file && executable(Path::new(&name)) {
                    return Err(invalid(
                        &root.join(name),
                        "unmanaged executable in plugin data",
                    ));
                }
                out.push(name);
            }
        }
        if let Some(missing) = required.first() {
            return Err(invalid(&root.join(missing), "deployment has changed"));
        }
    }
    Ok(extra)
}

pub(super) fn check_structure(path: &Path, unit: &Unit) -> Result<(), ProfileError> {
    extras(path, Some(unit)).map(|_| ())
}

pub(super) fn verify_lightweight(path: &Path, unit: &Unit) -> Result<(), ProfileError> {
    if !unit.directory {
        let [file] = unit.files.as_slice() else {
            return Err(invalid(path, "invalid file deployment manifest"));
        };
        let meta = at(path, fs::symlink_metadata(path))?;
        if paths::is_link(&meta) || !meta.is_file() || meta.len() != file.len {
            return Err(invalid(path, "deployment has changed"));
        }
        return Ok(());
    }
    check_structure(path, unit)?;
    for file in &unit.files {
        let target = path.join(&file.path);
        let meta = at(&target, target.symlink_metadata())?;
        if !meta.is_file() || paths::is_link(&meta) || meta.len() != file.len {
            return Err(invalid(&target, "deployment has changed"));
        }
    }
    Ok(())
}

pub(super) fn verify_staged(path: &Path, unit: &Unit, store: &Store) -> Result<(), ProfileError> {
    let store_base = store
        .read_entry(&unit.mod_id, &unit.version)
        .zip(store.resolve(&unit.mod_id, &unit.version))
        .map(|(manifest, payload)| {
            if manifest.is_v2_layout() {
                payload.join("plugins")
            } else {
                payload
            }
        });
    if !unit.directory {
        let [file] = unit.files.as_slice() else {
            return Err(invalid(path, "invalid file deployment manifest"));
        };
        let meta = at(path, fs::symlink_metadata(path))?;
        if paths::is_link(&meta) || !meta.is_file() || meta.len() != file.len {
            return Err(invalid(path, "deployment has changed"));
        }
        let hardlinked_same = meta.permissions().readonly()
            && store_base.as_ref().is_some_and(|base| {
                links::same_file(path, &base.join(&unit.target)).unwrap_or(false)
            });
        if !hardlinked_same && at(path, store::hash_file(path))? != file.sha256 {
            return Err(invalid(path, "deployment has changed"));
        }
        return Ok(());
    }
    check_structure(path, unit)?;
    let mut to_hash = Vec::new();
    for file in &unit.files {
        let target = path.join(&file.path);
        let meta = at(&target, target.symlink_metadata())?;
        if !meta.is_file() || paths::is_link(&meta) || meta.len() != file.len {
            return Err(invalid(&target, "deployment has changed"));
        }
        let hardlinked_same = meta.permissions().readonly()
            && store_base.as_ref().is_some_and(|base| {
                links::same_file(&target, &base.join(&file.path)).unwrap_or(false)
            });
        if !hardlinked_same {
            to_hash.push((target, file.sha256.as_str()));
        }
    }
    for (target, expected) in to_hash {
        if at(&target, store::hash_file(&target))? != expected {
            return Err(invalid(&target, "deployment has changed"));
        }
    }
    Ok(())
}

pub(super) fn verify(path: &Path, unit: &Unit) -> Result<(), ProfileError> {
    if !unit.directory {
        return verify_unit(path, unit);
    }
    check_structure(path, unit)?;
    let mut to_hash = Vec::with_capacity(unit.files.len());
    let mut total_bytes = 0u64;
    for file in &unit.files {
        let target = path.join(&file.path);
        let meta = at(&target, target.symlink_metadata())?;
        if !meta.is_file() || paths::is_link(&meta) || meta.len() != file.len {
            return Err(invalid(&target, "deployment has changed"));
        }
        total_bytes = total_bytes.saturating_add(file.len);
        to_hash.push((target, file.sha256.as_str()));
    }
    verify_hashes(&to_hash, total_bytes)
}

fn verify_hashes(items: &[(PathBuf, &str)], total_bytes: u64) -> Result<(), ProfileError> {
    let workers = if items.len() >= 4 && total_bytes >= 256 * 1024 {
        std::thread::available_parallelism()
            .map(|count| count.get())
            .unwrap_or(1)
            .clamp(1, 8)
            .min(items.len())
    } else {
        1
    };
    if workers <= 1 {
        for (target, expected) in items {
            if at(target, store::hash_file(target))? != *expected {
                return Err(invalid(target, "deployment has changed"));
            }
        }
        return Ok(());
    }
    let chunk_size = items.len().div_ceil(workers);
    let results: Vec<Result<(), ProfileError>> = std::thread::scope(|scope| {
        let handles: Vec<_> = items
            .chunks(chunk_size)
            .map(|chunk| {
                scope.spawn(move || {
                    for (target, expected) in chunk {
                        if at(target, store::hash_file(target))? != *expected {
                            return Err(invalid(target, "deployment has changed"));
                        }
                    }
                    Ok(())
                })
            })
            .collect();
        handles
            .into_iter()
            .map(|handle| {
                handle
                    .join()
                    .unwrap_or_else(|_| Err(invalid(Path::new("."), "hash worker failed")))
            })
            .collect()
    });
    for result in results {
        result?;
    }
    Ok(())
}

fn copy_data_file(from: &Path, to: &Path) -> Result<(), ProfileError> {
    use std::io::{Read, Write};

    let meta = at(from, from.symlink_metadata())?;
    if !meta.is_file() || paths::is_link(&meta) {
        return Err(invalid(from, "expected an ordinary data file"));
    }
    let mut input = at(from, fs::File::open(from))?;
    let mut permissions = at(from, input.metadata())?.permissions();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        permissions.set_mode(permissions.mode() | 0o200);
    }
    #[cfg(not(unix))]
    {
        permissions.set_readonly(false);
    }
    let mut output = at(
        to,
        fs::OpenOptions::new().write(true).create_new(true).open(to),
    )?;
    let mut hasher = Sha256::new();
    let mut buffer = vec![0u8; 128 * 1024];
    let copy_result = (|| -> io::Result<()> {
        loop {
            let read = match input.read(&mut buffer) {
                Ok(0) => break,
                Ok(n) => n,
                Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                Err(error) => return Err(error),
            };
            hasher.update(&buffer[..read]);
            output.write_all(&buffer[..read])?;
        }
        output.set_permissions(permissions)
    })();
    drop(output);
    if let Err(error) = copy_result {
        let _ = links::remove_file(to);
        return at(to, Err(error));
    }
    let hash: String = hasher
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    if at(from, store::hash_file(from))? != hash {
        let _ = links::remove_file(to);
        return Err(invalid(from, "data changed during copy"));
    }
    Ok(())
}

fn merge(from: &Path, to: &Path, extra: Extras) -> Result<(), ProfileError> {
    require_directory(to)?;
    let (files, dirs) = at(to, store::payload_inventory(to).map_err(io::Error::other))?;
    let mut occupied: BTreeMap<_, _> = dirs
        .into_iter()
        .map(|p| (p.to_lowercase(), Some(p)))
        .chain(files.into_iter().map(|p| (p.to_lowercase(), None)))
        .collect();
    for name in extra.dirs.iter().chain(extra.files.iter()) {
        let mut prefix = PathBuf::new();
        for component in Path::new(name).components() {
            prefix.push(component);
            let part = prefix.to_string_lossy().replace('\\', "/");
            let target = to.join(&prefix);
            if part == *name && extra.files.binary_search(name).is_ok() {
                if occupied.contains_key(&part.to_lowercase()) {
                    return Err(ProfileError::OccupiedTarget(target));
                }
                copy_data_file(&from.join(name), &target)?;
                occupied.insert(part.to_lowercase(), None);
            } else {
                match occupied.get(&part.to_lowercase()) {
                    Some(Some(old)) if old == &part => require_directory(&target)?,
                    Some(_) => return Err(ProfileError::OccupiedTarget(target)),
                    None => {
                        at(&target, fs::create_dir(&target))?;
                        occupied.insert(part.to_lowercase(), Some(part));
                    }
                }
            }
        }
    }
    Ok(())
}

fn transfer(
    root: &Path,
    next: &Generation,
    id: &str,
    from: &Path,
    extra: Extras,
) -> Result<(), ProfileError> {
    if extra.files.is_empty() && extra.dirs.is_empty() {
        return Ok(());
    }
    let active = next
        .profile
        .entries
        .iter()
        .find(|entry| entry.enabled && key(entry) == id);
    let target = if let Some(unit) = active.and_then(|entry| {
        next.units
            .iter()
            .find(|unit| unit.mod_id == entry.mod_id && unit.directory)
    }) {
        root.join("game/BepInEx/plugins").join(&unit.target)
    } else {
        let parent = root.join("mod-data");
        directory(&parent)?;
        let dest = parent.join(id);
        at(&dest, fs::create_dir(&dest))?;
        dest
    };
    merge(from, &target, extra)
}

pub(super) fn restore_parked(root: &Path, id: &str, target: &Path) -> Result<(), ProfileError> {
    let parent = root.join("mod-data");
    if exists(&parent)? {
        require_directory(&parent)?;
        let path = parent.join(id);
        if exists(&path)? {
            merge(&path, target, extras(&path, None)?)?;
        }
    }
    Ok(())
}

fn copy_top_level(
    plugins: &Path,
    target: &Path,
    old: &Generation,
    next: &Generation,
) -> Result<(), ProfileError> {
    let mut taken: BTreeSet<_> = next
        .units
        .iter()
        .map(|unit| unit.target.to_lowercase())
        .collect();
    for path in old.unmanaged(plugins)? {
        let name = path.file_name().ok_or(ProfileError::PlanChanged)?;
        let out = target.join(name);
        safe(Path::new(name))?;
        if !taken.insert(name.to_string_lossy().to_lowercase()) {
            return Err(ProfileError::OccupiedTarget(path));
        }
        let meta = at(&path, path.symlink_metadata())?;
        if paths::is_link(&meta) || (!meta.is_dir() && !meta.is_file()) {
            return Err(invalid(&path, "unexpected plugin data type"));
        }
        if meta.is_dir() {
            let data = extras(&path, None)?;
            at(&out, fs::create_dir(&out))?;
            merge(&path, &out, data)?;
        } else if !executable(&path) {
            copy_data_file(&path, &out)?;
        }
    }
    Ok(())
}

impl Generation {
    pub(crate) fn unmanaged(&self, plugins: &Path) -> Result<Vec<PathBuf>, ProfileError> {
        require_directory(plugins)?;
        let known: BTreeSet<_> = self
            .units
            .iter()
            .map(|u| std::ffi::OsStr::new(&u.target))
            .collect();
        let mut result = Vec::new();
        for item in at(plugins, fs::read_dir(plugins))? {
            let item = at(plugins, item)?;
            if !known.contains(item.file_name().as_os_str()) {
                result.push(item.path());
            }
        }
        result.sort();
        Ok(result)
    }

    pub(crate) fn check_unmanaged(&self, plugins: &Path) -> Result<BTreeSet<String>, ProfileError> {
        let mut names = BTreeSet::new();
        for path in self.unmanaged(plugins)? {
            let name = path.file_name().ok_or(ProfileError::PlanChanged)?;
            safe(Path::new(name))?;
            if !names.insert(name.to_string_lossy().to_lowercase()) {
                return Err(ProfileError::DuplicateTarget(path));
            }
            let meta = at(&path, path.symlink_metadata())?;
            if paths::is_link(&meta) || (!meta.is_dir() && !meta.is_file()) {
                return Err(invalid(&path, "unexpected plugin data type"));
            }
            if meta.is_dir() {
                extras(&path, None)?;
            }
        }
        Ok(names)
    }

    pub(super) fn validate_layout(&self, path: &Path) -> Result<(), ProfileError> {
        require_identity(&self.profile)?;
        let mut seen = BTreeSet::new();
        if self.format_version != VERSION
            || !valid_id(&self.id, "generation")
            || self.profile.entries.iter().any(|e| {
                !is_valid_name(&e.mod_id)
                    || !is_valid_name(&e.version)
                    || !seen.insert(e.mod_id.to_ascii_lowercase())
            })
            || !self
                .profile
                .entries
                .iter()
                .filter(|e| e.enabled && e.has_plugin_unit())
                .map(|e| (&e.mod_id, &e.version))
                .eq(self.units.iter().map(|u| (&u.mod_id, &u.version)))
        {
            return Err(invalid(path, "invalid runtime deployment manifest"));
        }
        seen.clear();
        let enabled = self
            .profile
            .entries
            .iter()
            .filter(|e| e.enabled && e.has_plugin_unit());
        for (unit, entry) in self.units.iter().zip(enabled) {
            let is_cur = entry.source.as_deref().is_some_and(crate::cur::valid_id);
            if !is_valid_name(&unit.target)
                || !crate::install::is_safe_component(&unit.target)
                || !seen.insert(unit.target.to_lowercase())
                || unit.mutable_link
                || (unit.directory
                    && !is_cur
                    && unit.target != directory_name(&unit.mod_id, entry.source.as_deref()))
                || (!unit.directory && !matches!(unit.files.as_slice(), [f] if f.path==unit.target))
            {
                return Err(invalid(path, "invalid runtime unit"));
            }
            validate_file_paths(path, &unit.files, unit.directories.as_deref())?;
        }
        Ok(())
    }
}

pub(super) fn inherit(
    previous: &Path,
    root: &Path,
    next: &Generation,
    store: &Store,
    skipped_resources: &BTreeSet<String>,
) -> Result<(), ProfileError> {
    let old = runtime_image::snapshot(previous, false)?;
    if old.profile.id != next.profile.id {
        return Err(ProfileError::PlanChanged);
    }
    let plugins = previous.join("game/BepInEx/plugins");
    let target = root.join("game/BepInEx/plugins");
    copy_top_level(&plugins, &target, &old, next)?;
    let parked = previous.join("disabled");
    if exists(&parked)? {
        require_directory(&parked)?;
    }
    let mut handled = BTreeSet::new();
    for entry in &old.profile.entries {
        let id = key(entry);
        let unit;
        let (source, old_unit) = if entry.enabled {
            let u = old
                .units
                .iter()
                .find(|u| u.mod_id == entry.mod_id)
                .ok_or(ProfileError::PlanChanged)?;
            (plugins.join(&u.target), u)
        } else {
            let path = parked.join(&id);
            if !exists(&path)? {
                continue;
            }
            unit = unit_from_manifest(store, &entry.mod_id, &entry.version)?;
            verify(&path, &unit)?;
            (path, &unit)
        };
        if !old_unit.directory {
            continue;
        }
        handled.insert(id.clone());
        if mutable::is_resource(entry) {
            if next
                .profile
                .entries
                .iter()
                .any(|e| e.enabled && mutable::is_resource(e) && key(e) == id)
            {
                let out = target.join(&old_unit.target);
                if !skipped_resources.contains(&id) {
                    // Only the newly staged Store seed is replaced, never the previous runtime.
                    require_directory(&out)?;
                    at(&out, fs::remove_dir_all(&out))?;
                }
                let copied = mutable::copy_resource_with_inventory(&source, &out)?;
                if copied != mutable::resource_inventory(&source)? {
                    return Err(ProfileError::PlanChanged);
                }
            } else {
                transfer(root, next, &id, &source, extras(&source, None)?)?;
            }
        } else {
            transfer(root, next, &id, &source, extras(&source, Some(old_unit))?)?;
        }
    }
    let saved = previous.join("mod-data");
    if exists(&saved)? {
        require_directory(&saved)?;
        for item in at(&saved, fs::read_dir(&saved))? {
            let path = at(&saved, item)?.path();
            let id = path
                .file_name()
                .and_then(|s| s.to_str())
                .filter(|s| s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit()))
                .ok_or_else(|| invalid(&path, "invalid stored mod data identity"))?;
            if !handled.contains(id) {
                transfer(root, next, id, &path, extras(&path, None)?)?;
            }
        }
    }
    Ok(())
}

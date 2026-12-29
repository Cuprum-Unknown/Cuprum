//! Preserve Store-backed rollback when compacting historical runtimes.
use super::*;
use runtime_data::exists;

const MAX_CLEANUP_ENTRIES: usize = 65_536;

pub(crate) fn pending(root: &Path) -> Result<bool, ProfileError> {
    exists(&root.join("unselected"))
}

pub(crate) fn mark_selected(
    launch: &super::super::catalog::DoorstopLaunch,
) -> Result<(), ProfileError> {
    let root = launch
        .preloader
        .ancestors()
        .nth(4)
        .ok_or(ProfileError::PlanChanged)?;
    let marker = root.join("unselected");
    if pending(root)? {
        at(&marker, fs::remove_file(&marker))?;
        sync_directory(root);
    }
    Ok(())
}

pub(crate) fn compacted(root: &Path) -> Result<bool, ProfileError> {
    exists(&root.join("compacted"))
}

impl Generation {
    pub(crate) fn verify_store(&self, store: &Store) -> Result<(), ProfileError> {
        self.verify_store_inner(store, None)
    }

    pub(crate) fn verify_store_for_runtime(
        &self,
        store: &Store,
        runtime_root: &Path,
    ) -> Result<(), ProfileError> {
        self.verify_store_inner(store, Some(&runtime_root.join("game/BepInEx/plugins")))
    }

    fn verify_store_inner(
        &self,
        store: &Store,
        verified_plugins: Option<&Path>,
    ) -> Result<(), ProfileError> {
        self.validate_layout(store.root())?;
        for (entry, unit) in self
            .profile
            .entries
            .iter()
            .filter(|e| e.enabled && e.has_plugin_unit())
            .zip(&self.units)
        {
            let Some(manifest) = store.read_entry(&entry.mod_id, &entry.version) else {
                return Err(invalid(store.root(), "snapshot and Store differ"));
            };
            if entry
                .source
                .as_ref()
                .is_some_and(|source| &manifest.source != source)
            {
                return Err(invalid(store.root(), "snapshot and Store differ"));
            }
            if let Some(plugins) = verified_plugins {
                let candidate = unit_from_manifest(store, &entry.mod_id, &entry.version)?;
                if candidate != *unit {
                    return Err(invalid(store.root(), "snapshot and Store differ"));
                }
                if let Some(payload) = store.resolve(&entry.mod_id, &entry.version) {
                    let store_base = if manifest.is_v2_layout() {
                        payload.join("plugins")
                    } else {
                        payload.clone()
                    };
                    let live_base = plugins.join(&unit.target);
                    let all_hardlinked = !manifest.is_v2_layout()
                        && !unit.files.is_empty()
                        && unit.files.iter().all(|file| {
                            let live = if unit.directory {
                                live_base.join(&file.path)
                            } else {
                                live_base.clone()
                            };
                            let stored = if unit.directory {
                                store_base.join(&file.path)
                            } else {
                                store_base.join(&unit.target)
                            };
                            links::same_file(&live, &stored).unwrap_or(false)
                        });
                    if all_hardlinked {
                        let (files, dirs) = at(
                            &payload,
                            store::payload_inventory(&payload).map_err(io::Error::other),
                        )?;
                        let dirs_ok = manifest
                            .directories
                            .as_ref()
                            .is_none_or(|expected| expected == &dirs);
                        if dirs_ok
                            && files.len() == manifest.files.len()
                            && files
                                .iter()
                                .zip(&manifest.files)
                                .all(|(actual, expected)| actual == &expected.path)
                        {
                            continue;
                        }
                    }
                }
            }
            if deployment_unit(store, &entry.mod_id, &entry.version)?.0 != *unit {
                return Err(invalid(store.root(), "snapshot and Store differ"));
            }
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum CleanupKind {
    Compact {
        snapshot: Generation,
        core_dirs: Vec<PathBuf>,
    },
    RemoveRuntime {
        dirs: Vec<PathBuf>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HistoryCleanup {
    pub root: PathBuf,
    pub bytes: u64,
    pub files: Vec<PathBuf>,
    expected: Vec<StoreFile>,
    kind: CleanupKind,
}

fn matches_file_metadata(
    root: &Path,
    relative: &Path,
    file: &StoreFile,
) -> Result<bool, ProfileError> {
    let mut path = root.to_owned();
    require_directory(&path)?;
    for part in relative.components() {
        path.push(part);
        if !exists(&path)? {
            return Ok(false);
        }
        if path != root.join(relative) {
            require_directory(&path)?;
        }
    }
    let meta = at(&path, fs::symlink_metadata(&path))?;
    Ok(meta.is_file() && !paths::is_link(&meta) && meta.len() == file.len)
}

fn matches_file(root: &Path, relative: &Path, file: &StoreFile) -> Result<bool, ProfileError> {
    if !matches_file_metadata(root, relative, file)? {
        return Ok(false);
    }
    let path = root.join(relative);
    Ok(at(&path, store::hash_file(&path))? == file.sha256)
}

/// Single-pass compaction for a runtime just superseded within the same deployment lock.
/// Skips redundant Store & hard-link SHA-256 re-hashing and `BepInEx/core` hashing while
/// preserving crash-safe marker ordering and user-data / rollback-manifest retention.
pub(crate) fn compact_superseded(
    root: &Path,
    snapshot: &Generation,
    store: &Store,
) -> Result<(), ProfileError> {
    snapshot.validate_layout(root)?;
    let mut files_to_remove: Vec<PathBuf> = Vec::new();

    for entry in &snapshot.profile.entries {
        if mutable::is_resource(entry) || !entry.has_plugin_unit() {
            continue;
        }
        let Some(manifest) = store.read_entry(&entry.mod_id, &entry.version) else {
            continue;
        };
        if entry
            .source
            .as_ref()
            .is_some_and(|source| &manifest.source != source)
        {
            continue;
        }
        let Some(payload) = store.resolve(&entry.mod_id, &entry.version) else {
            continue;
        };
        let store_base = if manifest.is_v2_layout() {
            payload.join("plugins")
        } else {
            payload
        };
        let (base, unit) = if entry.enabled {
            let Some(u) = snapshot.units.iter().find(|u| u.mod_id == entry.mod_id) else {
                continue;
            };
            (
                PathBuf::from("game/BepInEx/plugins").join(&u.target),
                u.clone(),
            )
        } else {
            let dir = root.join("disabled");
            if !exists(&dir)? {
                continue;
            }
            require_directory(&dir)?;
            let parked = PathBuf::from("disabled").join(runtime_data::key(entry));
            if !exists(&root.join(&parked))? {
                continue;
            }
            let Ok(u) = unit_from_manifest(store, &entry.mod_id, &entry.version) else {
                continue;
            };
            (parked, u)
        };
        for file in &unit.files {
            let rel = if unit.directory {
                base.join(&file.path)
            } else {
                base.clone()
            };
            if !matches_file_metadata(root, &rel, file)? {
                continue;
            }
            let live = root.join(&rel);
            let stored = if unit.directory {
                store_base.join(&file.path)
            } else {
                store_base.join(&unit.target)
            };
            let removable = links::same_file(&live, &stored).unwrap_or(false)
                || at(&live, store::hash_file(&live))? == file.sha256;
            if removable {
                files_to_remove.push(live);
            }
        }
    }

    let mut core_dirs = Vec::new();
    let game = root.join("game");
    let loader = game.join("BepInEx");
    let core = loader.join("core");
    if exists(&game)? {
        require_directory(&game)?;
        if exists(&loader)? {
            require_directory(&loader)?;
            if exists(&core)? {
                let (core_files, subdirs) = scan_cleanup_tree(&core)?;
                for rel in core_files {
                    files_to_remove.push(core.join(rel));
                }
                core_dirs = subdirs.into_iter().map(|dir| core.join(dir)).collect();
                core_dirs.push(core);
                core_dirs = deepest_first(core_dirs);
            }
        }
    }

    if files_to_remove.is_empty() && core_dirs.is_empty() {
        return Ok(());
    }
    let marker = root.join("compacted");
    if !compacted(root)? {
        at(
            &marker,
            crate::atomic::replace(&marker, snapshot.id().as_bytes()),
        )?;
    }
    for path in files_to_remove {
        at(&path, links::remove_file(&path))?;
    }
    #[cfg(windows)]
    restore_store_readonly(snapshot, store);
    for dir in core_dirs {
        remove_empty_dir(&dir)?;
    }
    Ok(())
}

fn scan_cleanup_tree(root: &Path) -> Result<(Vec<String>, Vec<String>), ProfileError> {
    require_directory(root)?;
    let mut files = Vec::new();
    let mut dirs = Vec::new();
    let mut pending = vec![(root.to_path_buf(), Vec::<String>::new())];
    while let Some((directory, segments)) = pending.pop() {
        for entry in at(&directory, fs::read_dir(&directory))? {
            let entry = at(&directory, entry)?;
            let path = entry.path();
            let meta = at(&path, fs::symlink_metadata(&path))?;
            if paths::is_link(&meta) {
                return Err(invalid(&path, "unexpected runtime link"));
            }
            let name = entry
                .file_name()
                .into_string()
                .map_err(|_| invalid(&path, "invalid runtime filename"))?;
            if !crate::install::is_safe_component(&name) {
                return Err(invalid(&path, "unsafe runtime filename"));
            }
            let mut child = segments.clone();
            child.push(name);
            let rel = child.join("/");
            if meta.is_dir() {
                if dirs.len() >= MAX_CLEANUP_ENTRIES {
                    return Err(invalid(&path, "too many directories in runtime cleanup"));
                }
                dirs.push(rel);
                pending.push((path, child));
            } else if meta.is_file() {
                if files.len() >= MAX_CLEANUP_ENTRIES {
                    return Err(invalid(&path, "too many files in runtime cleanup"));
                }
                files.push(rel);
            } else {
                return Err(invalid(&path, "unexpected runtime file type"));
            }
        }
    }
    files.sort();
    dirs.sort();
    Ok((files, dirs))
}

fn deepest_first(dirs: Vec<PathBuf>) -> Vec<PathBuf> {
    let mut dirs = dirs;
    dirs.sort_by(|a, b| {
        b.components()
            .count()
            .cmp(&a.components().count())
            .then_with(|| b.cmp(a))
    });
    dirs
}

fn removal_priority(rel: &str) -> u8 {
    match rel {
        "deployment.json" => 1,
        "generation.json" => 2,
        "unselected" => 3,
        _ => 0,
    }
}

fn remove_empty_dir(path: &Path) -> Result<(), ProfileError> {
    if !exists(path)? {
        return Ok(());
    }
    require_directory(path)?;
    match fs::remove_dir(path) {
        Ok(()) => Ok(()),
        Err(error)
            if matches!(
                error.kind(),
                io::ErrorKind::NotFound | io::ErrorKind::DirectoryNotEmpty
            ) =>
        {
            Ok(())
        }
        Err(error) => at(path, Err(error)),
    }
}

impl HistoryCleanup {
    pub(crate) fn preview(
        root: PathBuf,
        snapshot: Generation,
        store: &Store,
    ) -> Result<Option<Self>, ProfileError> {
        snapshot.validate_layout(&root)?;
        if snapshot.verify_store(store).is_err() {
            return Ok(None);
        }
        let mut bytes = 0u64;
        let mut files = vec![];
        let mut expected = vec![];
        for entry in &snapshot.profile.entries {
            if mutable::is_resource(entry) || !entry.has_plugin_unit() {
                continue;
            }
            let base = if entry.enabled {
                PathBuf::from("game/BepInEx/plugins")
            } else {
                let dir = root.join("disabled");
                if !exists(&dir)? {
                    continue;
                }
                require_directory(&dir)?;
                let parked = PathBuf::from("disabled").join(runtime_data::key(entry));
                if !exists(&root.join(&parked))? {
                    continue;
                }
                parked
            };
            let unit = if entry.enabled {
                snapshot
                    .units
                    .iter()
                    .find(|u| u.mod_id == entry.mod_id)
                    .ok_or(ProfileError::PlanChanged)?
                    .clone()
            } else {
                let Ok((unit, _)) = deployment_unit(store, &entry.mod_id, &entry.version) else {
                    continue;
                };
                unit
            };
            if entry.source.as_ref().is_some_and(|s| {
                !store
                    .read_entry(&entry.mod_id, &entry.version)
                    .is_some_and(|m| &m.source == s)
            }) {
                continue;
            }
            let target = if entry.enabled {
                base.join(&unit.target)
            } else {
                base
            };
            for file in unit.files {
                let path = if unit.directory {
                    target.join(&file.path)
                } else {
                    target.clone()
                };
                if matches_file(&root, &path, &file)? {
                    bytes = bytes.saturating_add(file.len);
                    files.push(path);
                    expected.push(file);
                }
            }
        }
        let mut core_dirs = Vec::new();
        let game = root.join("game");
        let loader = game.join("BepInEx");
        let core = loader.join("core");
        if exists(&game)? {
            require_directory(&game)?;
            if exists(&loader)? {
                require_directory(&loader)?;
                if exists(&core)? {
                    let (core_files, subdirs) = scan_cleanup_tree(&core)?;
                    let core_prefix = Path::new("game/BepInEx/core");
                    for rel in core_files {
                        let full = core.join(&rel);
                        let meta = at(&full, fs::symlink_metadata(&full))?;
                        let len = meta.len();
                        let sha256 = at(&full, store::hash_file(&full))?;
                        let rel_path = core_prefix.join(&rel);
                        bytes = bytes.saturating_add(len);
                        files.push(rel_path);
                        expected.push(StoreFile {
                            path: format!("game/BepInEx/core/{rel}"),
                            sha256,
                            len,
                        });
                    }
                    core_dirs = subdirs
                        .into_iter()
                        .map(|dir| core_prefix.join(dir))
                        .collect();
                    core_dirs.push(core_prefix.to_path_buf());
                    core_dirs = deepest_first(core_dirs);
                }
            }
        }
        let plan = Self {
            root,
            bytes,
            files,
            expected,
            kind: CleanupKind::Compact {
                snapshot,
                core_dirs,
            },
        };
        Ok((!plan.files.is_empty()).then_some(plan))
    }

    pub(crate) fn preview_removal(root: PathBuf) -> Result<Option<Self>, ProfileError> {
        let (mut raw_files, raw_dirs) = scan_cleanup_tree(&root)?;
        raw_files.sort_by(|a, b| {
            removal_priority(a)
                .cmp(&removal_priority(b))
                .then_with(|| a.cmp(b))
        });
        let mut bytes = 0u64;
        let mut files = Vec::with_capacity(raw_files.len());
        let mut expected = Vec::with_capacity(raw_files.len());
        for rel in raw_files {
            let full = root.join(&rel);
            let meta = at(&full, fs::symlink_metadata(&full))?;
            let len = meta.len();
            let sha256 = at(&full, store::hash_file(&full))?;
            bytes = bytes.saturating_add(len);
            files.push(PathBuf::from(&rel));
            expected.push(StoreFile {
                path: rel,
                sha256,
                len,
            });
        }
        let dirs = deepest_first(raw_dirs.into_iter().map(PathBuf::from).collect());
        Ok(Some(Self {
            root,
            bytes,
            files,
            expected,
            kind: CleanupKind::RemoveRuntime { dirs },
        }))
    }

    pub(crate) fn apply(&self, store: &Store) -> Result<(), ProfileError> {
        match &self.kind {
            CleanupKind::Compact {
                snapshot,
                core_dirs,
            } => {
                let current = runtime_image::snapshot(&self.root, false)?;
                if Self::preview(self.root.clone(), current, store)?.as_ref() != Some(self) {
                    return Err(ProfileError::PlanChanged);
                }
                let marker = self.root.join("compacted");
                if !compacted(&self.root)? {
                    at(
                        &marker,
                        crate::atomic::replace(&marker, snapshot.id().as_bytes()),
                    )?;
                }
                // If cleanup stops midway, the marker prevents selecting the partial tree.
                for (relative, expected) in self.files.iter().zip(&self.expected) {
                    if !matches_file_metadata(&self.root, relative, expected)? {
                        return Err(ProfileError::PlanChanged);
                    }
                    let path = self.root.join(relative);
                    at(&path, links::remove_file(&path))?;
                }
                #[cfg(windows)]
                restore_store_readonly(snapshot, store);
                for dir in core_dirs {
                    remove_empty_dir(&self.root.join(dir))?;
                }
                Ok(())
            }
            CleanupKind::RemoveRuntime { dirs } => {
                if Self::preview_removal(self.root.clone())?.as_ref() != Some(self) {
                    return Err(ProfileError::PlanChanged);
                }
                #[cfg(windows)]
                let snapshot = runtime_image::snapshot(&self.root, false).ok();
                let mut trailing = Vec::new();
                for (relative, expected) in self.files.iter().zip(&self.expected) {
                    if removal_priority(&expected.path) >= 2 {
                        trailing.push((relative, expected));
                        continue;
                    }
                    if !matches_file_metadata(&self.root, relative, expected)? {
                        return Err(ProfileError::PlanChanged);
                    }
                    let path = self.root.join(relative);
                    at(&path, links::remove_file(&path))?;
                }
                for dir in dirs {
                    let path = self.root.join(dir);
                    require_directory(&path)?;
                    at(&path, fs::remove_dir(&path))?;
                }
                for (relative, expected) in trailing {
                    if !matches_file_metadata(&self.root, relative, expected)? {
                        return Err(ProfileError::PlanChanged);
                    }
                    let path = self.root.join(relative);
                    at(&path, links::remove_file(&path))?;
                }
                #[cfg(windows)]
                if let Some(snapshot) = snapshot {
                    restore_store_readonly(&snapshot, store);
                }
                require_directory(&self.root)?;
                at(&self.root, fs::remove_dir(&self.root))?;
                if let Some(parent) = self.root.parent() {
                    sync_directory(parent);
                }
                Ok(())
            }
        }
    }
}

#[cfg(windows)]
fn restore_store_readonly(snapshot: &Generation, store: &Store) {
    for entry in &snapshot.profile.entries {
        if mutable::is_resource(entry) || !entry.has_plugin_unit() {
            continue;
        }
        let Some(manifest) = store.read_entry(&entry.mod_id, &entry.version) else {
            continue;
        };
        let Some(payload) = store.resolve(&entry.mod_id, &entry.version) else {
            continue;
        };
        for file in &manifest.files {
            let path = payload.join(&file.path);
            if !links::is_writable_text(&path) {
                let _ = links::set_readonly(&path);
            }
        }
    }
}

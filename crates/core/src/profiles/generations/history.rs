//! Preserve Store-backed rollback when compacting historical runtimes.
use super::*;
use runtime_data::exists;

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
        self.validate_layout(store.root())?;
        for (entry, unit) in self
            .profile
            .entries
            .iter()
            .filter(|e| e.enabled)
            .zip(&self.units)
        {
            if entry.source.as_ref().is_some_and(|source| {
                !store
                    .read_entry(&entry.mod_id, &entry.version)
                    .is_some_and(|manifest| &manifest.source == source)
            }) || deployment_unit(store, &entry.mod_id, &entry.version)?.0 != *unit
            {
                return Err(invalid(store.root(), "snapshot and Store differ"));
            }
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HistoryCleanup {
    pub root: PathBuf,
    pub bytes: u64,
    pub files: Vec<PathBuf>,
    snapshot: Generation,
    expected: Vec<StoreFile>,
}

fn matches_file(root: &Path, relative: &Path, file: &StoreFile) -> Result<bool, ProfileError> {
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
    Ok(meta.is_file()
        && !paths::is_link(&meta)
        && meta.len() == file.len
        && at(&path, store::hash_file(&path))? == file.sha256)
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
        let mut plan = Self {
            root,
            snapshot,
            bytes: 0,
            files: vec![],
            expected: vec![],
        };
        for entry in &plan.snapshot.profile.entries {
            if mutable::is_resource(entry) {
                continue;
            }
            let base = if entry.enabled {
                PathBuf::from("game/BepInEx/plugins")
            } else {
                let dir = plan.root.join("disabled");
                if !exists(&dir)? {
                    continue;
                }
                require_directory(&dir)?;
                let parked = PathBuf::from("disabled").join(runtime_data::key(entry));
                if !exists(&plan.root.join(&parked))? {
                    continue;
                }
                parked
            };
            let unit = if entry.enabled {
                plan.snapshot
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
                if matches_file(&plan.root, &path, &file)? {
                    plan.bytes = plan.bytes.saturating_add(file.len);
                    plan.files.push(path);
                    plan.expected.push(file);
                }
            }
        }
        Ok((!plan.files.is_empty()).then_some(plan))
    }

    pub(crate) fn apply(&self, store: &Store) -> Result<(), ProfileError> {
        let current = runtime_image::snapshot(&self.root, false)?;
        if Self::preview(self.root.clone(), current, store)?.as_ref() != Some(self) {
            return Err(ProfileError::PlanChanged);
        }
        let marker = self.root.join("compacted");
        if !compacted(&self.root)? {
            at(
                &marker,
                crate::atomic::replace(&marker, self.snapshot.id().as_bytes()),
            )?;
        }
        // If cleanup stops midway, the marker prevents selecting the partial tree.
        for (relative, expected) in self.files.iter().zip(&self.expected) {
            if !matches_file(&self.root, relative, expected)? {
                return Err(ProfileError::PlanChanged);
            }
            let path = self.root.join(relative);
            at(&path, fs::remove_file(&path))?;
        }
        Ok(())
    }
}

//! Explicit resource directories shared by generations of one profile.
use super::*;

pub(super) fn is_resource(entry: &crate::profiles::ProfileEntry) -> bool {
    entry.source.as_deref() == Some("legacy:preserved-directory")
}

fn resource_path(root: &Path, profile: &Profile, target: &str) -> Result<PathBuf, ProfileError> {
    require_identity(profile)?;
    if !is_valid_name(target) || !crate::install::is_safe_component(target) {
        return Err(invalid(root, "invalid mutable resource target"));
    }
    Ok(root
        .join("mutable")
        .join(
            profile
                .id
                .as_deref()
                .ok_or_else(|| invalid(root, "missing profile ID"))?,
        )
        .join(target))
}

pub(super) fn resource_inventory(
    path: &Path,
) -> Result<BTreeMap<PathBuf, OriginalEntry>, ProfileError> {
    require_directory(path)?;
    let inventory = collect_original(path)?;
    for (relative, entry) in &inventory {
        if matches!(entry, OriginalEntry::Link(_))
            || relative
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("dll"))
        {
            return Err(invalid(
                &path.join(relative),
                "mutable resources must not contain links or plugin DLLs",
            ));
        }
    }
    Ok(inventory)
}

fn plain_parents(root: &Path, path: &Path) -> Result<(), ProfileError> {
    let relative = path
        .strip_prefix(root)
        .map_err(|_| invalid(path, "mutable resource escaped deployment root"))?;
    let mut cursor = root.to_path_buf();
    require_directory(&cursor)?;
    for part in relative.components() {
        cursor.push(part);
        require_directory(&cursor)?;
    }
    Ok(())
}

pub(super) fn verify_resource(
    root: &Path,
    profile: &Profile,
    unit: &Unit,
    target: &Path,
) -> Result<(), ProfileError> {
    if !unit.directory || unit.target != unit.mod_id {
        return Err(invalid(target, "invalid mutable resource layout"));
    }
    if !unit.mutable_link {
        resource_inventory(target)?;
        return Ok(());
    }
    let deployment = root
        .parent()
        .and_then(Path::parent)
        .ok_or_else(|| invalid(root, "invalid generation root"))?;
    let shared = resource_path(deployment, profile, &unit.target)?;
    plain_parents(deployment, &shared)?;
    let metadata = at(target, fs::symlink_metadata(target))?;
    if !paths::is_link(&metadata)
        || at(target, target.canonicalize())? != at(&shared, shared.canonicalize())?
    {
        return Err(invalid(target, "mutable resource link changed"));
    }
    resource_inventory(&shared)?;
    Ok(())
}

impl GenerationStore {
    pub(super) fn ensure_mutable_saved(&self, id: &str) -> Result<(), ProfileError> {
        let generation = self.read_generation(id)?;
        self.ensure_closed()?;
        for unit in &generation.units {
            if !generation
                .profile
                .entries
                .iter()
                .any(|entry| entry.mod_id == unit.mod_id && is_resource(entry))
            {
                continue;
            }
            let plugins = self.generation_path(id)?.join(PLUGINS);
            let old = plugins.join(&unit.target);
            verify_resource(&plugins, &generation.profile, unit, &old)?;
            if !unit.mutable_link {
                self.seed_resource(&generation.profile, &unit.target, &old, true)?;
            }
        }
        Ok(())
    }

    fn seed_resource(
        &self,
        profile: &Profile,
        target: &str,
        source: &Path,
        compare: bool,
    ) -> Result<PathBuf, ProfileError> {
        let shared = resource_path(&self.root(), profile, target)?;
        let parent = shared
            .parent()
            .ok_or_else(|| invalid(&shared, "missing mutable parent"))?;
        let base = self.root().join("mutable");
        for dir in [&base, &parent.to_path_buf()] {
            match fs::create_dir(dir) {
                Ok(()) => (),
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => (),
                Err(error) => return at(dir, Err(error)),
            }
            require_directory(dir)?;
        }
        match fs::symlink_metadata(&shared) {
            Ok(_) => {
                let actual = resource_inventory(&shared)?;
                if compare && actual != resource_inventory(source)? {
                    return Err(invalid(
                        &shared,
                        "existing mutable copy differs from active legacy resource; both retained",
                    ));
                }
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                let original = resource_inventory(source)?;
                let staging = parent.join(new_id("resource"));
                links::copy_tree(source, &staging)?;
                if resource_inventory(&staging)? != original
                    || resource_inventory(source)? != original
                {
                    return Err(invalid(
                        &staging,
                        "resource changed during copy; copy retained",
                    ));
                }
                at(&shared, fs::rename(&staging, &shared))?;
                sync_directory(parent);
            }
            Err(error) => return at(&shared, Err(error)),
        }
        Ok(shared)
    }

    pub(super) fn link_mutable(
        &self,
        profile: &Profile,
        unit: &mut Unit,
        source: &Path,
        target: &Path,
    ) -> Result<(), ProfileError> {
        let shared = self.seed_resource(profile, &unit.target, source, false)?;
        #[cfg(unix)]
        at(target, std::os::unix::fs::symlink(&shared, target))?;
        #[cfg(windows)]
        at(target, junction::create(target, &shared))?;
        #[cfg(not(any(unix, windows)))]
        return Err(invalid(
            target,
            "mutable resource linking is not validated on this platform",
        ));
        #[cfg(any(unix, windows))]
        {
            unit.mutable_link = true;
            Ok(())
        }
    }
}

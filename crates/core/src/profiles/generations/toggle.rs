//! The published deployment manifest is the commit point for same-runtime toggles.
use super::*;
use runtime_data::{directory, exists, key};

#[derive(Serialize, Deserialize, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Toggle {
    installation: String,
    runtime: String,
    before: Generation,
    after: Generation,
}

pub(crate) fn doorstop_lock(game: &Path) -> Result<FileLockGuard, ProfileError> {
    let path = game.join(".cuprum-doorstop.lock");
    at(&path, lock_file(&path))
}

pub(crate) fn pending(app: &Path) -> bool {
    exists(&receipt(app)).unwrap_or(true)
}

fn receipt(app: &Path) -> PathBuf {
    app.join("Toggle-v2.json")
}

pub(crate) fn read(app: &Path) -> Result<Toggle, ProfileError> {
    read_json(&receipt(app))
}

fn seed(
    root: &Path,
    entry: &crate::profiles::ProfileEntry,
    unit: &Unit,
    source: &Path,
    parked: &Path,
) -> Result<(), ProfileError> {
    let temp = root.join(new_id("seed"));
    if unit.directory {
        links::materialize_tree(source, &temp)?;
    } else {
        links::materialize_file(source, &temp)?;
    }
    let result = (|| {
        if unit.directory {
            runtime_data::restore_parked(root, &key(entry), &temp)?;
        }
        runtime_data::verify(&temp, unit)?;
        require_absent(parked)?;
        at(parked, fs::rename(&temp, parked))
    })();
    if result.is_err() {
        if unit.directory {
            let _ = links::remove_dir_all(&temp);
        } else {
            let _ = links::remove_file(&temp);
        }
    }
    result
}

impl Toggle {
    pub(crate) fn prepare(
        installation: String,
        runtime: String,
        root: &Path,
        before: Generation,
        profile: &Profile,
        store: &Store,
    ) -> Result<Self, ProfileError> {
        let mut after = before.clone();
        after.id = new_id("generation");
        after.profile = Box::new(profile.clone());
        after.profile.active = false;
        after.units.clear();
        let disabled = root.join("disabled");
        directory(&disabled)?;
        let plugins = root.join("game/BepInEx/plugins");
        let enabled: BTreeSet<_> = profile
            .entries
            .iter()
            .filter(|e| e.enabled)
            .map(|e| &e.mod_id)
            .collect();
        // Reject drift before writing the journal. Unchanged units need structural
        // checks (including unexpected executables), but no second content digest.
        verify_plugins_parallel(
            &plugins,
            &before.units,
            &before.profile,
            &before.dev_targets,
            true,
            &|path, unit| {
                if !enabled.contains(&unit.mod_id) {
                    return runtime_data::verify(path, unit);
                }
                if unit.directory {
                    return runtime_data::check_structure(path, unit);
                }
                let meta = at(path, path.symlink_metadata())?;
                if paths::is_link(&meta) || !meta.is_file() || meta.len() != unit.files[0].len {
                    return Err(invalid(path, "deployment has changed"));
                }
                Ok(())
            },
        )?;
        let taken = before.check_unmanaged(&plugins)?;
        let previous: BTreeMap<_, _> = before
            .units
            .iter()
            .map(|unit| (&unit.mod_id, unit))
            .collect();
        for entry in after
            .profile
            .entries
            .iter()
            .filter(|e| e.enabled && e.has_plugin_unit())
        {
            let manifest = store
                .read_entry(&entry.mod_id, &entry.version)
                .ok_or(ProfileError::PlanChanged)?;
            if entry
                .source
                .as_ref()
                .is_some_and(|src| src != &manifest.source)
            {
                return Err(ProfileError::PlanChanged);
            }
            if let Some(&old) = previous.get(&entry.mod_id) {
                let payload = store
                    .resolve(&entry.mod_id, &entry.version)
                    .ok_or(ProfileError::PlanChanged)?;
                if !paths::is_inside(&payload, store.root()) {
                    return Err(invalid(
                        &payload,
                        "Store payload has escaped the content library",
                    ));
                }
                let layout = crate::profiles::deployment::manifest_deployment(&manifest);
                let (expected_target, directory) = match layout {
                    Deployment::File(name) => (name, false),
                    Deployment::Directory => (
                        crate::profiles::deployment::manifest_directory_name(
                            &entry.mod_id,
                            &manifest,
                        )
                        .to_owned(),
                        true,
                    ),
                };
                if directory != old.directory
                    || expected_target != old.target
                    || manifest.files != old.files
                    || manifest.directories != old.directories
                {
                    return Err(ProfileError::PlanChanged);
                }
                after.units.push(old.clone());
                continue;
            }
            let (unit, source) = deployment_unit(store, &entry.mod_id, &entry.version)?;
            if before.is_dev_target(&unit.target) {
                after.units.push(unit);
                continue;
            }
            if taken.contains(&unit.target.to_lowercase()) {
                return Err(ProfileError::OccupiedTarget(plugins.join(&unit.target)));
            }
            let parked = disabled.join(key(entry));
            if !exists(&parked)? {
                seed(root, entry, &unit, &source, &parked)?;
            } else {
                runtime_data::verify(&parked, &unit)?;
            }
            require_absent(&plugins.join(&unit.target))?;
            after.units.push(unit);
        }
        let value = Self {
            installation,
            runtime,
            before,
            after,
        };
        value.check(root)?;
        for (unit, enabling, id) in value.changes() {
            if !enabling {
                if !value.before.is_dev_target(&unit.target) {
                    require_absent(&disabled.join(id))?;
                }
                if unit_from_manifest(store, &unit.mod_id, &unit.version)? != *unit {
                    return Err(ProfileError::PlanChanged);
                }
            }
        }
        Ok(value)
    }

    fn check(&self, root: &Path) -> Result<(), ProfileError> {
        self.before.validate_layout(root)?;
        self.after.validate_layout(root)?;
        let mut expected = (*self.before.profile).clone();
        expected.name.clone_from(&self.after.profile.name);
        for (old, new) in expected.entries.iter_mut().zip(&self.after.profile.entries) {
            if old.enabled != new.enabled
                && (mutable::is_resource(old)
                    || old.source.as_deref() == Some("cuprum:bridge")
                    || old.source.as_deref() == Some("legacy:file")
                        && !old.mod_id.to_ascii_lowercase().ends_with(".dll"))
            {
                return Err(ProfileError::PlanChanged);
            }
            old.enabled = new.enabled;
        }
        if expected.accepted_mismatches != self.after.profile.accepted_mismatches {
            let mut before = (*self.before.profile).clone();
            before.name.clone_from(&expected.name);
            let plan = crate::transactions::TransactionPlan::for_toggle(&before, &expected)
                .map_err(|_| ProfileError::PlanChanged)?;
            expected.accepted_mismatches = plan.after.accepted_mismatches;
        }
        if expected != *self.after.profile
            || self.before.id == self.after.id
            || !valid_id(&self.installation, "installation")
            || !valid_id(&self.runtime, "runtime")
            || root.file_name() != Some(std::ffi::OsStr::new(&self.runtime))
            || root.parent().and_then(Path::file_name)
                != Some(std::ffi::OsStr::new(&self.installation))
        {
            return Err(ProfileError::PlanChanged);
        }
        Ok(())
    }

    fn changes(&self) -> impl Iterator<Item = (&Unit, bool, String)> {
        self.before
            .profile
            .entries
            .iter()
            .zip(&self.after.profile.entries)
            .filter(|(a, b)| a.enabled != b.enabled)
            .filter_map(|(a, b)| {
                let units = if b.enabled {
                    &self.after.units
                } else {
                    &self.before.units
                };
                units
                    .iter()
                    .find(|u| u.mod_id == a.mod_id)
                    .map(|u| (u, b.enabled, key(a)))
            })
    }

    fn reconcile(
        &self,
        root: &Path,
        forward: bool,
        verify_content: bool,
    ) -> Result<(), ProfileError> {
        let plugins = root.join("game/BepInEx/plugins");
        let disabled = root.join("disabled");
        require_directory(&plugins)?;
        require_directory(&disabled)?;
        for (unit, enabling, id) in self.changes() {
            if self.before.is_dev_target(&unit.target) {
                continue;
            }
            let live = plugins.join(&unit.target);
            let parked = disabled.join(id);
            let (src, dst) = if forward == enabling {
                (&parked, &live)
            } else {
                (&live, &parked)
            };
            match (exists(src)?, exists(dst)?) {
                (true, false) => {
                    if verify_content {
                        runtime_data::verify(src, unit)?;
                    } else {
                        runtime_data::verify_lightweight(src, unit)?;
                    }
                    require_absent(dst)?;
                    at(dst, fs::rename(src, dst))?;
                }
                (false, true) => {
                    if verify_content {
                        runtime_data::verify(dst, unit)?;
                    } else {
                        runtime_data::verify_lightweight(dst, unit)?;
                    }
                }
                _ => return Err(invalid(&live, "ambiguous plugin location during toggle")),
            }
        }
        sync_directory(&disabled);
        sync_directory(&plugins);
        Ok(())
    }

    pub(crate) fn start(&self, app: &Path, root: &Path) -> Result<(), ProfileError> {
        let path = receipt(app);
        require_absent(&path)?;
        if runtime_image::snapshot(root, false)? != self.before {
            return Err(ProfileError::PlanChanged);
        }
        let bytes = at(&path, serde_json::to_vec(self).map_err(io::Error::other))?;
        at(&path, crate::atomic::replace(&path, &bytes))
    }

    pub(crate) fn apply(&self, root: &Path) -> Result<(), ProfileError> {
        self.reconcile(root, true, false)?;
        let plugins = root.join("game/BepInEx/plugins");
        verify_plugins_parallel(
            &plugins,
            &self.after.units,
            &self.after.profile,
            &self.after.dev_targets,
            true,
            &|_, _| Ok(()),
        )?;
        Ok(())
    }

    pub(crate) fn commit(&self, app: &Path, root: &Path) -> Result<(), ProfileError> {
        if runtime_image::snapshot(root, false)? != self.before || read(app)? != *self {
            return Err(ProfileError::PlanChanged);
        }
        self.after.write_manifest(&root.join("deployment.json"))?;
        clear(app)
    }

    pub(crate) fn recover(
        &self,
        app: &Path,
        root: &Path,
        store: &Store,
    ) -> Result<(), ProfileError> {
        self.check(root)?;
        let selected = runtime_image::snapshot(root, false)?;
        let forward = if selected == self.before {
            false
        } else if selected == self.after {
            true
        } else {
            return Err(ProfileError::PlanChanged);
        };
        self.before.verify_store(store)?;
        self.after.verify_store(store)?;
        self.reconcile(root, forward, true)?;
        runtime_image::snapshot(root, true)?;
        clear(app)
    }
}

fn clear(app: &Path) -> Result<(), ProfileError> {
    let path = receipt(app);
    at(&path, fs::remove_file(&path))?;
    sync_directory(app);
    Ok(())
}

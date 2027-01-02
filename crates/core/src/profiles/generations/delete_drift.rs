//! Verify a v2 deletion while allowing only known file content to differ in selected units.
use super::*;
use crate::profiles::ProfileEntry;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct FileDrift {
    pub(crate) path: PathBuf,
    len: u64,
    sha256: String,
}

impl Generation {
    pub(crate) fn verify_delete(
        &self,
        plugins: &Path,
        selected: &[(&ProfileEntry, &Path)],
        store: &Store,
    ) -> Result<Vec<FileDrift>, ProfileError> {
        self.validate_layout(plugins)?;
        let mut drift = Vec::new();
        let mut expected = std::collections::BTreeMap::new();
        for &(entry, target) in selected {
            if !entry.enabled {
                continue;
            }
            let (unit, _) = deployment_unit(store, &entry.mod_id, &entry.version)?;
            if !paths::same_target(&plugins.join(&unit.target), target)
                || expected
                    .insert((&entry.mod_id, &entry.version), unit)
                    .is_some()
            {
                return Err(ProfileError::PlanChanged);
            }
        }
        verify_plugins_with(
            plugins,
            &self.units,
            &self.profile,
            &self.dev_targets,
            |path, unit| {
                let Some(expected_unit) = expected.get(&(&unit.mod_id, &unit.version)) else {
                    return runtime_data::verify(path, unit);
                };
                if unit != expected_unit {
                    return Err(invalid(path, "deployment unit differs from Store manifest"));
                }
                drift.extend(verify_unit_drift(path, unit)?);
                Ok(())
            },
        )?;
        if !drift.is_empty() {
            for retained in self
                .units
                .iter()
                .filter(|unit| !expected.contains_key(&(&unit.mod_id, &unit.version)))
            {
                let (expected, _) = deployment_unit(store, &retained.mod_id, &retained.version)?;
                let path = plugins.join(&expected.target);
                if retained != &expected {
                    return Err(invalid(
                        &path,
                        "retained deployment differs from Store manifest",
                    ));
                }
            }
        }
        Ok(drift)
    }
}

fn verify_unit_drift(target: &Path, unit: &Unit) -> Result<Vec<FileDrift>, ProfileError> {
    if unit.directory {
        runtime_data::check_structure(target, unit)?;
    } else if !matches!(unit.files.as_slice(), [file] if file.path == unit.target) {
        return Err(invalid(target, "invalid file deployment manifest"));
    }

    let mut drift = Vec::new();
    for file in &unit.files {
        let mut relative = PathBuf::from(&unit.target);
        let path = if unit.directory {
            relative.push(&file.path);
            target.join(&file.path)
        } else {
            target.to_owned()
        };
        let metadata = at(&path, fs::symlink_metadata(&path))?;
        if paths::is_link(&metadata) || !metadata.is_file() {
            return Err(invalid(&path, "expected an ordinary deployment file"));
        }
        let len = metadata.len();
        let sha256 = at(&path, store::hash_file(&path))?;
        if len != file.len || sha256 != file.sha256 {
            drift.push(FileDrift {
                path: relative,
                len,
                sha256,
            });
        }
    }
    drift.sort_unstable_by(|left, right| left.path.cmp(&right.path));
    Ok(drift)
}

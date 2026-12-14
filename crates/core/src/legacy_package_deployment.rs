//! Compatibility deployment for callers using the original per-target backend.

use std::{io, path::Path};

use crate::links::LinkIndex;
use crate::packages::{PackageError, PackagePlan, PackageReport, import_package};
use crate::profiles::{
    ApplyOp, Profile, ProfileEntry, ProfileError, ProfileStore, apply_plan,
    check_deployment_targets, deployment_target, plan_apply,
};
use crate::store::Store;

const DEFAULT_PROFILE: &str = "Default";

pub struct PackageContext<'a> {
    pub store: &'a Store,
    pub links: &'a mut LinkIndex,
    pub profiles: &'a ProfileStore,
    pub game_root: &'a Path,
    pub plugins_root: &'a Path,
    pub backup_root: &'a Path,
}

pub fn apply(
    plan: &PackagePlan,
    context: PackageContext<'_>,
) -> Result<PackageReport, PackageError> {
    let profile = active_or_default(context.profiles, context.links)?;
    apply_to_profile(plan, context, profile, Some(&plan.source))
}

fn apply_to_profile(
    plan: &PackagePlan,
    context: PackageContext<'_>,
    mut profile: Profile,
    profile_source: Option<&str>,
) -> Result<PackageReport, PackageError> {
    let stored = import_package(plan, context.store)?;
    profile.active = true;
    let previous_entry = profile
        .entries
        .iter()
        .find(|entry| entry.mod_id == plan.mod_id || plan.replacement.as_ref() == Some(*entry))
        .cloned();
    let thunderstore_update = plan.source.starts_with(crate::thunderstore::SOURCE_PREFIX)
        && plan.managed_previous.is_some();
    profile
        .entries
        .retain(|entry| entry.mod_id != plan.mod_id && plan.replacement.as_ref() != Some(entry));
    profile.entries.push(ProfileEntry {
        mod_id: plan.mod_id.clone(),
        version: plan.version.clone(),
        enabled: !thunderstore_update || previous_entry.as_ref().is_none_or(|entry| entry.enabled),
        automatic: thunderstore_update
            && previous_entry.as_ref().is_some_and(|entry| entry.automatic),
        source: profile_source.map(str::to_owned),
        dependencies: plan.dependencies.clone(),
        link: None,
        ..ProfileEntry::default()
    });
    let mut ops = plan_apply(
        &profile,
        context.links,
        context.store,
        context.game_root,
        context.plugins_root,
    )?;
    check_scope(plan, &context, &ops)?;
    let deploying = ops.iter().any(|op| matches!(op, ApplyOp::Deploy { .. }));
    let previous = plan.previous.as_deref().filter(|_| deploying);
    check_deployment_targets(context.links, &ops, previous)?;
    context
        .links
        .save_if_changed()
        .map_err(|source| PackageError::Io {
            path: context.links.path().to_path_buf(),
            source,
        })?;
    let backup = previous
        .map(|path| backup::save(path, context.backup_root))
        .transpose()?
        .flatten();
    ops.sort_by_key(|op| matches!(op, ApplyOp::Remove { .. }));
    let applied =
        apply_plan(context.links, context.store, context.game_root, &ops).map_err(|error| {
            if let (Some(previous), Some(backup)) = (previous, &backup) {
                let deployed = context.links.get(&plan.target).is_some_and(|entry| {
                    entry.mod_id == plan.mod_id && entry.version == plan.version
                });
                let recovery = (!deployed).then(|| backup::restore(previous, backup));
                after_backup(error.into(), backup, recovery)
            } else {
                error.into()
            }
        })?;
    context
        .profiles
        .save_deployed(&profile)
        .map_err(|error| match &backup {
            Some(backup) => after_backup(error.into(), backup, None),
            None => error.into(),
        })?;
    let profile_name = profile.name.clone();
    Ok(PackageReport {
        stored,
        files: plan.files.len(),
        backup,
        profile: profile_name,
        applied,
    })
}

fn check_scope(
    plan: &PackagePlan,
    context: &PackageContext<'_>,
    ops: &[ApplyOp],
) -> Result<(), PackageError> {
    let manifest = context
        .store
        .read_entry(&plan.mod_id, &plan.version)
        .ok_or_else(|| PackageError::MissingPayload(plan.target.clone()))?;
    if deployment_target(&manifest.files, &plan.mod_id, context.plugins_root) != plan.target
        || context.links.get(&plan.target).is_some_and(|entry| {
            entry.mod_id != plan.mod_id
                && !plan
                    .replacement
                    .as_ref()
                    .is_some_and(|old| old.mod_id == entry.mod_id && old.version == entry.version)
        })
    {
        return Err(ProfileError::PlanChanged.into());
    }
    for op in ops {
        let allowed = match op {
            ApplyOp::Deploy {
                target,
                mod_id,
                version,
            } => target == &plan.target && mod_id == &plan.mod_id && version == &plan.version,
            ApplyOp::Remove { target } => {
                plan.managed_previous
                    .as_ref()
                    .is_some_and(|previous| crate::paths::same_target(previous, target))
                    && context
                        .links
                        .get(target)
                        .is_some_and(|entry| entry.mod_id == plan.mod_id)
            }
        };
        if !allowed {
            return Err(ProfileError::AdditionalTarget(op.target().to_path_buf()).into());
        }
    }
    if let Some(previous) = &plan.previous {
        if previous.parent() != Some(context.plugins_root) || context.links.get(previous).is_some()
        {
            return Err(ProfileError::PlanChanged.into());
        }
        context.links.check_target(context.game_root, previous)?;
    }
    if let Some(previous) = &plan.managed_previous {
        context.links.check_target(context.game_root, previous)?;
        if context.links.get(previous).is_none() {
            match previous.symlink_metadata() {
                Ok(_) => return Err(ProfileError::PlanChanged.into()),
                Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                Err(source) => {
                    return Err(PackageError::Io {
                        path: previous.clone(),
                        source,
                    });
                }
            }
        }
    }
    Ok(())
}

fn after_backup(
    error: PackageError,
    backup: &Path,
    recovery: Option<Result<(), PackageError>>,
) -> PackageError {
    PackageError::AfterBackup {
        backup: backup.to_path_buf(),
        source: Box::new(error),
        recovery: recovery.map(|result| result.map_err(Box::new)),
    }
}

mod backup {
    use std::fs;
    use std::io;
    use std::path::{Path, PathBuf};

    use chrono::Utc;

    use super::{PackageError, after_backup};
    use crate::links::{copy_file, copy_tree};
    use crate::paths::is_link;

    pub(super) fn save(source: &Path, root: &Path) -> Result<Option<PathBuf>, PackageError> {
        let metadata = match fs::symlink_metadata(source) {
            Ok(metadata) => metadata,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(io_error(source, error)),
        };
        check_plain(source, &metadata)?;
        let name = source
            .file_name()
            .ok_or_else(|| PackageError::InvalidRelative(source.to_path_buf()))?;
        fs::create_dir_all(root).map_err(|error| io_error(root, error))?;
        let stamp = Utc::now().format("Package-%Y%m%d-%H%M%S");
        let backup = (0..)
            .find_map(|suffix| {
                let path = if suffix == 0 {
                    root.join(stamp.to_string())
                } else {
                    root.join(format!("{stamp}-{suffix}"))
                };
                match fs::create_dir(&path) {
                    Ok(()) => Some(Ok(path)),
                    Err(error) if error.kind() == io::ErrorKind::AlreadyExists => None,
                    Err(error) => Some(Err(io_error(&path, error))),
                }
            })
            .transpose()?
            .ok_or_else(|| io_error(root, io::Error::other("could not reserve a backup")))?;
        let target = backup.join(name);
        if let Err(error) = move_path(source, &target, &metadata) {
            if fs::remove_dir(&backup).is_ok() {
                return Err(error);
            }
            return Err(after_backup(error, &backup, None));
        }
        Ok(Some(backup))
    }

    pub(super) fn restore(target: &Path, backup: &Path) -> Result<(), PackageError> {
        let name = target
            .file_name()
            .ok_or_else(|| PackageError::InvalidRelative(target.to_path_buf()))?;
        let saved = backup.join(name);
        let metadata = fs::symlink_metadata(&saved).map_err(|error| io_error(&saved, error))?;
        check_plain(&saved, &metadata)?;
        match fs::symlink_metadata(target) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                move_path(&saved, target, &metadata)
            }
            Err(error) => Err(io_error(target, error)),
            Ok(_) => Err(io_error(
                target,
                io::Error::new(io::ErrorKind::AlreadyExists, "restore target is occupied"),
            )),
        }
    }

    fn check_plain(path: &Path, metadata: &fs::Metadata) -> Result<(), PackageError> {
        if !is_link(metadata) && (metadata.is_file() || metadata.is_dir()) {
            return Ok(());
        }
        Err(io_error(
            path,
            io::Error::new(
                io::ErrorKind::InvalidInput,
                "expected a regular file or directory",
            ),
        ))
    }

    fn move_path(
        source: &Path,
        target: &Path,
        metadata: &fs::Metadata,
    ) -> Result<(), PackageError> {
        match fs::rename(source, target) {
            Ok(()) => return Ok(()),
            Err(error) if error.kind() == io::ErrorKind::CrossesDevices => {}
            Err(error) => return Err(io_error(source, error)),
        }
        if metadata.is_dir() {
            copy_tree(source, target)?;
            fs::remove_dir_all(source).map_err(|error| io_error(source, error))
        } else {
            copy_file(source, target)?;
            fs::remove_file(source).map_err(|error| io_error(source, error))
        }
    }

    fn io_error(path: &Path, source: io::Error) -> PackageError {
        PackageError::Io {
            path: path.to_path_buf(),
            source,
        }
    }
}

pub(crate) fn active_or_default(
    profiles: &ProfileStore,
    links: &LinkIndex,
) -> Result<Profile, PackageError> {
    if let Some(name) = profiles.active() {
        return profiles
            .load(&name)
            .ok_or(PackageError::ProfileMissing(name));
    }
    if let Some(profile) = profiles.load(DEFAULT_PROFILE) {
        return Ok(profile);
    }
    let mut profile = Profile::new(DEFAULT_PROFILE);
    for (_, entry) in links.entries() {
        profile.entries.push(ProfileEntry {
            mod_id: entry.mod_id.clone(),
            version: entry.version.clone(),
            enabled: true,
            source: None,
            link: Some(entry.kind),
            ..ProfileEntry::default()
        });
    }
    Ok(profile)
}

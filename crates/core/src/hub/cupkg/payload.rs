//! Local bytes enter an isolated Store. Publication never selects a profile.
use super::{HubError, Locked, ProfileError, Result, Store, archive, verified};
use crate::profiles::cupkg::PackageKind;
use std::{fs, io::Write, path::Path};

pub(super) fn stage_embedded(
    scratch: &Path,
    temporary: &Store,
    lock: &Locked,
    files: Option<Vec<(String, Vec<u8>)>>,
) -> Result<Option<String>> {
    if lock.embedded != files.is_some() {
        return Err(HubError::Plan("Mismatched embedded file set".into()));
    }
    let Some(files) = files else { return Ok(None) };
    archive::validate_files(&files).map_err(HubError::Io)?;
    let local = Locked::local_package(
        &lock.version,
        lock.directories.clone(),
        &files,
        lock.no_plugin_unit,
        lock.layout_version,
        lock.plugin_directory.clone(),
    )
    .map_err(HubError::Plan)?;
    let id = stage_into_store(scratch, temporary, &local, files)?;
    if local.kind != lock.kind || local.sha256 != lock.sha256 {
        return Err(HubError::Plan(format!(
            "{}: embedded payload mismatch",
            lock.kind.name()
        )));
    }
    Ok(Some(id))
}

pub(in crate::hub) fn stage_local(
    scratch: &Path,
    temporary: &Store,
    version: &str,
    directories: Vec<String>,
    files: Vec<(String, Vec<u8>)>,
) -> Result<(String, Locked)> {
    archive::validate_files(&files).map_err(HubError::Io)?;
    let locked = Locked::local_localization(version, directories, &files).map_err(HubError::Plan)?;
    let id = stage_into_store(scratch, temporary, &locked, files)?;
    Ok((id, locked))
}

fn stage_into_store(
    scratch: &Path,
    temporary: &Store,
    locked: &Locked,
    files: Vec<(String, Vec<u8>)>,
) -> Result<String> {
    let id = format!("local.{}", &locked.sha256[..32]);
    let root = scratch.join(&id);
    fs::create_dir(&root).map_err(HubError::Io)?;
    for dir in &locked.directories {
        fs::create_dir_all(root.join(dir)).map_err(HubError::Io)?;
    }
    for (name, bytes) in files {
        let path = root.join(name);
        let parent = path.parent().ok_or(ProfileError::PlanChanged)?;
        fs::create_dir_all(parent).map_err(HubError::Io)?;
        let mut file = fs::File::create_new(&path).map_err(HubError::Io)?;
        file.write_all(&bytes).map_err(HubError::Io)?;
    }
    temporary
        .import_dir_with_layout(
            &root,
            &id,
            &locked.version,
            &locked.source,
            locked.plugin_directory.clone(),
            locked.layout_version,
        )
        .map_err(|e| HubError::Plan(e.to_string()))?;
    let entry = temporary
        .read_entry(&id, &locked.version)
        .ok_or(ProfileError::PlanChanged)?;
    if !locked.matches(&entry) {
        return Err(ProfileError::PlanChanged.into());
    }
    Ok(id)
}

pub(in crate::hub) fn publish_payload(
    store: &Store,
    temporary: Option<&Store>,
    id: &str,
    locked: &Locked,
) -> Result<()> {
    if matches!(locked.kind, PackageKind::Metapack) {
        return Ok(());
    }
    if let Some(temporary) = temporary {
        let (src, staged) = verified(temporary, id, &locked.version).map_err(HubError::Plan)?;
        if !locked.matches(&staged) {
            return Err(ProfileError::PlanChanged.into());
        }
        if store.resolve(id, &locked.version).is_none() {
            store
                .import_dir_with_layout(
                    &src,
                    id,
                    &locked.version,
                    &locked.source,
                    staged.plugin_directory.clone(),
                    staged.layout_version,
                )
                .map_err(|e| HubError::Install(e.to_string()))?;
        }
    }
    let (_, stored) = verified(store, id, &locked.version).map_err(HubError::Plan)?;
    if !locked.matches(&stored) {
        return Err(ProfileError::PlanChanged.into());
    }
    Ok(())
}

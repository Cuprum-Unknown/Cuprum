//! Store payload layout for v2 runtime deployment.
use super::{ProfileEntry, is_valid_name};
use crate::store::{Store, StoreEntry};
use std::path::{Path, PathBuf};

mod directories;
pub(super) use directories::directory_name;

pub(crate) fn entry_target(
    entry: &ProfileEntry,
    store: &Store,
    plugins_root: &Path,
) -> Option<PathBuf> {
    if !entry.has_plugin_unit() {
        return None;
    }
    let manifest = store.read_entry(&entry.mod_id, &entry.version)?;
    if !manifest.has_plugin_files() {
        return None;
    }
    Some(manifest_target(&entry.mod_id, &manifest, plugins_root))
}

pub(crate) fn manifest_target(mod_id: &str, manifest: &StoreEntry, plugins_root: &Path) -> PathBuf {
    let layout = manifest_deployment(manifest);
    match layout {
        Deployment::File(name) => plugins_root.join(name),
        Deployment::Directory => plugins_root.join(manifest_directory_name(mod_id, manifest)),
    }
}

pub(crate) fn manifest_directory_name<'a>(mod_id: &'a str, manifest: &'a StoreEntry) -> &'a str {
    if let Some(dir) = manifest
        .plugin_directory
        .as_deref()
        .filter(|dir| is_valid_name(dir) && crate::install::is_safe_component(dir))
    {
        return dir;
    }
    directory_name(mod_id, Some(&manifest.source))
}

pub(crate) enum Deployment {
    File(String),
    Directory,
}

impl Deployment {
    pub(crate) fn target(&self, mod_id: &str, source: &str, plugins_root: &Path) -> PathBuf {
        match self {
            Self::File(name) => plugins_root.join(name),
            Self::Directory => plugins_root.join(directory_name(mod_id, Some(source))),
        }
    }
}

pub(crate) fn manifest_deployment(manifest: &StoreEntry) -> Deployment {
    if manifest.plugin_directory.is_some() {
        return Deployment::Directory;
    }
    if manifest.is_v2_layout() {
        return deployment_from_paths(
            manifest
                .files
                .iter()
                .filter_map(|file| file.path.strip_prefix("plugins/")),
        );
    }
    match manifest.source.as_str() {
        "legacy:directory" | "legacy:preserved-directory" | "cuprum:bridge" => {
            Deployment::Directory
        }
        "legacy:file" if manifest.files.len() == 1 && is_valid_name(&manifest.files[0].path) => {
            Deployment::File(manifest.files[0].path.clone())
        }
        _ => deployment_from_paths(manifest.files.iter().map(|file| file.path.as_str())),
    }
}

pub(crate) fn verified_deployment_source(
    payload: PathBuf,
    manifest: &StoreEntry,
) -> Result<(Deployment, PathBuf), PathBuf> {
    crate::store::verify_payload(&payload, manifest)?;
    let layout = manifest_deployment(manifest);
    let base = if manifest.is_v2_layout() {
        payload.join("plugins")
    } else {
        payload
    };
    let source = match &layout {
        Deployment::File(name) => base.join(name),
        Deployment::Directory => base,
    };
    Ok((layout, source))
}

pub(crate) fn deployment_from_paths<'a>(paths: impl IntoIterator<Item = &'a str>) -> Deployment {
    let mut paths = paths.into_iter();
    let Some(name) = paths.next() else {
        return Deployment::Directory;
    };
    if paths.next().is_some() {
        return Deployment::Directory;
    }
    // A single DLL is its own unit at the top of Plugins, so its target keeps the file name.
    if is_valid_name(name) && name.to_ascii_lowercase().ends_with(".dll") {
        return Deployment::File(name.to_owned());
    }
    Deployment::Directory
}

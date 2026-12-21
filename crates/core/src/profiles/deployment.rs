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
    let manifest = store.read_entry(&entry.mod_id, &entry.version)?;
    Some(manifest_deployment(&manifest).target(&entry.mod_id, &manifest.source, plugins_root))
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
    let source = match &layout {
        Deployment::File(name) => payload.join(name),
        Deployment::Directory => payload,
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

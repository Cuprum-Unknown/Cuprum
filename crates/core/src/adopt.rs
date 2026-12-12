//! Identify loose Plugins entries that can be migrated into the Store.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use crate::links::LinkIndex;
use crate::mods::InstalledMod;
use crate::profiles::{self, Deployment};
use crate::store::{self, Store};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AdoptItem {
    pub mod_id: String,
    pub version: String,
    pub source: PathBuf,
    pub target: PathBuf,
    pub directory: bool,
    pub file: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AdoptSkip {
    Disabled,
    AlreadyManaged,
    OutsidePlugins,
    InvalidName,
    MissingVersion,
    StoreHasVersion,
    DuplicateName,
    DuplicateTarget,
    BuiltIn,
    UnsafeFiles,
}

#[cfg_attr(not(test), allow(dead_code))]
pub(crate) fn classify_mods<'a>(
    mods: &'a [InstalledMod],
    plugins_root: &'a Path,
    store: &'a Store,
    links: &'a LinkIndex,
) -> impl Iterator<Item = (&'a InstalledMod, Result<AdoptItem, AdoptSkip>)> {
    let mut names: BTreeSet<String> = BTreeSet::new();
    let mut targets: BTreeSet<PathBuf> = BTreeSet::new();
    mods.iter().map(move |item| {
        let candidate = (|| {
            let Some(file_name) = item.source_path.file_name().and_then(|name| name.to_str())
            else {
                return Err(AdoptSkip::InvalidName);
            };
            let id_source = if item.source_path.is_dir() {
                file_name
            } else {
                item.source_path
                    .file_stem()
                    .and_then(|stem| stem.to_str())
                    .unwrap_or(file_name)
            };
            let Some(mod_id) = mod_id_for(id_source) else {
                return Err(AdoptSkip::InvalidName);
            };
            if item.disabled {
                return Err(AdoptSkip::Disabled);
            }
            if !is_direct_child(&item.source_path, plugins_root) {
                return Err(AdoptSkip::OutsidePlugins);
            }
            if crate::paths::same_target(
                &item.source_path,
                &plugins_root.join(crate::bridge::install::BRIDGE_DIR),
            ) {
                return Err(AdoptSkip::BuiltIn);
            }
            let (target, file) = if item.source_path.is_dir() {
                let deployment = store::scan_source_paths(&item.source_path)
                    .map(|paths| profiles::deployment_from_paths(paths.iter().map(String::as_str)))
                    .unwrap_or(Deployment::Directory);
                match deployment {
                    Deployment::File(name) => {
                        let target = plugins_root.join(&name);
                        (target, Some(name))
                    }
                    Deployment::Directory => (plugins_root.join(&mod_id), None),
                }
            } else {
                (plugins_root.join(file_name), Some(file_name.to_owned()))
            };
            let managed = links.get(&item.source_path).is_some()
                || links.get(&target).is_some()
                || links.entries().any(|(_, link)| link.mod_id == mod_id);
            if managed {
                return Err(AdoptSkip::AlreadyManaged);
            }
            let version = item
                .installed_version
                .as_deref()
                .or(item.assembly_version.as_deref())
                .and_then(version_for);
            let Some(version) = version else {
                return Err(AdoptSkip::MissingVersion);
            };
            if store.read_entry(&mod_id, &version).is_some() {
                return Err(AdoptSkip::StoreHasVersion);
            }
            if names.contains(&mod_id) {
                return Err(AdoptSkip::DuplicateName);
            }
            if !targets.insert(target.clone()) {
                return Err(AdoptSkip::DuplicateTarget);
            }
            names.insert(mod_id.clone());
            Ok(AdoptItem {
                mod_id,
                version,
                source: item.source_path.clone(),
                target,
                directory: item.source_path.is_dir(),
                file,
            })
        })();
        (item, candidate)
    })
}

#[cfg_attr(not(test), allow(dead_code))]
fn mod_id_for(name: &str) -> Option<String> {
    let mut id = String::new();
    for character in name.chars() {
        if character.is_ascii_alphanumeric() || matches!(character, '.' | '-' | '_') {
            id.push(character.to_ascii_lowercase());
        } else if !id.ends_with('-') {
            id.push('-');
        }
    }
    let trimmed = id.trim_matches(|character| matches!(character, '-' | '.' | '_'));
    (!trimmed.is_empty()).then(|| trimmed.to_owned())
}

#[cfg_attr(not(test), allow(dead_code))]
fn version_for(version: &str) -> Option<String> {
    let trimmed = version.trim();
    if trimmed.is_empty() || trimmed == "." || trimmed == ".." {
        return None;
    }
    trimmed
        .bytes()
        .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'-' | b'_'))
        .then(|| trimmed.to_owned())
}

#[cfg_attr(not(test), allow(dead_code))]
fn is_direct_child(path: &Path, parent: &Path) -> bool {
    path.parent() == Some(parent) && path.file_name().is_some()
}

#[cfg(test)]
mod tests;

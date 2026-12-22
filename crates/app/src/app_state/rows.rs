//! Row models and the pure functions that build them from hub data.

use cuprum_core::hub::Hub;
use cuprum_core::metadata::MetadataMod;
use cuprum_core::mods::{InstalledMod, ModStatus};
use cuprum_core::source_choice::mod_key;
use nsh_core::prelude::*;
use std::collections::BTreeSet;
use std::path::PathBuf;

#[derive(Clone, PartialEq, Eq)]
pub struct NexusModRow {
    pub id: String,
    pub name: String,
    pub author: String,
    pub version: String,
    pub downloads_count: i64,
    pub endorsements: i64,
    pub unique_downloads: i64,
    pub description: String,
    pub description_source: std::sync::Arc<str>,
    pub dependencies: Vec<String>,
    pub cover: Option<String>,
    pub page_url: Option<String>,
    pub adult: bool,
    pub has_page: bool,
    pub download_id: Option<String>,
    pub status: Option<ModStatus>,
    pub installed_version: Option<String>,
}

impl NexusModRow {
    pub fn state_key(&self) -> &'static str {
        match self.status {
            Some(ModStatus::Disabled) => "status.disabled",
            Some(ModStatus::OutOfDate) => "status.update_available",
            Some(_) => "nexus.status_installed",
            None => "status.not_installed",
        }
    }
}

#[derive(Clone, PartialEq, Eq)]
pub struct LocalModRow {
    pub key: String,
    pub item: InstalledMod,
    pub managed: bool,
    pub target: Option<cuprum_core::hub::LocalTarget>,
    pub legacy_github: bool,
    pub loaded: bool,
}

impl LocalModRow {
    pub fn row_key(&self) -> String {
        self.key.clone()
    }

    pub fn focus_key(&self) -> String {
        // An enabled DLL and its disabled sibling can coexist on disk.
        format!("{:?}", self.item.source_path)
    }

    pub fn selectable(&self) -> bool {
        self.target
            .as_ref()
            .is_some_and(|target| target.selectable())
    }

    pub fn can_batch_update(&self) -> bool {
        self.selectable() && self.item.thunderstore_package.is_none() && self.can_update()
    }

    pub fn can_update(&self) -> bool {
        if self.target.is_none() || self.item.disabled || self.legacy_github {
            return false;
        }
        if self.item.thunderstore_package.is_some() {
            return self.item.status == ModStatus::OutOfDate;
        }
        self.item.metadata_id.is_some() && self.item.status == ModStatus::OutOfDate
    }
}

pub(super) fn build_local_rows(
    hub: &Hub,
    mods: &[InstalledMod],
    loaded_guids: &BTreeSet<String>,
) -> Vec<LocalModRow> {
    let legacy_targets = hub.legacy_github_targets();
    let targets = hub.local_targets();
    mods.iter()
        .zip(hub.managed_mod_status(mods))
        .map(|(item, managed)| {
            let key = source_key(item);
            let legacy_github = legacy_targets.contains(&item.source_path);
            let loaded = item
                .guid
                .as_deref()
                .is_some_and(|guid| loaded_guids.contains(guid));
            let target = targets.get(&item.source_path).cloned();
            LocalModRow {
                target,
                key: format!(
                    "{key}|{}|{managed}|{loaded}|{legacy_github}|{:?}|{:?}|{:?}",
                    item.row_key(),
                    targets.get(&item.source_path).map(|t| (
                        t.name(),
                        t.version(),
                        t.source(),
                        t.enabled()
                    )),
                    item.missing_dependencies,
                    item.incompatible_with,
                ),
                item: item.clone(),
                managed,
                legacy_github,
                loaded,
            }
        })
        .collect()
}

pub(super) fn source_key(item: &InstalledMod) -> String {
    if let Some(id) = &item.thunderstore_package {
        return format!("thunderstore:{}", id.to_ascii_lowercase());
    }
    let stems = dll_stems(item);
    mod_key(item.guid.as_deref(), &stems)
        .unwrap_or_else(|| format!("name:{}", item.name.to_lowercase()))
}

pub(super) fn dll_stems(item: &InstalledMod) -> Vec<&str> {
    item.dll_paths
        .iter()
        .filter_map(|path| path.file_stem().and_then(|stem| stem.to_str()))
        .collect()
}

pub(super) fn build_nexus_rows(
    metadata: &[MetadataMod],
    mods: &[InstalledMod],
    legacy_targets: &[PathBuf],
    language: &str,
) -> Vec<NexusModRow> {
    metadata
        .iter()
        .map(|entry| {
            let installed = mods
                .iter()
                .find(|installed| installed.metadata_id.as_deref() == Some(entry.id.as_str()));
            NexusModRow {
                downloads_count: entry.statistics.total_downloads,
                endorsements: entry.statistics.endorsements,
                unique_downloads: entry.statistics.unique_downloads,
                description: super::nexus::description_text(&entry.description),
                description_source: entry.description.as_str().into(),
                dependencies: Vec::new(),
                cover: entry.image_url().map(str::to_owned),
                page_url: entry
                    .nexus_url()
                    .and_then(cuprum_core::metadata::nexus_public_page)
                    .map(|url| url.to_string()),
                id: entry.id.clone(),
                name: if entry.name.trim().is_empty() {
                    t!("nexus.unknown_mod", locale = language)
                } else {
                    entry.name.clone()
                },
                author: if entry.author.trim().is_empty() {
                    t!("nexus.unknown_author", locale = language)
                } else {
                    entry.author.clone()
                },
                version: if entry.version.trim().is_empty() {
                    t!("nexus.unknown_version", locale = language)
                } else {
                    entry.version.clone()
                },
                adult: entry.is_adult_content(),
                has_page: entry.nexus_download_page_url().is_some(),
                download_id: (!installed
                    .is_some_and(|item| legacy_targets.contains(&item.source_path)))
                .then(|| {
                    entry
                        .id
                        .strip_prefix("nexus-")
                        .unwrap_or(&entry.id)
                        .parse::<u64>()
                        .ok()
                        .filter(|id| *id > 0)
                        .map(|id| id.to_string())
                })
                .flatten(),
                status: installed.map(|installed| {
                    if installed.thunderstore_package.is_some() && !installed.disabled {
                        ModStatus::Unknown
                    } else {
                        installed.status
                    }
                }),
                installed_version: installed.and_then(|installed| {
                    if installed.thunderstore_package.is_some() {
                        installed.bepinex_version.clone()
                    } else {
                        installed.installed_version.clone()
                    }
                }),
            }
        })
        .collect()
}

pub const CATALOGUE_PAGE_SIZE: usize = 50;

pub fn catalogue_page_count(total: usize) -> usize {
    total.div_ceil(CATALOGUE_PAGE_SIZE).max(1)
}

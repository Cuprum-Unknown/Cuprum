//! Isolated per-profile developer mods stored under `<appdata>/DevMods/<profileId>/`.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::{Hub, HubError};
use crate::install;
use crate::links;
use crate::paths;
use crate::profiles::{self, DevModEntry, ProfileError};

const ALLOWED_EXTENSIONS: &[&str] = &["dll", "zip", "7z", "rar"];

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DevModItem {
    pub name: String,
    pub enabled: bool,
    pub directory: bool,
    pub path: PathBuf,
    pub exists_on_disk: bool,
    pub synced: bool,
    pub shadows_managed: bool,
}

impl Hub {
    pub fn dev_mods_dir(&self) -> Result<PathBuf, HubError> {
        self.require_generation_deployment()?;
        let (_, profile) = self.active_profile().ok_or(ProfileError::PlanChanged)?;
        let profile_id = profile.id.as_deref().ok_or(ProfileError::PlanChanged)?;
        self.ensure_dev_mods_dir(profile_id)
    }

    pub fn list_dev_mods(&self) -> Result<Vec<DevModItem>, HubError> {
        let Some(installation) = self.v2_installation()? else {
            return Ok(Vec::new());
        };
        let catalog = self.profile_catalog();
        let Some(launch) = catalog.selected_launch(&installation)? else {
            return Ok(Vec::new());
        };
        let (_, generation, profile) = catalog.snapshot_for_launch(&launch, false)?;
        let Some(profile_id) = profile.id.as_deref() else {
            return Ok(Vec::new());
        };
        let plugins = self.plugins_dir().ok();
        let managed_names: BTreeSet<String> = plugins
            .as_deref()
            .map(|plugins| {
                profile
                    .entries
                    .iter()
                    .filter(|entry| entry.enabled)
                    .filter_map(|entry| profiles::entry_target(entry, &self.store, plugins))
                    .filter_map(|path| {
                        path.file_name()
                            .and_then(|name| name.to_str())
                            .map(|name| name.to_ascii_lowercase())
                    })
                    .collect()
            })
            .unwrap_or_default();

        let dev_dir = catalog.dev_mods_dir(profile_id);
        let disk_items = scan_dev_dir(&dev_dir)?;
        let mut by_key: BTreeMap<String, DevModItem> = BTreeMap::new();

        for entry in &profile.dev_mods {
            let key = entry.name.to_ascii_lowercase();
            let disk = disk_items.get(&key);
            let name = disk.map_or_else(|| entry.name.clone(), |(name, _)| name.clone());
            let directory = disk.map_or(entry.directory, |(_, is_dir)| *is_dir);
            let exists_on_disk = disk.is_some();
            let deployed = generation.is_dev_target(&name);
            let synced = exists_on_disk && (entry.enabled == deployed);
            let shadows_managed = managed_names.contains(&key);
            by_key.insert(
                key,
                DevModItem {
                    path: dev_dir.join(&name),
                    name,
                    enabled: entry.enabled,
                    directory,
                    exists_on_disk,
                    synced,
                    shadows_managed,
                },
            );
        }

        for (key, (name, is_dir)) in disk_items {
            by_key.entry(key.clone()).or_insert_with(|| DevModItem {
                path: dev_dir.join(&name),
                name,
                enabled: true,
                directory: is_dir,
                exists_on_disk: true,
                synced: false,
                shadows_managed: managed_names.contains(&key),
            });
        }

        Ok(by_key.into_values().collect())
    }

    pub fn import_dev_mod(&mut self, file: &Path) -> Result<DevModItem, HubError> {
        self.require_generation_deployment()?;
        self.ensure_game_closed()?;
        let metadata = fs::symlink_metadata(file)
            .map_err(|error| HubError::Install(format!("{}: {error}", file.display())))?;
        if !metadata.is_file() || paths::is_link(&metadata) {
            return Err(HubError::Install(format!(
                "{} is not a regular file",
                file.display()
            )));
        }
        let allowed = file
            .extension()
            .and_then(|ext| ext.to_str())
            .is_some_and(|ext| {
                ALLOWED_EXTENSIONS
                    .iter()
                    .any(|candidate| ext.eq_ignore_ascii_case(candidate))
            });
        if !allowed {
            return Err(HubError::Install(format!(
                "unsupported dev mod file type: {}",
                file.display()
            )));
        }

        let staged = self.stage_download(file, &self.staging_root())?;
        let staged_root = staged.staging_root.clone();
        let result = (|| -> Result<(String, bool), HubError> {
            let payload = install::plan_package(&staged)
                .map_err(|error| HubError::Plan(error.to_string()))?;
            if payload.files.is_empty() {
                return Err(HubError::Plan(String::from(
                    "the dev mod package has no files to import",
                )));
            }
            let (target_name, directory) = if payload.single && payload.files.len() == 1 {
                let name = payload.files[0]
                    .relative
                    .file_name()
                    .and_then(|name| name.to_str())
                    .map(str::to_owned)
                    .ok_or_else(|| {
                        HubError::Plan(format!("invalid dev mod filename: {}", file.display()))
                    })?;
                (name, false)
            } else {
                let stem = file
                    .file_stem()
                    .and_then(|name| name.to_str())
                    .ok_or_else(|| {
                        HubError::Plan(format!("invalid dev mod filename: {}", file.display()))
                    })?;
                (install::normalize_install_name(stem), true)
            };
            validate_dev_name(&target_name)?;

            let dev_dir = self.dev_mods_dir()?;
            remove_existing_dev_target(&dev_dir, &target_name)?;
            let destination = dev_dir.join(&target_name);
            if !paths::is_inside(&destination, &dev_dir) {
                return Err(HubError::Plan(format!(
                    "unsafe dev mod target: {}",
                    destination.display()
                )));
            }

            if directory {
                fs::create_dir(&destination).map_err(HubError::Io)?;
                for item in &payload.files {
                    validate_relative_path(&item.relative)?;
                    let dest = destination.join(&item.relative);
                    if !paths::is_inside(&dest, &destination) {
                        return Err(HubError::Plan(format!(
                            "unsafe dev mod file path: {}",
                            item.relative.display()
                        )));
                    }
                    if let Some(parent) = dest.parent() {
                        fs::create_dir_all(parent).map_err(HubError::Io)?;
                    }
                    copy_writable_file(&item.staged, &dest)?;
                }
            } else {
                copy_writable_file(&payload.files[0].staged, &destination)?;
            }
            Ok((target_name, directory))
        })();
        self.discard_staging(&staged_root);
        let (target_name, directory) = result?;

        let _lock = self.deployment_lock()?;
        self.ensure_game_closed()?;
        let (_, before) = self.active_profile().ok_or(ProfileError::PlanChanged)?;
        let profile_id = before.id.clone().ok_or(ProfileError::PlanChanged)?;
        let mut after = before.clone();
        if let Some(existing) = after
            .dev_mods
            .iter_mut()
            .find(|entry| entry.name.eq_ignore_ascii_case(&target_name))
        {
            existing.name = target_name.clone();
            existing.enabled = true;
            existing.directory = directory;
        } else {
            after.dev_mods.push(DevModEntry {
                name: target_name.clone(),
                enabled: true,
                directory,
            });
        }
        self.profile_catalog()
            .set_dev_mods(&profile_id, after.dev_mods.clone())?;
        self.publish_v2(Some(&before), &after, || Ok(()))?;
        self.logs.activity(
            "DevMods",
            &format!(
                "Imported dev mod {target_name} into profile {}.",
                after.name
            ),
        );

        self.list_dev_mods()?
            .into_iter()
            .find(|item| item.name.eq_ignore_ascii_case(&target_name))
            .ok_or_else(|| ProfileError::PlanChanged.into())
    }

    pub fn toggle_dev_mod(&mut self, name: &str, enabled: bool) -> Result<(), HubError> {
        self.require_generation_deployment()?;
        self.ensure_game_closed()?;
        validate_dev_name(name)?;
        let _lock = self.deployment_lock()?;
        self.ensure_game_closed()?;
        let (_, before) = self.active_profile().ok_or(ProfileError::PlanChanged)?;
        let profile_id = before.id.clone().ok_or(ProfileError::PlanChanged)?;
        let dev_dir = self.profile_catalog().dev_mods_dir(&profile_id);
        let disk_items = scan_dev_dir(&dev_dir)?;
        let mut after = before.clone();
        let key = name.to_ascii_lowercase();
        if let Some(existing) = after
            .dev_mods
            .iter_mut()
            .find(|entry| entry.name.eq_ignore_ascii_case(name))
        {
            existing.enabled = enabled;
            if let Some((disk_name, is_dir)) = disk_items.get(&key) {
                existing.name.clone_from(disk_name);
                existing.directory = *is_dir;
            }
        } else if let Some((disk_name, is_dir)) = disk_items.get(&key) {
            after.dev_mods.push(DevModEntry {
                name: disk_name.clone(),
                enabled,
                directory: *is_dir,
            });
        } else {
            return Err(HubError::Plan(format!("dev mod {name:?} was not found")));
        }
        self.profile_catalog()
            .set_dev_mods(&profile_id, after.dev_mods.clone())?;
        self.publish_v2(Some(&before), &after, || Ok(()))?;
        self.logs.activity(
            "DevMods",
            &format!(
                "{} dev mod {name} in profile {}.",
                if enabled { "Enabled" } else { "Disabled" },
                after.name
            ),
        );
        Ok(())
    }

    pub fn remove_dev_mod(&mut self, name: &str) -> Result<(), HubError> {
        self.require_generation_deployment()?;
        self.ensure_game_closed()?;
        validate_dev_name(name)?;
        let _lock = self.deployment_lock()?;
        self.ensure_game_closed()?;
        let (_, before) = self.active_profile().ok_or(ProfileError::PlanChanged)?;
        let profile_id = before.id.clone().ok_or(ProfileError::PlanChanged)?;
        let dev_dir = self.profile_catalog().dev_mods_dir(&profile_id);
        if dev_dir.exists() {
            remove_existing_dev_target(&dev_dir, name)?;
        }
        let mut after = before.clone();
        after
            .dev_mods
            .retain(|entry| !entry.name.eq_ignore_ascii_case(name));
        self.profile_catalog()
            .set_dev_mods(&profile_id, after.dev_mods.clone())?;
        self.publish_v2(Some(&before), &after, || Ok(()))?;
        self.logs.activity(
            "DevMods",
            &format!("Removed dev mod {name} from profile {}.", after.name),
        );
        Ok(())
    }

    pub fn sync_dev_mods(&mut self) -> Result<(), HubError> {
        self.require_generation_deployment()?;
        self.ensure_game_closed()?;
        let _lock = self.deployment_lock()?;
        self.ensure_game_closed()?;
        let (_, before) = self.active_profile().ok_or(ProfileError::PlanChanged)?;
        let profile_id = before.id.clone().ok_or(ProfileError::PlanChanged)?;
        let dev_dir = self.profile_catalog().dev_mods_dir(&profile_id);
        let disk_items = scan_dev_dir(&dev_dir)?;
        let mut after = before.clone();
        let mut next = Vec::new();
        let mut seen = BTreeSet::new();
        for entry in &before.dev_mods {
            let key = entry.name.to_ascii_lowercase();
            if let Some((disk_name, is_dir)) = disk_items.get(&key)
                && seen.insert(key)
            {
                next.push(DevModEntry {
                    name: disk_name.clone(),
                    enabled: entry.enabled,
                    directory: *is_dir,
                });
            }
        }
        for (key, (disk_name, is_dir)) in disk_items {
            if seen.insert(key) {
                next.push(DevModEntry {
                    name: disk_name,
                    enabled: true,
                    directory: is_dir,
                });
            }
        }
        after.dev_mods = next;
        self.profile_catalog()
            .set_dev_mods(&profile_id, after.dev_mods.clone())?;
        self.publish_v2(Some(&before), &after, || Ok(()))?;
        self.logs.activity(
            "DevMods",
            &format!("Synchronized dev mods for profile {}.", after.name),
        );
        Ok(())
    }

    fn ensure_dev_mods_dir(&self, profile_id: &str) -> Result<PathBuf, HubError> {
        let root = self.app_data.join("DevMods");
        let dir = self.profile_catalog().dev_mods_dir(profile_id);
        if !paths::is_inside(&dir, &self.app_data) {
            return Err(HubError::Plan(format!(
                "dev mods directory escapes application data: {}",
                dir.display()
            )));
        }
        for path in [&root, &dir] {
            match fs::create_dir(path) {
                Ok(()) => {}
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
                    let meta = fs::symlink_metadata(path).map_err(HubError::Io)?;
                    if paths::is_link(&meta) || !meta.is_dir() {
                        return Err(HubError::Io(io::Error::new(
                            io::ErrorKind::InvalidData,
                            format!("{} is not an ordinary directory", path.display()),
                        )));
                    }
                }
                Err(error) => return Err(HubError::Io(error)),
            }
        }
        Ok(dir)
    }
}

fn validate_dev_name(name: &str) -> Result<(), HubError> {
    if !install::is_safe_component(name)
        || name.contains(['\\', '/'])
        || name.chars().any(char::is_control)
    {
        return Err(HubError::Plan(format!("unsafe dev mod name: {name:?}")));
    }
    Ok(())
}

fn validate_relative_path(relative: &Path) -> Result<(), HubError> {
    for component in relative.components() {
        let Some(part) = component.as_os_str().to_str() else {
            return Err(HubError::Plan(format!(
                "invalid path component in {}",
                relative.display()
            )));
        };
        validate_dev_name(part)?;
    }
    Ok(())
}

fn scan_dev_dir(dev_dir: &Path) -> Result<BTreeMap<String, (String, bool)>, HubError> {
    let mut found = BTreeMap::new();
    match fs::symlink_metadata(dev_dir) {
        Ok(meta) if !paths::is_link(&meta) && meta.is_dir() => {}
        Ok(_) => {
            return Err(HubError::Io(io::Error::new(
                io::ErrorKind::InvalidData,
                format!("{} is not an ordinary directory", dev_dir.display()),
            )));
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(found),
        Err(error) => return Err(HubError::Io(error)),
    }
    for entry in fs::read_dir(dev_dir).map_err(HubError::Io)? {
        let entry = entry.map_err(HubError::Io)?;
        let path = entry.path();
        let meta = match fs::symlink_metadata(&path) {
            Ok(meta) => meta,
            Err(_) => continue,
        };
        if paths::is_link(&meta) {
            continue;
        }
        let Some(name) = entry.file_name().to_str().map(str::to_owned) else {
            continue;
        };
        if validate_dev_name(&name).is_err() {
            continue;
        }
        if meta.is_dir() {
            found.insert(name.to_ascii_lowercase(), (name, true));
        } else if meta.is_file() && install::is_dll_file(&path) {
            found.insert(name.to_ascii_lowercase(), (name, false));
        }
    }
    Ok(found)
}

fn remove_existing_dev_target(dev_dir: &Path, target_name: &str) -> Result<(), HubError> {
    let Some(existing) = paths::find_child(dev_dir, target_name) else {
        return Ok(());
    };
    let meta = fs::symlink_metadata(&existing).map_err(HubError::Io)?;
    if paths::is_link(&meta) {
        return Err(HubError::Io(io::Error::new(
            io::ErrorKind::InvalidData,
            format!("refusing to replace symlink {}", existing.display()),
        )));
    }
    if meta.is_dir() {
        links::remove_dir_all(&existing).map_err(HubError::Io)?;
    } else {
        links::remove_file(&existing).map_err(HubError::Io)?;
    }
    Ok(())
}

fn copy_writable_file(source: &Path, destination: &Path) -> Result<(), HubError> {
    links::copy_file(source, destination).map_err(|error| HubError::Io(io::Error::other(error)))?;
    let meta = fs::symlink_metadata(destination).map_err(HubError::Io)?;
    if !paths::is_link(&meta) && meta.permissions().readonly() {
        let mut permissions = meta.permissions();
        links::ensure_writable(&mut permissions);
        fs::set_permissions(destination, permissions).map_err(HubError::Io)?;
    }
    Ok(())
}

#[cfg(all(test, any(windows, target_os = "linux")))]
mod tests;

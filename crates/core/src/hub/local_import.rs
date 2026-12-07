use std::fs;
use std::path::Path;

use super::{Hub, HubError};
use crate::install;
use crate::mods;
use crate::packages::PackagePlan;
use crate::paths;

pub(super) const SOURCE: &str = "local";

impl Hub {
    pub fn prepare_local_import(&self, file: &Path) -> Result<PackagePlan, HubError> {
        self.require_generation_deployment()?;
        let plugins = self.plugins_dir()?;
        let metadata = fs::symlink_metadata(file)
            .map_err(|error| HubError::Install(format!("{}: {error}", file.display())))?;
        if !metadata.is_file() || paths::is_link(&metadata) {
            return Err(HubError::Install(format!(
                "{} is not a regular file",
                file.display()
            )));
        }
        let name = file
            .file_stem()
            .and_then(|name| name.to_str())
            .ok_or_else(|| {
                HubError::Install(format!("invalid mod file name: {}", file.display()))
            })?;
        let staged = self.stage_download(file, &self.staging_root())?;
        let requirements = self.catalogs.dependencies.requirements_for(&[name]);
        let result = self
            .finish_package(&staged, None, Some(name), SOURCE, requirements)
            .and_then(|plan| {
                self.check_local_import(&plan, &plugins)?;
                Ok(plan)
            });
        if result.is_err() {
            self.discard_staging(&staged.staging_root);
        }
        result
    }

    pub(super) fn check_local_import(
        &self,
        plan: &PackagePlan,
        plugins: &Path,
    ) -> Result<(), HubError> {
        if plan.target.parent() != Some(plugins) {
            return Err(crate::profiles::ProfileError::PlanChanged.into());
        }
        check_import_target(plan, plugins)?;
        let profile = self.profile_for_planning()?;
        if profile
            .entries
            .iter()
            .any(|entry| same_id(&entry.mod_id, plan))
        {
            return Err(existing_target(&plan.target));
        }
        self.check_import_plugins(plan)
    }
    fn check_import_plugins(&self, plan: &PackagePlan) -> Result<(), HubError> {
        let mut dlls = plan
            .files
            .iter()
            .filter(|file| install::is_dll_file(&file.relative))
            .peekable();
        if dlls.peek().is_none() {
            return Err(HubError::Plan(String::from(
                "the package has no plugin DLLs to install",
            )));
        }
        let guids: Vec<_> = dlls
            .filter_map(|file| mods::read_identity(&file.staged).and_then(|(_, guid)| guid))
            .collect();
        if !guids.is_empty()
            && let Some(existing) = self.scan_mods()?.into_iter().find(|item| {
                item.guid.as_ref().is_some_and(|guid| {
                    guids
                        .iter()
                        .any(|incoming| incoming.eq_ignore_ascii_case(guid))
                })
            })
        {
            return Err(HubError::Plan(format!(
                "{} is already installed at {}",
                existing.name,
                existing.source_path.display()
            )));
        }
        Ok(())
    }
}

fn check_import_target(plan: &PackagePlan, plugins: &Path) -> Result<(), HubError> {
    let name = plan
        .target
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or_else(|| HubError::Plan(format!("invalid mod target: {}", plan.target.display())))?;
    if let Some(existing) = paths::find_child(plugins, name) {
        return Err(existing_target(&existing));
    }
    if plan.single
        && let Some(disabled) = paths::find_child(plugins, &format!("{name}.disabled"))
    {
        return Err(existing_target(&disabled));
    }
    Ok(())
}

fn same_id(id: &str, plan: &PackagePlan) -> bool {
    id.eq_ignore_ascii_case(&plan.mod_id)
}

fn existing_target(path: &Path) -> HubError {
    HubError::Plan(format!("{} already exists", path.display()))
}

#[cfg(test)]
mod tests;

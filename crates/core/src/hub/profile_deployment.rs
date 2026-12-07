//! Profile deployment entry points and confirmation checks.

use std::path::Path;

use super::{Hub, HubError};
use crate::mods::{self, InstalledMod, ModStatus};
use crate::profiles::{self, ApplyOp, ApplyReport, ProfileEntry};

impl Hub {
    pub fn build_profile_generation(
        &self,
        name: &str,
    ) -> Result<profiles::generations::Generation, HubError> {
        self.check_pending_install()?;
        let game = self.game_folder().ok_or(HubError::NoGameFolder)?;
        let deployment = profiles::generations::GenerationStore::open(&game)?;
        let profile = self
            .profiles
            .prepare_generation_profile(name)
            .map_err(HubError::Io)?;
        Ok(deployment.build(&profile, &self.store)?)
    }

    pub fn set_managed_mod_enabled(
        &mut self,
        item: &InstalledMod,
        enabled: bool,
    ) -> Result<(usize, Option<InstalledMod>), HubError> {
        self.require_generation_deployment()?;
        let (_, profile, index) = self
            .profile_entry_index(&item.source_path)
            .ok_or(HubError::ManagedByProfile)?;
        let entry = profile.entries[index].clone();
        let count = self.set_profile_entry_enabled(enabled, (profile, index))?;
        let plugins = self.plugins_dir()?;
        let target = profiles::entry_target(&entry, &self.store, &plugins);
        let updated = self
            .scan_mods()?
            .into_iter()
            .find(|item| Some(&item.source_path) == target.as_ref());
        Ok((count, updated))
    }

    pub(super) fn build_disabled_profile_mod(
        &self,
        entry: &ProfileEntry,
        payload: &Path,
        target: &Path,
        deployment: profiles::Deployment,
    ) -> Option<InstalledMod> {
        let source = self.source_entry_for(entry);
        let preferred = source.map_or(&[][..], |source| source.matcher.dll.as_slice());
        let mut item = mods::build_mod_with_preferred(
            payload,
            &self.metadata,
            preferred,
            source.map(|source| source.name.as_str()),
        )?;
        if let Some(source) = source {
            item.name.clone_from(&source.name);
        }
        item.source_path = target.to_path_buf();
        item.dll_paths = match deployment {
            profiles::Deployment::File(_) => vec![target.to_path_buf()],
            profiles::Deployment::Directory => item
                .dll_paths
                .iter()
                .map(|dll| target.join(dll.strip_prefix(payload).unwrap_or(dll)))
                .collect(),
        };
        item.disabled = true;
        item.status = ModStatus::Disabled;
        Some(item)
    }

    pub(super) fn build_sourced_profile_mod(
        &self,
        entry: &ProfileEntry,
        target: &Path,
    ) -> Option<InstalledMod> {
        let source = self
            .source_entry_for(entry)
            .filter(|source| !source.matcher.dll.is_empty())?;
        let mut item = mods::build_mod_with_preferred(
            target,
            &self.metadata,
            &source.matcher.dll,
            Some(&source.name),
        )?;
        item.name.clone_from(&source.name);
        Some(item)
    }

    pub fn plan_profile(&self, name: &str) -> Result<Vec<ApplyOp>, HubError> {
        self.plan_generation_profile(name)
    }

    pub fn apply_confirmed_profile(
        &mut self,
        name: &str,
        confirmed: &[ApplyOp],
    ) -> Result<ApplyReport, HubError> {
        self.apply_generation_profile(name, confirmed)
    }
}
#[cfg(test)]
mod tests;

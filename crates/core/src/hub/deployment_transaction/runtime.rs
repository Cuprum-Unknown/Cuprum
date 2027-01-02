//! Build, validate and activate a v2 runtime snapshot.

use super::{Hub, HubError};
use crate::profiles::{
    Profile, ProfileError,
    catalog::{DoorstopLaunch, RuntimeSelection, SelectionCommit},
    generations::history,
};

struct ActiveRuntimeWrite {
    selected: Option<DoorstopLaunch>,
    active: Option<(String, Profile)>,
}

impl Hub {
    fn prepare_runtime_write(
        &self,
        catalog: &crate::profiles::catalog::ProfileCatalog,
        installation: &str,
        expected: Option<&Profile>,
        verified_active: Option<&(String, Profile)>,
    ) -> Result<ActiveRuntimeWrite, HubError> {
        let selected = catalog.selected_launch(installation)?;
        let active = if let Some(verified) = verified_active {
            let current = catalog.active_snapshot(installation, false)?;
            if current.as_ref() != Some(verified) {
                return Err(ProfileError::PlanChanged.into());
            }
            current
        } else {
            catalog.active_snapshot(installation, true)?
        };
        if active.as_ref().map(|(_, profile)| profile) != expected {
            return Err(ProfileError::PlanChanged.into());
        }
        Ok(ActiveRuntimeWrite { selected, active })
    }

    fn require_writable_game_root(&self) -> Result<std::path::PathBuf, HubError> {
        self.check_pending_install()?;
        let game = self.game_folder().ok_or(HubError::NoGameFolder)?;
        if self.game_running()? {
            return Err(HubError::GameRunning);
        }
        Ok(game)
    }

    pub(in crate::hub) fn try_reuse_profile_runtime_verified(
        &self,
        expected: Option<&Profile>,
        verified_active: Option<&(String, Profile)>,
        profile: &Profile,
    ) -> Result<bool, HubError> {
        let game = self.require_writable_game_root()?;
        let catalog = self.profile_catalog();
        let Some(installation) = catalog.installation_for_game(&game)? else {
            return Ok(false);
        };
        let ActiveRuntimeWrite { selected, active } =
            self.prepare_runtime_write(&catalog, &installation, expected, verified_active)?;
        let profile_id = profile.id.as_deref().ok_or(ProfileError::PlanChanged)?;
        let mut candidate = None;
        for (id, snapshot) in catalog.runtime_history(&installation, profile_id)? {
            if !history::compacted(&catalog.runtime_root(&installation, &id))? {
                candidate = Some((id, snapshot));
                break;
            }
        }
        let Some((runtime_id, snapshot)) = candidate else {
            return Ok(false);
        };
        if snapshot.profile().id != profile.id
            || snapshot.profile().entries != profile.entries
            || snapshot.profile().accepted_mismatches != profile.accepted_mismatches
            || snapshot.profile().dev_mods != profile.dev_mods
            || profile.dev_mods.iter().any(|dev| dev.enabled)
        {
            return Ok(false);
        }
        let root = catalog.runtime_root(&installation, &runtime_id);
        self.validate_generation_dependencies(profile)?;
        catalog.verify_runtime(&installation, &runtime_id)?;
        snapshot.verify_store_for_runtime(&self.store, &root)?;
        let plugins = root.join("game/BepInEx/plugins");
        snapshot.check_unmanaged(&plugins)?;
        if !crate::profiles::generations::runtime_image::loader_core_matches(&game, &root)? {
            return Ok(false);
        }
        if !crate::profiles::generations::cur_targets::verify_reusable(&root, profile, &self.store)?
        {
            return Ok(false);
        }
        self.validate_runtime_payload(&plugins)?;
        if let Some((_, active)) = active.as_ref()
            && let Some(id) = active.id.as_deref()
        {
            catalog.save_snapshot(id, active)?;
        }
        let commit = catalog.select_if_current(
            &installation,
            selected.as_ref(),
            RuntimeSelection {
                profile_id: profile_id.to_owned(),
                runtime_id,
            },
        )?;
        self.report_selection(commit);
        Ok(true)
    }

    pub(in crate::hub) fn publish_v2(
        &self,
        expected: Option<&Profile>,
        profile: &Profile,
        cancel: impl FnOnce() -> Result<(), HubError>,
    ) -> Result<(), HubError> {
        self.publish_v2_verified(expected, None, profile, |_| cancel())
    }

    #[cfg(test)]
    pub(in crate::hub) fn publish_v2_checked(
        &self,
        expected: Option<&Profile>,
        profile: &Profile,
        validate: impl FnOnce(&std::path::Path) -> Result<(), HubError>,
    ) -> Result<(), HubError> {
        self.publish_v2_verified(expected, None, profile, validate)
    }

    pub(in crate::hub) fn publish_v2_verified(
        &self,
        expected: Option<&Profile>,
        verified_active: Option<&(String, Profile)>,
        profile: &Profile,
        validate: impl FnOnce(&std::path::Path) -> Result<(), HubError>,
    ) -> Result<(), HubError> {
        let game = self.require_writable_game_root()?;
        let catalog = self.profile_catalog();
        let installation = catalog.register_installation(&game)?;
        let ActiveRuntimeWrite { selected, active } =
            self.prepare_runtime_write(&catalog, &installation, expected, verified_active)?;
        // Rebuild the raw graph so external evidence is checked again.
        self.validate_generation_dependencies(profile)?;
        let profile_id = profile.id.as_deref().ok_or(ProfileError::PlanChanged)?;
        let previous =
            if let Some((runtime, _)) = active.as_ref().filter(|(_, old)| old.id == profile.id) {
                Some(runtime.clone())
            } else {
                let mut previous = None;
                for (id, _) in catalog.runtime_history(&installation, profile_id)? {
                    if !history::compacted(&catalog.runtime_root(&installation, &id))? {
                        catalog.verify_runtime(&installation, &id)?;
                        previous = Some(id);
                        break;
                    }
                }
                previous
            };
        let staged = catalog.build_snapshot(
            &installation,
            &game,
            profile,
            &self.store,
            previous.as_deref(),
        )?;
        let plugins = staged.plugins();
        self.validate_runtime_payload(&plugins)?;
        validate(&plugins)?;
        // Keep the selected snapshot authoritative if recording the last-used entries fails.
        if let Some((_, active)) = active.as_ref()
            && let Some(id) = active.id.as_deref()
        {
            catalog.save_snapshot(id, active)?;
        }
        let runtime_id = staged.publish()?;
        let commit = catalog.select_if_current(
            &installation,
            selected.as_ref(),
            RuntimeSelection {
                profile_id: profile_id.to_owned(),
                runtime_id: runtime_id.clone(),
            },
        )?;
        self.report_selection(commit);
        if let Some(previous_id) = previous.as_deref() {
            self.compact_superseded_runtime(&installation, previous_id, &runtime_id);
        }
        Ok(())
    }

    pub(in crate::hub) fn compact_superseded_runtime(
        &self,
        installation: &str,
        previous_id: &str,
        active_id: &str,
    ) {
        if previous_id == active_id {
            return;
        }
        let catalog = self.profile_catalog();
        let root = catalog.runtime_root(installation, previous_id);
        let result = (|| -> Result<(), ProfileError> {
            let active = catalog
                .active_snapshot(installation, false)?
                .map(|(id, _)| id);
            if active.as_deref() != Some(active_id) {
                return Ok(());
            }
            let snapshot = crate::profiles::generations::runtime_image::snapshot(&root, false)?;
            history::compact_superseded(&root, &snapshot, &self.store)
        })();
        if let Err(error) = result {
            self.logs().error(
                "Runtime selected; automatic history compaction deferred",
                &error,
            );
        }
    }

    pub(in crate::hub) fn report_selection(&self, commit: SelectionCommit) {
        if let Some(error) = commit.cleanup_error {
            self.logs().error(
                "Runtime selected. History marker cleanup will retry before switching away",
                &error,
            );
        }
    }
}

//! Build, validate and activate a v2 runtime snapshot.

use super::{Hub, HubError};
use crate::profiles::{
    Profile, ProfileError,
    catalog::{ProfileCatalog, RuntimeSelection, SelectionCommit},
    generations::{history, runtime_image::LoaderData},
};

impl Hub {
    pub(in crate::hub) fn publish_v2(
        &self,
        expected: Option<&Profile>,
        profile: &Profile,
        cancel: impl FnOnce() -> Result<(), HubError>,
    ) -> Result<(), HubError> {
        self.publish_v2_checked(expected, profile, false, |_| cancel())
    }

    pub(in crate::hub) fn publish_v2_checked(
        &self,
        expected: Option<&Profile>,
        profile: &Profile,
        migrate_loader_data: bool,
        validate: impl FnOnce(&std::path::Path) -> Result<(), HubError>,
    ) -> Result<(), HubError> {
        self.check_pending_install()?;
        let game = self.game_folder().ok_or(HubError::NoGameFolder)?;
        if self.game_running()? {
            return Err(HubError::GameRunning);
        }
        let catalog = self.profile_catalog();
        let installation = catalog.register_installation(&game)?;
        let selected = catalog.selected_launch(&installation)?;
        let active = catalog.active_snapshot(&installation, true)?;
        if active.as_ref().map(|(_, profile)| profile) != expected {
            return Err(ProfileError::PlanChanged.into());
        }
        self.validate_generation_dependencies(profile)?;
        let profile_id = profile.id.as_deref().ok_or(ProfileError::PlanChanged)?;
        let previous =
            if let Some((runtime, _)) = active.as_ref().filter(|(_, old)| old.id == profile.id) {
                Some(runtime.clone())
            } else if migrate_loader_data {
                None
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
            if migrate_loader_data {
                LoaderData::Legacy
            } else {
                LoaderData::Previous(previous.as_deref())
            },
        )?;
        let plugins = staged.plugins();
        self.validate_runtime_payload(&plugins)?;
        validate(&plugins)?;
        // Keep the selected snapshot authoritative if recording the last-used entries fails.
        if let Some((_, active)) = active.as_ref()
            && let Some(id) = active.id.as_deref()
        {
            catalog.set_entries(id, ProfileCatalog::entries_from(active))?;
        }
        let runtime_id = staged.publish()?;
        let commit = catalog.select_if_current(
            &installation,
            selected.as_ref(),
            RuntimeSelection {
                profile_id: profile_id.to_owned(),
                runtime_id,
            },
        )?;
        self.report_selection(commit);
        Ok(())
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

//! Confirmation-bound uninstall of one entry from a selected v2 runtime.
use std::path::{Path, PathBuf};

use super::{Hub, HubError, local_mods::protected_runtime_entry};
use crate::mods::InstalledMod;
use crate::profiles::{
    self, Profile, ProfileError,
    catalog::{DoorstopLaunch, ProfileCatalog, RuntimeSelection},
    generations::{FileDrift, Generation, runtime_image::LoaderData},
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeleteDrift {
    scope: DeleteSnapshot,
    files: Vec<PathBuf>,
}

impl DeleteDrift {
    /// Changed file paths relative to the selected runtime's Plugins directory.
    pub fn files(&self) -> &[PathBuf] {
        &self.files
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct DeleteSnapshot {
    installation: String,
    launch: DoorstopLaunch,
    runtime: String,
    generation: Generation,
    profile: Profile,
    index: usize,
    source_path: PathBuf,
    changes: Vec<FileDrift>,
}

impl Hub {
    pub fn delete_mod(&mut self, item: &InstalledMod) -> Result<usize, HubError> {
        self.delete_selected_mod(item, None)
    }

    pub fn delete_mod_with_drift(
        &mut self,
        item: &InstalledMod,
        confirmation: &DeleteDrift,
    ) -> Result<usize, HubError> {
        self.delete_selected_mod(item, Some(confirmation))
    }

    fn delete_selected_mod(
        &self,
        item: &InstalledMod,
        confirmation: Option<&DeleteDrift>,
    ) -> Result<usize, HubError> {
        let _lock = self.deployment_lock()?;
        self.require_generation_deployment()?;
        if self.game_running()? {
            return Err(HubError::GameRunning);
        }
        let snapshot = self.delete_snapshot(&item.source_path)?;
        if confirmation.is_some_and(|approved| approved.scope != snapshot) {
            return Err(ProfileError::PlanChanged.into());
        }
        let mut after = snapshot.profile.clone();
        after.entries.remove(snapshot.index);
        self.validate_generation_dependencies(&after)?;
        if confirmation.is_none() && !snapshot.changes.is_empty() {
            return Err(HubError::DeleteDrift(Box::new(DeleteDrift {
                files: snapshot
                    .changes
                    .iter()
                    .map(|file| file.path.clone())
                    .collect(),
                scope: snapshot,
            })));
        }
        self.publish_delete(&snapshot, &after)?;
        Ok(1)
    }

    fn delete_snapshot(&self, path: &Path) -> Result<DeleteSnapshot, HubError> {
        let catalog = self.profile_catalog();
        let installation = self.v2_installation()?.ok_or(HubError::ManagedByProfile)?;
        let launch = catalog
            .selected_launch(&installation)?
            .ok_or(HubError::ManagedByProfile)?;
        let (runtime, generation, profile) = catalog.snapshot_for_launch(&launch, false)?;
        let plugins = launch
            .preloader
            .ancestors()
            .nth(2)
            .ok_or(ProfileError::PlanChanged)?
            .join("plugins");
        let mut matches = profile.entries.iter().enumerate().filter(|(_, entry)| {
            profiles::entry_target(entry, &self.store, &plugins)
                .is_some_and(|target| crate::paths::same_target(&target, path))
        });
        let (index, entry) = matches.next().ok_or(HubError::ManagedByProfile)?;
        if protected_runtime_entry(entry) || matches.next().is_some() {
            return Err(HubError::ManagedByProfile);
        }
        let changes = generation.verify_delete(&plugins, entry, &self.store, path)?;
        Ok(DeleteSnapshot {
            installation,
            launch,
            runtime,
            generation,
            profile,
            index,
            source_path: path.to_owned(),
            changes,
        })
    }

    fn publish_delete(&self, before: &DeleteSnapshot, after: &Profile) -> Result<(), HubError> {
        let catalog = self.profile_catalog();
        let game = self.game_folder().ok_or(HubError::NoGameFolder)?;
        let installation = &before.installation;
        let profile_id = after.id.as_deref().ok_or(ProfileError::PlanChanged)?;
        let staged = catalog.build_snapshot(
            installation,
            &game,
            after,
            &self.store,
            LoaderData::Previous(Some(&before.runtime)),
        )?;
        self.validate_runtime_payload(&staged.plugins())?;
        let recheck = || {
            let current =
                self.delete_snapshot(&before.source_path)
                    .map_err(|error| match error {
                        HubError::Profile(error) => error,
                        _ => ProfileError::PlanChanged,
                    })?;
            if current != *before {
                return Err(ProfileError::PlanChanged);
            }
            Ok(())
        };
        recheck()?;
        // Keep the selected snapshot authoritative if recording the prior entries fails.
        catalog.set_entries(profile_id, ProfileCatalog::entries_from(&before.profile))?;
        let runtime_id = staged.publish()?;
        let commit = catalog.select_if_current_checked(
            installation,
            Some(&before.launch),
            RuntimeSelection {
                profile_id: profile_id.to_owned(),
                runtime_id,
            },
            recheck,
        )?;
        self.report_selection(commit);
        Ok(())
    }
}

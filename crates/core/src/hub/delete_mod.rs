//! Confirmation-bound uninstall of one or more entries from a selected v2 runtime.
use std::path::PathBuf;

use super::{Hub, HubError, LocalTarget, local_mods::protected_runtime_entry};
use crate::mods::InstalledMod;
use crate::profiles::{
    self, Profile, ProfileError,
    catalog::{DoorstopLaunch, RuntimeSelection},
    generations::{FileDrift, Generation},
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
    indices: std::collections::BTreeSet<usize>,
    paths: Vec<PathBuf>,
    changes: Vec<FileDrift>,
}

impl Hub {
    pub fn delete_mod(&self, item: &InstalledMod) -> Result<usize, HubError> {
        self.remove_local(std::slice::from_ref(&item.source_path), None, None)
    }

    pub fn delete_mod_with_drift(
        &self,
        item: &InstalledMod,
        confirmation: &DeleteDrift,
    ) -> Result<usize, HubError> {
        self.remove_local(
            std::slice::from_ref(&item.source_path),
            None,
            Some(confirmation),
        )
    }

    pub fn delete_selected_mods(
        &self,
        selected: &[LocalTarget],
        confirmation: Option<&DeleteDrift>,
    ) -> Result<usize, HubError> {
        let paths: Vec<_> = selected.iter().map(|target| target.path.clone()).collect();
        self.remove_local(&paths, Some(selected), confirmation)
    }

    fn remove_local(
        &self,
        paths: &[PathBuf],
        selected: Option<&[LocalTarget]>,
        confirmation: Option<&DeleteDrift>,
    ) -> Result<usize, HubError> {
        let _lock = self.deployment_lock()?;
        self.require_generation_deployment()?;
        if self.game_running()? {
            return Err(HubError::GameRunning);
        }
        let snapshot = self.delete_snapshot(paths)?;
        if let Some(targets) = selected {
            let indices =
                self.resolve_selection(&snapshot.profile, &self.plugins_dir()?, targets)?;
            if indices != snapshot.indices {
                return Err(ProfileError::PlanChanged.into());
            }
        }
        if confirmation.is_some_and(|approved| approved.scope != snapshot) {
            return Err(ProfileError::PlanChanged.into());
        }
        let mut after = snapshot.profile.clone();
        for &index in snapshot.indices.iter().rev() {
            after.entries.remove(index);
        }
        after.prune_mismatches();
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
        Ok(snapshot.indices.len())
    }

    fn delete_snapshot(&self, paths: &[PathBuf]) -> Result<DeleteSnapshot, HubError> {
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
        if paths.is_empty() {
            return Err(HubError::ManagedByProfile);
        }
        let targets: Vec<_> = profile
            .entries
            .iter()
            .map(|entry| profiles::entry_target(entry, &self.store, &plugins))
            .collect();
        let mut indices = std::collections::BTreeSet::new();
        let mut selected = Vec::new();
        for path in paths {
            let mut matches = targets.iter().enumerate().filter(|(_, target)| {
                target
                    .as_ref()
                    .is_some_and(|target| target == path || crate::paths::same_target(target, path))
            });
            let (index, _) = matches.next().ok_or(HubError::ManagedByProfile)?;
            let entry = &profile.entries[index];
            if protected_runtime_entry(entry) || matches.next().is_some() || !indices.insert(index)
            {
                return Err(HubError::ManagedByProfile);
            }
            selected.push((entry, path.as_path()));
        }
        let changes = generation.verify_delete(&plugins, &selected, &self.store)?;
        Ok(DeleteSnapshot {
            installation,
            launch,
            runtime,
            generation,
            profile,
            indices,
            paths: paths.to_vec(),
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
            Some(&before.runtime),
        )?;
        self.validate_runtime_payload(&staged.plugins())?;
        let recheck = || -> Result<(), ProfileError> {
            let launch = catalog
                .selected_launch(installation)?
                .ok_or(ProfileError::PlanChanged)?;
            if launch != before.launch {
                return Err(ProfileError::PlanChanged);
            }
            let (runtime, generation, profile) = catalog.snapshot_for_launch(&launch, false)?;
            if runtime != before.runtime
                || generation != before.generation
                || profile != before.profile
            {
                return Err(ProfileError::PlanChanged);
            }
            Ok(())
        };
        recheck()?;
        // Keep the selected snapshot authoritative if recording the prior entries fails.
        catalog.save_snapshot(profile_id, &before.profile)?;
        let runtime_id = staged.publish()?;
        let commit = catalog.select_if_current_checked(
            installation,
            Some(&before.launch),
            RuntimeSelection {
                profile_id: profile_id.to_owned(),
                runtime_id: runtime_id.clone(),
            },
            recheck,
        )?;
        self.report_selection(commit);
        self.compact_superseded_runtime(installation, &before.runtime, &runtime_id);
        Ok(())
    }
}

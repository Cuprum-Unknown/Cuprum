//! Confirmed removal of unreferenced, verified content library versions.
use super::*;
use crate::{
    profiles::{
        Profile,
        generations::{
            history::{self, HistoryCleanup},
            toggle,
        },
    },
    store::{StoreEntry, StoredMod},
};
use std::collections::BTreeSet;

type GcReferences = (Vec<PathBuf>, BTreeSet<(String, String)>);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoreGcCandidate {
    pub item: StoredMod,
    manifest: StoreEntry,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoreGcPlan {
    pub root: PathBuf,
    pub candidates: Vec<StoreGcCandidate>,
    pub history: Vec<HistoryCleanup>,
    pub reclaimable_bytes: u64,
    pub protected_versions: usize,
    pub game_roots: Vec<PathBuf>,
}

fn error(message: impl Into<String>) -> HubError {
    HubError::Plan(message.into())
}

fn add_profile(used: &mut BTreeSet<(String, String)>, profile: &Profile) {
    for entry in &profile.entries {
        used.insert((
            entry.mod_id.to_ascii_lowercase(),
            entry.version.to_ascii_lowercase(),
        ));
    }
}

impl Hub {
    fn gc_references(&self) -> Result<GcReferences, HubError> {
        self.check_pending_install()?;
        if !self.settings.store_path.trim().is_empty() {
            return Err(error("Cleanup is unavailable for a custom/shared Store"));
        }
        let game = self.game_folder().ok_or(HubError::NoGameFolder)?;
        if !self.generation_active()? {
            return Err(error("Select a v2 profile before cleaning unused versions"));
        }
        if self.game_running()? {
            return Err(HubError::GameRunning);
        }
        let mut roots = BTreeSet::new();
        roots.insert(game.canonicalize().map_err(HubError::Io)?);
        let mut used = BTreeSet::new();
        for set in self.localization_ledger()?.values() {
            for entry in set.values() {
                used.insert((entry.id(), super::localization::REVISION.into()));
            }
        }
        let catalog = self.profile_catalog();
        let state = catalog.load()?;
        for profile in state.profiles.values() {
            for entry in &profile.entries {
                used.insert((
                    entry.mod_id.to_ascii_lowercase(),
                    entry.version.to_ascii_lowercase(),
                ));
            }
        }
        for (installation, record) in &state.installations {
            let root = match record.game_root.canonicalize() {
                Ok(path) => path,
                Err(err) if err.kind() == io::ErrorKind::NotFound => record.game_root.clone(),
                Err(err) => return Err(HubError::Io(err)),
            };
            roots.insert(root);
            for (_, runtime) in catalog.all_runtimes(installation)? {
                add_profile(&mut used, runtime.profile());
            }
        }
        Ok((roots.into_iter().collect(), used))
    }

    fn history_cleanup(&self) -> Result<Vec<HistoryCleanup>, HubError> {
        let catalog = self.profile_catalog();
        let mut plans = vec![];
        for (installation, record) in catalog.load()?.installations {
            if record.game_root.exists()
                && crate::install::game_running(&record.game_root).map_err(HubError::Io)?
            {
                return Err(HubError::GameRunning);
            }
            let classified = catalog.classify_runtimes(&installation)?;
            for root in classified.orphaned {
                if let Some(plan) = HistoryCleanup::preview_removal(root)? {
                    plans.push(plan);
                }
            }
            let mut latest = BTreeSet::new();
            for (id, snapshot) in classified.live {
                let root = catalog.runtime_root(&installation, &id);
                let protected =
                    !history::compacted(&root)? && latest.insert(snapshot.profile().id.clone());
                if protected || classified.active.as_ref() == Some(&id) {
                    continue;
                }
                if let Some(plan) = HistoryCleanup::preview(root, snapshot, &self.store)? {
                    plans.push(plan);
                }
            }
        }
        plans.sort_by(|a, b| a.root.cmp(&b.root));
        Ok(plans)
    }

    pub fn preview_store_gc(&self) -> Result<StoreGcPlan, HubError> {
        let (roots, used) = self.gc_references()?;
        let mut plan = StoreGcPlan {
            root: self.store.root().to_owned(),
            candidates: vec![],
            history: self.history_cleanup()?,
            reclaimable_bytes: 0,
            protected_versions: 0,
            game_roots: roots,
        };
        for item in self.store.list().map_err(|e| error(e.to_string()))? {
            if used.contains(&(
                item.mod_id.to_ascii_lowercase(),
                item.version.to_ascii_lowercase(),
            )) {
                plan.protected_versions += 1;
                continue;
            }
            let manifest = match self.store.verified_gc_entry(&item) {
                Ok(entry) => entry,
                Err(_) => {
                    plan.protected_versions += 1;
                    continue;
                }
            };
            plan.reclaimable_bytes = plan.reclaimable_bytes.saturating_add(item.size_bytes);
            plan.candidates.push(StoreGcCandidate { item, manifest });
        }
        Ok(plan)
    }

    pub fn apply_store_gc(&self, confirmed: &StoreGcPlan) -> Result<usize, HubError> {
        let _lock = self.deployment_lock()?;
        let _guards = self
            .profile_catalog()
            .load()?
            .installations
            .values()
            .filter(|record| record.game_root.exists())
            .map(|record| toggle::doorstop_lock(&record.game_root))
            .collect::<Result<Vec<_>, _>>()?;
        if self.preview_store_gc()? != *confirmed {
            return Err(error("Cleanup preview changed; review again"));
        }
        for item in &confirmed.history {
            item.apply(&self.store)?;
        }
        let mut removed = 0;
        for candidate in &confirmed.candidates {
            // Re-read references after each removal; never sweep a newly referenced version.
            let (roots, used) = self.gc_references()?;
            if roots != confirmed.game_roots
                || used.contains(&(
                    candidate.item.mod_id.to_ascii_lowercase(),
                    candidate.item.version.to_ascii_lowercase(),
                ))
                || !self
                    .store
                    .verified_gc_entry(&candidate.item)
                    .is_ok_and(|entry| entry == candidate.manifest)
            {
                return Err(error(format!(
                    "Cleanup stopped after {removed} versions: references or payload changed"
                )));
            }
            self.store
                .remove(&candidate.item.mod_id, &candidate.item.version)
                .map_err(|e| error(format!("Cleanup stopped after {removed} versions: {e}")))?;
            removed += 1;
        }
        Ok(removed)
    }
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;
    #[test]
    fn cleanup_protects_disabled_and_historical_versions_and_rechecks_preview() {
        let root = crate::test_support::temp_dir("store-gc");
        let game = root.join("game");
        let plugins = game.join("BepInEx/plugins");
        fs::create_dir_all(&plugins).unwrap();
        let mut hub = Hub::open_at(root.join("app"));
        hub.settings.game_path = game.to_string_lossy().into_owned();
        let file = root.join("Sample.dll");
        fs::write(&file, b"content").unwrap();
        for id in [
            "old",
            "unused",
            "disabled",
            "late",
            "other-game",
            "modified",
        ] {
            hub.store.import_file(&file, id, "1", "local").unwrap();
        }
        let mut profile = Profile::new("Test");
        profile.active = true;
        profile.entries.push(crate::profiles::ProfileEntry {
            mod_id: "old".into(),
            version: "1".into(),
            source: Some("local".into()),
            ..Default::default()
        });
        fs::write(plugins.join("Sample.dll"), b"content").unwrap();
        crate::hub::profile_catalog::activate_profile_fixture(&hub, &profile);
        let before = hub.desktop_profile("Test").unwrap();
        let mut after = before.clone();
        after.entries.clear();
        hub.apply_generation_profile_change(&before, &after)
            .unwrap();
        let mut other = Profile::new("Other");
        other.entries.push(crate::profiles::ProfileEntry {
            mod_id: "disabled".into(),
            version: "1".into(),
            enabled: false,
            ..Default::default()
        });
        let catalog = hub.profile_catalog();
        let other_id = catalog.create_imported_profile(&other).unwrap();
        let mut second = Profile::new("Second");
        second.entries.push(crate::profiles::ProfileEntry {
            mod_id: "other-game".into(),
            version: "1".into(),
            ..Default::default()
        });
        let first_game = hub.settings.game_path.clone();
        let second_game = root.join("second-game");
        fs::create_dir(&second_game).unwrap();
        hub.settings.game_path = second_game.to_string_lossy().into_owned();
        crate::hub::profile_catalog::activate_profile_fixture(&hub, &second);
        hub.settings.game_path = first_game;
        fs::write(
            hub.store
                .resolve("modified", "1")
                .unwrap()
                .join("Sample.dll"),
            b"user file",
        )
        .unwrap();
        let preview = hub.preview_store_gc().unwrap();
        assert_eq!(preview.candidates.len(), 2);
        assert_eq!(preview.game_roots.len(), 2);
        other.entries.push(crate::profiles::ProfileEntry {
            mod_id: "late".into(),
            version: "1".into(),
            enabled: false,
            ..Default::default()
        });
        catalog
            .set_entries(
                &other_id,
                crate::profiles::catalog::ProfileCatalog::entries_from(&other),
            )
            .unwrap();
        assert!(hub.apply_store_gc(&preview).is_err());
        let preview = hub.preview_store_gc().unwrap();
        assert_eq!(preview.candidates.len(), 1);
        let corrupt = hub.app_data.join("Profiles-v2.json");
        let saved = fs::read(&corrupt).unwrap();
        fs::write(&corrupt, b"invalid").unwrap();
        assert!(hub.apply_store_gc(&preview).is_err());
        fs::write(corrupt, saved).unwrap();
        for name in [
            "Joint-deployment.json",
            "Links.json",
            "Deployment-roots.json",
        ] {
            fs::write(hub.app_data.join(name), b"untouched").unwrap();
        }
        let old = hub.app_data.join("Profiles/Old.json");
        fs::create_dir_all(old.parent().unwrap()).unwrap();
        fs::write(
            &old,
            br#"{"name":"Old","entries":[{"modId":"unused","version":"1"}]}"#,
        )
        .unwrap();
        assert!(!hub.joint_recovery_pending());
        hub.recover_joint_transaction().unwrap();
        assert_eq!(
            fs::read(hub.app_data.join("Joint-deployment.json")).unwrap(),
            b"untouched"
        );
        assert_eq!(hub.preview_store_gc().unwrap(), preview);
        let receipt = hub.app_data.join("Toggle-v2.json");
        fs::write(&receipt, b"pending").unwrap();
        assert!(hub.apply_store_gc(&preview).is_err());
        fs::remove_file(receipt).unwrap();
        assert_eq!(hub.apply_store_gc(&preview).unwrap(), 1);
        for id in ["old", "disabled", "late", "other-game", "modified"] {
            assert!(hub.store.resolve(id, "1").is_some());
        }
        assert!(hub.store.resolve("unused", "1").is_none());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn store_gc_succeeds_when_historical_game_folder_was_removed() {
        let root = crate::test_support::temp_dir("store-gc-missing-root");
        let game = root.join("game");
        fs::create_dir_all(game.join("BepInEx/plugins")).unwrap();
        let mut hub = Hub::open_at(root.join("app"));
        hub.settings.game_path = game.to_string_lossy().into_owned();
        let file = root.join("Sample.dll");
        fs::write(&file, b"content").unwrap();
        for id in ["active-mod", "other-game", "unused"] {
            hub.store.import_file(&file, id, "1", "local").unwrap();
        }
        let mut first = Profile::new("First");
        first.active = true;
        first.entries.push(crate::profiles::ProfileEntry {
            mod_id: "active-mod".into(),
            version: "1".into(),
            source: Some("local".into()),
            ..Default::default()
        });
        crate::hub::profile_catalog::activate_profile_fixture(&hub, &first);

        let mut second = Profile::new("Second");
        second.entries.push(crate::profiles::ProfileEntry {
            mod_id: "other-game".into(),
            version: "1".into(),
            source: Some("local".into()),
            ..Default::default()
        });
        let first_game = hub.settings.game_path.clone();
        let second_game = root.join("second-game");
        fs::create_dir(&second_game).unwrap();
        hub.settings.game_path = second_game.to_string_lossy().into_owned();
        crate::hub::profile_catalog::activate_profile_fixture(&hub, &second);
        hub.settings.game_path = first_game;

        fs::remove_dir_all(&second_game).unwrap();
        assert!(!second_game.exists());

        let preview = hub.preview_store_gc().unwrap();
        assert_eq!(preview.candidates.len(), 1);
        assert_eq!(preview.candidates[0].item.mod_id, "unused");
        assert_eq!(preview.game_roots.len(), 2);
        assert_eq!(hub.apply_store_gc(&preview).unwrap(), 1);
        assert!(hub.store.resolve("active-mod", "1").is_some());
        assert!(hub.store.resolve("other-game", "1").is_some());
        assert!(hub.store.resolve("unused", "1").is_none());
        fs::remove_dir_all(root).unwrap();
    }
}

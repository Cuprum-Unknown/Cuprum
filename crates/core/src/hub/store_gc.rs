//! Confirmed removal of unreferenced, verified content library versions.
use super::*;
use crate::{
    profiles::Profile,
    store::{StoreEntry, StoredMod},
};
use std::collections::BTreeSet;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoreGcCandidate {
    pub item: StoredMod,
    manifest: StoreEntry,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoreGcPlan {
    pub root: PathBuf,
    pub candidates: Vec<StoreGcCandidate>,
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
    fn gc_roots_path(&self) -> PathBuf {
        self.app_data.join("Deployment-roots.json")
    }

    fn recorded_game_roots(&self) -> Result<BTreeSet<PathBuf>, HubError> {
        let path = self.gc_roots_path();
        match fs::symlink_metadata(&path) {
            Ok(metadata) if !crate::paths::is_link(&metadata) && metadata.is_file() => Ok(
                serde_json::from_slice(&fs::read(&path).map_err(HubError::Io)?)?,
            ),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(BTreeSet::new()),
            Err(e) => Err(HubError::Io(e)),
            _ => Err(error("Invalid deployment roots registry")),
        }
    }

    pub(super) fn remember_deployment_root(&self, game: &Path) -> Result<(), HubError> {
        let mut roots = self.recorded_game_roots()?;
        let game = game.canonicalize().map_err(HubError::Io)?;
        if roots.insert(game) {
            crate::atomic::replace(&self.gc_roots_path(), &serde_json::to_vec(&roots)?)
                .map_err(HubError::Io)?;
        }
        Ok(())
    }

    fn gc_references(&self) -> Result<(Vec<PathBuf>, BTreeSet<(String, String)>), HubError> {
        self.check_pending_install()?;
        if !self.settings.store_path.trim().is_empty() {
            return Err(error("Cleanup is unavailable for a custom/shared Store"));
        }
        let game = self.game_folder().ok_or(HubError::NoGameFolder)?;
        if !self.generation_active()? {
            return Err(error(
                "Migrate the current deployment before cleaning unused versions",
            ));
        }
        if self.game_running()? {
            return Err(HubError::GameRunning);
        }
        let mut roots = self.recorded_game_roots()?;
        roots.insert(game.canonicalize().map_err(HubError::Io)?);
        let mut used = BTreeSet::new();
        let profiles = self.app_data.join("Profiles");
        let metadata = fs::symlink_metadata(&profiles).map_err(HubError::Io)?;
        if crate::paths::is_link(&metadata) || !metadata.is_dir() {
            return Err(error("Invalid Profiles directory"));
        }
        for child in fs::read_dir(&profiles).map_err(HubError::Io)? {
            let child = child.map_err(HubError::Io)?;
            let path = child.path();
            if path.extension().and_then(|ext| ext.to_str()) != Some("json") {
                continue;
            }
            let metadata = child.file_type().map_err(HubError::Io)?;
            if !metadata.is_file() {
                return Err(error(format!("Unreadable profile: {}", path.display())));
            }
            let name = path
                .file_stem()
                .and_then(|name| name.to_str())
                .ok_or_else(|| error("Invalid profile name"))?;
            let profile = self
                .profiles
                .load(name)
                .ok_or_else(|| error(format!("Unreadable profile: {name}")))?;
            add_profile(&mut used, &profile);
        }
        let links = LinkIndex::load(&self.app_data);
        links.check_loaded().map_err(HubError::Io)?;
        for (path, entry) in links.entries() {
            used.insert((
                entry.mod_id.to_ascii_lowercase(),
                entry.version.to_ascii_lowercase(),
            ));
            let plugin = Path::new(path)
                .parent()
                .ok_or_else(|| error("Invalid legacy link target"))?;
            let loader = plugin
                .parent()
                .ok_or_else(|| error("Invalid legacy link target"))?;
            if plugin
                .file_name()
                .is_none_or(|name| !name.eq_ignore_ascii_case("plugins"))
                || loader
                    .file_name()
                    .is_none_or(|name| !name.eq_ignore_ascii_case("bepinex"))
            {
                return Err(error(format!("Unknown legacy deployment root: {path}")));
            }
            let root = loader
                .parent()
                .ok_or_else(|| error("Invalid legacy deployment root"))?;
            roots.insert(root.canonicalize().map_err(HubError::Io)?);
        }
        for root in &roots {
            let deployment = GenerationStore::open(root)?;
            for generation in deployment.all_generations()? {
                add_profile(&mut used, generation.profile());
            }
        }
        Ok((roots.into_iter().collect(), used))
    }

    pub fn preview_store_gc(&self) -> Result<StoreGcPlan, HubError> {
        let (roots, used) = self.gc_references()?;
        let mut plan = StoreGcPlan {
            root: self.store.root().to_owned(),
            candidates: vec![],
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
        let _lock = self.thunderstore_apply_lock()?;
        if self.preview_store_gc()? != *confirmed {
            return Err(error("Cleanup preview changed; review again"));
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
        hub.profiles.save(&profile).unwrap();
        let migration = hub.preview_legacy_migration().unwrap();
        hub.apply_legacy_migration(&migration).unwrap();
        let before = hub.profiles.load("Test").unwrap();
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
        hub.profiles.save(&other).unwrap();
        let second_game = root.join("other-game");
        fs::create_dir_all(second_game.join("BepInEx/plugins")).unwrap();
        let mut second_profile = hub.profiles.prepare_generation_profile("Other").unwrap();
        second_profile.entries = vec![crate::profiles::ProfileEntry {
            mod_id: "other-game".into(),
            version: "1".into(),
            ..Default::default()
        }];
        GenerationStore::open(&second_game)
            .unwrap()
            .build(&second_profile, &hub.store)
            .unwrap();
        hub.remember_deployment_root(&second_game).unwrap();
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
        hub.profiles.save(&other).unwrap();
        assert!(hub.apply_store_gc(&preview).is_err());
        let preview = hub.preview_store_gc().unwrap();
        assert_eq!(preview.candidates.len(), 1);
        let corrupt = hub.app_data.join("Profiles/Corrupt.json");
        fs::write(&corrupt, b"invalid").unwrap();
        assert!(hub.apply_store_gc(&preview).is_err());
        fs::remove_file(corrupt).unwrap();
        let receipt = hub.app_data.join("Joint-deployment.json");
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
}

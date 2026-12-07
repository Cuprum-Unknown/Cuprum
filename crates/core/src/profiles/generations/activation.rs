//! Bind the game's fixed Plugins entry to a verified generation, retaining legacy files.

use super::*;

const ORIGINAL: &str = "legacy-plugins";
const MIGRATION: &str = "migration.json";

#[derive(Debug, PartialEq, Eq)]
pub struct MigrationPreview {
    entry: PathBuf,
    original: BTreeMap<PathBuf, OriginalEntry>,
    generation: Generation,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum OriginalEntry {
    Directory,
    File(String),
    Link(PathBuf),
}

#[derive(Debug, Serialize, Deserialize)]
struct Migration {
    entry: String,
}

impl MigrationPreview {
    pub fn plugins_directory(&self) -> &Path {
        &self.entry
    }

    pub fn generation(&self) -> &Generation {
        &self.generation
    }
}

impl GenerationStore {
    pub(crate) fn managed_installation(game: &Path) -> Result<bool, ProfileError> {
        let loader = paths::resolve_child(game, "BepInEx");
        let receipt = loader.join(DIRECTORY).join(MIGRATION);
        match fs::symlink_metadata(&receipt) {
            Ok(_) => (),
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(false),
            Err(error) => return at(&receipt, Err(error)),
        }
        let deployment = Self::open(game)?;
        require_directory(&deployment.root())?;
        let _: Migration = read_json(&deployment.root().join(MIGRATION))?;
        if deployment.active_id()?.is_some() {
            return Ok(true);
        }
        let backup = deployment.root().join(ORIGINAL);
        match fs::symlink_metadata(&backup) {
            Ok(_) => {
                return Err(invalid(
                    &backup,
                    "Plugins migration needs recovery before game launch or deployment",
                ));
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => (),
            Err(error) => return at(&backup, Err(error)),
        }
        require_directory(&deployment.entry())?;
        Ok(false)
    }

    pub fn active_id(&self) -> Result<Option<String>, ProfileError> {
        let entry = self.entry();
        let metadata = match fs::symlink_metadata(&entry) {
            Ok(metadata) => metadata,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return at(&entry, Err(error)),
        };
        if !paths::is_link(&metadata) && metadata.is_dir() {
            return Ok(None);
        }
        require_directory(&self.root())?;
        let target = at(&entry, entry.canonicalize())?;
        let id = target
            .strip_prefix(self.root())
            .ok()
            .and_then(|relative| {
                let parent = relative.parent()?;
                let id = parent.to_str()?;
                (valid_id(id, "generation") && relative.file_name()? == PLUGINS).then_some(id)
            })
            .ok_or_else(|| invalid(&entry, "Plugins does not point to a Cuprum generation"))?;
        require_directory(&self.generation_path(id)?)?;
        require_directory(&self.generation_path(id)?.join(PLUGINS))?;
        self.read_generation(id)?;
        Ok(Some(id.to_owned()))
    }

    pub fn activate(&self, current: &str, next: &Generation) -> Result<Generation, ProfileError> {
        let _lock = self.lock()?;
        if self.active_id()?.as_deref() != Some(current) {
            return Err(ProfileError::PlanChanged);
        }
        let generation = self.verify(next.id())?;
        if &generation != next {
            return Err(ProfileError::PlanChanged);
        }
        self.ensure_closed()?;
        if current != next.id() {
            self.ensure_mutable_saved(current)?;
            if self.active_id()?.as_deref() != Some(current) {
                return Err(ProfileError::PlanChanged);
            }
            let entry = self.entry();
            let target = self.generation_path(next.id())?.join(PLUGINS);
            self.publish_link(&entry, &target, true)?;
        }
        Ok(generation)
    }

    pub(crate) fn restore_missing_selector(
        &self,
        expected: &Generation,
    ) -> Result<(), ProfileError> {
        let _lock = self.lock()?;
        self.ensure_closed()?;
        let entry = self.entry();
        require_absent(&entry)?;
        let generation = self.verify(expected.id())?;
        if &generation != expected {
            return Err(ProfileError::PlanChanged);
        }
        let target = self.generation_path(expected.id())?.join(PLUGINS);
        self.publish_link(&entry, &target, false)
    }

    /// Only migrate a legacy directory whose entire contents equal the managed snapshot.
    pub fn preview_exact_migration(
        &self,
        generation: &str,
    ) -> Result<MigrationPreview, ProfileError> {
        let preview = self.preview_migration(generation)?;
        verify_plugins(
            &preview.entry,
            &preview.generation.units,
            &preview.generation.profile,
        )?;
        let target = self.generation_path(generation)?.join(PLUGINS);
        if preview.original != collect_original(&target)? {
            return Err(ProfileError::PlanChanged);
        }
        Ok(preview)
    }

    pub fn preview_migration(&self, generation: &str) -> Result<MigrationPreview, ProfileError> {
        let entry = self.entry();
        require_directory(&entry)?;
        require_absent(&self.root().join(ORIGINAL))?;
        Ok(MigrationPreview {
            original: collect_original(&entry)?,
            generation: self.verify(generation)?,
            entry,
        })
    }

    pub fn migrate(&self, confirmed: &MigrationPreview) -> Result<(), ProfileError> {
        let _lock = self.lock()?;
        let planned = self.preview_migration(confirmed.generation.id())?;
        if &planned != confirmed {
            return Err(ProfileError::PlanChanged);
        }
        let entry = &confirmed.entry;
        let name = entry
            .file_name()
            .and_then(|value| value.to_str())
            .ok_or_else(|| invalid(entry, "invalid Plugins name"))?;
        let receipt = self.root().join(MIGRATION);
        let data = serde_json::to_vec(&Migration {
            entry: name.to_owned(),
        })
        .map_err(io::Error::other);
        at(
            &receipt,
            crate::atomic::replace(&receipt, &at(&receipt, data)?),
        )?;
        self.ensure_closed()?;
        let backup = self.root().join(ORIGINAL);
        let target = self
            .generation_path(confirmed.generation.id())?
            .join(PLUGINS);
        at(entry, fs::rename(entry, &backup))?;
        if let Err(error) = self.publish_link(entry, &target, false) {
            let recovery = self.restore_original();
            return match recovery {
                Ok(true) => Err(error),
                Ok(false) => Err(invalid(
                    entry,
                    &format!(
                        "{error}; original Plugins preserved at {}",
                        backup.display()
                    ),
                )),
                Err(recovery) => Err(invalid(
                    entry,
                    &format!("{error}; restoring Plugins failed: {recovery}"),
                )),
            };
        }
        Ok(())
    }

    pub fn recover_migration(&self) -> Result<bool, ProfileError> {
        let _lock = self.lock()?;
        self.ensure_closed()?;
        let restored = self.restore_original()?;
        require_absent(&self.root().join(ORIGINAL))?;
        require_directory(&self.entry())?;
        Ok(restored)
    }

    fn restore_original(&self) -> Result<bool, ProfileError> {
        let backup = self.root().join(ORIGINAL);
        match fs::symlink_metadata(&backup) {
            Ok(_) => require_directory(&backup)?,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(false),
            Err(error) => return at(&backup, Err(error)),
        }
        let receipt = self.root().join(MIGRATION);
        let migration: Migration = read_json(&receipt)?;
        if !migration.entry.eq_ignore_ascii_case(PLUGINS) {
            return Err(invalid(&receipt, "invalid migration destination"));
        }
        if paths::find_child(&self.loader, PLUGINS).is_some() {
            return Ok(false);
        }
        let entry = self.loader.join(migration.entry);
        require_absent(&entry)?;
        at(&entry, fs::rename(&backup, &entry))?;
        sync_directory(&self.loader);
        sync_directory(&self.root());
        Ok(true)
    }

    fn entry(&self) -> PathBuf {
        paths::resolve_child(&self.loader, PLUGINS)
    }

    pub(super) fn ensure_closed(&self) -> Result<(), ProfileError> {
        if at(&self.game, crate::install::game_running(&self.game))? {
            return Err(invalid(
                &self.game,
                "close the game before switching deployments",
            ));
        }
        Ok(())
    }

    fn publish_link(&self, entry: &Path, target: &Path, replace: bool) -> Result<(), ProfileError> {
        let temporary = self.root().join(new_id("selector"));
        let expected = at(target, target.canonicalize())?;
        at(entry, update_link(&temporary, entry, target, replace))?;
        sync_directory(&self.loader);
        sync_directory(&self.root());
        if at(entry, entry.canonicalize())? != expected {
            return Err(invalid(
                entry,
                "Plugins points to an unexpected deployment after switching",
            ));
        }
        Ok(())
    }
}

pub(crate) fn collect_original(
    root: &Path,
) -> Result<BTreeMap<PathBuf, OriginalEntry>, ProfileError> {
    let mut result = BTreeMap::new();
    let mut pending = vec![PathBuf::new()];
    while let Some(relative) = pending.pop() {
        let directory = root.join(&relative);
        for entry in at(&directory, fs::read_dir(&directory))? {
            let child = at(&directory, entry)?;
            let path = child.path();
            let relative = relative.join(child.file_name());
            let metadata = at(&path, fs::symlink_metadata(&path))?;
            let evidence = if paths::is_link(&metadata) {
                OriginalEntry::Link(at(&path, fs::read_link(&path))?)
            } else if metadata.is_dir() {
                pending.push(relative.clone());
                OriginalEntry::Directory
            } else if metadata.is_file() {
                OriginalEntry::File(at(&path, store::hash_file(&path))?)
            } else {
                return Err(invalid(
                    &path,
                    "cannot verify a special file in the legacy Plugins directory",
                ));
            };
            result.insert(relative, evidence);
        }
    }
    Ok(result)
}

#[cfg(unix)]
fn update_link(temporary: &Path, entry: &Path, target: &Path, replace: bool) -> io::Result<()> {
    use std::os::unix::fs::symlink;
    if !replace {
        return symlink(target, entry);
    }
    symlink(target, temporary)?;
    let result = fs::rename(temporary, entry);
    if result.is_err() {
        let _ = fs::remove_file(temporary);
    }
    result
}

#[cfg(windows)]
fn update_link(temporary: &Path, entry: &Path, target: &Path, replace: bool) -> io::Result<()> {
    if replace {
        return junction::set(entry, target);
    }
    junction::create(temporary, target)?;
    let result = fs::rename(temporary, entry);
    if result.is_err() {
        let _ = fs::remove_dir(temporary);
    }
    result
}

#[cfg(all(test, any(target_os = "linux", windows)))]
mod tests {
    use super::*;
    use crate::profiles::{ProfileEntry, ProfileStore};
    use crate::test_support::temp_dir;

    #[test]
    fn migrates_and_switches_independent_generations_then_refuses_drift() {
        let root = temp_dir("cuprum-generations");
        let game = root.join("game");
        let plugins = game.join("BepInEx/plugins");
        fs::create_dir_all(&plugins).unwrap();
        fs::write(plugins.join("legacy.dll"), b"legacy").unwrap();
        let source = root.join("mod.dll");
        let store = Store::new(root.join("store"));
        fs::write(&source, b"one").unwrap();
        store.import_file(&source, "mod", "1", "local").unwrap();
        fs::write(&source, b"two").unwrap();
        store.import_file(&source, "mod", "2", "local").unwrap();
        let profiles = ProfileStore::new(root.join("app"));
        let mut profile = Profile::new("one");
        profile.entries.push(ProfileEntry {
            mod_id: "mod".into(),
            version: "1".into(),
            ..Default::default()
        });
        profiles.save(&profile).unwrap();
        let first = profiles.prepare_generation_profile("one").unwrap();
        let store_deploy = GenerationStore::open(&game).unwrap();
        let first = store_deploy.build(&first, &store).unwrap();
        profiles.rename("one", "renamed").unwrap();
        let mut second = profiles.prepare_generation_profile("renamed").unwrap();
        assert_eq!(first.profile().id, second.id);
        second.entries[0].version = "2".into();
        let second = store_deploy.build(&second, &store).unwrap();

        let preview = store_deploy.preview_migration(first.id()).unwrap();
        store_deploy.migrate(&preview).unwrap();
        assert_eq!(fs::read(plugins.join("mod.dll")).unwrap(), b"one");
        assert!(!plugins.join("legacy.dll").exists());
        assert_eq!(
            fs::read(store_deploy.root().join(ORIGINAL).join("legacy.dll")).unwrap(),
            b"legacy"
        );
        store_deploy.activate(first.id(), &second).unwrap();
        assert_eq!(fs::read(plugins.join("mod.dll")).unwrap(), b"two");
        store_deploy.activate(second.id(), &first).unwrap();
        assert_eq!(fs::read(plugins.join("mod.dll")).unwrap(), b"one");

        fs::write(plugins.join("mod.dll"), b"drift").unwrap();
        assert_eq!(
            fs::read(store.resolve("mod", "1").unwrap().join("mod.dll")).unwrap(),
            b"one"
        );
        store_deploy.activate(first.id(), &second).unwrap();
        assert!(store_deploy.activate(second.id(), &first).is_err());
        assert_eq!(
            store_deploy.active_id().unwrap().as_deref(),
            Some(second.id())
        );
        assert_eq!(store_deploy.history(second.profile()).unwrap().len(), 2);
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn interrupted_migration_restores_the_original_directory() {
        let root = temp_dir("cuprum-generation-recovery");
        let plugins = root.join("BepInEx/Plugins");
        fs::create_dir_all(&plugins).unwrap();
        let deployment = GenerationStore::open(&root).unwrap();
        let lock = deployment.lock().unwrap();
        let backup = deployment.root().join(ORIGINAL);
        fs::write(deployment.root().join(MIGRATION), br#"{"entry":"Plugins"}"#).unwrap();
        fs::write(plugins.join("local.dll"), b"original").unwrap();
        fs::rename(&plugins, &backup).unwrap();
        drop(lock);

        assert!(GenerationStore::managed_installation(&root).is_err());
        assert!(deployment.recover_migration().unwrap());
        assert_eq!(fs::read(plugins.join("local.dll")).unwrap(), b"original");
        assert!(!GenerationStore::managed_installation(&root).unwrap());
        fs::remove_dir_all(root).unwrap();
    }
}

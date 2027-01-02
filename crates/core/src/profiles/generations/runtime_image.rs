//! Stage v2 loaders and disposable game images before publishing them.
use super::*;

const GAME_EXE: &str = "CasualtiesUnknown.exe";
const PRELOADER: &str = "BepInEx.Preloader.dll";

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct RuntimeManifest {
    schema_version: u32,
    profile_id: String,
}

pub fn build(
    base: &Path,
    runtime_parent: &Path,
    profile: &Profile,
    store: &Store,
    previous_runtime: Option<&str>,
) -> Result<PathBuf, ProfileError> {
    let staged = materialize(
        base,
        runtime_parent,
        profile,
        store,
        previous_runtime,
        None,
        true,
    )?;
    let exe = staged.destination.join("game");
    staged.publish()?;
    Ok(paths::resolve_child(&exe, GAME_EXE))
}

pub(in crate::profiles) fn build_loader(
    base: &Path,
    runtime_parent: &Path,
    profile: &Profile,
    store: &Store,
    previous_runtime: Option<&str>,
    dev_mods_dir: Option<&Path>,
) -> Result<StagedRuntime, ProfileError> {
    materialize(
        base,
        runtime_parent,
        profile,
        store,
        previous_runtime,
        dev_mods_dir,
        false,
    )
}

pub(crate) struct StagedRuntime {
    path: PathBuf,
    destination: PathBuf,
    id: String,
    published: bool,
}

impl StagedRuntime {
    pub(crate) fn plugins(&self) -> PathBuf {
        self.path.join("game/BepInEx/plugins")
    }

    pub(crate) fn publish(mut self) -> Result<String, ProfileError> {
        require_absent(&self.destination)?;
        at(&self.path, fs::rename(&self.path, &self.destination))?;
        self.published = true;
        if let Some(parent) = self.destination.parent() {
            sync_directory(parent);
        }
        Ok(std::mem::take(&mut self.id))
    }
}

impl Drop for StagedRuntime {
    fn drop(&mut self) {
        if !self.published {
            let _ = links::remove_dir_all(&self.path);
        }
    }
}

fn materialize(
    base: &Path,
    runtime_parent: &Path,
    profile: &Profile,
    store: &Store,
    previous_runtime: Option<&str>,
    dev_mods_dir: Option<&Path>,
    copy_game: bool,
) -> Result<StagedRuntime, ProfileError> {
    let base = at(base, base.canonicalize())?;
    let runtime_parent = at(runtime_parent, runtime_parent.canonicalize())?;
    if paths::is_inside(&runtime_parent, &base) || paths::is_inside(&runtime_parent, store.root()) {
        return Err(invalid(
            &runtime_parent,
            "runtime parent overlaps the game or Store",
        ));
    }
    require_identity(profile)?;
    let previous_loader = previous_runtime
        .map(|id| runtime_loader(&runtime_parent, id, profile))
        .transpose()?;
    let previous_root = previous_runtime.map(|id| runtime_parent.join(id));
    let id = new_id("runtime");
    let staging = runtime_parent.join(format!(".{id}.staging"));
    let destination = runtime_parent.join(&id);
    at(&staging, fs::create_dir(&staging))?;
    let staged = StagedRuntime {
        path: staging,
        destination,
        id,
        published: false,
    };
    build_into(
        &base,
        &staged.path,
        profile,
        store,
        PreviousRuntime {
            loader: previous_loader.as_deref(),
            root: previous_root.as_deref(),
        },
        dev_mods_dir,
        copy_game,
    )?;
    if !copy_game {
        let marker = staged.path.join("unselected");
        at(&marker, crate::atomic::replace(&marker, b""))?;
    }
    Ok(staged)
}

pub(in crate::profiles) fn published_profile_id(
    parent: &Path,
    id: &str,
) -> Result<String, ProfileError> {
    if !valid_id(id, "runtime") {
        return Err(invalid(parent, "invalid previous runtime ID"));
    }
    let root = parent.join(id);
    require_directory(&root)?;
    let manifest = root.join(MANIFEST);
    let previous: RuntimeManifest = read_json(&manifest)?;
    if previous.schema_version != 2 || !valid_id(&previous.profile_id, "profile") {
        return Err(invalid(
            &manifest,
            "previous runtime belongs to a different profile or format",
        ));
    }
    Ok(previous.profile_id)
}

fn published_loader(parent: &Path, id: &str, profile_id: &str) -> Result<PathBuf, ProfileError> {
    if published_profile_id(parent, id)? != profile_id {
        return Err(invalid(parent, "runtime belongs to a different profile"));
    }
    if history::compacted(&parent.join(id))? {
        return Err(invalid(parent, "compacted history requires a rebuild"));
    }
    let game = parent.join(id).join("game");
    require_directory(&game)?;
    let loader = game.join("BepInEx");
    require_directory(&loader)?;
    Ok(loader)
}

pub(in crate::profiles) fn published_preloader(
    parent: &Path,
    id: &str,
    profile_id: &str,
) -> Result<PathBuf, ProfileError> {
    let loader = published_loader(parent, id, profile_id)?;
    require_directory(&loader.join(PLUGINS))?;
    let core = loader.join("core");
    require_directory(&core)?;
    let preloader = core.join(PRELOADER);
    require_file(&preloader)?;
    at(&preloader, preloader.canonicalize())
}

pub(in crate::profiles) fn installed_executable(game: &Path) -> Result<PathBuf, ProfileError> {
    require_directory(game)?;
    let exe = paths::resolve_child(game, GAME_EXE);
    require_file(&exe)?;
    Ok(exe)
}

pub(crate) fn snapshot(root: &Path, verify: bool) -> Result<Generation, ProfileError> {
    let generation: Generation = read_json(&root.join("deployment.json"))?;
    generation.validate_layout(root)?;
    if verify {
        verify_plugins_parallel(
            &root.join("game/BepInEx/plugins"),
            &generation.units,
            generation.profile(),
            &generation.dev_targets,
            true,
            &runtime_data::verify,
        )?;
    }
    Ok(generation)
}

pub(crate) fn snapshot_lightweight(root: &Path) -> Result<Generation, ProfileError> {
    let generation: Generation = read_json(&root.join("deployment.json"))?;
    generation.validate_layout(root)?;
    verify_plugins_parallel(
        &root.join("game/BepInEx/plugins"),
        &generation.units,
        generation.profile(),
        &generation.dev_targets,
        false,
        &runtime_data::verify_lightweight,
    )?;
    Ok(generation)
}

pub(crate) fn loader_core_matches(base: &Path, runtime_root: &Path) -> Result<bool, ProfileError> {
    let source_loader = paths::resolve_child(base, "BepInEx");
    require_directory(&source_loader)?;
    let source_core = paths::resolve_child(&source_loader, "core");
    require_directory(&source_core)?;
    let target_loader = runtime_root.join("game/BepInEx");
    require_directory(&target_loader)?;
    let target_core = target_loader.join("core");
    require_directory(&target_core)?;
    for name in ["config", "patchers"] {
        let dir = target_loader.join(name);
        require_directory(&dir)?;
        at(
            &dir,
            store::payload_inventory(&dir).map_err(io::Error::other),
        )?;
    }
    let (src_files, src_dirs) = at(
        &source_core,
        store::payload_inventory(&source_core).map_err(io::Error::other),
    )?;
    let (dst_files, dst_dirs) = at(
        &target_core,
        store::payload_inventory(&target_core).map_err(io::Error::other),
    )?;
    if src_dirs != dst_dirs || src_files != dst_files {
        return Ok(false);
    }
    for rel in src_files {
        let src = source_core.join(&rel);
        let dst = target_core.join(&rel);
        let src_meta = at(&src, fs::symlink_metadata(&src))?;
        let dst_meta = at(&dst, fs::symlink_metadata(&dst))?;
        if paths::is_link(&src_meta) || !src_meta.is_file() {
            return Err(invalid(&src, "a game image requires a regular file"));
        }
        if paths::is_link(&dst_meta) || !dst_meta.is_file() {
            return Err(invalid(&dst, "deployment has changed"));
        }
        if src_meta.len() != dst_meta.len()
            || at(&src, store::hash_file(&src))? != at(&dst, store::hash_file(&dst))?
        {
            return Ok(false);
        }
    }
    Ok(true)
}

fn runtime_loader(parent: &Path, id: &str, profile: &Profile) -> Result<PathBuf, ProfileError> {
    let profile_id = profile.id.as_deref().unwrap_or_default();
    let loader = published_loader(parent, id, profile_id)?;
    require_directory(&loader)?;
    Ok(loader)
}

struct PreviousRuntime<'a> {
    loader: Option<&'a Path>,
    root: Option<&'a Path>,
}

fn build_into(
    base: &Path,
    staging: &Path,
    profile: &Profile,
    store: &Store,
    previous: PreviousRuntime<'_>,
    dev_mods_dir: Option<&Path>,
    copy_game: bool,
) -> Result<(), ProfileError> {
    let previous_loader = previous.loader;
    let previous_root = previous.root;
    installed_executable(base)?;
    let source_loader = paths::resolve_child(base, "BepInEx");
    require_directory(&source_loader)?;
    let source_core = paths::resolve_child(&source_loader, "core");
    require_directory(&source_core)?;

    let game = staging.join("game");
    at(&game, fs::create_dir(&game))?;
    if copy_game {
        copy_game_files(base, &game, &source_loader)?;
    } else {
        require_file(&source_core.join(PRELOADER))?;
    }
    build_loader_tree(&source_core, &game, previous_loader)?;

    require_directory(&game.join("BepInEx"))?;
    let plugins = game.join("BepInEx").join(PLUGINS);
    let mut skipped_resources = BTreeSet::new();
    if let Some(prev) = previous_root
        && let Ok(old) = snapshot(prev, false)
        && old.profile.id == profile.id
    {
        for entry in old
            .profile
            .entries
            .iter()
            .filter(|e| e.enabled && mutable::is_resource(e))
        {
            let id = runtime_data::key(entry);
            if profile
                .entries
                .iter()
                .any(|e| e.enabled && mutable::is_resource(e) && runtime_data::key(e) == id)
            {
                skipped_resources.insert(id);
            }
        }
    }
    let generation = stage_plugins_with_skip(
        profile,
        |_| store,
        &new_id("generation"),
        &plugins,
        &skipped_resources,
        dev_mods_dir,
    )?;
    if let Some(root) = previous_root {
        runtime_data::inherit(root, staging, &generation, store, &skipped_resources)?;
    }
    cur_targets::apply_targets(staging, previous_root, profile, store)?;
    let record_path = staging.join("deployment.json");
    generation.write_manifest(&record_path)?;
    if read_json::<Generation>(&record_path)? != generation {
        return Err(invalid(
            &record_path,
            "deployment manifest changed during build",
        ));
    }
    generation.validate_layout(staging)?;
    verify_plugins_parallel(
        &plugins,
        &generation.units,
        generation.profile(),
        &generation.dev_targets,
        true,
        &|path, unit| runtime_data::verify_staged(path, unit, store),
    )?;
    let manifest = staging.join(MANIFEST);
    let record = RuntimeManifest {
        schema_version: 2,
        profile_id: profile.id.clone().unwrap_or_default(),
    };
    let bytes = at(
        &manifest,
        serde_json::to_vec_pretty(&record).map_err(io::Error::other),
    )?;
    at(&manifest, crate::atomic::replace(&manifest, &bytes))?;
    Ok(())
}

fn copy_game_files(base: &Path, game: &Path, source_loader: &Path) -> Result<(), ProfileError> {
    for entry in at(base, fs::read_dir(base))? {
        let entry = at(base, entry)?;
        let source = entry.path();
        if source == source_loader {
            continue;
        }
        let target = game.join(entry.file_name());
        let metadata = at(&source, source.symlink_metadata())?;
        if paths::is_link(&metadata) {
            return Err(invalid(&source, "a game image cannot copy a link"));
        }
        if metadata.is_dir() {
            links::copy_tree(&source, &target)?;
        } else {
            require_file(&source)?;
            links::copy_file(&source, &target)?;
        }
    }
    Ok(())
}

fn build_loader_tree(
    source_core: &Path,
    game: &Path,
    previous_loader: Option<&Path>,
) -> Result<(), ProfileError> {
    let loader = game.join("BepInEx");
    at(&loader, fs::create_dir(&loader))?;
    links::copy_tree(source_core, &loader.join("core"))?;
    for name in ["patchers", "config"] {
        let target = loader.join(name);
        if let Some(previous) = previous_loader {
            let source = paths::resolve_child(previous, name);
            match fs::symlink_metadata(&source) {
                Ok(_) => {
                    require_directory(&source)?;
                    links::copy_tree(&source, &target)?;
                    continue;
                }
                Err(error) if error.kind() == io::ErrorKind::NotFound => (),
                Err(error) => return at(&source, Err(error)),
            }
        }
        at(&target, fs::create_dir(&target))?;
    }
    let config = loader.join("config");

    // Keep BepInEx plugins updating after the game loads its first scene.
    let loader_config = config.join("BepInEx.cfg");
    match loader_config.try_exists() {
        Ok(true) => (),
        Ok(false) => at(
            &loader_config,
            fs::write(
                &loader_config,
                "[Chainloader]\nHideManagerGameObject = true\n",
            ),
        )?,
        Err(error) => return at(&loader_config, Err(error)),
    }

    Ok(())
}

fn require_file(path: &Path) -> Result<(), ProfileError> {
    let metadata = at(path, path.symlink_metadata())?;
    if metadata.is_file() && !paths::is_link(&metadata) {
        Ok(())
    } else {
        Err(invalid(path, "a game image requires a regular file"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::profiles::ProfileEntry;

    #[test]
    fn copies_game_and_profile_without_using_live_plugins_or_writable_state() {
        let root = crate::test_support::temp_dir("runtime-image");
        let base = root.join("base");
        let loader = base.join("BepInEx");
        let runtime = root.join("runtime");
        for folder in [
            loader.join("core"),
            loader.join("plugins"),
            loader.join("config"),
            runtime.clone(),
        ] {
            fs::create_dir_all(folder).unwrap();
        }
        fs::write(base.join(GAME_EXE), b"game").unwrap();
        fs::write(loader.join("core/BepInEx.dll"), b"loader").unwrap();
        fs::write(loader.join("plugins/foreign.dll"), b"foreign").unwrap();
        fs::write(loader.join("config/foreign.cfg"), b"private").unwrap();
        let input = root.join("Example.dll");
        fs::write(&input, b"plugin").unwrap();
        let store = Store::new(root.join("store"));
        store.import_file(&input, "example", "1", "local").unwrap();
        let mut profile = Profile::new("Example");
        profile.id = Some(new_id("profile"));
        profile.entries.push(ProfileEntry {
            mod_id: "example".into(),
            version: "1".into(),
            ..Default::default()
        });

        assert!(build(&base, &loader, &profile, &store, None).is_err());
        let app = build(&base, &runtime, &profile, &store, None).unwrap();
        let game = app.parent().unwrap();
        assert_eq!(fs::read(&app).unwrap(), b"game");
        assert_eq!(
            fs::read(game.join("BepInEx/plugins/Example.dll")).unwrap(),
            b"plugin"
        );
        assert!(!game.join("BepInEx/plugins/foreign.dll").exists());
        assert!(!game.join("BepInEx/config/foreign.cfg").exists());
        assert_eq!(
            fs::read_to_string(game.join("BepInEx/config/BepInEx.cfg")).unwrap(),
            "[Chainloader]\nHideManagerGameObject = true\n"
        );
        let mut other_profile = Profile::new("Other");
        other_profile.id = Some(new_id("profile"));
        let other_app = build(&base, &runtime, &other_profile, &store, None).unwrap();
        let other_game = other_app.parent().unwrap();
        assert_ne!(game, other_game);
        assert!(!other_game.join("BepInEx/plugins/Example.dll").exists());
        fs::write(game.join("BepInEx/config/example.cfg"), b"first profile").unwrap();
        assert!(!other_game.join("BepInEx/config/example.cfg").exists());
        let runtime_id = game
            .parent()
            .unwrap()
            .file_name()
            .unwrap()
            .to_str()
            .unwrap();
        assert!(build(&base, &runtime, &other_profile, &store, Some(runtime_id)).is_err());
        assert!(build(&base, &runtime, &profile, &store, Some("../base")).is_err());

        profile.name = "Renamed".into();
        profile.entries.clear();
        let updated = build(&base, &runtime, &profile, &store, Some(runtime_id)).unwrap();
        let updated_game = updated.parent().unwrap();
        let updated_config = updated_game.join("BepInEx/config/example.cfg");
        assert_eq!(fs::read(&updated_config).unwrap(), b"first profile");
        assert!(!updated_game.join("BepInEx/plugins/Example.dll").exists());
        fs::write(updated_config, b"new runtime").unwrap();
        assert_eq!(
            fs::read(game.join("BepInEx/config/example.cfg")).unwrap(),
            b"first profile"
        );
        assert!(game.parent().unwrap().join(MANIFEST).is_file());
        let deployed_dll = game.join("BepInEx/plugins/Example.dll");
        let stored_dll = store.resolve("example", "1").unwrap().join("Example.dll");
        assert!(links::same_file(&deployed_dll, &stored_dll).unwrap());
        assert!(fs::write(&deployed_dll, b"changed").is_err());
        assert_eq!(fs::read(&stored_dll).unwrap(), b"plugin");
        assert_eq!(
            fs::read(loader.join("config/foreign.cfg")).unwrap(),
            b"private"
        );
        links::remove_dir_all(&root).unwrap();
    }
}

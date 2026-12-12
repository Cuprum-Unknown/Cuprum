//! Materialize a disposable game image for validating independent launch.
use super::*;

const GAME_EXE: &str = "CasualtiesUnknown.exe";
const PRELOADER: &str = "BepInEx.Preloader.dll";

pub(crate) enum LoaderData<'a> {
    Previous(Option<&'a str>),
    Legacy,
}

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
    let (root, _) = materialize(
        base,
        runtime_parent,
        profile,
        store,
        LoaderData::Previous(previous_runtime),
        true,
    )?;
    Ok(paths::resolve_child(&root.join("game"), GAME_EXE))
}

pub(in crate::profiles) fn build_loader(
    base: &Path,
    runtime_parent: &Path,
    profile: &Profile,
    store: &Store,
    loader_data: LoaderData<'_>,
) -> Result<String, ProfileError> {
    let (_, id) = materialize(base, runtime_parent, profile, store, loader_data, false)?;
    Ok(id)
}

fn materialize(
    base: &Path,
    runtime_parent: &Path,
    profile: &Profile,
    store: &Store,
    loader_data: LoaderData<'_>,
    copy_game: bool,
) -> Result<(PathBuf, String), ProfileError> {
    let base = at(base, base.canonicalize())?;
    let runtime_parent = at(runtime_parent, runtime_parent.canonicalize())?;
    if paths::is_inside(&runtime_parent, &base) || paths::is_inside(&runtime_parent, store.root()) {
        return Err(invalid(
            &runtime_parent,
            "runtime parent overlaps the game or Store",
        ));
    }
    require_identity(profile)?;
    let (previous_loader, previous_root) = match loader_data {
        LoaderData::Previous(id) => (
            id.map(|id| runtime_loader(&runtime_parent, id, profile))
                .transpose()?,
            id.map(|id| runtime_parent.join(id)),
        ),
        LoaderData::Legacy => (Some(paths::resolve_child(&base, "BepInEx")), None),
    };
    let id = new_id("runtime");
    let staging = runtime_parent.join(format!(".{id}.staging"));
    let destination = runtime_parent.join(&id);
    at(&staging, fs::create_dir(&staging))?;
    let result = build_into(
        &base,
        &staging,
        profile,
        store,
        previous_loader.as_deref(),
        previous_root.as_deref(),
        copy_game,
    )
    .and_then(|()| {
        require_absent(&destination)?;
        at(&destination, fs::rename(&staging, &destination))
    });
    if result.is_err() {
        let _ = fs::remove_dir_all(&staging);
    }
    result?;
    sync_directory(&runtime_parent);
    Ok((destination, id))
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

pub(in crate::profiles) fn snapshot(root: &Path, verify: bool) -> Result<Generation, ProfileError> {
    let generation: Generation = read_json(&root.join("deployment.json"))?;
    if verify {
        verify_plugins(
            &root.join("game/BepInEx/plugins"),
            &generation.units,
            generation.profile(),
        )?;
    }
    Ok(generation)
}

fn runtime_loader(parent: &Path, id: &str, profile: &Profile) -> Result<PathBuf, ProfileError> {
    let profile_id = profile.id.as_deref().unwrap_or_default();
    let loader = published_loader(parent, id, profile_id)?;
    require_directory(&loader)?;
    Ok(loader)
}

fn build_into(
    base: &Path,
    staging: &Path,
    profile: &Profile,
    store: &Store,
    previous_loader: Option<&Path>,
    previous_root: Option<&Path>,
    copy_game: bool,
) -> Result<(), ProfileError> {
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

    let deployment = GenerationStore::open(&game)?;
    let generation = deployment.build(profile, store)?;
    if let Some(root) = previous_root {
        reject_occupied_targets(root, &generation)?;
    }
    let source = deployment.verified_plugins(generation.id())?;
    let target = game.join("BepInEx").join(PLUGINS);
    at(&target, fs::rename(source, &target))?;
    let snapshot = deployment.generation_path(generation.id())?.join(MANIFEST);
    at(
        &snapshot,
        fs::rename(&snapshot, staging.join("deployment.json")),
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
    at(&deployment.root(), fs::remove_dir_all(deployment.root()))?;
    Ok(())
}

/// A file the previous image does not deploy may sit anywhere in Plugins, but it may not
/// occupy a target the new image would take over.
fn reject_occupied_targets(previous: &Path, next: &Generation) -> Result<(), ProfileError> {
    let manifest = previous.join("deployment.json");
    if fs::symlink_metadata(&manifest).is_err() {
        return Ok(());
    }
    let snapshot: Generation = read_json(&manifest)?;
    let plugins = previous.join("game").join("BepInEx").join(PLUGINS);
    let unmanaged: BTreeSet<String> = verify_plugins_with(
        &plugins,
        &snapshot.units,
        snapshot.profile(),
        |_, _| Ok(()),
    )?
    .iter()
    .filter_map(|entry| entry.file_name())
    .map(|name| name.to_string_lossy().to_lowercase())
    .collect();
    for unit in &next.units {
        if unmanaged.contains(&unit.target.to_lowercase()) {
            return Err(ProfileError::OccupiedTarget(plugins.join(&unit.target)));
        }
    }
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
        fs::write(game.join("BepInEx/plugins/Example.dll"), b"changed").unwrap();
        assert_eq!(
            fs::read(store.resolve("example", "1").unwrap().join("Example.dll")).unwrap(),
            b"plugin"
        );
        assert_eq!(
            fs::read(loader.join("config/foreign.cfg")).unwrap(),
            b"private"
        );
        fs::remove_dir_all(root).unwrap();
    }
}

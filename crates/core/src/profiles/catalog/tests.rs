use super::*;

#[test]
fn selects_and_rolls_back_runtimes_per_installation_after_profile_rename() {
    let root = crate::test_support::temp_dir("profiles-v2");
    let app_data = root.join("app");
    let catalog = ProfileCatalog::new(&app_data);
    let store = Store::new(root.join("store"));
    let first_game = make_game(&root, "first");
    let second_game = make_game(&root, "second");
    let input = root.join("Example.dll");
    fs::write(&input, b"mod").unwrap();
    store.import_file(&input, "example", "1", "local").unwrap();

    assert!(catalog.load().unwrap().profiles.is_empty());
    let profile = catalog.create_profile("原版测试".into()).unwrap();
    let other_profile = catalog.create_profile("Second".into()).unwrap();
    catalog
        .set_entries(
            &profile,
            vec![ModVersion {
                mod_id: "example".into(),
                version: "1".into(),
                enabled: true,
                source: Some("local".into()),
                automatic: false,
                dependencies: Vec::new(),
                cur: None,
                metapack: false,
                no_plugin_unit: false,
            }],
        )
        .unwrap();

    let first = catalog.register_installation(&first_game).unwrap();
    let second = catalog.register_installation(&second_game).unwrap();
    assert_eq!(catalog.register_installation(&first_game).unwrap(), first);
    let first_runtime = catalog
        .build_runtime(&first, &profile, &store, None)
        .unwrap();
    assert!(catalog.selected_launch(&first).unwrap().is_none());
    let first_selection = RuntimeSelection {
        profile_id: profile.clone(),
        runtime_id: first_runtime,
    };
    let old_launch = catalog
        .select_runtime(&first, first_selection.clone())
        .unwrap();
    assert!(
        old_launch
            .preloader
            .parent()
            .unwrap()
            .parent()
            .unwrap()
            .join("plugins/Example.dll")
            .is_file()
    );

    assert_eq!(
        old_launch.executable,
        first_game
            .canonicalize()
            .unwrap()
            .join("CasualtiesUnknown.exe")
    );
    let runtime_game = old_launch.preloader.ancestors().nth(3).unwrap();
    assert!(!runtime_game.join("CasualtiesUnknown.exe").exists());
    assert!(
        !old_launch
            .executable
            .with_file_name("BepInEx")
            .join("plugins")
            .exists()
    );
    let configured = doorstop::active_target(&first_game).unwrap().unwrap();
    assert_eq!(configured, old_launch.target().unwrap());
    assert_eq!(
        fs::read(first_game.join("doorstop_config.ini.cuprum-original")).unwrap(),
        DOORSTOP_INI.as_bytes()
    );
    assert!(
        catalog
            .selected_for_game(&first_game.canonicalize().unwrap())
            .unwrap()
    );

    let second_runtime = catalog
        .build_runtime(&second, &other_profile, &store, None)
        .unwrap();
    let second_selection = RuntimeSelection {
        profile_id: other_profile.clone(),
        runtime_id: second_runtime,
    };
    let second_launch = catalog
        .select_runtime(&second, second_selection.clone())
        .unwrap();
    assert!(catalog.select_runtime(&first, second_selection).is_err());
    let wrong_profile = RuntimeSelection {
        profile_id: other_profile,
        runtime_id: first_selection.runtime_id.clone(),
    };
    assert!(catalog.select_runtime(&first, wrong_profile).is_err());
    assert_eq!(
        catalog.selected_launch(&first).unwrap(),
        Some(old_launch.clone())
    );

    catalog
        .rename_profile(&profile, "Custom — test run".into())
        .unwrap();
    catalog.set_entries(&profile, Vec::new()).unwrap();
    let updated_runtime = catalog
        .build_runtime(&first, &profile, &store, Some(&first_selection.runtime_id))
        .unwrap();
    let updated_launch = catalog
        .select_runtime(
            &first,
            RuntimeSelection {
                profile_id: profile.clone(),
                runtime_id: updated_runtime,
            },
        )
        .unwrap();
    assert!(
        !updated_launch
            .preloader
            .parent()
            .unwrap()
            .parent()
            .unwrap()
            .join("plugins/Example.dll")
            .exists()
    );
    assert_eq!(
        catalog.select_runtime(&first, first_selection).unwrap(),
        old_launch
    );

    let reopened = ProfileCatalog::new(&app_data);
    assert_eq!(reopened.selected_launch(&first).unwrap(), Some(old_launch));
    assert_eq!(
        reopened.selected_launch(&second).unwrap(),
        Some(second_launch)
    );
    let state = reopened.load().unwrap();
    assert_eq!(state.profiles[&profile].name, "Custom — test run");
    assert!(state.profiles[&profile].entries.is_empty());
    assert!(!app_data.join("Profiles").exists());
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn rejects_legacy_or_invalid_v2_data_without_replacing_it() {
    let root = crate::test_support::temp_dir("profiles-v2-schema");
    let catalog = ProfileCatalog::new(&root);
    for invalid in [
        r#"{"schemaVersion":1,"profiles":{},"installations":{}}"#,
        r#"{"schemaVersion":2,"profiles":{},"installations":{},"active":"main"}"#,
    ] {
        let path = root.join(FILE);
        fs::write(&path, invalid).unwrap();
        assert!(catalog.create_profile("main".into()).is_err());
        assert_eq!(fs::read_to_string(path).unwrap(), invalid);
    }
    fs::remove_dir_all(root).unwrap();
}

const DOORSTOP_INI: &str = "[General]\r\nenabled=true\r\ntarget_assembly=BepInEx\\core\\BepInEx.Preloader.dll\r\n[UnityMono]\r\ndebug_enabled=false\r\n";

fn make_game(root: &Path, name: &str) -> PathBuf {
    let game = root.join(name);
    fs::create_dir_all(game.join("BepInEx/core")).unwrap();
    fs::write(game.join("CasualtiesUnknown.exe"), name).unwrap();
    fs::write(game.join("BepInEx/core/BepInEx.Preloader.dll"), b"loader").unwrap();
    fs::write(game.join("doorstop_config.ini"), DOORSTOP_INI).unwrap();
    game
}

#[test]
fn converts_proton_paths_without_shell_parsing() {
    assert_eq!(
        proton_path("/home/player/My Mods/BepInEx/core/BepInEx.Preloader.dll").as_deref(),
        Some(r"Z:\home\player\My Mods\BepInEx\core\BepInEx.Preloader.dll")
    );
    assert!(proton_path("relative/path").is_none());
    assert!(proton_path("/home/player/invalid:name").is_none());
}

#[test]
fn new_directory_ids_are_short_and_old_ids_still_validate() {
    for (kind, prefix) in [("installation", "i-"), ("runtime", "r-")] {
        let compact = new_id(kind);
        assert_eq!(compact.len(), 18);
        assert!(compact.starts_with(prefix));
        assert!(valid_id(&compact, kind));
        assert!(valid_id(
            &format!("{kind}-000000000000000018eeb2ad0582802c-00004004-0000000000000001"),
            kind
        ));
        assert!(!valid_id(&format!("{prefix}../0000000000000"), kind));
    }
}

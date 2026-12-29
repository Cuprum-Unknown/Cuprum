use super::*;
use crate::metadata::parse_mods;
use crate::test_support::temp_dir;

fn catalogue(json: &str) -> Vec<MetadataMod> {
    parse_mods(json).unwrap()
}

#[test]
fn scans_directories_files_and_disabled_dlls() {
    let dir = temp_dir("mods-scan");
    let plugins = dir.join("BepInEx").join("Plugins");
    fs::create_dir_all(plugins.join("Pack")).unwrap();
    fs::write(plugins.join("Pack").join("PackCore.dll"), b"x").unwrap();
    fs::write(plugins.join("Pack").join("PackExtra.dll.disabled"), b"x").unwrap();
    fs::create_dir_all(plugins.join("Off")).unwrap();
    fs::write(plugins.join("Off").join("Off.dll.disabled"), b"x").unwrap();
    fs::write(plugins.join("Loose.dll"), b"x").unwrap();

    let metadata = catalogue(
        r#"[
            {"Id":"1","Name":"Pack Mod","Version":"2.0","DllNames":["PackCore"],"Author":"Pack Author"},
            {"Id":"2","Name":"Loose","Version":"1.0","DllNames":["Loose"],"Author":"Loose Author"}
        ]"#,
    );
    let mods = scan(&plugins, &metadata, &Catalogs::default(), &[]).unwrap();
    assert_eq!(mods.len(), 3);
    let pack = mods.iter().find(|item| item.name == "Pack Mod").unwrap();
    assert!(!pack.disabled);
    assert_eq!(pack.expected_version.as_deref(), Some("2.0"));
    assert_eq!(pack.author.as_deref(), Some("Pack Author"));
    assert_eq!(pack.dll_paths.len(), 2);
    let off = mods.iter().find(|item| item.name == "Off").unwrap();
    assert!(off.disabled);
    assert_eq!(off.status, ModStatus::Disabled);
    let loose = mods.iter().find(|item| item.name == "Loose").unwrap();
    assert!(!loose.disabled);
    assert_eq!(loose.expected_version.as_deref(), Some("1.0"));
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn preferred_dll_wins_over_alphabetical_order() {
    let dir = temp_dir("mods-preferred-dll");
    let pack = dir.join("Casualties-Together");
    fs::create_dir_all(pack.join("Together")).unwrap();
    fs::write(pack.join("CUCoreLib.dll"), b"x").unwrap();
    fs::write(pack.join("Together").join("CasualtiesMP.dll"), b"x").unwrap();

    let metadata = catalogue(
        r#"[
            {"Id":"1","Name":"CUCoreLib","Version":"1.1","DllNames":["CUCoreLib.dll"]},
            {"Id":"2","Name":"Casualties Together","Version":"5.5.3","DllNames":["CasualtiesMP.dll"]},
            {"Id":"3","Name":"CasualtiesMP","Version":"9.9","DllNames":["CasualtiesMP.dll"]}
        ]"#,
    );
    let default = build_mod(&pack, &metadata).unwrap();
    assert_eq!(default.name, "CUCoreLib");

    let ambiguous =
        build_mod_with_preferred(&pack, &metadata, &[String::from("CasualtiesMP")], None).unwrap();
    assert_eq!(ambiguous.expected_version.as_deref(), Some("9.9"));

    let preferred = build_mod_with_preferred(
        &pack,
        &metadata,
        &[String::from("CasualtiesMP")],
        Some("Casualties Together"),
    )
    .unwrap();
    assert_eq!(preferred.name, "Casualties Together");
    assert_eq!(preferred.expected_version.as_deref(), Some("5.5.3"));
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn uses_file_time_only_for_positive_update_evidence() {
    let dir = temp_dir("mods-status");
    let plugins = dir.join("Plugins");
    fs::create_dir_all(&plugins).unwrap();
    fs::write(plugins.join("Old.dll"), b"x").unwrap();
    fs::write(plugins.join("Future.dll"), b"x").unwrap();

    let metadata = catalogue(
        r#"[
            {"Id":"1","Name":"Old","Version":"1.0","DllNames":["Old"],"FileModifiedDate":"2000-01-01T00:00:00Z"},
            {"Id":"2","Name":"Future","Version":"1.0","DllNames":["Future"],"FileModifiedDate":"2999-01-01T00:00:00Z"}
        ]"#,
    );
    let mods = scan(&plugins, &metadata, &Catalogs::default(), &[]).unwrap();
    let old = mods.iter().find(|item| item.name == "Old").unwrap();
    let future = mods.iter().find(|item| item.name == "Future").unwrap();
    assert_eq!(old.status, ModStatus::UpToDate);
    assert_eq!(future.status, ModStatus::Unknown);
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn unmatched_mods_are_listed_without_a_catalogue_match() {
    let dir = temp_dir("mods-unmatched");
    let plugins = dir.join("Plugins");
    fs::create_dir_all(&plugins).unwrap();
    fs::write(plugins.join("UnknownThing.dll"), b"x").unwrap();

    let mods = scan(&plugins, &[], &Catalogs::default(), &[]).unwrap();
    assert_eq!(mods.len(), 1);
    assert_eq!(mods[0].name, "UnknownThing");
    assert_eq!(mods[0].status, ModStatus::Unlisted);
    assert!(mods[0].version_label().contains("No version"));
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn fills_missing_dependencies_but_not_disabled_mods() {
    let dir = temp_dir("mods-dependencies");
    let plugins = dir.join("Plugins");
    fs::create_dir_all(&plugins).unwrap();
    fs::write(plugins.join("CorePack.dll"), b"x").unwrap();
    fs::write(plugins.join("NeedsCore.dll"), b"x").unwrap();
    fs::write(plugins.join("Off.dll.disabled"), b"x").unwrap();

    let metadata = catalogue(
        r#"[
            {"Id":"1","Name":"CorePack","Version":"1.0","DllNames":["CorePack"]},
            {"Id":"2","Name":"NeedsCore","Version":"1.0","DllNames":["NeedsCore"]},
            {"Id":"3","Name":"Off","Version":"1.0","DllNames":["Off"]}
        ]"#,
    );
    let catalogs = Catalogs::default();
    let mods = scan(&plugins, &metadata, &catalogs, &[]).unwrap();
    assert!(mods.iter().all(|item| item.missing_dependencies.is_empty()));
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn compares_versions_and_ignores_placeholders() {
    assert_eq!(
        compare_update(Some("1.2.0"), Some("1.2.0.0"), None, None),
        ModStatus::UpToDate
    );
    assert_eq!(
        compare_update(Some("1.2.0.1"), Some("1.2.0"), None, None),
        ModStatus::UpToDate
    );
    assert_eq!(
        compare_update(Some("1.2.0"), Some("1.2.1"), None, None),
        ModStatus::OutOfDate
    );
    assert_eq!(
        compare_update(Some("0.0.0.0"), Some("1.0"), None, None),
        ModStatus::Unknown
    );
}

#[test]
fn missing_plugins_is_not_an_error_for_discovery() {
    let dir = temp_dir("mods-find-plugins");
    let game = dir.join("Game");
    fs::create_dir_all(&game).unwrap();
    assert!(find_plugins_dir(&game).is_none());
    fs::create_dir_all(game.join("BepInEx").join("Plugins")).unwrap();
    assert!(find_plugins_dir(&game).is_some());
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn plugins_dir_resolves_the_real_case_of_the_game_layout() {
    let dir = temp_dir("mods-plugins");
    let game = dir.join("Casualties Unknown");
    fs::create_dir_all(game.join("BepInEx").join("Plugins")).unwrap();
    let found = plugins_dir(&game).unwrap();
    assert_eq!(found, game.join("BepInEx").join("Plugins"));
    let _ = fs::remove_dir_all(dir);
}

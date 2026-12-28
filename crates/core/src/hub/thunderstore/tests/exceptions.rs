use super::*;

#[test]
fn force_preview_preserves_installed_library_and_rechecks_original_pin() {
    let mut fixture = Fixture::new();
    crate::hub::profile_catalog::activate_profile_fixture(&fixture.hub, &Profile::new("Default"));
    let initial = fixture.plan(None, vec![]).unwrap();
    fixture.hub.apply_generation_package(&initial).unwrap();
    let root = catalogue_package("Test", "Addon", "1.0.0", &["Test-Sample-1.0.0"]);
    save_catalogue(&fixture, std::slice::from_ref(&root));
    let plan = fixture
        .hub
        .preview_thunderstore_transaction("Test-Addon", "1.0.0")
        .unwrap();
    assert!(plan.can_force_install());
    assert!(
        fixture
            .hub
            .preview_compatible_thunderstore("Test-Addon", "1.0.0")
            .unwrap()
            .is_none()
    );
    let mut edited = plan.clone();
    edited.dependencies.clear();
    assert!(
        fixture
            .hub
            .apply_joint_with(&edited, |_| panic!("changed confirmation"))
            .is_err()
    );
    let addon = plan
        .after
        .entries
        .iter()
        .find(|e| e.source.as_deref() == Some("thunderstore:Test-Addon"))
        .unwrap();
    let archive = directories::archive(&fixture, &root);
    fixture
        .hub
        .apply_joint_with(&plan, |hub| {
            let staged = hub.stage_download(&archive, &hub.staging_root())?;
            let package = hub.plan_thunderstore(&root, &root.versions[0], &staged)?;
            assert_eq!(package.files.len(), 4);
            packages::import_package(&package, &hub.store)?;
            Ok(())
        })
        .unwrap();
    let active = fixture.hub.active_runtime(true).unwrap().unwrap().1;
    assert_eq!(active.entries, plan.after.entries);
    assert_eq!(addon.dependencies, ["Test-Sample-1.0.0"]);
    assert_eq!(active.accepted_mismatches, plan.after.accepted_mismatches);
    assert_eq!(active.accepted_mismatches.len(), 1);
    let hub = &mut fixture.hub;
    hub.validate_generation_dependencies(&active).unwrap();
    let mut unsigned = active.clone();
    unsigned.accepted_mismatches.clear();
    assert!(hub.validate_generation_dependencies(&unsigned).is_err());
    let item = |hub: &Hub, name: &str| {
        crate::mods::build_mod(&hub.plugins_dir().unwrap().join(name), &[]).unwrap()
    };
    let sample = item(hub, "Sample.dll");
    assert!(hub.set_mod_enabled(&sample, false).is_err());
    assert!(hub.delete_mod(&sample).is_err());
    let addon = item(hub, &root.mod_id());
    let data = addon.source_path.join("Structures/nested/Lab.txt");
    assert_eq!(fs::read(&data).unwrap(), b"lab");
    assert_eq!(hub.set_mod_enabled(&addon, false).unwrap(), 1);
    assert!(!data.exists());
    assert_eq!(hub.set_mod_enabled(&addon, true).unwrap(), 1);
    assert_eq!(fs::read(&data).unwrap(), b"lab");
    assert_eq!(hub.set_all_mods_enabled(false).unwrap(), 2);
    assert!(matches!(
        hub.set_mod_enabled(&addon, true),
        Err(HubError::Plan(_))
    ));
    assert_eq!(hub.set_all_mods_enabled(true).unwrap(), 2);

    let unrelated = fixture.root.join("Unrelated.dll");
    fs::write(&unrelated, DLL).unwrap();
    let local = hub.prepare_local_import(&unrelated).unwrap();
    hub.apply_package(&local).unwrap();
    assert_eq!(hub.delete_mod(&item(hub, "Unrelated.dll")).unwrap(), 1);
    hub.save_desktop_profile("Clean", false, false).unwrap();
    let ops = hub.plan_profile("Clean").unwrap();
    hub.apply_confirmed_profile("Clean", &ops).unwrap();
    assert!(
        hub.active_profile()
            .unwrap()
            .1
            .accepted_mismatches
            .is_empty()
    );

    let game = hub.game_folder().unwrap();
    let mut hub = Hub::open_at(fixture.root.join("app"));
    hub.settings.game_path = game.to_string_lossy().into_owned();
    let ops = hub.plan_profile("Default").unwrap();
    hub.apply_confirmed_profile("Default", &ops).unwrap();
    let restored = hub.active_runtime(true).unwrap().unwrap().1;
    assert_eq!(restored, active);
    let addon = item(&hub, &root.mod_id());
    assert_eq!(
        fs::read(
            addon
                .source_path
                .join("Structures/Abandoned Medbay.ms2.json")
        )
        .unwrap(),
        b"{}"
    );
    let targets = hub.local_targets();
    let selected = std::slice::from_ref(&targets[&addon.source_path]);
    assert_eq!(hub.set_selected_mods_enabled(selected, false).unwrap(), 1);
    let targets = hub.local_targets();
    assert_eq!(
        hub.set_selected_mods_enabled(std::slice::from_ref(&targets[&addon.source_path]), true)
            .unwrap(),
        1
    );
    assert_eq!(hub.delete_mod(&addon).unwrap(), 1);
    assert!(
        hub.active_profile()
            .unwrap()
            .1
            .accepted_mismatches
            .is_empty()
    );
}

#[test]
fn installed_cur_bepinex_mod_allows_subsequent_thunderstore_and_cur_previews() {
    let fixture = Fixture::new();
    fixture.write_bepinex([5, 4, 23, 5]);
    let mut profile = Profile::new("Default");
    let cur_entry = crate::profiles::ProfileEntry {
        mod_id: "cur.test.cooking".into(),
        version: "1.0.0".into(),
        source: Some("cur:test/cooking".into()),
        dependencies: vec!["bepinex>=5.0.0,<6.0.0".into()],
        cur: Some(Default::default()),
        ..Default::default()
    };
    let stub = fixture.root.join("cooking-stub");
    fs::create_dir_all(&stub).unwrap();
    fs::write(stub.join("Cooking.dll"), DLL).unwrap();
    fixture
        .hub
        .store
        .import_dir(
            &stub,
            &cur_entry.mod_id,
            &cur_entry.version,
            cur_entry.source.as_deref().unwrap(),
        )
        .unwrap();
    profile.entries.push(cur_entry);
    crate::hub::profile_catalog::activate_profile_fixture(&fixture.hub, &profile);

    let ts_pack = catalogue_package("BepInEx", "BepInExPack", BEPINEX_PACK_VERSION, &[]);
    let ts_lib = catalogue_package(
        "Jimmyking",
        "CUCoreLib",
        "1.2.1",
        &[&format!("{BEPINEX_PACK}-{BEPINEX_PACK_VERSION}")],
    );
    save_catalogue(&fixture, &[ts_pack, ts_lib]);

    // 1. Subsequent Thunderstore preview sees BepInEx version for already-installed CUR mod.
    let ts_plan = fixture
        .hub
        .preview_thunderstore_transaction("Jimmyking-CUCoreLib", "1.2.1")
        .unwrap();
    assert_eq!(ts_plan.pending_mismatches().count(), 0);
    assert!(ts_plan.dependencies.iter().any(|edge| {
        edge.requirement == "bepinex>=5.0.0,<6.0.0"
            && matches!(
                edge.state,
                crate::transactions::DependencyState::ExternalVerified { .. }
            )
    }));

    // 2. Subsequent local CUR preview without its own bepinex dependency still validates the installed one.
    let other_path = fixture.root.join("other.json");
    fs::write(
        &other_path,
        serde_json::to_vec(&serde_json::json!({
            "schema_version": 3,
            "package": {
                "id": "cur:local/test/other",
                "version": "1.0.0",
                "revision": 1,
                "kind": "mod",
                "name": "Other",
                "upstream": "https://github.com/test/other",
                "license": "MIT"
            },
            "sources": [{
                "id": "release",
                "kind": "file",
                "filename": "Other.dll",
                "origin": {
                    "type": "https",
                    "url": "https://github.com/test/other/releases/download/v1.0.0/Other.dll"
                },
                "sha256": "c".repeat(64)
            }],
            "install": [{
                "from": "release",
                "target": "plugins"
            }]
        }))
        .unwrap(),
    )
    .unwrap();
    let cur_plan = fixture.hub.preview_cur_local_recipe(&other_path).unwrap();
    assert_eq!(cur_plan.pending_mismatches().count(), 0);

    // 3. CUR mod pulling a new Thunderstore dependency satisfies BepInEx-BepInExPack via runtime.
    let cross_path = fixture.root.join("delight.json");
    fs::write(
        &cross_path,
        serde_json::to_vec(&serde_json::json!({
            "schema_version": 3,
            "package": {
                "id": "cur:local/test/delight",
                "version": "2.2.0",
                "revision": 1,
                "kind": "mod",
                "name": "Delight",
                "upstream": "https://github.com/test/delight",
                "license": "MIT"
            },
            "relations": {
                "depends": [
                    "bepinex>=5.0.0,<6.0.0",
                    "thunderstore:Jimmyking-CUCoreLib>=1.2.0"
                ]
            },
            "sources": [{
                "id": "release",
                "kind": "file",
                "filename": "Delight.dll",
                "origin": {
                    "type": "https",
                    "url": "https://github.com/test/delight/releases/download/v2.2.0/Delight.dll"
                },
                "sha256": "d".repeat(64)
            }],
            "install": [{
                "from": "release",
                "target": "plugins"
            }]
        }))
        .unwrap(),
    )
    .unwrap();
    let cross_plan = fixture.hub.preview_cur_local_recipe(&cross_path).unwrap();
    assert_eq!(cross_plan.pending_mismatches().count(), 0);
    assert!(cross_plan.after.entries.iter().any(|entry| {
        entry.source.as_deref() == Some("thunderstore:Jimmyking-CUCoreLib")
            && entry.version == "1.2.1"
    }));
    assert!(!cross_plan.after.entries.iter().any(|entry| {
        entry
            .source
            .as_deref()
            .is_some_and(|src| src.eq_ignore_ascii_case("thunderstore:BepInEx-BepInExPack"))
    }));
}

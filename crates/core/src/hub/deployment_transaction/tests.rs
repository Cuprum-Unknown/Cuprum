use super::*;
use crate::profiles::ProfileEntry;

#[test]
fn journal_recovers_both_sides_of_activation() {
    let root = crate::test_support::temp_dir("joint-journal");
    let game = root.join("game");
    let plugins = game.join("BepInEx/plugins");
    fs::create_dir_all(&plugins).unwrap();
    let mut hub = Hub::open_at(root.join("app"));
    hub.settings.game_path = game.to_string_lossy().into_owned();
    let source = root.join("Test.dll");
    fs::write(&source, b"old").unwrap();
    hub.store
        .import_file(&source, "test", "1", "local")
        .unwrap();
    fs::write(&source, b"new").unwrap();
    hub.store
        .import_file(&source, "test", "2", "local")
        .unwrap();
    fs::write(plugins.join("Test.dll"), b"old").unwrap();
    let mut profile = Profile::new("Test");
    profile.active = true;
    profile.entries.push(ProfileEntry {
        mod_id: "test".into(),
        version: "1".into(),
        source: Some("local".into()),
        ..Default::default()
    });
    hub.profiles.save(&profile).unwrap();
    let before = hub.profiles.prepare_generation_profile("Test").unwrap();
    let mut after = before.clone();
    after.entries[0].version = "2".into();
    let deployment = GenerationStore::open(&game).unwrap();
    let old = deployment.build(&before, &hub.store).unwrap();
    let next = deployment.build(&after, &hub.store).unwrap();
    let receipt = JointReceipt {
        previous_target: None,
        game,
        store: hub.store.root().to_owned(),
        old: old.id().into(),
        next: next.id().into(),
        before: before.clone(),
        after: after.clone(),
    };
    let write_receipt = || {
        crate::atomic::replace(
            &hub.joint_receipt_path(),
            &serde_json::to_vec(&receipt).unwrap(),
        )
        .unwrap()
    };
    deployment
        .migrate(&deployment.preview_exact_migration(old.id()).unwrap())
        .unwrap();
    write_receipt();
    #[cfg(windows)]
    fs::remove_dir(&plugins).unwrap();
    #[cfg(unix)]
    fs::remove_file(&plugins).unwrap();
    hub.recover_joint_transaction().unwrap();
    assert_eq!(hub.profiles.load("Test"), Some(before));
    assert_eq!(deployment.active_id().unwrap().as_deref(), Some(old.id()));
    assert_eq!(
        fs::read(
            receipt
                .game
                .join("BepInEx/.cuprum-deployments/legacy-plugins/Test.dll")
        )
        .unwrap(),
        b"old"
    );
    write_receipt();
    deployment.activate(old.id(), &next).unwrap();
    hub.recover_joint_transaction().unwrap();
    assert_eq!(hub.profiles.load("Test"), Some(after));
    assert_eq!(fs::read(plugins.join("Test.dll")).unwrap(), b"new");
    assert!(!hub.joint_recovery_pending());
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn legacy_migration_preserves_loose_files_and_rejects_changed_preview() {
    let root = crate::test_support::temp_dir("legacy-adopt");
    let game = root.join("game");
    let plugins = game.join("BepInEx/plugins");
    fs::create_dir_all(plugins.join("Loose/empty")).unwrap();
    fs::create_dir_all(plugins.join("EmptyResource/slot")).unwrap();
    fs::write(plugins.join("Loose/one.dll"), b"one").unwrap();
    fs::write(plugins.join("Standalone.dll"), b"two").unwrap();
    fs::write(plugins.join("unknown.txt"), b"keep").unwrap();
    fs::write(plugins.join("Disabled.dll.disabled"), b"disabled").unwrap();
    let mut hub = Hub::open_at(root.join("app"));
    hub.settings.game_path = game.to_string_lossy().into_owned();
    let mut profile = Profile::new("Test");
    profile.active = true;
    hub.profiles.save(&profile).unwrap();
    let stale = hub.preview_legacy_migration().unwrap();
    fs::write(plugins.join("unknown.txt"), b"changed").unwrap();
    assert!(hub.apply_legacy_migration(&stale).is_err());
    let inventory = profiles::generations::collect_original(&plugins).unwrap();
    let confirmed = hub.preview_legacy_migration().unwrap();
    assert_eq!(confirmed.additions.len(), 5);
    hub.apply_legacy_migration(&confirmed).unwrap();
    assert_eq!(
        profiles::generations::collect_original(&plugins).unwrap(),
        inventory
    );
    assert!(GenerationStore::managed_installation(&hub.game_folder().unwrap()).unwrap());
    assert!(!hub.joint_recovery_pending());
    assert_eq!(hub.profiles.load("Test").unwrap().entries.len(), 5);
    fs::remove_dir_all(root).unwrap();
}

#[test]
#[ignore = "requires explicitly prepared disposable game and app-data fixture"]
fn legacy_migration_real_copy() {
    let root = PathBuf::from(std::env::var_os("CUPRUM_MIGRATION_FIXTURE").unwrap());
    assert!(root.join("disposable-fixture").is_file());
    let game = root.join("game");
    let plugins = game.join("BepInEx/plugins");
    let inventory = profiles::generations::collect_original(&plugins).unwrap();
    let bridge = plugins.join("CuprumBridge/CuprumBridge.Core.dll");
    assert_eq!(
        crate::mods::bridge_protocol(&bridge),
        Some((
            crate::bridge::proto::PROTO_MAJOR,
            crate::bridge::proto::PROTO_MINOR
        ))
    );
    let mut hub = Hub::open_at(root.join("app"));
    hub.settings.game_path = game.to_string_lossy().into_owned();
    hub.settings.store_path = String::new();
    hub.store = crate::store::Store::new(root.join("app/Store"));
    let preview = hub.preview_legacy_migration().unwrap();
    eprintln!("Legacy fixture: {} new units", preview.additions.len());
    hub.apply_legacy_migration(&preview).unwrap();
    assert_eq!(
        profiles::generations::collect_original(&plugins).unwrap(),
        inventory
    );
    assert!(GenerationStore::managed_installation(&hub.game_folder().unwrap()).unwrap());
    assert!(!hub.joint_recovery_pending());
    let profile = hub.active_profile().unwrap().1;
    assert!(
        profile.entries.iter().any(|entry| entry.enabled
            && entry.source.as_deref().is_some_and(
                |source| source.eq_ignore_ascii_case("thunderstore:Jimmyking-CUCoreLib")
            )
            && entry.version == "1.1.0")
            || hub.verified_profile_provider(&profile, "Jimmyking-CUCoreLib", "1.1.0")
    );
    hub.validate_generation_dependencies(&profile).unwrap();
    // Re-install the same actual Bridge package through the new transaction path.
    let archive = root.join("bridge.zip");
    {
        use std::io::Write;
        let mut zip = zip::ZipWriter::new(fs::File::create(&archive).unwrap());
        for name in ["CuprumBridge.Core.dll", "CuprumBridge.Plugin.dll"] {
            zip.start_file(name, zip::write::SimpleFileOptions::default())
                .unwrap();
            zip.write_all(&fs::read(plugins.join("CuprumBridge").join(name)).unwrap())
                .unwrap();
        }
        zip.finish().unwrap();
    }
    let new_resource = plugins.join("CustomSprites/verification-resource.txt");
    fs::write(&new_resource, b"runtime data").unwrap();
    hub.install_bridge(&archive).unwrap();
    assert_eq!(fs::read(&new_resource).unwrap(), b"runtime data");
    let actual = profiles::generations::collect_original(&plugins).unwrap();
    for (path, expected) in &inventory {
        if matches!(expected, profiles::generations::OriginalEntry::File(_)) {
            assert_eq!(
                crate::store::hash_file(&plugins.join(path)).unwrap(),
                match expected {
                    profiles::generations::OriginalEntry::File(hash) => hash.clone(),
                    _ => unreachable!(),
                }
            );
        }
        if matches!(expected, profiles::generations::OriginalEntry::Directory) {
            assert!(plugins.join(path).is_dir());
        }
    }
    assert!(!actual.is_empty());
}

#[cfg(unix)]
#[test]
fn migration_refuses_symlink_without_touching_original() {
    let root = crate::test_support::temp_dir("legacy-symlink");
    let game = root.join("game");
    let plugins = game.join("BepInEx/plugins");
    fs::create_dir_all(&plugins).unwrap();
    let outside = root.join("outside.dll");
    fs::write(&outside, b"outside").unwrap();
    std::os::unix::fs::symlink(&outside, plugins.join("linked.dll")).unwrap();
    let mut hub = Hub::open_at(root.join("app"));
    hub.settings.game_path = game.to_string_lossy().into_owned();
    let mut profile = Profile::new("Test");
    profile.active = true;
    hub.profiles.save(&profile).unwrap();
    assert!(hub.preview_legacy_migration().is_err());
    assert_eq!(fs::read(&outside).unwrap(), b"outside");
    assert!(!hub.joint_recovery_pending());
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn migration_rejects_modified_managed_payload_before_activation() {
    let root = crate::test_support::temp_dir("legacy-drift");
    let game = root.join("game");
    let plugins = game.join("BepInEx/plugins");
    fs::create_dir_all(&plugins).unwrap();
    let mut hub = Hub::open_at(root.join("app"));
    hub.settings.game_path = game.to_string_lossy().into_owned();
    let source = root.join("Test.dll");
    fs::write(&source, b"expected").unwrap();
    hub.store
        .import_file(&source, "test", "1", "local")
        .unwrap();
    fs::write(plugins.join("Test.dll"), b"drift").unwrap();
    let mut profile = Profile::new("Test");
    profile.active = true;
    profile.entries.push(ProfileEntry {
        mod_id: "test".into(),
        version: "1".into(),
        source: Some("local".into()),
        ..Default::default()
    });
    hub.profiles.save(&profile).unwrap();
    let preview = hub.preview_legacy_migration().unwrap();
    assert!(hub.apply_legacy_migration(&preview).is_err());
    assert_eq!(fs::read(plugins.join("Test.dll")).unwrap(), b"drift");
    assert!(!hub.joint_recovery_pending());
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn v2_keeps_configuration_when_updating_switching_and_rolling_back() {
    let root = crate::test_support::temp_dir("v2-runtime-config");
    let game = root.join("game");
    fs::create_dir(&game).unwrap();
    let mut hub = Hub::open_at(root.join("app"));
    hub.settings.game_path = game.to_string_lossy().into_owned();
    let source = root.join("Sample.dll");
    fs::write(&source, b"sample").unwrap();
    hub.store
        .import_file(&source, "sample", "1", "local")
        .unwrap();
    let mut profile = Profile::new("Test");
    profile.entries.push(ProfileEntry {
        mod_id: "sample".into(),
        version: "1".into(),
        ..Default::default()
    });
    crate::hub::profile_catalog::activate_profile_fixture(&hub, &profile);
    let first_plugins = hub.plugins_dir().unwrap();
    let first_config = first_plugins.with_file_name("config").join("sample.cfg");
    fs::write(&first_config, b"first").unwrap();

    hub.set_all_mods_enabled(false).unwrap();
    let second_plugins = hub.plugins_dir().unwrap();
    let second_config = second_plugins.with_file_name("config").join("sample.cfg");
    assert_eq!(first_plugins, second_plugins);
    assert_eq!(fs::read(&second_config).unwrap(), b"first");
    assert!(!second_plugins.join("Sample.dll").exists());
    fs::write(&second_config, b"updated").unwrap();

    assert!(hub.joint_rollback_candidates().unwrap().is_empty());
    hub.set_all_mods_enabled(true).unwrap();
    let item = crate::mods::build_mod(&second_plugins.join("Sample.dll"), &[]).unwrap();
    hub.delete_mod(&item).unwrap();
    assert!(!hub.plugins_dir().unwrap().join("Sample.dll").exists());
    let previous = hub.joint_rollback_candidates().unwrap().remove(0);
    hub.rollback_joint_generation(previous.id(), previous.profile())
        .unwrap();
    let plugins = hub.plugins_dir().unwrap();
    assert!(plugins.join("Sample.dll").exists());
    assert_eq!(
        fs::read(plugins.with_file_name("config").join("sample.cfg")).unwrap(),
        b"updated"
    );

    hub.save_desktop_profile("Other", false, false).unwrap();
    let ops = hub.plan_profile("Other").unwrap();
    hub.apply_confirmed_profile("Other", &ops).unwrap();
    assert!(
        !hub.plugins_dir()
            .unwrap()
            .with_file_name("config")
            .join("sample.cfg")
            .exists()
    );
    let ops = hub.plan_profile("Test").unwrap();
    hub.apply_confirmed_profile("Test", &ops).unwrap();
    assert!(hub.plugins_dir().unwrap().join("Sample.dll").exists());
    assert_eq!(
        fs::read(
            hub.plugins_dir()
                .unwrap()
                .with_file_name("config")
                .join("sample.cfg")
        )
        .unwrap(),
        b"updated"
    );
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn initializes_a_fresh_install_only_after_confirmation() {
    let root = crate::test_support::temp_dir("fresh-deployment");
    let game = root.join("game");
    let plugins = game.join("BepInEx").join("plugins");
    fs::create_dir_all(plugins.parent().unwrap()).unwrap();
    let mut hub = Hub::open_at(root.join("app"));
    hub.settings.game_path = game.to_string_lossy().into_owned();
    let plan = hub.preview_legacy_migration().unwrap();
    assert!(!plugins.exists());
    assert!(hub.profiles.active().is_none());
    assert!(hub.set_all_mods_enabled(false).is_err());
    hub.apply_legacy_migration(&plan).unwrap();
    assert!(GenerationStore::managed_installation(&hub.game_folder().unwrap()).unwrap());
    assert_eq!(hub.profiles.active().as_deref(), Some("Default"));
    assert!(fs::read_dir(&plugins).unwrap().next().is_none());
    assert!(
        root.join("game/BepInEx/.cuprum-deployments/legacy-plugins")
            .is_dir()
    );
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn first_adoption_recovers_when_profile_json_was_written_without_active_marker() {
    let root = crate::test_support::temp_dir("first-adoption-marker");
    let game = root.join("game");
    let plugins = game.join("BepInEx").join("plugins");
    fs::create_dir_all(&plugins).unwrap();
    let mut hub = Hub::open_at(root.join("app"));
    hub.settings.game_path = game.to_string_lossy().into_owned();
    let dll = plugins.join("Example.dll");
    fs::write(&dll, b"plugin").unwrap();
    hub.store
        .import_file(&dll, "example", "1", "local")
        .unwrap();
    hub.profiles.save(&Profile::new("Default")).unwrap();
    let before = hub.profiles.prepare_generation_profile("Default").unwrap();
    let mut after = before.clone();
    after.active = true;
    after.entries.push(ProfileEntry {
        mod_id: "example".into(),
        version: "1".into(),
        source: Some("local".into()),
        ..Default::default()
    });
    let deployment = GenerationStore::open(&game).unwrap();
    let next = deployment.build(&after, &hub.store).unwrap();
    let receipt = JointReceipt {
        previous_target: None,
        game,
        store: hub.store.root().to_owned(),
        old: next.id().into(),
        next: next.id().into(),
        before,
        after: after.clone(),
    };
    let receipt_path = hub.joint_receipt_path();
    fs::write(&receipt_path, serde_json::to_vec(&receipt).unwrap()).unwrap();
    deployment
        .migrate(&deployment.preview_exact_migration(next.id()).unwrap())
        .unwrap();
    fs::write(
        root.join("app/Profiles/Default.json"),
        serde_json::to_vec(&after).unwrap(),
    )
    .unwrap();
    assert!(hub.profiles.active().is_none());

    hub.recover_joint_transaction().unwrap();
    hub.recover_joint_transaction().unwrap();
    assert_eq!(hub.profiles.load("Default"), Some(after));
    assert_eq!(deployment.active_id().unwrap().as_deref(), Some(next.id()));
    assert!(!receipt_path.exists());
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn first_adoption_cancels_changed_input_before_cutover() {
    let root = crate::test_support::temp_dir("first-adoption-changed");
    let game = root.join("game");
    let plugins = game.join("BepInEx").join("plugins");
    fs::create_dir_all(&plugins).unwrap();
    let mut hub = Hub::open_at(root.join("app"));
    hub.settings.game_path = game.to_string_lossy().into_owned();
    hub.profiles.save(&Profile::new("Default")).unwrap();
    let before = hub.profiles.prepare_generation_profile("Default").unwrap();
    let deployment = GenerationStore::open(&game).unwrap();
    let next = deployment.build(&before, &hub.store).unwrap();
    let mut after = before.clone();
    after.active = true;
    let receipt = JointReceipt {
        previous_target: None,
        game,
        store: hub.store.root().to_owned(),
        old: next.id().into(),
        next: next.id().into(),
        before: before.clone(),
        after,
    };
    fs::write(
        hub.joint_receipt_path(),
        serde_json::to_vec(&receipt).unwrap(),
    )
    .unwrap();
    let changed_file = plugins.join("Added.txt");
    fs::write(&changed_file, b"user data").unwrap();

    hub.recover_joint_transaction().unwrap();
    assert!(!hub.joint_recovery_pending());
    assert_eq!(deployment.active_id().unwrap(), None);
    assert_eq!(hub.profiles.load("Default"), Some(before));
    assert_eq!(fs::read(&changed_file).unwrap(), b"user data");
    assert!(hub.preview_legacy_migration().is_ok());
    fs::remove_dir_all(root).unwrap();
}

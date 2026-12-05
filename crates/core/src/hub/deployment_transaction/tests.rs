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
    write_receipt();
    hub.recover_joint_transaction().unwrap();
    assert_eq!(hub.profiles.load("Test"), Some(before.clone()));
    assert!(!hub.joint_recovery_pending());
    deployment
        .migrate(&deployment.preview_exact_migration(old.id()).unwrap())
        .unwrap();
    write_receipt();
    hub.recover_joint_transaction().unwrap();
    assert_eq!(hub.profiles.load("Test"), Some(before));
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
    assert!(hub.generation_active().unwrap());
    assert!(!hub.joint_recovery_pending());
    assert_eq!(hub.profiles.load("Test").unwrap().entries.len(), 5);
    let stale = hub.profiles.load("Test").unwrap();
    hub.set_all_mods_enabled(false).unwrap();
    assert!(plugins.join("EmptyResource/slot").is_dir());
    assert_eq!(fs::read(plugins.join("unknown.txt")).unwrap(), b"changed");
    assert_eq!(
        fs::read(plugins.join("Disabled.dll.disabled")).unwrap(),
        b"disabled"
    );
    assert!(hub.apply_generation_profile_change(&stale, &stale).is_err());
    hub.set_all_mods_enabled(true).unwrap();
    assert!(plugins.join("EmptyResource/slot").is_dir());
    assert_eq!(fs::read(plugins.join("Loose/one.dll")).unwrap(), b"one");
    assert_eq!(fs::read(plugins.join("Standalone.dll")).unwrap(), b"two");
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
    assert!(hub.generation_active().unwrap());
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
fn mutable_resources_survive_updates_profile_switch_and_rollback() {
    let root = crate::test_support::temp_dir("mutable-resources");
    let game = root.join("game");
    let plugins = game.join("BepInEx/plugins");
    fs::create_dir_all(plugins.join("CustomSprites")).unwrap();
    fs::write(plugins.join("CustomSprites/sprite.png"), b"original").unwrap();
    fs::write(plugins.join("Sample.dll"), b"mod").unwrap();
    let mut hub = Hub::open_at(root.join("app"));
    hub.settings.game_path = game.to_string_lossy().into_owned();
    let mut profile = Profile::new("Test");
    profile.active = true;
    hub.profiles.save(&profile).unwrap();
    let migration = hub.preview_legacy_migration().unwrap();
    hub.apply_legacy_migration(&migration).unwrap();
    let before = hub.profiles.load("Test").unwrap();
    fs::write(plugins.join("CustomSprites/sprite.png"), b"user edit").unwrap();
    hub.set_all_mods_enabled(false).unwrap();
    assert!(plugins.join("CustomSprites").is_symlink());
    assert_eq!(
        fs::read(plugins.join("CustomSprites/sprite.png")).unwrap(),
        b"user edit"
    );
    fs::write(plugins.join("CustomSprites/new.png"), b"new").unwrap();
    let deploy = GenerationStore::open(&game).unwrap();
    let old = deploy
        .history(&before)
        .unwrap()
        .into_iter()
        .find(|g| g.profile().entries.iter().all(|e| e.enabled))
        .unwrap();
    hub.rollback_joint_generation(old.id(), old.profile())
        .unwrap();
    assert_eq!(
        fs::read(plugins.join("CustomSprites/new.png")).unwrap(),
        b"new"
    );
    let other = Profile::new("Other");
    hub.profiles.save(&other).unwrap();
    let ops = hub.plan_generation_profile("Other").unwrap();
    hub.apply_generation_profile("Other", &ops).unwrap();
    assert!(!plugins.join("CustomSprites").exists());
    let ops = hub.plan_generation_profile("Test").unwrap();
    hub.apply_generation_profile("Test", &ops).unwrap();
    assert_eq!(
        fs::read(plugins.join("CustomSprites/new.png")).unwrap(),
        b"new"
    );
    fs::write(
        plugins.join("CustomSprites/injected.dll"),
        b"not a resource",
    )
    .unwrap();
    assert!(hub.set_all_mods_enabled(false).is_err());
    assert!(plugins.join("Sample.dll").exists());
    fs::remove_dir_all(root).unwrap();
}

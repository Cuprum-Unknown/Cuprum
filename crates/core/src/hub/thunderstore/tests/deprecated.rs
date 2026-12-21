//! Two publishers can distribute the same plugin without being interchangeable.
use super::*;

#[test]
fn deprecated_save_manager_remains_manageable_and_conflicts_by_guid() {
    let mut fixture = Fixture::new();
    let mut old = catalogue_package("1101", "SaveManager", "0.3.2", &[]);
    old.is_deprecated = true;
    let current = catalogue_package("SuzuAy", "SaveManager", "0.7.4", &[]);
    assert_ne!(old.mod_id(), current.mod_id());
    save_catalogue(&fixture, &[old.clone(), current.clone()]);
    let hub = &mut fixture.hub;
    let old_dll = fixture.root.join("Original.dll");
    let guid = "test.savemanager";
    fs::write(&old_dll, plugin_bytes("SaveManager", guid, "0.3.2")).unwrap();
    hub.store
        .import_file(&old_dll, &old.mod_id(), "0.3.2", &old.source())
        .unwrap();
    let mut profile = Profile::new("Default");
    profile.entries.push(profiles::ProfileEntry {
        mod_id: old.mod_id(),
        version: "0.3.2".into(),
        source: Some(old.source()),
        ..Default::default()
    });
    crate::hub::profile_catalog::activate_profile_fixture(hub, &profile);
    let mods = hub.scan_mods().unwrap();
    assert_eq!(mods.len(), 1);
    assert_eq!(
        mods[0].thunderstore_package.as_deref(),
        Some("1101-SaveManager")
    );
    assert!(mods[0].thunderstore_deprecated);
    assert_eq!(mods[0].expected_version.as_deref(), Some("0.3.2"));
    assert!(
        hub.thunderstore_migration_candidate(&current.full_name, &mods)
            .is_none()
    );

    let plan = hub
        .preview_thunderstore_transaction(&current.full_name, "0.7.4")
        .unwrap();
    assert_eq!(plan.after.entries.len(), 2);
    assert!(plan.after.entries.contains(&plan.before.entries[0]));
    let before = hub.plugins_dir().unwrap();
    let new_dll = fixture.root.join("Renamed.dll");
    fs::write(&new_dll, plugin_bytes("SaveManager", guid, "0.7.4")).unwrap();
    let err = hub
        .apply_joint_with(&plan, |hub| {
            hub.store
                .import_file(&new_dll, &current.mod_id(), "0.7.4", &current.source())
                .unwrap();
            Ok(())
        })
        .unwrap_err();
    assert!(err.to_string().contains(guid), "{err}");
    assert_eq!(before, hub.plugins_dir().unwrap());
    assert_eq!(
        hub.thunderstore_installed(),
        vec![(old.full_name, "0.3.2".into())]
    );
    hub.set_mod_enabled(&mods[0], false).unwrap();
    let disabled = hub.scan_mods().unwrap().pop().unwrap();
    assert!(disabled.disabled && disabled.thunderstore_deprecated);
    assert_eq!(hub.delete_mod(&disabled).unwrap(), 1);
    assert!(hub.thunderstore_installed().is_empty());
    assert!(
        hub.store
            .resolve("thunderstore.1101-savemanager", "0.3.2")
            .is_some()
    );
}

#[test]
fn same_display_name_with_distinct_guids_keeps_both_packages() {
    let mut fixture = Fixture::new();
    let first = catalogue_package("First", "Example", "1.0.0", &[]);
    let second = catalogue_package("Second", "Example", "2.0.0", &[]);
    save_catalogue(&fixture, &[first.clone(), second.clone()]);
    let hub = &mut fixture.hub;
    crate::hub::profile_catalog::activate_profile_fixture(hub, &Profile::new("Default"));
    for package in [&first, &second] {
        let version = &package.versions[0].version_number;
        let plan = hub
            .preview_thunderstore_transaction(&package.full_name, version)
            .unwrap();
        let path = fixture.root.join(format!("{}.dll", package.owner));
        fs::write(
            &path,
            plugin_bytes("Example", &format!("test.{}", package.owner), version),
        )
        .unwrap();
        hub.apply_joint_with(&plan, |hub| {
            hub.store
                .import_file(&path, &package.mod_id(), version, &package.source())
                .unwrap();
            Ok(())
        })
        .unwrap();
    }
    let installed = hub.thunderstore_installed();
    assert_eq!(installed.len(), 2);
    assert!(installed.contains(&(first.full_name, "1.0.0".into())));
    assert!(installed.contains(&(second.full_name, "2.0.0".into())));
}

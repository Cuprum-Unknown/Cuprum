use super::*;
use crate::{hub::HubError, profiles::catalog::ProfileCatalog};

fn resource(p: &Pair, source: &str) -> ProfileEntry {
    let sprites = p.root.join("CustomSprites");
    fs::create_dir(&sprites).unwrap();
    fs::write(sprites.join("sprite.png"), b"local sprite").unwrap();
    p.sender
        .store
        .import_dir(&sprites, "CustomSprites", "legacy-1", source)
        .unwrap();
    ProfileEntry {
        mod_id: "CustomSprites".into(),
        source: Some(source.into()),
        version: "legacy-1".into(),
        ..Default::default()
    }
}

#[test]
fn preserved_directory_is_excluded_before_numbering_embedded_mods() {
    let p = Pair::new("local");
    let mut profile = p.sender.desktop_profile("Example").unwrap();
    profile
        .entries
        .insert(0, resource(&p, "legacy:preserved-directory"));
    activate_profile_fixture(&p.sender, &profile);
    let before = p.sender.desktop_profile("Example").unwrap();
    let plan = p
        .sender
        .plan_cupkg_with_translations("Example", &p.package, &[0], &[])
        .unwrap();
    assert!(plan.blockers.is_empty(), "{:?}", plan.blockers);
    assert_eq!(
        plan.excluded_resources().collect::<Vec<_>>(),
        ["CustomSprites"]
    );
    assert_eq!(plan.items.len(), 1);
    assert!(plan.items[0].embedded);
    assert!(
        p.sender
            .plan_cupkg_with_translations("Example", &p.package, &[1], &[])
            .is_err()
    );
    p.sender.apply_cupkg_controlled(&plan, None).unwrap();
    let (raw, files) = cupkg_archive::read(&p.package).unwrap();
    assert!(!String::from_utf8_lossy(&raw).contains("CustomSprites"));
    assert_eq!(files.len(), 1);
    assert_eq!(files[&0], [("example.dll".into(), b"plugin".to_vec())]);
    assert_eq!(p.sender.desktop_profile("Example").unwrap(), before);
    let import = p.receiver.plan_cupkg_import(&p.package, "Copy").unwrap();
    p.receiver.apply_cupkg_controlled(&import, None).unwrap();
    assert_eq!(p.receiver.desktop_profile("Copy").unwrap().entries.len(), 1);
}

#[test]
fn resource_only_and_broken_plugin_profiles_still_block_export() {
    for source in ["legacy:preserved-directory", "legacy:directory", "local"] {
        let p = Pair::new("local");
        let mut profile = Profile::new("Only");
        profile.entries.push(resource(&p, source));
        p.sender
            .profile_catalog()
            .create_imported_profile(&profile)
            .unwrap();
        let plan = p
            .sender
            .plan_cupkg_with_translations("Only", &p.package, &[], &[])
            .unwrap();
        assert_eq!(plan.blockers.len(), 1);
        if source == "legacy:preserved-directory" {
            assert_eq!(plan.excluded_resources().count(), 1);
            assert!(!plan.blockers[0].contains("Missing plugin DLL"));
        } else {
            assert_eq!(plan.excluded_resources().count(), 0);
            assert!(plan.blockers[0].contains("Missing plugin DLL"));
        }
        assert!(p.sender.apply_cupkg_controlled(&plan, None).is_err());
        assert!(!p.package.exists());
    }
}

#[test]
fn confirmation_rechecks_the_original_profile_including_exclusions() {
    let p = Pair::new("local");
    let mut profile = p.sender.desktop_profile("Example").unwrap();
    profile.name = "Saved".into();
    let catalog = p.sender.profile_catalog();
    let id = catalog.create_imported_profile(&profile).unwrap();
    let plan = p
        .sender
        .plan_cupkg_with_translations("Saved", &p.package, &[], &[])
        .unwrap();
    assert!(plan.blockers.is_empty());
    profile
        .entries
        .push(resource(&p, "legacy:preserved-directory"));
    catalog
        .set_entries(&id, ProfileCatalog::entries_from(&profile))
        .unwrap();
    assert!(matches!(
        p.sender.apply_cupkg_controlled(&plan, None),
        Err(HubError::Profile(ProfileError::PlanChanged))
    ));
    assert!(!p.package.exists());
}

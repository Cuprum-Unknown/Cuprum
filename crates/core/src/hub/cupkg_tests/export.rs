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
fn resource_only_and_unsupported_sources_block_export_while_non_dll_local_payloads_succeed() {
    for source in ["legacy:preserved-directory", "legacy:directory"] {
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
        } else {
            assert_eq!(plan.excluded_resources().count(), 0);
            assert!(plan.blockers[0].contains("Unsupported source"));
        }
        assert!(p.sender.apply_cupkg_controlled(&plan, None).is_err());
        assert!(!p.package.exists());
    }

    let p = Pair::new("local");
    let mut profile = Profile::new("ScriptOnly");
    let dir = p.root.join("BarkScript");
    fs::create_dir(&dir).unwrap();
    fs::write(dir.join("main.lua"), b"print('bark')").unwrap();
    p.sender
        .store
        .import_dir(&dir, "BarkScript", "1.0.0", "local")
        .unwrap();
    profile.entries.push(ProfileEntry {
        mod_id: "BarkScript".into(),
        source: Some("local".into()),
        version: "1.0.0".into(),
        ..Default::default()
    });
    activate_profile_fixture(&p.sender, &profile);
    let plan = p
        .sender
        .plan_cupkg_with_translations("ScriptOnly", &p.package, &[0], &[])
        .unwrap();
    assert!(plan.blockers.is_empty(), "{:?}", plan.blockers);
    assert_eq!(plan.items.len(), 1);
    assert!(plan.items[0].label.starts_with("main.lua"));
    p.sender.apply_cupkg_controlled(&plan, None).unwrap();
    let import = p.receiver.plan_cupkg_import(&p.package, "Copy").unwrap();
    assert!(import.blockers.is_empty(), "{:?}", import.blockers);
    p.receiver.apply_cupkg_controlled(&import, None).unwrap();
    let imported = p.receiver.desktop_profile("Copy").unwrap();
    assert_eq!(imported.entries.len(), 1);
    assert!(!imported.entries[0].no_plugin_unit);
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

fn cur_localization(p: &Pair, bytes: &[u8]) -> ProfileEntry {
    let source = "cur:dodo23333/cu-chinese-wiki-translations";
    let mod_id = "cur.dodo23333.cu-chinese-wiki-translations";
    let version = "2.2.9";
    let dir = p.root.join("cur-loc");
    let lang = dir.join("lang");
    fs::create_dir_all(&lang).unwrap();
    fs::write(lang.join("wiki_translations_official.json"), bytes).unwrap();
    p.sender
        .store
        .import_dir_with_layout(&dir, mod_id, version, source, None, Some(2))
        .unwrap();
    p.receiver
        .store
        .import_dir_with_layout(&dir, mod_id, version, source, None, Some(2))
        .unwrap();
    ProfileEntry {
        mod_id: mod_id.into(),
        source: Some(source.into()),
        version: version.into(),
        cur: Some(Default::default()),
        no_plugin_unit: true,
        ..Default::default()
    }
}

#[test]
fn cur_localization_and_metapack_roundtrip_through_cupkg_v3() {
    use super::super::localization::tests::{retail, sample};
    let p = Pair::new("local");
    retail(&p.sender.game_folder().unwrap());
    let receiver_lang = retail(&p.receiver.game_folder().unwrap());

    let bytes = sample("WikiZH");
    let loc = cur_localization(&p, &bytes);
    let metapack = ProfileEntry {
        mod_id: "cur.demo.starter".into(),
        source: Some("cur:demo/starter".into()),
        version: "1.0.0".into(),
        cur: Some(Default::default()),
        metapack: true,
        ..Default::default()
    };

    let mut profile = p.sender.desktop_profile("Example").unwrap();
    profile.entries.push(loc.clone());
    profile.entries.push(metapack);
    activate_profile_fixture(&p.sender, &profile);

    // Apply CUR localization on sender so it is in Localizations.json; export must NOT duplicate it
    // in manual `translations()` attachments because it is already locked as a CUR entry.
    p.sender
        .apply_cur_localization(&loc.mod_id, loc.source.as_deref().unwrap(), &loc.version)
        .unwrap();

    let plan = p
        .sender
        .plan_cupkg_with_translations("Example", &p.package, &[0], &[])
        .unwrap();
    assert!(plan.blockers.is_empty(), "{:?}", plan.blockers);
    assert_eq!(plan.items.len(), 3);
    assert!(plan.translations().is_empty());

    p.sender.apply_cupkg_controlled(&plan, None).unwrap();
    let (raw, files) = cupkg_archive::read(&p.package).unwrap();
    let manifest: Value = serde_json::from_slice(&raw).unwrap();
    assert_eq!(manifest["format"], 3);
    assert_eq!(manifest["entries"][0]["payload"]["kind"], "mod");
    assert_eq!(manifest["entries"][1]["payload"]["kind"], "payload");
    assert_eq!(
        manifest["entries"][1]["payload"]["entry"],
        "lang/wiki_translations_official.json"
    );
    assert_eq!(manifest["entries"][1]["no_plugin_unit"], true);
    assert_eq!(manifest["entries"][1]["layout_version"], 2);
    assert_eq!(manifest["entries"][2]["payload"]["kind"], "metapack");
    assert_eq!(files.len(), 1);

    let import = p.receiver.plan_cupkg_import(&p.package, "Copy").unwrap();
    assert!(import.blockers.is_empty(), "{:?}", import.blockers);
    assert!(import.hosts.is_empty());
    p.receiver.apply_cupkg_controlled(&import, None).unwrap();

    let copied = p.receiver.desktop_profile("Copy").unwrap();
    assert_eq!(copied.entries.len(), 3);
    assert!(copied.entries[1].no_plugin_unit);
    assert!(copied.entries[2].metapack);

    let receiver_rows = p.receiver.localizations().unwrap();
    let managed = receiver_rows
        .iter()
        .find(|row| row.status == super::super::LocalizationStatus::Managed)
        .expect("CUR localization should be applied on import");
    assert_eq!(
        managed.cur_source.as_deref(),
        Some("cur:dodo23333/cu-chinese-wiki-translations")
    );
    assert_eq!(managed.cur_version.as_deref(), Some("2.2.9"));
    assert_eq!(fs::read(receiver_lang.join(&managed.file)).unwrap(), bytes);
}

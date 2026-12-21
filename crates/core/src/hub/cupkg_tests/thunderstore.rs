use super::*;
use crate::hub::HubError;

const HOST: &str = "BepInEx-BepInExPack-5.4.2305";
const SOURCE: &str = "thunderstore:Example-TestMod";

pub(super) fn cache(pair: &Pair, version: &str, dependencies: &[&str]) {
    let data = json!([{
        "name": "TestMod",
        "owner": "Example",
        "full_name": "Example-TestMod",
        "versions": [{
            "version_number": version,
            "description": "",
            "dependencies": dependencies,
            "download_url": format!("https://thunderstore.io/package/download/Example/TestMod/{version}/"),
            "file_size": 1
        }]
    }]);
    let path = pair
        .sender
        .app_data()
        .join("Cache/Thunderstore/packages.json");
    crate::atomic::replace(&path, &serde_json::to_vec(&data).unwrap()).unwrap();
}

#[test]
fn completes_missing_declarations_only_in_the_exported_manifest() {
    let p = Pair::new(SOURCE);
    let before = p.sender.desktop_profile("Example").unwrap();
    assert!(before.entries[0].dependencies.is_empty());
    cache(&p, "1.2.3", &[HOST]);
    p.export(&[]);
    let (bytes, files) = cupkg_archive::read(&p.package).unwrap();
    let manifest: Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(manifest["entries"][0]["dependencies"], json!([HOST]));
    assert_eq!(manifest["entries"].as_array().unwrap().len(), 1);
    assert!(files.is_empty());
    assert_eq!(p.sender.desktop_profile("Example").unwrap(), before);
    let plan = p.receiver.plan_cupkg_import(&p.package, "Copy").unwrap();
    assert!(plan.requires_download(0));
    assert!(plan.blockers.is_empty());
    p.unchanged();
}

#[test]
fn missing_invalid_or_wrong_version_cache_stops_export() {
    let p = Pair::new(SOURCE);
    let check = || {
        assert!(matches!(
            p.sender.plan_cupkg_with_translations("Example", &p.package, &[], &[]),
            Err(HubError::CupkgReleaseUnavailable(release)) if release == "Example-TestMod@1.2.3"
        ));
        assert!(!p.package.exists());
    };
    check();
    cache(&p, "1.2.4", &[HOST]);
    check();
    fs::write(
        p.sender.app_data().join("Cache/Thunderstore/packages.json"),
        b"bad",
    )
    .unwrap();
    check();
}

#[test]
fn confirmation_rechecks_the_dependency_snapshot() {
    let p = Pair::new(SOURCE);
    cache(&p, "1.2.3", &[]);
    let plan = p
        .sender
        .plan_cupkg_with_translations("Example", &p.package, &[], &[])
        .unwrap();
    cache(&p, "1.2.3", &[HOST]);
    assert!(matches!(
        p.sender.apply_cupkg_controlled(&plan, None),
        Err(HubError::Profile(ProfileError::PlanChanged))
    ));
    assert!(!p.package.exists());
}

#[test]
fn refuses_to_replace_conflicting_versions_and_reports_both_sides() {
    let p = Pair::new(SOURCE);
    let old = "BepInEx-BepInExPack-5.4.2100";
    let mut profile = p.sender.desktop_profile("Example").unwrap();
    profile.name = "Conflict".into();
    profile.entries[0].dependencies = vec![old.into()];
    p.sender
        .profile_catalog()
        .create_imported_profile(&profile)
        .unwrap();
    cache(&p, "1.2.3", &[HOST]);
    assert!(matches!(
        p.sender.plan_cupkg_with_translations("Conflict", &p.package, &[], &[]),
        Err(HubError::CupkgDependencyMismatch { release, missing, extra })
            if release == "Example-TestMod@1.2.3" && missing == [HOST] && extra == [old]
    ));
    assert!(!p.package.exists());
}

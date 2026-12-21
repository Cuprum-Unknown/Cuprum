use super::*;
use crate::profiles::ProfileEntry;

const EXAMPLE: &str = "cur:test/example";

fn installed_bridge() -> ProfileEntry {
    ProfileEntry {
        mod_id: "CuprumBridge".into(),
        version: "0.1.2".into(),
        source: Some(BRIDGE_ID.into()),
        cur: Some(Default::default()),
        dependencies: vec![
            "cuprum>=0.1.0,<0.2.0".into(),
            "cuprum-bridge-protocol>=1.0.0,<2.0.0".into(),
        ],
        ..Default::default()
    }
}

fn activate(fixture: &Fixture, entries: Vec<ProfileEntry>) {
    let mut profile = Profile::new("Default");
    profile.entries = entries;
    crate::hub::profile_catalog::activate_profile_fixture(&fixture.hub, &profile);
}

fn activate_stubs(fixture: &Fixture, entries: Vec<ProfileEntry>) {
    for entry in &entries {
        let dir = fixture.root.join(&entry.mod_id);
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join(format!("{}.dll", entry.mod_id)), b"old").unwrap();
        fixture
            .hub
            .store
            .import_dir(
                &dir,
                &entry.mod_id,
                &entry.version,
                entry.source.as_ref().unwrap(),
            )
            .unwrap();
    }
    activate(fixture, entries);
}

fn compatible_release(id: &str) -> Value {
    let mut record = release(id, "0.1.3");
    record["package"]["dependencies"] =
        json!(["cuprum>=0.1.0", "cuprum-bridge-protocol>=1.0.0,<2.0.0"]);
    record
}

#[test]
fn only_explicit_newer_same_source_can_repair_a_host_mismatch() {
    let fixture = Fixture::new();
    activate_stubs(&fixture, vec![installed_bridge()]);
    let hub = &fixture.hub;
    let before = hub.active_runtime(true).unwrap().unwrap();
    assert!(hub.validate_generation_dependencies(&before.1).is_err());
    let index = parse(&[
        release(BRIDGE_ID, "0.1.1"),
        release(BRIDGE_ID, "0.1.2"),
        compatible_release(BRIDGE_ID),
        compatible_release(EXAMPLE),
    ])
    .unwrap();
    for (id, version) in [
        (BRIDGE_ID, "0.1.1"),
        (BRIDGE_ID, "0.1.2"),
        (EXAMPLE, "0.1.3"),
    ] {
        assert!(hub.preview_cur_with(id, version, |_| Ok(&index)).is_err());
    }
    let plan = hub
        .preview_cur_with(BRIDGE_ID, "0.1.3", |_| Ok(&index))
        .unwrap();
    assert_eq!(plan.before, before.1);
    assert_eq!(plan.changes[0].action, PackageAction::Upgrade);
    hub.validate_generation_dependencies(&plan.after).unwrap();
    for dependency in [
        "cuprum<0.2.0",
        "cuprum-bridge-protocol>=2.0.0",
        "cur:test/missing",
    ] {
        let mut bad = compatible_release(BRIDGE_ID);
        bad["package"]["dependencies"] = json!([dependency]);
        let changed = parse(&[bad]).unwrap();
        assert!(
            hub.preview_cur_with(BRIDGE_ID, "0.1.3", |_| Ok(&changed))
                .is_err()
        );
        let result = hub.apply_cur_with(
            &plan,
            &AtomicBool::new(false),
            |_, _, _| Ok(changed),
            |_| panic!("a conflicting target must not reach import"),
        );
        assert!(matches!(
            result,
            Err(HubError::Profile(ProfileError::PlanChanged))
        ));
    }
    assert_eq!(hub.active_runtime(true).unwrap().unwrap(), before);
}

#[test]
fn upgrade_does_not_exempt_other_packages_or_missing_cur_dependencies() {
    let index = parse(&[compatible_release(BRIDGE_ID)]).unwrap();
    let mut other = installed_bridge();
    other.mod_id = "cur.test.example".into();
    other.source = Some(EXAMPLE.into());
    let mut broken = installed_bridge();
    broken.dependencies.push("cur:test/missing".into());
    for entries in [vec![installed_bridge(), other], vec![broken]] {
        let fixture = Fixture::new();
        activate_stubs(&fixture, entries);
        let result = fixture
            .hub
            .preview_cur_with(BRIDGE_ID, "0.1.3", |_| Ok(&index));
        assert!(matches!(result, Err(HubError::Plan(_))));
    }
}

#[test]
fn confirmed_cur_upgrade_replaces_stale_protocol_dependency() {
    let fixture = Fixture::new();
    let hub = &fixture.hub;
    activate_stubs(
        &fixture,
        vec![ProfileEntry {
            mod_id: "cur.test.example".into(),
            source: Some(EXAMPLE.into()),
            dependencies: vec!["cuprum-bridge-protocol<1.0.0".into()],
            ..installed_bridge()
        }],
    );
    let zip = fixture.zip("upgrade.zip", &[("BepInEx/plugins/Example.dll", b"new")]);
    let mut record = compatible_release(EXAMPLE);
    record["publication"]["sha256"] =
        json!(format!("{:x}", Sha256::digest(fs::read(&zip).unwrap())));
    let index = parse(&[record]).unwrap();
    let plan = hub
        .preview_cur_with(EXAMPLE, "0.1.3", |_| Ok(&index))
        .unwrap();
    let old = hub.active_runtime(true).unwrap().unwrap();
    let cancel = AtomicBool::new(false);
    let failed = hub.apply_cur_with(
        &plan,
        &cancel,
        |_, _, _| Ok(index.clone()),
        |_| Err(HubError::Cancelled),
    );
    assert!(matches!(failed, Err(HubError::Cancelled)));
    assert_eq!(hub.active_runtime(true).unwrap().unwrap(), old);
    hub.apply_cur_with(
        &plan,
        &cancel,
        |_, _, _| Ok(index),
        |release| hub.import_cur_zip(release, &zip, &fixture.root.join("stage")),
    )
    .unwrap();
    let (runtime, profile) = hub.active_runtime(true).unwrap().unwrap();
    assert_ne!(runtime, old.0);
    assert_eq!(profile.entries, plan.after.entries);
    hub.validate_generation_dependencies(&profile).unwrap();
}

#[test]
#[ignore = "requires the original 0.1.2 and compatible 0.1.3 CUR releases and ZIPs"]
fn upgrades_published_bridge_with_stale_host_bound() {
    let fixture = Fixture::new();
    let hub = &fixture.hub;
    let index =
        Index::parse(&fs::read(std::env::var_os("CUPRUM_CUR_TEST_INDEX").unwrap()).unwrap())
            .unwrap();
    let old = PathBuf::from(std::env::var_os("CUPRUM_CUR_TEST_OLD_ZIP").unwrap());
    let new = PathBuf::from(std::env::var_os("CUPRUM_CUR_TEST_ZIP").unwrap());
    let release = index
        .available()
        .find(|r| r.package.id == BRIDGE_ID && r.package.version == "0.1.2")
        .unwrap();
    let entry = installed_bridge();
    assert_eq!(release.package.dependencies, entry.dependencies);
    hub.import_cur_zip(release, &old, &fixture.root.join("old"))
        .unwrap();
    activate(&fixture, vec![entry]);
    assert_eq!(
        hub.bridge_install_status().unwrap().version.as_deref(),
        Some("0.1.2")
    );
    let plan = hub
        .preview_cur_with(BRIDGE_ID, "0.1.3", |_| Ok(&index))
        .unwrap();
    assert_eq!(plan.changes[0].action, PackageAction::Upgrade);
    hub.apply_cur_with(
        &plan,
        &AtomicBool::new(false),
        |_, _, _| Ok(index),
        |release| hub.import_cur_zip(release, &new, &fixture.root.join("new")),
    )
    .unwrap();
    assert_eq!(
        hub.bridge_install_status().unwrap().version.as_deref(),
        Some("0.1.3")
    );
    let (_, profile) = hub.active_runtime(true).unwrap().unwrap();
    assert_eq!(profile.entries, plan.after.entries);
    hub.validate_generation_dependencies(&profile).unwrap();
}

#[test]
fn installed_library_outside_range_is_previewed_but_host_and_missing_stay_strict() {
    let fixture = Fixture::new();
    activate_stubs(
        &fixture,
        vec![ProfileEntry {
            mod_id: "cur.test.library".into(),
            source: Some("cur:test/library".into()),
            version: "2.0.0".into(),
            cur: Some(Default::default()),
            ..Default::default()
        }],
    );
    let mut root = release(EXAMPLE, "1.0.0");
    root["package"]["dependencies"] = json!(["cur:test/library<2.0.0"]);
    let index = parse(&[root.clone()]).unwrap();
    let plan = fixture
        .hub
        .preview_cur_with(EXAMPLE, "1.0.0", |_| Ok(&index))
        .unwrap();
    assert!(plan.can_force_install());
    assert_eq!(plan.dependencies[0].requirement, "cur:test/library<2.0.0");
    assert_eq!(plan.pending_mismatches().count(), 1);
    fixture
        .hub
        .validate_generation_dependencies(&plan.after)
        .unwrap();
    let mut unconfirmed = plan.after.clone();
    unconfirmed.accepted_mismatches.clear();
    assert!(
        fixture
            .hub
            .validate_generation_dependencies(&unconfirmed)
            .is_err()
    );
    for other in [
        "cur:test/missing",
        "cuprum>=99.0.0",
        "cuprum-bridge-protocol>=99.0.0",
    ] {
        root["package"]["dependencies"] = json!(["cur:test/library<2.0.0", other]);
        assert!(
            fixture
                .hub
                .preview_cur_with(EXAMPLE, "1.0.0", |_| Ok(parse(&[root.clone()]).unwrap()))
                .is_err()
        );
    }
}

#[test]
fn enabling_a_changed_dependency_requires_a_fresh_scoped_confirmation() {
    let mut fixture = Fixture::new();
    let provider = ProfileEntry {
        mod_id: "cur.test.library".into(),
        source: Some("cur:test/library".into()),
        version: "2.1.0".into(),
        cur: Some(Default::default()),
        ..Default::default()
    };
    let addon = ProfileEntry {
        mod_id: "cur.test.example".into(),
        source: Some(EXAMPLE.into()),
        version: "1.0.0".into(),
        dependencies: vec!["cur:test/library<2.0.0".into()],
        cur: Some(Default::default()),
        enabled: false,
        ..Default::default()
    };
    activate_stubs(&fixture, vec![provider, addon]);
    let hub = &mut fixture.hub;
    let (_, before) = hub.active_runtime(true).unwrap().unwrap();
    let Err(HubError::EnableConfirmation(plan)) = hub.set_all_mods_enabled(true) else {
        panic!("expected a version confirmation");
    };
    assert_eq!(plan.pending_mismatches().count(), 1);
    assert_eq!(before, hub.active_profile().unwrap().1);
    let mut changed = plan.clone();
    changed.dependencies.clear();
    assert!(hub.confirm_enable(&changed).is_err());
    assert_eq!(before, hub.active_profile().unwrap().1);
    let targets: Vec<_> = hub
        .local_targets()
        .into_values()
        .filter(|t| !t.enabled())
        .collect();
    let Err(HubError::EnableConfirmation(selected)) = hub.set_selected_mods_enabled(&targets, true)
    else {
        panic!("multiselect must request the same confirmation");
    };
    assert_eq!(selected, plan);
    assert_eq!(hub.confirm_enable(&selected).unwrap(), 1);
    assert!(hub.confirm_enable(&plan).is_err());
    assert_eq!(hub.set_all_mods_enabled(false).unwrap(), 2);
    assert_eq!(hub.set_all_mods_enabled(true).unwrap(), 2);
    let mut active = hub.active_profile().unwrap().1;
    assert_eq!(active.accepted_mismatches.len(), 1);
    for hard_requirement in [
        "cur:test/missing",
        "cuprum>=99.0.0",
        "cuprum-bridge-protocol>=99.0.0",
    ] {
        active.entries[1].dependencies.push(hard_requirement.into());
        assert!(hub.validate_generation_dependencies(&active).is_err());
        active.entries[1].dependencies.pop();
    }
}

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
        fs::write(dir.join(format!("{}.dll", entry.mod_id)), b"MZold").unwrap();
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

fn compatible_recipe(id: &str) -> Value {
    let mut record = recipe_json(id, "0.1.3");
    record["relations"] = json!({
        "depends": ["cuprum>=0.1.0", "cuprum-bridge-protocol>=1.0.0,<2.0.0"]
    });
    record
}

#[test]
fn only_explicit_newer_same_source_can_repair_a_host_mismatch() {
    let fixture = Fixture::new();
    activate_stubs(&fixture, vec![installed_bridge()]);
    let hub = &fixture.hub;
    let before = hub.active_runtime(true).unwrap().unwrap();
    assert!(hub.validate_generation_dependencies(&before.1).is_err());
    let recipes = parse(&[
        recipe_json(BRIDGE_ID, "0.1.1"),
        recipe_json(BRIDGE_ID, "0.1.2"),
        compatible_recipe(BRIDGE_ID),
        compatible_recipe(EXAMPLE),
    ])
    .unwrap();
    for (id, version) in [
        (BRIDGE_ID, "0.1.1"),
        (BRIDGE_ID, "0.1.2"),
        (EXAMPLE, "0.1.3"),
    ] {
        assert!(
            hub.preview_cur_with(id, version, |_| Ok(recipes.clone()))
                .is_err()
        );
    }
    let plan = hub
        .preview_cur_with(BRIDGE_ID, "0.1.3", |_| Ok(recipes))
        .unwrap();
    assert_eq!(plan.before, before.1);
    assert_eq!(plan.changes[0].action, PackageAction::Upgrade);
    hub.validate_generation_dependencies(&plan.after).unwrap();
    for dependency in [
        "cuprum<0.2.0",
        "cuprum-bridge-protocol>=2.0.0",
        "cur:test/missing",
    ] {
        let mut bad = compatible_recipe(BRIDGE_ID);
        bad["relations"]["depends"] = json!([dependency]);
        let changed = parse(&[bad]).unwrap();
        assert!(
            hub.preview_cur_with(BRIDGE_ID, "0.1.3", |_| Ok(changed.clone()))
                .is_err()
        );
        let result = hub.apply_cur_with(
            &plan,
            &AtomicBool::new(false),
            |_, _, _| Ok(changed),
            &mut |_| panic!("a conflicting target must not reach import"),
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
    let recipes = parse(&[compatible_recipe(BRIDGE_ID)]).unwrap();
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
            .preview_cur_with(BRIDGE_ID, "0.1.3", |_| Ok(recipes.clone()));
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
    let zip = fixture.zip("upgrade.zip", &[("BepInEx/plugins/Example.dll", b"MZnew")]);
    let mut record = compatible_recipe(EXAMPLE);
    record["sources"][0]["sha256"] =
        json!(format!("{:x}", Sha256::digest(fs::read(&zip).unwrap())));
    let recipes = parse(&[record]).unwrap();
    let plan = hub
        .preview_cur_with(EXAMPLE, "0.1.3", |_| Ok(recipes.clone()))
        .unwrap();
    let old = hub.active_runtime(true).unwrap().unwrap();
    let cancel = AtomicBool::new(false);
    let failed = hub.apply_cur_with(&plan, &cancel, |_, _, _| Ok(recipes.clone()), &mut |_| {
        Err(HubError::Cancelled)
    });
    assert!(matches!(failed, Err(HubError::Cancelled)));
    assert_eq!(hub.active_runtime(true).unwrap().unwrap(), old);
    let stage = fixture.root.join("stage");
    hub.apply_cur_with(
        &plan,
        &cancel,
        |_, _, _| Ok(recipes),
        &mut |item| match item {
            CurImport::Recipe(recipe) => import_zip_for_recipe(hub, recipe, &zip, &stage),
            CurImport::Thunderstore(_) => panic!("no ts"),
        },
    )
    .unwrap();
    let (runtime, profile) = hub.active_runtime(true).unwrap().unwrap();
    assert_ne!(runtime, old.0);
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
    let mut root = recipe_json(EXAMPLE, "1.0.0");
    root["relations"] = json!({ "depends": ["cur:test/library<2.0.0"] });
    let recipes = parse(&[root.clone()]).unwrap();
    let plan = fixture
        .hub
        .preview_cur_with(EXAMPLE, "1.0.0", |_| Ok(recipes))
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
        root["relations"]["depends"] = json!(["cur:test/library<2.0.0", other]);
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

#[test]
fn cur_preview_validates_bepinex_for_already_installed_cur_mod() {
    let fixture = Fixture::new();
    let game = fixture.root.join("game");
    let core = game.join("BepInEx/core");
    fs::create_dir_all(&core).unwrap();
    let mut assembly = dotnetdll::prelude::Assembly::new("BepInEx");
    assembly.version.major = 5;
    assembly.version.minor = 4;
    assembly.version.build = 23;
    assembly.version.revision = 5;
    let mut resolution =
        dotnetdll::prelude::Resolution::new(dotnetdll::prelude::Module::new("BepInEx.dll"));
    resolution.assembly = Some(assembly);
    fs::write(
        core.join("BepInEx.dll"),
        resolution
            .write(dotnetdll::prelude::WriteOptions::default())
            .unwrap(),
    )
    .unwrap();
    fs::write(game.join("winhttp.dll"), b"MZ\x90\x00").unwrap();
    fs::write(game.join("doorstop_config.ini"), b"[General]").unwrap();

    activate_stubs(
        &fixture,
        vec![ProfileEntry {
            mod_id: "cur.test.cooking".into(),
            source: Some("cur:test/cooking".into()),
            version: "1.0.0".into(),
            dependencies: vec!["bepinex>=5.0.0,<6.0.0".into()],
            cur: Some(Default::default()),
            ..Default::default()
        }],
    );
    let other = parse(&[recipe_json(EXAMPLE, "1.0.0")]).unwrap();
    let plan = fixture
        .hub
        .preview_cur_with(EXAMPLE, "1.0.0", |_| Ok(other))
        .unwrap();
    assert_eq!(plan.pending_mismatches().count(), 0);
    assert!(plan.dependencies.iter().any(|edge| {
        edge.requirement == "bepinex>=5.0.0,<6.0.0"
            && edge.state
                == DependencyState::ExternalVerified {
                    evidence: "bepinex@5.4.23".into(),
                }
    }));
}

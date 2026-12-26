#![allow(clippy::unwrap_used)]
use super::*;
use crate::cur::BRIDGE_ID;
use crate::transactions::solver::SolveError;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
};

fn recipe_json(id: &str, version: &str) -> Value {
    json!({
        "schema_version": 3,
        "package": {
            "id": id,
            "version": version,
            "revision": 1,
            "kind": "mod",
            "name": "Fixture",
            "upstream": "https://github.com/test/example",
            "license": "MIT"
        },
        "sources": [{
            "id": "release",
            "kind": "archive",
            "format": "zip",
            "origin": {
                "type": "https",
                "url": "https://github.com/test/example/releases/download/v1/example.zip"
            },
            "sha256": "a".repeat(64)
        }],
        "install": [{
            "from": "release",
            "strip_prefix": "BepInEx/plugins",
            "target": "plugins"
        }],
        "publication": {
            "published_at": "2026-12-08T00:00:00Z"
        }
    })
}

fn parse(values: &[Value]) -> Result<Vec<Recipe>, String> {
    let mut seen = BTreeSet::new();
    let mut recipes = Vec::with_capacity(values.len());
    for value in values {
        let recipe = Recipe::parse_json(&serde_json::to_vec(value).unwrap())?;
        if !seen.insert((recipe.package.id.clone(), recipe.version_key())) {
            return Err("Duplicate recipe".into());
        }
        recipes.push(recipe);
    }
    Ok(recipes)
}

fn import_zip_for_recipe(
    hub: &Hub,
    recipe: &Recipe,
    zip: &Path,
    stage: &Path,
) -> Result<(), HubError> {
    let mut map = BTreeMap::new();
    map.insert("release".to_owned(), zip.to_path_buf());
    hub.import_assembled_recipe(recipe, &map, stage)
}

#[test]
fn recipe_checks_identity_attribution_hash_and_revocation() {
    let mut first = recipe_json("cur:test/example", "1.2.3");
    assert!(parse(&[first.clone(), first.clone()]).is_err());
    for (field, value) in [("id", "../example"), ("license", ""), ("version", "01.2.3")] {
        let mut invalid = first.clone();
        invalid["package"][field] = json!(value);
        assert!(parse(&[invalid]).is_err(), "{field}");
    }
    let mut bad_sha = first.clone();
    bad_sha["sources"][0]["sha256"] = json!("abc");
    assert!(parse(&[bad_sha]).is_err());

    let mut bad_nexus = first.clone();
    bad_nexus["sources"][0]["origin"]["url"] =
        json!("https://cf-files.nexusmods.com/1/2/example.zip");
    assert!(parse(&[bad_nexus]).is_err());

    first["publication"]["revoked_at"] = json!("2026-12-08T00:00:01Z");
    let parsed = parse(&[first]).unwrap();
    assert_eq!(parsed.iter().filter(|r| r.available()).count(), 0);
}

#[test]
fn exact_request_never_selects_a_fork_by_alias() {
    let fixture = Fixture::new();
    let hub = &fixture.hub;
    let empty = Profile::new("Default");
    let empty = TransactionPlan::between(&empty, &empty).unwrap();
    let upstream = recipe_json("cur:test/upstream", "1.0.0");
    let mut fork = recipe_json("cur:fork/upstream", "9.0.0");
    fork["package"]["kind"] = json!("fork");
    fork["package"]["fork_of"] = json!("cur:test/upstream");
    fork["relations"] = json!({
        "provides": ["cur:test/upstream@1.0.0"],
        "conflicts": ["cur:test/upstream"]
    });
    let mut dependent = recipe_json("cur:test/patch", "1.0.0");
    dependent["relations"] = json!({
        "depends": ["cur:test/upstream>=1.0.0,<2.0.0", "cur:test/upstream@1.0.0"]
    });
    let recipes = parse(&[upstream, fork.clone(), dependent.clone()]).unwrap();
    let plan = hub
        .solve_cur(&recipes, &empty, "cur:test/patch", "1.0.0")
        .unwrap();
    assert_eq!(plan.cur_recipes.len(), 2);
    assert!(
        plan.after
            .entries
            .iter()
            .all(|entry| entry.source.as_deref() != Some("cur:fork/upstream"))
    );
    assert!(plan.after.orphaned_dependencies().is_empty());

    let forks_only = parse(&[fork, dependent]).unwrap();
    assert!(matches!(
        hub.solve_cur(&forks_only, &empty, "cur:test/patch", "1.0.0"),
        Err(HubError::DependencyResolution(SolveError::Conflict(_)))
    ));
    let selected = hub
        .solve_cur(&recipes, &empty, "cur:fork/upstream", "9.0.0")
        .unwrap();
    let plan = hub
        .solve_cur(&recipes, &selected, "cur:test/patch", "1.0.0")
        .unwrap();
    assert_eq!(
        plan.dependencies[0].state,
        DependencyState::Matched {
            provider: "cur.fork.upstream".into()
        }
    );
    assert_eq!(plan.dependencies[1].state, plan.dependencies[0].state);
    assert!(matches!(
        hub.solve_cur(&recipes, &selected, "cur:test/upstream", "1.0.0"),
        Err(HubError::DependencyResolution(SolveError::Conflict(_)))
    ));
}

#[test]
fn cur_ranges_intersect_across_the_dependency_graph() {
    let fixture = Fixture::new();
    let hub = &fixture.hub;
    let mut root = recipe_json("cur:test/root", "1.0.0");
    root["relations"] = json!({ "depends": ["cur:test/library>=1.2.0,<3.0.0", "cur:test/helper"] });
    let mut helper = recipe_json("cur:test/helper", "1.0.0");
    helper["relations"] = json!({ "depends": ["cur:test/library>1.2.0,<=1.10.0"] });
    let versions = ["2.0.0", "1.2.0", "1.10.0", "1.9.0"]
        .map(|version| recipe_json("cur:test/library", version));
    let recipes = parse(
        &[root.clone(), helper.clone()]
            .into_iter()
            .chain(versions.clone())
            .collect::<Vec<_>>(),
    )
    .unwrap();
    let plan = hub
        .preview_cur_with("cur:test/root", "1.0.0", |_| Ok(recipes.clone()))
        .unwrap();
    assert_eq!(
        plan.after
            .entries
            .iter()
            .find(|entry| entry.mod_id == "cur.test.library")
            .unwrap()
            .version,
        "1.10.0"
    );
    assert!(
        plan.dependencies
            .iter()
            .all(|edge| matches!(edge.state, DependencyState::Matched { .. }))
    );
    assert!(plan.after.orphaned_dependencies().is_empty());
    hub.validate_generation_dependencies(&plan.after).unwrap();
    let mut bad = plan.after.clone();
    bad.entries
        .iter_mut()
        .find(|entry| entry.mod_id == "cur.test.library")
        .unwrap()
        .enabled = false;
    assert!(hub.validate_generation_dependencies(&bad).is_err());

    let mut revoked = versions[2].clone();
    revoked["publication"]["revoked_at"] = json!("2026-12-08T00:00:01Z");
    let exhausted = parse(&[
        root,
        helper,
        versions[0].clone(),
        versions[1].clone(),
        revoked,
    ])
    .unwrap();
    let error = hub
        .preview_cur_with("cur:test/root", "1.0.0", |_| Ok(exhausted))
        .unwrap_err();
    let HubError::DependencyResolution(SolveError::Conflict(report)) = error else {
        panic!("expected solver conflict");
    };
    assert!(
        report
            .requirements
            .iter()
            .any(|edge| edge.needs.package() == "cur:test/library"
                && edge.needs.version_label() == ">1.2.0,<=1.10.0")
    );
}

#[test]
fn virtual_version_mismatch_cannot_be_satisfied_by_an_index_package() {
    let fixture = Fixture::new();
    let hub = &fixture.hub;
    let mut root = recipe_json("cur:test/root", "1.0.0");
    root["relations"] = json!({ "depends": ["cuprum-bridge-protocol<0.0.0"] });
    let recipes = parse(&[
        root,
        recipe_json("cur:test/cuprum-bridge-protocol", "1.0.0"),
    ])
    .unwrap();
    let error = hub
        .preview_cur_with("cur:test/root", "1.0.0", |_| Ok(recipes))
        .unwrap_err();
    let HubError::DependencyResolution(SolveError::Conflict(report)) = error else {
        panic!("expected solver conflict");
    };
    assert!(
        report
            .requirements
            .iter()
            .any(|edge| edge.missing && edge.needs.package() == "cuprum-bridge-protocol")
    );
    assert!(hub.store.list().unwrap().is_empty());
}

struct Fixture {
    root: PathBuf,
    hub: Hub,
}

impl Fixture {
    fn new() -> Self {
        let root = crate::test_support::temp_dir("cur");
        let mut hub = Hub::open_at(root.join("app"));
        hub.settings.game_path = root.join("game").to_string_lossy().into_owned();
        super::super::profile_catalog::activate_profile_fixture(&hub, &Profile::new("Default"));
        Self { root, hub }
    }

    fn zip(&self, name: &str, files: &[(&str, &[u8])]) -> PathBuf {
        let archive = self.root.join(name);
        let mut writer = zip::ZipWriter::new(fs::File::create(&archive).unwrap());
        for (path, contents) in files {
            writer
                .start_file(*path, zip::write::SimpleFileOptions::default())
                .unwrap();
            writer.write_all(contents).unwrap();
        }
        writer.finish().unwrap();
        archive
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

#[test]
fn cur_catalog_cache_keeps_last_valid_directory_after_failed_refresh() {
    let root = crate::test_support::temp_dir("cur-cache");
    let fixture = Fixture {
        hub: Hub::open_at(root.join("app")),
        root,
    };
    let registry = fixture.hub.cur_registry();
    let revision = "a".repeat(40);
    let body = serde_json::to_vec(&json!({
        "schema_version": 3, "revision": revision, "packages": []
    }))
    .unwrap();
    assert!(registry.cached_catalog().unwrap().is_none());
    assert_eq!(
        registry.refresh_with(|| Ok(body)).unwrap().revision(),
        revision
    );
    assert!(registry.refresh_with(|| Ok(b"malformed".to_vec())).is_err());
    assert!(
        registry
            .refresh_with(|| Err(HubError::NetworkUnavailable))
            .is_err()
    );
    let reopened = fixture.hub.cur_registry();
    assert_eq!(
        reopened.cached_catalog().unwrap().unwrap().revision(),
        revision
    );
}

#[test]
fn cur_confirmation_rechecks_revocation_and_preserves_registry_error() {
    let fixture = Fixture::new();
    let hub = &fixture.hub;
    let id = "cur:test/example";
    let mut record = recipe_json(id, "1.0.0");
    let recipes = parse(&[record.clone()]).unwrap();
    let plan = hub.preview_cur_with(id, "1.0.0", |_| Ok(recipes)).unwrap();
    let cancel = AtomicBool::new(false);
    let failure = hub.apply_cur_with(
        &plan,
        &cancel,
        |_, actual_id, version| {
            assert_eq!((actual_id, version), (id, "1.0.0"));
            Err(HubError::CurRegistry("Invalid CUR package index".into()))
        },
        &mut |_| panic!("broken index cannot reach import"),
    );
    assert!(matches!(failure, Err(HubError::CurRegistry(_))));
    record["publication"]["revoked_at"] = json!("2026-12-08T00:00:01Z");
    let fresh = parse(&[record]).unwrap();
    let failure = hub.apply_cur_with(&plan, &cancel, |_, _, _| Ok(fresh), &mut |_| {
        panic!("revoked release cannot reach import")
    });
    assert!(matches!(
        failure,
        Err(HubError::Profile(ProfileError::PlanChanged))
    ));
    assert!(hub.store.list().unwrap().is_empty());
}

#[test]
fn verified_zip_installs_transactionally_and_retains_user_config() {
    let fixture = Fixture::new();
    let hub = &fixture.hub;
    let previous = hub.plugins_dir().unwrap();
    let config = previous.parent().unwrap().join("config/user.cfg");
    fs::write(&config, b"user edits").unwrap();
    let artifact = fixture.zip(
        "package.zip",
        &[
            ("BepInEx/plugins/Example.dll", b"MZ\x90\x00fixture"),
            ("BepInEx/plugins/resources/readme.txt", b"resource"),
        ],
    );
    let bad = fixture.zip("bad.zip", &[("BepInEx/plugins/Example.dll", b"MZwrong")]);
    let mut record = recipe_json("cur:test/example", "1.0.0");
    record["relations"] = json!({
        "depends": [
            "cuprum>=0.2.0,<0.3.0",
            "cuprum-bridge-protocol>=1.0.0,<2.0.0"
        ]
    });
    record["sources"][0]["sha256"] = json!(format!(
        "{:x}",
        Sha256::digest(fs::read(&artifact).unwrap())
    ));
    let recipes = parse(&[record.clone()]).unwrap();
    let plan = hub
        .preview_cur_with("cur:test/example", "1.0.0", |_| Ok(recipes.clone()))
        .unwrap();
    assert_eq!(plan.after.entries.len(), 1);
    assert_eq!(plan.cur_recipes.len(), 1);
    assert_eq!(plan.dependencies.len(), 2);
    assert!(
        plan.dependencies
            .iter()
            .all(|edge| matches!(edge.state, DependencyState::ExternalVerified { .. }))
    );
    let cancel = AtomicBool::new(false);
    record["sources"][0]["sha256"] = json!("a".repeat(64));
    let changed = parse(&[record]).unwrap();
    assert!(matches!(
        hub.apply_cur_with(&plan, &cancel, |_, _, _| Ok(changed), &mut |_| panic!(
            "plan changed"
        ),),
        Err(HubError::Profile(ProfileError::PlanChanged))
    ));
    let stage = fixture.root.join("stage");
    assert!(
        hub.apply_cur_with(
            &plan,
            &cancel,
            |_, _, _| Ok(recipes.clone()),
            &mut |item| match item {
                CurImport::Recipe(recipe) => import_zip_for_recipe(hub, recipe, &bad, &stage),
                CurImport::Thunderstore(_) => panic!("no ts"),
            },
        )
        .is_err()
    );
    assert_eq!(hub.plugins_dir().unwrap(), previous);
    assert!(hub.store.list().unwrap().is_empty());
    hub.apply_cur_with(
        &plan,
        &cancel,
        |_, _, _| Ok(recipes),
        &mut |item| match item {
            CurImport::Recipe(recipe) => import_zip_for_recipe(hub, recipe, &artifact, &stage),
            CurImport::Thunderstore(_) => panic!("no ts"),
        },
    )
    .unwrap();
    let current = hub.plugins_dir().unwrap();
    assert_ne!(current, previous);
    assert_eq!(
        fs::read(current.join("cur.test.example/resources/readme.txt")).unwrap(),
        b"resource"
    );
    assert_eq!(
        fs::read(current.parent().unwrap().join("config/user.cfg")).unwrap(),
        b"user edits"
    );
    assert_eq!(fs::read(config).unwrap(), b"user edits");
    assert_eq!(hub.store.list().unwrap().len(), 1);
    let (_, active) = hub.active_runtime(true).unwrap().unwrap();
    assert_eq!(active.entries.len(), 1);
    assert_eq!(active.entries[0].version, "1.0.0");
    hub.validate_generation_dependencies(&active).unwrap();
}

#[test]
fn explicit_bridge_request_can_migrate_only_the_legacy_source_to_newer_version() {
    let fixture = Fixture::new();
    let mut before = Profile::new("Default");
    before.entries.push(crate::profiles::ProfileEntry {
        mod_id: crate::bridge::install::BRIDGE_DIR.into(),
        version: "0.1.1".into(),
        source: Some("cuprum:bridge".into()),
        ..Default::default()
    });
    let recipes = parse(&[recipe_json(BRIDGE_ID, "0.1.2")]).unwrap();
    let current = TransactionPlan::between(&before, &before).unwrap();
    let plan = fixture
        .hub
        .solve_cur(&recipes, &current, BRIDGE_ID, "0.1.2")
        .unwrap();
    assert_eq!(plan.cur_recipes.len(), 1);
    assert_eq!(plan.changes[0].action, PackageAction::Replace);
    assert_eq!(plan.after.entries[0].source.as_deref(), Some(BRIDGE_ID));
    let older = parse(&[recipe_json(BRIDGE_ID, "0.1.1")]).unwrap();
    assert!(
        fixture
            .hub
            .solve_cur(&older, &current, BRIDGE_ID, "0.1.1")
            .is_err()
    );
    before.entries[0].source = Some("other:bridge".into());
    let current = TransactionPlan::between(&before, &before).unwrap();
    assert!(
        fixture
            .hub
            .solve_cur(&recipes, &current, BRIDGE_ID, "0.1.2")
            .is_err()
    );
}

mod upgrade;

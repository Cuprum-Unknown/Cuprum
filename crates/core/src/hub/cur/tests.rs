#![allow(clippy::unwrap_used)]
use super::*;
use crate::transactions::solver::SolveError;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{io::Write, path::PathBuf};

fn release(id: &str, version: &str) -> Value {
    json!({
        "package": {
            "id": id,
            "version": version,
            "name": "Fixture",
            "category": "mod",
            "source": "https://github.com/test/example",
            "license": "MIT"
        },
        "publication": {
            "artifact": "https://github.com/test/example/releases/download/v1/example.zip",
            "sha256": "a".repeat(64),
            "published_at": "2026-12-08T00:00:00Z"
        }
    })
}

fn parse(releases: &[Value]) -> Result<Index, String> {
    Index::parse(
        &serde_json::to_vec(&json!({ "schema_version": 1, "releases": releases })).unwrap(),
    )
}

#[test]
fn index_checks_identity_attribution_hash_and_revocation() {
    let mut first = release("cur:test/example", "1.2.3");
    assert!(parse(&[first.clone(), first.clone()]).is_err());
    for (table, field, value) in [
        ("package", "id", "../example"),
        ("package", "license", ""),
        ("package", "version", "01.2.3"),
        ("publication", "sha256", "abc"),
        (
            "publication",
            "artifact",
            "https://example.test/example.zip",
        ),
    ] {
        let mut invalid = first.clone();
        invalid[table][field] = json!(value);
        assert!(parse(&[invalid]).is_err(), "{field}");
    }
    first["publication"]["revoked_at"] = json!("2026-12-08T00:00:01Z");
    assert_eq!(parse(&[first]).unwrap().available().count(), 0);
}

#[test]
fn exact_request_never_selects_a_fork_by_alias() {
    let fixture = Fixture::new();
    let hub = &fixture.hub;
    let empty = Profile::new("Default");
    let empty = TransactionPlan::between(&empty, &empty).unwrap();
    let upstream = release("cur:test/upstream", "1.0.0");
    let mut fork = release("cur:fork/upstream", "9.0.0");
    fork["package"]["category"] = json!("fork");
    fork["package"]["fork_of"] = json!("cur:test/upstream");
    fork["package"]["relations"] = json!({
        "provides": ["cur:test/upstream@1.0.0"],
        "conflicts": ["cur:test/upstream"]
    });
    let mut dependent = release("cur:test/patch", "1.0.0");
    dependent["package"]["dependencies"] =
        json!(["cur:test/upstream>=1.0.0,<2.0.0", "cur:test/upstream@1.0.0",]);
    let index = parse(&[upstream, fork.clone(), dependent.clone()]).unwrap();
    let plan = hub
        .solve_cur(&index, &empty, "cur:test/patch", "1.0.0")
        .unwrap();
    assert_eq!(plan.cur_releases.len(), 2);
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
        .solve_cur(&index, &empty, "cur:fork/upstream", "9.0.0")
        .unwrap();
    let plan = hub
        .solve_cur(&index, &selected, "cur:test/patch", "1.0.0")
        .unwrap();
    assert_eq!(
        plan.dependencies[0].state,
        DependencyState::Matched {
            provider: "cur.fork.upstream".into()
        }
    );
    assert_eq!(plan.dependencies[1].state, plan.dependencies[0].state);
    assert!(matches!(
        hub.solve_cur(&index, &selected, "cur:test/upstream", "1.0.0"),
        Err(HubError::DependencyResolution(SolveError::Conflict(_)))
    ));
}

#[test]
fn cur_ranges_intersect_across_the_dependency_graph() {
    let fixture = Fixture::new();
    let hub = &fixture.hub;
    let mut root = release("cur:test/root", "1.0.0");
    root["package"]["dependencies"] = json!(["cur:test/library>=1.2.0,<3.0.0", "cur:test/helper"]);
    let mut helper = release("cur:test/helper", "1.0.0");
    helper["package"]["dependencies"] = json!(["cur:test/library>1.2.0,<=1.10.0"]);
    let versions =
        ["2.0.0", "1.2.0", "1.10.0", "1.9.0"].map(|version| release("cur:test/library", version));
    let index = parse(
        &[root.clone(), helper.clone()]
            .into_iter()
            .chain(versions.clone())
            .collect::<Vec<_>>(),
    )
    .unwrap();
    let plan = hub
        .preview_cur_with("cur:test/root", "1.0.0", |_| Ok(&index))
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
        .preview_cur_with("cur:test/root", "1.0.0", |_| Ok(&exhausted))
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
    let mut root = release("cur:test/root", "1.0.0");
    root["package"]["dependencies"] = json!(["cuprum-bridge-protocol<0.0.0"]);
    let index = parse(&[root, release("cur:test/cuprum-bridge-protocol", "1.0.0")]).unwrap();
    let error = hub
        .preview_cur_with("cur:test/root", "1.0.0", |_| Ok(&index))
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
        "schema_version": 2, "revision": revision, "packages": []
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
    let mut record = release(id, "1.0.0");
    let index = parse(&[record.clone()]).unwrap();
    let plan = hub.preview_cur_with(id, "1.0.0", |_| Ok(&index)).unwrap();
    let cancel = AtomicBool::new(false);
    let failure = hub.apply_cur_with(
        &plan,
        &cancel,
        |_, actual_id, version| {
            assert_eq!((actual_id, version), (id, "1.0.0"));
            Err(HubError::CurRegistry("Invalid CUR package index".into()))
        },
        |_| panic!("broken index cannot reach import"),
    );
    assert!(matches!(failure, Err(HubError::CurRegistry(_))));
    record["publication"]["revoked_at"] = json!("2026-12-08T00:00:01Z");
    let fresh = parse(&[record]).unwrap();
    let failure = hub.apply_cur_with(
        &plan,
        &cancel,
        |_, _, _| Ok(fresh),
        |_| panic!("revoked release cannot reach import"),
    );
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
            ("BepInEx/plugins/Example.dll", b"fixture"),
            ("BepInEx/plugins/resources/readme.txt", b"resource"),
        ],
    );
    let bad = fixture.zip("bad.zip", &[("BepInEx/plugins/Example.dll", b"wrong")]);
    let mut record = release("cur:test/example", "1.0.0");
    record["package"]["dependencies"] = json!([
        "cuprum>=0.2.0,<0.3.0",
        "cuprum-bridge-protocol>=1.0.0,<2.0.0"
    ]);
    record["publication"]["sha256"] = json!(format!(
        "{:x}",
        Sha256::digest(fs::read(&artifact).unwrap())
    ));
    let index = parse(&[record.clone()]).unwrap();
    let plan = hub
        .preview_cur_with("cur:test/example", "1.0.0", |_| Ok(&index))
        .unwrap();
    assert_eq!(plan.after.entries.len(), 1);
    assert_eq!(plan.cur_releases.len(), 1);
    assert_eq!(plan.dependencies.len(), 2);
    assert!(
        plan.dependencies
            .iter()
            .all(|edge| matches!(edge.state, DependencyState::ExternalVerified { .. }))
    );
    let cancel = AtomicBool::new(false);
    record["publication"]["sha256"] = json!("a".repeat(64));
    let changed = parse(&[record]).unwrap();
    assert!(matches!(
        hub.apply_cur_with(
            &plan,
            &cancel,
            |_, _, _| Ok(changed),
            |_| panic!("plan changed")
        ),
        Err(HubError::Profile(ProfileError::PlanChanged))
    ));
    let stage = fixture.root.join("stage");
    assert!(
        hub.apply_cur_with(
            &plan,
            &cancel,
            |_, _, _| Ok(index.clone()),
            |release| { hub.import_cur_zip(release, &bad, &stage) }
        )
        .is_err()
    );
    assert_eq!(hub.plugins_dir().unwrap(), previous);
    assert!(hub.store.list().unwrap().is_empty());
    hub.apply_cur_with(
        &plan,
        &cancel,
        |_, _, _| Ok(index),
        |release| hub.import_cur_zip(release, &artifact, &stage),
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
#[ignore = "requires a Store-generated v2 snapshot and the compatible Bridge 0.1.3 ZIP"]
fn installs_bridge_from_a_store_generated_v2_snapshot() {
    let fixture = Fixture::new();
    let hub = &fixture.hub;
    let snapshot = PathBuf::from(std::env::var_os("CUPRUM_CUR_TEST_SNAPSHOT").unwrap());
    let zip = PathBuf::from(std::env::var_os("CUPRUM_CUR_TEST_ZIP").unwrap());
    let catalog = Catalog::parse(&fs::read(snapshot.join("catalog.json")).unwrap()).unwrap();
    let load = |before: &Profile, id: &str, version: &str| {
        catalog.resolve_index_for_profile(id, version, before, |package| {
            let slug = package.strip_prefix(PREFIX).unwrap();
            let path = snapshot.join("packages").join(format!("{slug}.json"));
            let bytes = fs::read(path).map_err(HubError::Io)?;
            catalog
                .parse_package(package, &bytes)
                .map_err(HubError::CurRegistry)
        })
    };
    let version = "0.1.3";
    let plan = hub
        .preview_cur_with(BRIDGE_ID, version, |before| {
            load(before, BRIDGE_ID, version)
        })
        .unwrap();
    let stage = fixture.root.join("stage");
    hub.apply_cur_with(&plan, &AtomicBool::new(false), load, |release| {
        hub.import_cur_zip(release, &zip, &stage)
    })
    .unwrap();
    let (_, profile) = hub.active_profile().unwrap();
    assert_eq!(profile.entries.len(), 1);
    assert_eq!(profile.entries[0].source.as_deref(), Some(BRIDGE_ID));
    assert_eq!(profile.entries[0].version, version);
}

#[test]
#[ignore = "requires the local test index and the published CuprumBridge ZIP"]
fn installs_the_published_bridge_as_the_only_test_package() {
    let fixture = Fixture::new();
    let hub = &fixture.hub;
    let index_path = std::env::var_os("CUPRUM_CUR_TEST_INDEX").unwrap();
    let zip = PathBuf::from(std::env::var_os("CUPRUM_CUR_TEST_ZIP").unwrap());
    let index = Index::parse(&fs::read(index_path).unwrap()).unwrap();
    let releases: Vec<_> = index.available().collect();
    assert_eq!(releases.len(), 1);
    let bridge = &releases[0].package;
    assert_eq!(bridge.id, BRIDGE_ID);
    let version = bridge.version.clone();
    let plan = hub
        .preview_cur_with(BRIDGE_ID, &version, |_| Ok(&index))
        .unwrap();
    let stage = fixture.root.join("stage");
    hub.apply_cur_with(
        &plan,
        &AtomicBool::new(false),
        |_, _, _| Ok(index),
        |release| hub.import_cur_zip(release, &zip, &stage),
    )
    .unwrap();
    let status = hub.bridge_install_status().unwrap();
    assert!(status.installed);
    assert_eq!(status.version.as_deref(), Some(version.as_str()));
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
    let index = parse(&[release(BRIDGE_ID, "0.1.2")]).unwrap();
    let current = TransactionPlan::between(&before, &before).unwrap();
    let plan = fixture
        .hub
        .solve_cur(&index, &current, BRIDGE_ID, "0.1.2")
        .unwrap();
    assert_eq!(plan.cur_releases.len(), 1);
    assert_eq!(plan.changes[0].action, PackageAction::Replace);
    assert_eq!(plan.after.entries[0].source.as_deref(), Some(BRIDGE_ID));
    let older = parse(&[release(BRIDGE_ID, "0.1.1")]).unwrap();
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
            .solve_cur(&index, &current, BRIDGE_ID, "0.1.2")
            .is_err()
    );
}

#[test]
#[ignore = "requires local old and new CuprumBridge ZIPs"]
fn migrates_legacy_bridge_through_confirmed_cur_transaction() {
    let fixture = Fixture::new();
    let old = PathBuf::from(std::env::var_os("CUPRUM_CUR_TEST_OLD_ZIP").unwrap());
    let new = PathBuf::from(std::env::var_os("CUPRUM_CUR_TEST_ZIP").unwrap());
    let index_path = std::env::var_os("CUPRUM_CUR_TEST_INDEX").unwrap();
    let index = Index::parse(&fs::read(index_path).unwrap()).unwrap();
    let version = index.available().next().unwrap().package.version.clone();
    let staged = crate::install::stage_archive(&old, &fixture.root.join("old")).unwrap();
    let payload = crate::install::plan_package(&staged).unwrap();
    let checked = crate::bridge::install::validate_payload(&payload).unwrap();
    let old_version = crate::mods::read_mod_version(&checked.plugin).unwrap();
    let id = crate::bridge::install::BRIDGE_DIR;
    fixture
        .hub
        .store
        .import_dir(
            checked.plugin.parent().unwrap(),
            id,
            &old_version,
            "cuprum:bridge",
        )
        .unwrap();
    let mut profile = Profile::new("Default");
    profile.entries.push(crate::profiles::ProfileEntry {
        mod_id: id.into(),
        version: old_version,
        source: Some("cuprum:bridge".into()),
        ..Default::default()
    });
    crate::hub::profile_catalog::activate_profile_fixture(&fixture.hub, &profile);
    let hub = &fixture.hub;
    let plan = hub
        .preview_cur_with(BRIDGE_ID, &version, |_| Ok(&index))
        .unwrap();
    assert_eq!(plan.changes[0].action, PackageAction::Replace);
    let stage = fixture.root.join("stage");
    hub.apply_cur_with(
        &plan,
        &AtomicBool::new(false),
        |_, _, _| Ok(index),
        |release| hub.import_cur_zip(release, &new, &stage),
    )
    .unwrap();
    let status = hub.bridge_install_status().unwrap();
    assert_eq!(status.version.as_deref(), Some(version.as_str()));
    assert_eq!(
        hub.active_profile().unwrap().1.entries[0].source.as_deref(),
        Some(BRIDGE_ID)
    );
}

mod upgrade;

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "test fixtures build known-good JSON documents"
)]

use cuprum_core::cur::{Catalog, Index, MAX_INDEX_BYTES};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

const ROOT: &str = "cur:demo/root";
const DEP: &str = "cur:demo/dependency";
const OTHER: &str = "cur:demo/other";
const REF: &str = "0123456789abcdef0123456789abcdef01234567";

fn release(id: &str, version: &str, dependencies: &[&str]) -> Value {
    json!({
        "package": {
            "id": id, "version": version, "name": id, "category": "mod",
            "source": "https://github.com/sample/project", "license": "MIT",
            "dependencies": dependencies
        },
        "publication": {
            "artifact": "https://github.com/sample/project/releases/download/v1/package.zip",
            "sha256": "a".repeat(64), "published_at": "2026-01-01T00:00:00Z"
        }
    })
}

fn shard(id: &str, releases: &[Value]) -> Vec<u8> {
    serde_json::to_vec(&json!({"schema_version": 2, "id": id, "releases": releases})).unwrap()
}

fn summary(id: &str, version: Option<&str>, bytes: &[u8]) -> Value {
    json!({"id": id, "name": id, "category": "mod", "latest_version": version,
        "sha256": format!("{:x}", Sha256::digest(bytes))})
}

fn catalog_document(packages: &[Value]) -> Value {
    json!({"schema_version": 2, "revision": REF, "packages": packages})
}

fn parse(value: &Value) -> Result<Catalog, String> {
    Catalog::parse(&serde_json::to_vec(value).unwrap())
}

#[test]
fn catalog_accepts_only_canonical_schema_and_ids() {
    let valid = summary(DEP, Some("1.2.0"), &[]);
    let document = catalog_document(std::slice::from_ref(&valid));
    let catalog = parse(&document).unwrap();
    assert_eq!(catalog.revision(), REF);
    assert_eq!(
        catalog.package_url(DEP).unwrap(),
        format!(
            "https://raw.githubusercontent.com/Cuprum-Unknown/Cuprum-Store/{REF}/cur/v2/packages/demo/dependency.json"
        )
    );
    assert_eq!(catalog.package_url(ROOT), None);
    assert_eq!(catalog.package_url("cur:demo/../dependency"), None);
    assert!(parse(&catalog_document(&[valid.clone(), valid.clone()])).is_err());
    assert!(parse(&catalog_document(&[summary(ROOT, None, &[]), valid])).is_err());
    for (key, bad) in [
        ("id", json!("cur:demo/%2F")),
        ("id", json!("cur:DEMO/raw")),
        ("name", json!("   ")),
        ("category", json!("other")),
        ("latest_version", json!("01.0.0")),
        ("sha256", json!("C".repeat(64))),
        ("url", json!("https://other.example/")),
    ] {
        let mut mutated = document.clone();
        mutated["packages"][0][key] = bad;
        assert!(parse(&mutated).is_err(), "accepted malformed {key}");
    }
    let mut muted = document.clone();
    muted["packages"][0]
        .as_object_mut()
        .unwrap()
        .remove("latest_version");
    assert!(parse(&muted).is_err());
    muted = document;
    muted["revision"] = json!("../../another-ref");
    assert!(parse(&muted).is_err());
    assert!(Catalog::parse(&vec![b' '; MAX_INDEX_BYTES as usize + 1]).is_err());
}

#[test]
fn shard_is_bound_to_summary_and_checks_release_metadata() {
    let valid = release(DEP, "2.0.0", &[]);
    let mut revoked = release(DEP, "10.0.0", &[]);
    revoked["publication"]["revoked_at"] = json!("2026-02-01T00:00:00Z");
    let bytes = shard(
        DEP,
        &[revoked.clone(), valid.clone(), release(DEP, "1.2.0", &[])],
    );
    let catalog = parse(&catalog_document(&[summary(DEP, Some("2.0.0"), &bytes)])).unwrap();
    assert_eq!(
        catalog
            .parse_package(DEP, &bytes)
            .unwrap()
            .available()
            .count(),
        2
    );
    assert!(
        catalog
            .parse_package(ROOT, &bytes)
            .unwrap_err()
            .contains("absent")
    );
    let mut tampered = bytes.clone();
    tampered.push(b' ');
    assert!(
        catalog
            .parse_package(DEP, &tampered)
            .unwrap_err()
            .contains("SHA-256")
    );
    assert!(
        catalog
            .parse_package(DEP, &vec![b' '; MAX_INDEX_BYTES as usize + 1])
            .unwrap_err()
            .contains("size limit")
    );

    let revoked_only = shard(DEP, &[revoked]);
    let catalog = parse(&catalog_document(&[summary(DEP, None, &revoked_only)])).unwrap();
    assert_eq!(
        catalog
            .parse_package(DEP, &revoked_only)
            .unwrap()
            .available()
            .count(),
        0
    );

    let wrong_latest = parse(&catalog_document(&[summary(DEP, Some("10.0.0"), &bytes)])).unwrap();
    assert!(wrong_latest.parse_package(DEP, &bytes).is_err());
    let mut wrong_display = summary(DEP, Some("2.0.0"), &bytes);
    wrong_display["name"] = json!("other name");
    assert!(
        parse(&catalog_document(&[wrong_display]))
            .unwrap()
            .parse_package(DEP, &bytes)
            .is_err()
    );

    let mut bad_release = valid.clone();
    bad_release["publication"]["artifact"] = json!("https://example.com/package.zip");
    for bytes in [
        shard(DEP, &[]),
        shard(DEP, &[valid.clone(), valid]),
        shard(ROOT, &[release(DEP, "2.0.0", &[])]),
        shard(DEP, &[release(ROOT, "2.0.0", &[])]),
        shard(DEP, &[bad_release]),
    ] {
        let catalog = parse(&catalog_document(&[summary(DEP, Some("2.0.0"), &bytes)])).unwrap();
        assert!(catalog.parse_package(DEP, &bytes).is_err());
    }
}

#[test]
fn closure_keeps_range_alternatives_but_skips_unrelated_and_incompatible_shards() {
    const PARENT: &str = "cur:demo/parent";
    let root = shard(
        ROOT,
        &[
            release(ROOT, "2.0.0", &[OTHER]),
            release(ROOT, "1.0.0", &[PARENT, "cuprum"]),
        ],
    );
    let parent = shard(
        PARENT,
        &[
            release(PARENT, "2.0.0", &["cur:demo/dependency@2.0.0"]),
            release(PARENT, "1.0.0", &["cur:demo/dependency@1.0.0"]),
        ],
    );
    let dep = shard(
        DEP,
        &[
            release(DEP, "3.0.0", &[OTHER]),
            release(DEP, "2.0.0", &[ROOT]),
            release(DEP, "1.0.0", &["cur:demo/missing"]),
        ],
    );
    let catalog = parse(&catalog_document(&[
        summary(DEP, Some("3.0.0"), &dep),
        summary(OTHER, None, &[]),
        summary(PARENT, Some("2.0.0"), &parent),
        summary(ROOT, Some("2.0.0"), &root),
    ]))
    .unwrap();
    let mut requested = Vec::new();
    let resolved = catalog
        .resolve_index(ROOT, "1.0.0", |id| {
            requested.push(id.to_owned());
            let bytes = match id {
                ROOT => &root,
                DEP => &dep,
                PARENT => &parent,
                _ => panic!("unexpected fetch: {id}"),
            };
            catalog.parse_package(id, bytes)
        })
        .unwrap();
    assert_eq!(requested, [ROOT, PARENT, DEP]);
    let mut versions: Vec<_> = resolved
        .available()
        .map(|r| (r.package.id.as_str(), r.package.version.as_str()))
        .collect();
    versions.sort_unstable();
    assert_eq!(
        versions,
        [
            (DEP, "1.0.0"),
            (DEP, "2.0.0"),
            (PARENT, "1.0.0"),
            (PARENT, "2.0.0"),
            (ROOT, "1.0.0")
        ]
    );
}

#[test]
fn does_not_search_alias_providers_and_propagates_failed_fetches_for_listed_targets() {
    let mut package = release(
        ROOT,
        "1.0.0",
        &["cur:demo/dependency@1.0.0", "cur:demo/missing"],
    );
    package["package"]["relations"] = json!({"provides": ["cur:demo/missing@1.0.0"]});
    let root = shard(ROOT, &[package]);
    let catalog = parse(&catalog_document(&[
        summary(DEP, Some("1.0.0"), &[]),
        summary(OTHER, Some("1.0.0"), &[]),
        summary(ROOT, Some("1.0.0"), &root),
    ]))
    .unwrap();
    let root_index = catalog.parse_package(ROOT, &root).unwrap();
    assert!(
        catalog
            .resolve_index("cur:demo/missing", "1.0.0", |_| -> Result<Index, &str> {
                unreachable!()
            })
            .unwrap()
            .available()
            .next()
            .is_none()
    );
    assert_eq!(
        catalog.resolve_index(ROOT, "1.0.0", |id| match id {
            ROOT => Ok(root_index.clone()),
            DEP => Err("offline shard"),
            _ => panic!("unexpected fetch {id}"),
        }),
        Err("offline shard")
    );
}

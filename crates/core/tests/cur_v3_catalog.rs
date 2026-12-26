#![allow(clippy::unwrap_used)]

use cuprum_core::cur::{CATALOG_URL, MAX_INDEX_BYTES, RepoCatalog};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

const REVISION: &str = "0123456789abcdef0123456789abcdef01234567";

fn bridge_recipe(version: &str, revoked: Option<&str>) -> Value {
    let mut pub_obj = json!({ "published_at": "2026-12-18T04:35:12Z" });
    if let Some(rev) = revoked {
        pub_obj["revoked_at"] = json!(rev);
    }
    json!({
        "schema_version": 3,
        "package": {
            "id": "cur:cuprum/cuprumbridge",
            "version": version,
            "revision": 1,
            "kind": "mod",
            "name": "CuprumBridge",
            "upstream": "https://github.com/Cuprum-Unknown/CuprumBridge",
            "license": "AGPL-3.0-or-later",
            "summary": "Official multiplayer bridge"
        },
        "relations": {
            "depends": ["cuprum>=0.1.0", "cuprum-bridge-protocol>=1.0.0,<2.0.0"]
        },
        "sources": [{
            "id": "release",
            "kind": "archive",
            "format": "zip",
            "origin": {
                "type": "https",
                "url": "https://github.com/Cuprum-Unknown/CuprumBridge/releases/download/v0.1.3/CuprumBridge.zip"
            },
            "sha256": "884acae14fc7d8f9d345368d94d03a28ede0ed672eaf01f3047f917d5d7ee85b"
        }],
        "install": [{
            "from": "release",
            "strip_prefix": "CuprumBridge",
            "include": ["CuprumBridge.Plugin.dll", "CuprumBridge.Core.dll"],
            "target": "plugins",
            "directory": "CuprumBridge"
        }],
        "publication": pub_obj
    })
}

#[test]
fn official_v3_catalog_pins_shard_url_to_revision_and_verifies_digest() {
    let shard = serde_json::to_vec(&json!({
        "schema_version": 3,
        "id": "cur:cuprum/cuprumbridge",
        "recipes": [
            bridge_recipe("0.1.3", None),
            bridge_recipe("0.1.2", Some("2026-12-19T00:00:00Z")),
        ]
    }))
    .unwrap();
    let sha = format!("{:x}", Sha256::digest(&shard));
    let catalog_bytes = serde_json::to_vec(&json!({
        "schema_version": 3,
        "revision": REVISION,
        "packages": [{
            "id": "cur:cuprum/cuprumbridge",
            "name": "CuprumBridge",
            "kind": "mod",
            "latest_version": "0.1.3",
            "summary": "Official multiplayer bridge",
            "tags": ["multiplayer"],
            "sha256": sha
        }]
    }))
    .unwrap();

    let catalog = RepoCatalog::parse(None, &catalog_bytes).unwrap();
    assert_eq!(catalog.revision(), REVISION);
    assert_eq!(
        catalog.official_package_url("cur:cuprum/cuprumbridge").as_deref(),
        Some(format!(
            "https://raw.githubusercontent.com/Cuprum-Unknown/Cuprum-Store/{REVISION}/cur/v3/packages/cuprum/cuprumbridge.json"
        ).as_str())
    );
    assert!(CATALOG_URL.ends_with("/cur-v3/cur/v3/catalog.json"));

    let recipes = catalog
        .parse_package("cur:cuprum/cuprumbridge", &shard)
        .unwrap();
    assert_eq!(recipes.len(), 2);
    assert!(recipes[0].available());
    assert!(!recipes[1].available());

    let mut tampered = shard.clone();
    tampered.push(b' ');
    assert!(
        catalog
            .parse_package("cur:cuprum/cuprumbridge", &tampered)
            .is_err()
    );
    assert!(RepoCatalog::parse(None, &vec![b' '; MAX_INDEX_BYTES as usize + 1]).is_err());
}

#[test]
fn official_catalog_rejects_third_party_or_local_ids() {
    let bad = serde_json::to_vec(&json!({
        "schema_version": 3,
        "revision": REVISION,
        "packages": [{
            "id": "cur:friends/alice/hud",
            "name": "Alice HUD",
            "kind": "assets",
            "latest_version": "1.0.0",
            "sha256": "a".repeat(64)
        }]
    }))
    .unwrap();
    assert!(RepoCatalog::parse(None, &bad).is_err());
    assert!(RepoCatalog::parse(Some("friends"), &bad).is_ok());
}

use super::*;
use crate::cur::{Category, Package, Publication, Relations};
use serde_json::json;

const ROOT: &str = "cur:sample/root";
const DEP: &str = "cur:sample/dependency";
const CLIENT: &str = "cur:sample/client";

fn entry(id: &str, version: &str) -> ProfileEntry {
    ProfileEntry {
        mod_id: store_id(id),
        source: Some(id.into()),
        version: version.into(),
        enabled: true,
        ..ProfileEntry::default()
    }
}

fn shard(id: &str, version: &str, dependencies: &[&str]) -> Index {
    Index {
        releases: vec![Release {
            package: Package {
                id: id.into(),
                version: version.into(),
                name: id.into(),
                category: Category::Mod,
                source: "https://github.com/example/project".into(),
                license: "MIT".into(),
                description: None,
                fork_of: None,
                dependencies: dependencies.iter().map(|dep| (*dep).to_owned()).collect(),
                relations: Relations::default(),
            },
            publication: Publication {
                artifact: "https://github.com/example/project/releases/download/v2/artifact.zip"
                    .into(),
                sha256: "e".repeat(64),
                published_at: "2026-01-01T00:00:00Z".into(),
                revoked_at: None,
            },
        }],
    }
}

fn catalog() -> Catalog {
    let packages = [DEP, ROOT].map(|id| {
        json!({"id": id, "name": id, "category": "mod", "latest_version": "2.0.0",
            "sha256": "a".repeat(64)})
    });
    Catalog::parse(
        &serde_json::to_vec(&json!({
            "schema_version": 2, "revision": "b".repeat(40), "packages": packages,
        }))
        .unwrap(),
    )
    .unwrap()
}

#[test]
fn retained_client_fetches_the_direct_target_after_root_drops_its_alias() {
    let mut client = entry(CLIENT, "1.0.0");
    client.dependencies.push(format!("{DEP}>=1.0.0"));
    let mut installed_root = entry(ROOT, "1.0.0");
    installed_root.cur = Some(Relations {
        provides: vec![format!("{DEP}@1.0.0")],
        ..Relations::default()
    });
    let profile = Profile {
        entries: vec![installed_root, client],
        ..Profile::default()
    };
    let mut requested = Vec::new();
    let index = catalog()
        .resolve_index_for_profile(ROOT, "2.0.0", &profile, |id| {
            requested.push(id.to_owned());
            Ok::<_, ()>(shard(id, "2.0.0", &[]))
        })
        .unwrap();
    assert_eq!(requested, [ROOT, DEP]);
    assert_eq!(index.available().count(), 2);
}

#[test]
fn enabled_explicit_retained_alias_satisfies_root_without_fetching_target() {
    let mut installed = entry(CLIENT, "1.0.0");
    installed.cur = Some(Relations {
        provides: vec![format!("{DEP}@2.0.0")],
        ..Relations::default()
    });
    let mut profile = Profile {
        entries: vec![installed],
        ..Profile::default()
    };
    let mut requested = Vec::new();
    let mut fetch = |id: &str| {
        requested.push(id.to_owned());
        Ok::<_, ()>(shard(id, "2.0.0", if id == ROOT { &[DEP] } else { &[] }))
    };
    assert_eq!(
        catalog()
            .resolve_index_for_profile(ROOT, "2.0.0", &profile, &mut fetch)
            .unwrap()
            .available()
            .count(),
        1
    );
    profile.entries[0].automatic = true;
    assert_eq!(
        catalog()
            .resolve_index_for_profile(ROOT, "2.0.0", &profile, &mut fetch)
            .unwrap()
            .available()
            .count(),
        2
    );
    assert_eq!(requested, [ROOT, ROOT, DEP]);
}

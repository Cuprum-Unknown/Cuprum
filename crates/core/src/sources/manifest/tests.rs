use super::*;
use crate::test_support::temp_dir;

const DOC: &str = r#"{"schemaVersion":1,"generatedAt":"2026-10-01T00:00:00Z","mods":[{"name":"ScavLib","repo":"starfi5h/ScavLib","match":{"guid":"Starfi5h.ScavLib"}}]}"#;

#[test]
fn missing_file_is_none() {
    let dir = temp_dir("manifest-missing");
    let loaded = load_manifest_optional(&manifest_path(&dir)).expect("load");
    assert!(loaded.is_none());
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn reads_a_local_manifest() {
    let dir = temp_dir("manifest-local");
    let path = manifest_path(&dir);
    fs::create_dir_all(path.parent().expect("parent")).expect("mkdir");
    fs::write(&path, DOC).expect("write");
    let loaded = load_manifest_optional(&path).expect("load").expect("some");
    assert_eq!(loaded.entries.len(), 1);
    assert_eq!(loaded.entries[0].repo.slug(), "starfi5h/ScavLib");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn entries_carry_declared_dependencies() {
    let text = r#"{"schemaVersion":1,"generatedAt":"2026-10-01T00:00:00Z","mods":[{"name":"Target","repo":"owner/target","match":{"dll":["Target"]},"depends":[{"name":"ScavLib","minimumVersion":"1.2.0"},{"guid":"Starfi5h.CoreLib","optional":true}]}]}"#;
    let manifest = SourceManifest::parse(text).expect("parse");
    let entry = manifest.entries.first().expect("entry");
    assert_eq!(entry.depends.len(), 2);
    assert_eq!(entry.depends[0].name, "ScavLib");
    assert_eq!(entry.depends[0].minimum_version.as_deref(), Some("1.2.0"));
    assert_eq!(entry.depends[1].name, "Starfi5h.CoreLib");
    assert!(entry.depends[1].optional);
}

#[test]
fn broken_manifest_is_an_error() {
    let dir = temp_dir("manifest-broken");
    let path = manifest_path(&dir);
    fs::create_dir_all(path.parent().expect("parent")).expect("mkdir");
    fs::write(&path, "{not json").expect("write");
    assert!(matches!(
        load_manifest_optional(&path),
        Err(LoadError::Manifest(_))
    ));
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn manifest_reads_entries() {
    let manifest = SourceManifest::parse(SAMPLE).expect("manifest");
    assert!(manifest.skipped.is_empty());
    assert_eq!(manifest.entries.len(), 2);
    let first = &manifest.entries[0];
    assert_eq!(first.name, "ScavLib");
    assert_eq!(first.repo.slug(), "starfi5h/ScavLib");
    assert_eq!(first.matcher.dll, vec!["ScavLib".to_owned()]);
    assert_eq!(first.notes.as_deref(), Some("unofficial mirror"));
}

#[test]
fn manifest_reads_an_asset_name() {
    let text = r#"{"schemaVersion":1,"generatedAt":"2026-10-01T00:00:00Z","mods":[{"name":"QoL Unknown","repo":"jimmyking9999999/QoL-Unknown","match":{"dll":["QoL Unknown"]},"asset":"QoL-Unknown.zip"}]}"#;
    let manifest = SourceManifest::parse(text).expect("manifest");
    assert_eq!(
        manifest.entries[0].asset.as_deref(),
        Some("QoL-Unknown.zip")
    );
}

#[test]
fn manifest_skips_an_unsafe_asset_name() {
    let text = r#"{"schemaVersion":1,"generatedAt":"2026-10-01T00:00:00Z","mods":[{"name":"Bad asset","repo":"a/b","match":{"dll":["Bad"]},"asset":"../evil.zip"}]}"#;
    let manifest = SourceManifest::parse(text).expect("manifest");
    assert!(manifest.entries.is_empty());
    assert!(manifest.skipped[0].reason.contains("asset"));
}
#[test]
fn manifest_skips_bad_entries_with_their_index() {
    let manifest = SourceManifest::parse(BAD_SAMPLE).expect("manifest");
    assert_eq!(manifest.entries.len(), 1);
    assert_eq!(manifest.skipped.len(), 2);
    assert_eq!(manifest.skipped[0].index, 0);
    assert_eq!(manifest.skipped[0].name.as_deref(), Some("Bad repo"));
    assert_eq!(manifest.skipped[1].index, 1);
    assert!(manifest.skipped[1].reason.contains("no match keys"));
}

#[test]
fn manifest_rejects_unknown_schema() {
    let error = SourceManifest::parse(
        r#"{"schemaVersion": 2, "generatedAt": "2026-11-15T00:00:00Z", "mods": []}"#,
    )
    .unwrap_err();
    assert!(error.to_string().contains("schemaVersion 2"));
}

#[test]
fn staleness_uses_the_snapshot_timestamp() {
    let manifest = SourceManifest::parse(SAMPLE).expect("manifest");
    let max_age = Duration::minutes(DEFAULT_SNAPSHOT_MAX_AGE_MINUTES as i64);
    let fresh = manifest.generated_at + Duration::minutes(119);
    let stale = manifest.generated_at + Duration::minutes(121);
    assert!(!manifest.is_stale(fresh, max_age));
    assert!(manifest.is_stale(stale, max_age));
}

#[test]
fn manifest_rejects_a_bad_timestamp() {
    let error =
        SourceManifest::parse(r#"{"schemaVersion": 1, "generatedAt": "yesterday", "mods": []}"#)
            .unwrap_err();
    assert!(error.to_string().contains("RFC 3339"), "{error}");
}

const SAMPLE: &str = r#"{
  "schemaVersion": 1,
  "generatedAt": "2026-11-15T00:00:00Z",
  "mods": [
    {
      "name": "ScavLib",
      "repo": "starfi5h/ScavLib",
      "match": { "guid": "Starfi5h.ScavLib", "dll": ["ScavLib.dll"] },
      "notes": "unofficial mirror"
    },
    {
      "name": "Console",
      "repo": "example/Console",
      "match": { "name": ["Console Mod"] }
    }
  ]
}"#;

const BAD_SAMPLE: &str = r#"{
  "schemaVersion": 1,
  "generatedAt": "2026-11-15T00:00:00Z",
  "mods": [
    { "name": "Bad repo", "repo": "not-a-slug", "match": { "guid": "x.y" } },
    { "name": "No keys", "repo": "example/none", "match": {} },
    { "name": "Fine", "repo": "example/fine", "match": { "dll": ["Fine.dll"] } }
  ]
}"#;

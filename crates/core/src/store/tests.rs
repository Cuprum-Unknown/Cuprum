use super::*;
use crate::test_support::temp_dir;

fn payload_source(directory: &Path) -> PathBuf {
    let source = directory.join("source");
    fs::create_dir_all(source.join("bin")).unwrap();
    fs::write(source.join("plugin.dll"), b"MZ payload").unwrap();
    fs::write(source.join("bin").join("extra.txt"), b"extra").unwrap();
    source
}

#[test]
fn imports_a_version_with_layout_manifest_and_hashes() {
    let directory = temp_dir("store-import");
    let source = payload_source(&directory);
    let store = Store::new(directory.clone());
    assert_eq!(store.root(), directory.as_path());
    let stored = store
        .import_dir(&source, "com.author.qol", "1.2.3", "nexus:12345")
        .unwrap();
    assert_eq!(stored.mod_id, "com.author.qol");
    assert_eq!(stored.version, "1.2.3");
    let version_dir = directory.join("mods/com.author.qol/1.2.3");
    assert_eq!(stored.path, version_dir.join("payload"));
    assert_eq!(stored.size_bytes, 15);
    assert_eq!(
        fs::read(stored.path.join("plugin.dll")).unwrap(),
        b"MZ payload"
    );
    assert_eq!(
        fs::read(stored.path.join("bin/extra.txt")).unwrap(),
        b"extra"
    );
    let mut names: Vec<String> = fs::read_dir(&version_dir)
        .unwrap()
        .flatten()
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    assert_eq!(names, vec!["entry.json".to_string(), "payload".to_string()]);
    let entry = store.read_entry("com.author.qol", "1.2.3").unwrap();
    assert_eq!(entry.source, "nexus:12345");
    assert!(chrono::DateTime::parse_from_rfc3339(&entry.installed_at).is_ok());
    assert_eq!(entry.files.len(), 2);
    assert_eq!(entry.files[0].path, "bin/extra.txt");
    assert_eq!(entry.files[0].len, 5);
    assert_eq!(entry.files[0].sha256, sha256_hex(b"extra"));
    assert_eq!(entry.files[1].path, "plugin.dll");
    assert_eq!(entry.files[1].len, 10);
    assert_eq!(
        entry.files[1].sha256,
        sha256_hex(&fs::read(stored.path.join("plugin.dll")).unwrap())
    );
    let raw = fs::read_to_string(version_dir.join("entry.json")).unwrap();
    assert!(raw.contains("\"installed_at\""));
    assert!(raw.contains("\"sha256\""));
    let _ = fs::remove_dir_all(directory);
}

#[test]
fn rejects_ids_and_versions_outside_the_allow_list() {
    let directory = temp_dir("store-ids");
    let source = payload_source(&directory);
    let store = Store::new(directory.clone());
    for bad in [
        "",
        ".",
        "..",
        "../evil",
        "a/b",
        "a\\b",
        "white space",
        "café",
    ] {
        let error = store
            .import_dir(&source, bad, "1.0", "nexus:1")
            .unwrap_err();
        assert!(
            matches!(error, StoreError::InvalidId(value) if value == bad),
            "mod id {bad}"
        );
    }
    for bad in ["", ".", "..", "../1.0", "1.0/beta"] {
        let error = store
            .import_dir(&source, "mod", bad, "nexus:1")
            .unwrap_err();
        assert!(
            matches!(error, StoreError::InvalidVersion(value) if value == bad),
            "version {bad}"
        );
    }
    assert!(matches!(
        store.remove("..", "1.0"),
        Err(StoreError::InvalidId(_))
    ));
    assert!(matches!(
        store.remove("mod", ".."),
        Err(StoreError::InvalidVersion(_))
    ));
    assert!(store.resolve("../evil", "1.0").is_none());
    assert!(!directory.join("mods").exists());
    let _ = fs::remove_dir_all(directory);
}

#[test]
fn refuses_to_replace_an_existing_version() {
    let directory = temp_dir("store-duplicate");
    let source = payload_source(&directory);
    let store = Store::new(directory.clone());
    store.import_dir(&source, "mod", "1.0", "nexus:1").unwrap();
    let error = store
        .import_dir(&source, "mod", "1.0", "nexus:2")
        .unwrap_err();
    assert!(matches!(error, StoreError::AlreadyExists(path) if path.ends_with("mod/1.0")));
    assert_eq!(store.read_entry("mod", "1.0").unwrap().source, "nexus:1");
    let _ = fs::remove_dir_all(directory);
}

#[test]
fn lists_resolves_and_removes_versions() {
    let directory = temp_dir("store-list");
    let source = payload_source(&directory);
    let store = Store::new(directory.clone());
    store
        .import_dir(&source, "beta", "2.0", "github:o/r")
        .unwrap();
    store
        .import_dir(&source, "alpha", "1.0", "github:o/r")
        .unwrap();
    let listed = store.list().unwrap();
    let keys: Vec<(&str, &str)> = listed
        .iter()
        .map(|stored| (stored.mod_id.as_str(), stored.version.as_str()))
        .collect();
    assert_eq!(keys, vec![("alpha", "1.0"), ("beta", "2.0")]);
    let payload = store.resolve("alpha", "1.0").unwrap();
    assert!(payload.join("plugin.dll").is_file());
    assert!(store.resolve("alpha", "9.9").is_none());
    store.remove("alpha", "1.0").unwrap();
    assert!(store.resolve("alpha", "1.0").is_none());
    assert!(!directory.join("mods/alpha").exists());
    store.remove("alpha", "1.0").unwrap();
    assert_eq!(store.list().unwrap().len(), 1);
    let _ = fs::remove_dir_all(directory);
}

#[test]
fn an_empty_store_lists_nothing() {
    let directory = temp_dir("store-none");
    let store = Store::new(directory.clone());
    assert!(store.list().unwrap().is_empty());
    assert!(store.resolve("mod", "1.0").is_none());
    assert!(store.read_entry("mod", "1.0").is_none());
    store.remove("mod", "1.0").unwrap();
    let _ = fs::remove_dir_all(directory);
}

#[test]
fn rejects_empty_and_non_directory_sources() {
    let directory = temp_dir("store-source");
    let empty = directory.join("empty");
    fs::create_dir_all(empty.join("nested")).unwrap();
    let store = Store::new(directory.clone());
    assert!(matches!(
        store.import_dir(&empty, "mod", "1.0", "nexus:1"),
        Err(StoreError::EmptySource(_))
    ));
    let file = directory.join("archive.zip");
    fs::write(&file, b"PK").unwrap();
    assert!(matches!(
        store.import_dir(&file, "mod", "1.0", "nexus:1"),
        Err(StoreError::Io { .. })
    ));
    assert!(matches!(
        store.import_dir(&directory.join("missing"), "mod", "1.0", "nexus:1"),
        Err(StoreError::Io { .. })
    ));
    assert!(!directory.join("Store").exists());
    let _ = fs::remove_dir_all(directory);
}

#[cfg(unix)]
#[test]
fn rejects_symbolic_links_inside_the_source() {
    use std::os::unix::fs::symlink;
    let directory = temp_dir("store-symlink");
    let source = directory.join("source");
    fs::create_dir_all(&source).unwrap();
    fs::write(source.join("real.dll"), b"MZ").unwrap();
    let outside = directory.join("outside.dll");
    fs::write(&outside, b"foreign").unwrap();
    symlink(&outside, source.join("link.dll")).unwrap();
    let store = Store::new(directory.clone());
    let error = store
        .import_dir(&source, "mod", "1.0", "nexus:1")
        .unwrap_err();
    assert!(matches!(error, StoreError::SourceSymlink(_)));
    fs::remove_file(source.join("link.dll")).unwrap();
    symlink(&directory, source.join("linked-dir")).unwrap();
    let error = store
        .import_dir(&source, "mod", "1.0", "nexus:1")
        .unwrap_err();
    assert!(matches!(error, StoreError::SourceSymlink(_)));
    assert!(store.resolve("mod", "1.0").is_none());
    assert!(!directory.join("Store").exists());
    let _ = fs::remove_dir_all(directory);
}

#[test]
fn refuses_more_files_than_the_entry_limit() {
    let directory = temp_dir("store-many");
    let source = directory.join("source");
    fs::create_dir_all(&source).unwrap();
    for index in 0..=MAX_ENTRIES {
        fs::write(source.join(format!("file{index:04}.txt")), b"x").unwrap();
    }
    let store = Store::new(directory.clone());
    let error = store
        .import_dir(&source, "mod", "1.0", "nexus:1")
        .unwrap_err();
    assert!(matches!(error, StoreError::TooManyFiles { .. }));
    assert!(store.resolve("mod", "1.0").is_none());
    let _ = fs::remove_dir_all(directory);
}

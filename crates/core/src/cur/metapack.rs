//! Offline CUR metapack snapshots. The Hub validates the full portable manifest.

use std::collections::BTreeSet;
use std::io::{self, Read};
use std::path::Path;

use serde::Deserialize;
use sha2::{Digest, Sha256};

use super::{MAX_INDEX_BYTES, exact, valid_id, valid_lower_hex, valid_version};
use crate::{install::is_safe_component, paths::is_link};

#[cfg(unix)]
#[path = "metapack_unix.rs"]
mod platform;
#[cfg(windows)]
#[path = "metapack_windows.rs"]
mod platform;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Snapshot {
    schema_version: u32,
    releases: Vec<Release>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Release {
    id: String,
    version: String,
    file: String,
    sha256: String,
    revoked_at: Option<String>,
}

pub(crate) fn versions(index: &Path) -> io::Result<Vec<String>> {
    Ok(load(index)?
        .into_iter()
        .filter(|release| release.revoked_at.is_none())
        .map(|release| format!("{}@{}", release.id, release.version))
        .collect())
}

pub(crate) fn read(index: &Path, key: &str) -> io::Result<Vec<u8>> {
    let (id, version) = exact(key).ok_or_else(|| invalid(index, "expected a CUR ID@version"))?;
    let release = load(index)?
        .into_iter()
        .find(|r| r.id == id && r.version == version)
        .ok_or_else(|| invalid(index, &format!("missing metapack {key}")))?;
    if release.revoked_at.is_some() {
        return Err(invalid(index, &format!("revoked metapack {key}")));
    }
    let path = index.with_file_name(release.file);
    let bytes = read_file(&path)?;
    if format!("{:x}", Sha256::digest(&bytes)) != release.sha256 {
        return Err(invalid(&path, "metapack SHA-256 mismatch"));
    }

    #[derive(Deserialize)]
    struct Manifest {
        format: u32,
        entries: Vec<Entry>,
    }
    #[derive(Deserialize)]
    struct Entry {
        embedded: bool,
    }
    let manifest: Manifest = parse_object(&path, &bytes)?;
    if manifest.format != 1 || manifest.entries.iter().any(|entry| entry.embedded) {
        return Err(invalid(&path, "expected a plain .cupkg v1 without embeds"));
    }
    Ok(bytes)
}

fn load(index: &Path) -> io::Result<Vec<Release>> {
    let snapshot: Snapshot = parse_object(index, &read_file(index)?)?;
    if snapshot.schema_version != 1 {
        return Err(invalid(index, "unsupported CUR metapack index version"));
    }
    let mut seen = BTreeSet::new();
    for (i, release) in snapshot.releases.iter().enumerate() {
        if !valid_id(&release.id)
            || !valid_version(&release.version)
            || !valid_file_name(&release.file)
            || !valid_lower_hex(&release.sha256, 64)
            || release
                .revoked_at
                .as_ref()
                .is_some_and(|time| chrono::DateTime::parse_from_rfc3339(time).is_err())
            || !seen.insert((&release.id, &release.version))
        {
            let reason = format!("invalid or duplicate metapack release #{}", i + 1);
            return Err(invalid(index, &reason));
        }
    }
    Ok(snapshot.releases)
}

fn valid_file_name(name: &str) -> bool {
    is_safe_component(name)
        && name.ends_with(".cupkg")
        && name
            .as_bytes()
            .first()
            .is_some_and(u8::is_ascii_alphanumeric)
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_'))
}

fn invalid(path: &Path, reason: &str) -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidData,
        format!("{}: {reason}", path.display()),
    )
}

fn parse_object<T: serde::de::DeserializeOwned>(path: &Path, bytes: &[u8]) -> io::Result<T> {
    // Serde also accepts positional arrays for structs, but snapshots are JSON objects.
    if !bytes.trim_ascii_start().starts_with(b"{") {
        return Err(invalid(path, "expected a JSON object"));
    }
    serde_json::from_slice(bytes).map_err(|e| invalid(path, &format!("invalid JSON: {e}")))
}

fn read_file(path: &Path) -> io::Result<Vec<u8>> {
    let context = |e: io::Error| io::Error::new(e.kind(), format!("{}: {e}", path.display()));
    platform::check_path(path)?;
    for parent in path.ancestors().skip(1) {
        if !parent.as_os_str().is_empty() && is_link(&parent.symlink_metadata().map_err(context)?) {
            return Err(invalid(parent, "linked snapshot directory"));
        }
    }
    let before = path.symlink_metadata().map_err(context)?;
    if !before.is_file() || is_link(&before) {
        return Err(invalid(path, "expected a regular file, not a link"));
    }
    let file = platform::open(path).map_err(context)?;
    let opened = file.metadata().map_err(context)?;
    if !opened.is_file() || is_link(&opened) {
        return Err(invalid(path, "file changed while opening"));
    }
    platform::check_file(path, &file, &before, &opened)?;
    let mut bytes = Vec::new();
    file.take(MAX_INDEX_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(context)?;
    if bytes.len() as u64 > MAX_INDEX_BYTES {
        return Err(invalid(path, "CUR metapack file exceeds 2 MiB"));
    }
    Ok(bytes)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, reason = "disposable index fixtures")]
mod tests {
    use super::*;
    use crate::test_support::temp_dir;
    use serde_json::{Value, json};
    use std::fs;

    const KEY: &str = "cur:demo/starter@1.0.0";
    const FILE: &str = "starter-1.0.0.cupkg";
    const MANIFEST: &[u8] = b" {\"format\":1,\"entries\":[{\"embedded\":false}]}\r\n";

    fn release(bytes: &[u8]) -> Value {
        json!({
            "id": "cur:demo/starter", "version": "1.0.0", "file": FILE,
            "sha256": format!("{:x}", Sha256::digest(bytes)), "revoked_at": null
        })
    }

    fn write_index(index: &Path, releases: Value) {
        let snapshot = json!({"schema_version": 1, "releases": releases});
        fs::write(index, snapshot.to_string()).unwrap();
    }

    #[test]
    fn exact_selection_rechecks_bytes_and_revocation() {
        let dir = temp_dir("metapack");
        let index = dir.join("index.json");
        let mut first = release(MANIFEST);
        let mut second = first.clone();
        second["version"] = json!("2.0.0");
        second["file"] = json!("other.cupkg");
        second.as_object_mut().unwrap().remove("revoked_at");
        write_index(&index, json!([first, second]));
        assert_eq!(versions(&index).unwrap(), [KEY, "cur:demo/starter@2.0.0"]);
        assert!(read(&index, "cur:demo/starter").is_err());
        assert!(read(&index, "cur:demo/starter@2.0.0").is_err());
        assert!(read(&index, "cur:demo/starter@3.0.0").is_err());
        let path = dir.join(FILE);
        fs::write(&path, MANIFEST).unwrap();
        assert_eq!(read(&index, KEY).unwrap(), MANIFEST);
        fs::write(&path, MANIFEST.trim_ascii()).unwrap();
        let error = read(&index, KEY).unwrap_err();
        assert!(error.to_string().contains("SHA-256"));
        fs::write(&path, MANIFEST).unwrap();
        first["revoked_at"] = json!("2026-01-01T00:00:00Z");
        write_index(&index, json!([first, second]));
        assert_eq!(versions(&index).unwrap(), ["cur:demo/starter@2.0.0"]);
        let error = read(&index, KEY).unwrap_err();
        assert!(error.to_string().contains("revoked"));
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn rejects_ambiguous_or_invalid_snapshots() {
        let dir = temp_dir("metapack-invalid");
        let index = dir.join("index.json");
        let good = release(MANIFEST);
        fs::write(&index, br#"{"schema_version":2,"releases":[]}"#).unwrap();
        assert!(versions(&index).is_err());
        for (field, bad) in [
            ("id", "cur:Bad/name"),
            ("version", "01.0.0"),
            ("sha256", &"A".repeat(64)),
            ("sha256", "123"),
            ("revoked_at", ""),
            ("url", "https://example.org/pack.cupkg"),
            ("file", "../a.cupkg"),
            ("file", r"..\a.cupkg"),
            ("file", "C:a.cupkg"),
            ("file", "/a.cupkg"),
            ("file", "https://example.org/a.cupkg"),
            ("file", "NUL.cupkg"),
            ("file", "pack.zip"),
        ] {
            let mut item = good.clone();
            item[field] = json!(bad);
            write_index(&index, json!([item]));
            assert!(versions(&index).is_err(), "{field}={bad}");
        }
        let mut revoked = good.clone();
        revoked["revoked_at"] = json!("2026-01-01T00:00:00Z");
        write_index(&index, json!([good, revoked]));
        assert!(versions(&index).is_err());
        assert!(read(&index, KEY).is_err());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn matching_digest_cannot_authorize_embeds_or_oversized_data() {
        let dir = temp_dir("metapack-bytes");
        let index = dir.join("index.json");
        let path = dir.join(FILE);
        for bad in [
            "PK\x03\x04",
            r#"{"format":1,"entries":[{"embedded":true}]}"#,
            r#"{"format":2,"entries":[]}"#,
            r#"{"format":1,"entries":[]}{}"#,
            r#"[1,[]]"#,
        ] {
            fs::write(&path, bad).unwrap();
            write_index(&index, json!([release(bad.as_bytes())]));
            assert!(read(&index, KEY).is_err());
        }
        let mut large = MANIFEST.to_vec();
        large.resize(MAX_INDEX_BYTES as usize, b' ');
        fs::write(&path, &large).unwrap();
        write_index(&index, json!([release(&large)]));
        assert_eq!(read(&index, KEY).unwrap().len(), large.len());
        large.push(b' ');
        fs::write(&path, &large).unwrap();
        write_index(&index, json!([release(&large)]));
        assert!(read(&index, KEY).is_err());
        let mut padded = br#"{"schema_version":1,"releases":[]}"#.to_vec();
        padded.resize(MAX_INDEX_BYTES as usize + 1, b' ');
        fs::write(&index, padded).unwrap();
        assert!(versions(&index).is_err());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn refuses_links_even_with_a_matching_digest() {
        let dir = temp_dir("metapack-links");
        let index = dir.join("index.json");
        write_index(&index, json!([release(MANIFEST)]));
        let source = dir.join("data");
        fs::write(&source, MANIFEST).unwrap();
        fs::hard_link(&source, dir.join(FILE)).unwrap();
        assert!(read(&index, KEY).is_err());
        #[cfg(unix)]
        {
            use std::os::unix::fs::symlink;
            let alias = dir.join("alias.json");
            let linked_dir = dir.join("linked");
            symlink(&dir, &linked_dir).unwrap();
            assert!(versions(&linked_dir.join("index.json")).is_err());
            symlink(&index, &alias).unwrap();
            assert!(versions(&alias).is_err());
            fs::remove_file(dir.join(FILE)).unwrap();
            symlink(&source, dir.join(FILE)).unwrap();
            assert!(read(&index, KEY).is_err());
        }
        fs::remove_dir_all(dir).unwrap();
    }
}

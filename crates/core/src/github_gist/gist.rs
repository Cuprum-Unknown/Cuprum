//! Secret GitHub Gist storage for portable `.cupkg` JSON profile manifests.

use std::collections::BTreeMap;

use chrono::Utc;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use super::auth::GithubGistError;
use crate::network::{Fetch, Network, NetworkError};

pub const INDEX_FILE: &str = "cuprum-backup-index.json";
const INDEX_SCHEMA_VERSION: u32 = 1;
const GIST_DESCRIPTION: &str = "Cuprum Profile Backups (managed by Cuprum)";
const GITHUB_API_HOST: &str = "api.github.com";
const GIST_RAW_HOST: &str = "gist.githubusercontent.com";
const GISTS_URL: &str = "https://api.github.com/gists";
const MAX_GIST_JSON_BYTES: u64 = 4 * 1024 * 1024;
const MAX_PROFILE_FILE_BYTES: u64 = 2 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GistBackupEntry {
    pub id: String,
    pub name: String,
    pub file: String,
    pub updated_at_utc: String,
    pub mod_count: usize,
    pub sha256: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GistBackupIndex {
    pub schema_version: u32,
    pub profiles: Vec<GistBackupEntry>,
}

impl Default for GistBackupIndex {
    fn default() -> Self {
        Self {
            schema_version: INDEX_SCHEMA_VERSION,
            profiles: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GistBackupSnapshot {
    pub gist_id: String,
    pub html_url: Option<String>,
    pub backups: Vec<GistBackupEntry>,
}

#[derive(Deserialize)]
struct GistListItem {
    id: String,
    #[serde(default)]
    public: bool,
    #[serde(default)]
    files: BTreeMap<String, serde_json::Value>,
}

#[derive(Deserialize)]
struct GistDetail {
    id: String,
    #[serde(default)]
    html_url: Option<String>,
    #[serde(default)]
    files: BTreeMap<String, GistFile>,
}

#[derive(Deserialize)]
struct GistFile {
    #[serde(default)]
    content: Option<String>,
    #[serde(default)]
    truncated: bool,
    #[serde(default)]
    raw_url: Option<String>,
}

/// Builds a safe, deterministic Gist filename for a profile identifier or name.
pub fn profile_filename(profile_id: &str) -> String {
    let mut slug = String::new();
    for ch in profile_id.chars() {
        if ch.is_ascii_alphanumeric() || ch == '-' || ch == '_' {
            slug.push(ch.to_ascii_lowercase());
        } else if !slug.ends_with('-') {
            slug.push('-');
        }
        if slug.len() >= 48 {
            break;
        }
    }
    let slug = slug.trim_matches('-');
    let suffix = if slug.is_empty() {
        let digest = sha256_hex(profile_id.as_bytes());
        digest[..12].to_owned()
    } else {
        let digest = sha256_hex(profile_id.as_bytes());
        format!("{slug}-{}", &digest[..8])
    };
    format!("profile-{suffix}.cupkg.json")
}

fn valid_gist_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 64 && id.bytes().all(|b| b.is_ascii_alphanumeric())
}

fn valid_backup_filename(name: &str) -> bool {
    name.starts_with("profile-")
        && name.ends_with(".cupkg.json")
        && name.len() <= 96
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
}

fn valid_gist_html_url(raw: &str) -> Option<String> {
    let url = reqwest::Url::parse(raw).ok()?;
    (url.scheme() == "https"
        && url.host_str() == Some("gist.github.com")
        && url.port().is_none()
        && url.username().is_empty()
        && url.password().is_none())
    .then(|| raw.to_owned())
}

fn valid_gist_raw_url(raw: &str) -> Option<String> {
    let url = reqwest::Url::parse(raw).ok()?;
    (url.scheme() == "https"
        && url.host_str() == Some(GIST_RAW_HOST)
        && url.port().is_none()
        && url.username().is_empty()
        && url.password().is_none())
    .then(|| raw.to_owned())
}

fn sha256_hex(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

fn api_headers(auth: &str) -> [(&'static str, &str); 3] {
    [
        ("Accept", "application/vnd.github+json"),
        ("X-GitHub-Api-Version", "2022-11-28"),
        ("Authorization", auth),
    ]
}

fn fetch_gist_by_id(
    network: &Network,
    auth: &str,
    gist_id: &str,
) -> Result<Option<GistDetail>, GithubGistError> {
    if !valid_gist_id(gist_id) {
        return Ok(None);
    }
    let url = format!("{GISTS_URL}/{gist_id}");
    match network.get_with_headers(&url, &api_headers(auth), MAX_GIST_JSON_BYTES) {
        Ok(Fetch::Fetched { body, .. }) => {
            let detail: GistDetail = serde_json::from_slice(&body)
                .map_err(|error| GithubGistError::InvalidResponse(error.to_string()))?;
            Ok(Some(detail))
        }
        Ok(Fetch::NotModified) => Err(GithubGistError::InvalidResponse("unexpected 304".into())),
        Err(NetworkError::HttpStatus { status: 404, .. }) => Ok(None),
        Err(error) => Err(error.into()),
    }
}

fn find_existing_gist(
    network: &Network,
    auth: &str,
    saved_gist_id: Option<&str>,
) -> Result<Option<GistDetail>, GithubGistError> {
    if let Some(id) = saved_gist_id
        && let Some(detail) = fetch_gist_by_id(network, auth, id)?
    {
        return Ok(Some(detail));
    }
    let url = format!("{GISTS_URL}?per_page=100");
    let body = match network.get_with_headers(&url, &api_headers(auth), MAX_GIST_JSON_BYTES)? {
        Fetch::Fetched { body, .. } => body,
        Fetch::NotModified => {
            return Err(GithubGistError::InvalidResponse("unexpected 304".into()));
        }
    };
    let items: Vec<GistListItem> = serde_json::from_slice(&body)
        .map_err(|error| GithubGistError::InvalidResponse(error.to_string()))?;
    let Some(found) = items
        .into_iter()
        .find(|item| !item.public && item.files.contains_key(INDEX_FILE))
    else {
        return Ok(None);
    };
    fetch_gist_by_id(network, auth, &found.id)
}

fn read_gist_file_bytes(file: &GistFile) -> Result<Vec<u8>, GithubGistError> {
    if !file.truncated
        && let Some(content) = &file.content
    {
        if content.len() as u64 > MAX_PROFILE_FILE_BYTES {
            return Err(GithubGistError::InvalidResponse(
                "backup file exceeds size limit".into(),
            ));
        }
        return Ok(content.as_bytes().to_vec());
    }
    let Some(raw_url) = file.raw_url.as_deref().and_then(valid_gist_raw_url) else {
        return Err(GithubGistError::InvalidResponse(
            "missing or invalid Gist raw URL".into(),
        ));
    };
    let raw_client = Network::same_host(GIST_RAW_HOST)?;
    match raw_client.get(&raw_url, None, None, MAX_PROFILE_FILE_BYTES)? {
        Fetch::Fetched { body, .. } => Ok(body),
        Fetch::NotModified => Err(GithubGistError::InvalidResponse("unexpected 304".into())),
    }
}

fn parse_index(detail: &GistDetail) -> Result<GistBackupIndex, GithubGistError> {
    let Some(file) = detail.files.get(INDEX_FILE) else {
        return Ok(GistBackupIndex::default());
    };
    let bytes = read_gist_file_bytes(file)?;
    let mut index: GistBackupIndex = serde_json::from_slice(&bytes)
        .map_err(|error| GithubGistError::InvalidResponse(error.to_string()))?;
    if index.schema_version != INDEX_SCHEMA_VERSION {
        return Err(GithubGistError::InvalidResponse(format!(
            "unsupported backup index schema version {}",
            index.schema_version
        )));
    }
    index
        .profiles
        .retain(|entry| valid_backup_filename(&entry.file));
    Ok(index)
}

fn snapshot_from_detail(detail: &GistDetail) -> Result<GistBackupSnapshot, GithubGistError> {
    let mut index = parse_index(detail)?;
    index
        .profiles
        .sort_by(|a, b| b.updated_at_utc.cmp(&a.updated_at_utc));
    Ok(GistBackupSnapshot {
        gist_id: detail.id.clone(),
        html_url: detail.html_url.as_deref().and_then(valid_gist_html_url),
        backups: index.profiles,
    })
}

pub fn list_backups(
    token: &str,
    saved_gist_id: Option<&str>,
) -> Result<Option<GistBackupSnapshot>, GithubGistError> {
    let network = Network::same_host(GITHUB_API_HOST)?;
    let auth = format!("Bearer {token}");
    let Some(detail) = find_existing_gist(&network, &auth, saved_gist_id)? else {
        return Ok(None);
    };
    Ok(Some(snapshot_from_detail(&detail)?))
}

pub fn upload_profile_backup(
    token: &str,
    saved_gist_id: Option<&str>,
    profile_id: &str,
    profile_name: &str,
    mod_count: usize,
    manifest_bytes: &[u8],
) -> Result<GistBackupSnapshot, GithubGistError> {
    if manifest_bytes.len() as u64 > MAX_PROFILE_FILE_BYTES {
        return Err(GithubGistError::InvalidResponse(
            "profile manifest exceeds 2 MiB limit".into(),
        ));
    }
    let manifest_text = std::str::from_utf8(manifest_bytes)
        .map_err(|_| GithubGistError::InvalidResponse("manifest must be valid UTF-8".into()))?;
    let file = profile_filename(profile_id);
    let entry = GistBackupEntry {
        id: profile_id.to_owned(),
        name: profile_name.to_owned(),
        file: file.clone(),
        updated_at_utc: Utc::now().to_rfc3339(),
        mod_count,
        sha256: sha256_hex(manifest_bytes),
    };

    let network = Network::same_host(GITHUB_API_HOST)?;
    let auth = format!("Bearer {token}");
    let existing = find_existing_gist(&network, &auth, saved_gist_id)?;
    let mut index = match &existing {
        Some(detail) => parse_index(detail)?,
        None => GistBackupIndex::default(),
    };
    index
        .profiles
        .retain(|item| item.id != entry.id && item.file != entry.file);
    index.profiles.push(entry);
    let index_json = serde_json::to_string_pretty(&index)
        .map_err(|error| GithubGistError::InvalidResponse(error.to_string()))?;

    let mut files = serde_json::Map::new();
    files.insert(file, serde_json::json!({ "content": manifest_text }));
    files.insert(
        INDEX_FILE.to_owned(),
        serde_json::json!({ "content": index_json }),
    );

    let response_body = match existing {
        Some(detail) => {
            let url = format!("{GISTS_URL}/{}", detail.id);
            let payload = serde_json::json!({
                "description": GIST_DESCRIPTION,
                "files": files,
            });
            let body = serde_json::to_vec(&payload)
                .map_err(|error| GithubGistError::InvalidResponse(error.to_string()))?;
            network.patch_json_with_headers(
                &url,
                &api_headers(&auth),
                &body,
                MAX_GIST_JSON_BYTES,
            )?
        }
        None => {
            let payload = serde_json::json!({
                "description": GIST_DESCRIPTION,
                "public": false,
                "files": files,
            });
            let body = serde_json::to_vec(&payload)
                .map_err(|error| GithubGistError::InvalidResponse(error.to_string()))?;
            network.post_json_with_headers(
                GISTS_URL,
                &api_headers(&auth),
                &body,
                MAX_GIST_JSON_BYTES,
            )?
        }
    };
    let updated: GistDetail = serde_json::from_slice(&response_body)
        .map_err(|error| GithubGistError::InvalidResponse(error.to_string()))?;
    snapshot_from_detail(&updated)
}

pub fn download_backup_manifest(
    token: &str,
    saved_gist_id: Option<&str>,
    file_name: &str,
    expected_sha256: &str,
) -> Result<Vec<u8>, GithubGistError> {
    if !valid_backup_filename(file_name) {
        return Err(GithubGistError::InvalidResponse(
            "invalid backup filename".into(),
        ));
    }
    let network = Network::same_host(GITHUB_API_HOST)?;
    let auth = format!("Bearer {token}");
    let detail = find_existing_gist(&network, &auth, saved_gist_id)?
        .ok_or_else(|| GithubGistError::InvalidResponse("backup Gist not found".into()))?;
    let file = detail
        .files
        .get(file_name)
        .ok_or_else(|| GithubGistError::InvalidResponse("backup file not found in Gist".into()))?;
    let bytes = read_gist_file_bytes(file)?;
    if sha256_hex(&bytes) != expected_sha256 {
        return Err(GithubGistError::InvalidResponse(
            "backup file checksum mismatch".into(),
        ));
    }
    Ok(bytes)
}

pub fn delete_backup(
    token: &str,
    saved_gist_id: Option<&str>,
    file_name: &str,
) -> Result<GistBackupSnapshot, GithubGistError> {
    if !valid_backup_filename(file_name) {
        return Err(GithubGistError::InvalidResponse(
            "invalid backup filename".into(),
        ));
    }
    let network = Network::same_host(GITHUB_API_HOST)?;
    let auth = format!("Bearer {token}");
    let detail = find_existing_gist(&network, &auth, saved_gist_id)?
        .ok_or_else(|| GithubGistError::InvalidResponse("backup Gist not found".into()))?;
    let mut index = parse_index(&detail)?;
    index.profiles.retain(|entry| entry.file != file_name);
    let index_json = serde_json::to_string_pretty(&index)
        .map_err(|error| GithubGistError::InvalidResponse(error.to_string()))?;

    let mut files = serde_json::Map::new();
    files.insert(file_name.to_owned(), serde_json::Value::Null);
    files.insert(
        INDEX_FILE.to_owned(),
        serde_json::json!({ "content": index_json }),
    );
    let payload = serde_json::json!({ "files": files });
    let body = serde_json::to_vec(&payload)
        .map_err(|error| GithubGistError::InvalidResponse(error.to_string()))?;
    let url = format!("{GISTS_URL}/{}", detail.id);
    let response_body =
        network.patch_json_with_headers(&url, &api_headers(&auth), &body, MAX_GIST_JSON_BYTES)?;
    let updated: GistDetail = serde_json::from_slice(&response_body)
        .map_err(|error| GithubGistError::InvalidResponse(error.to_string()))?;
    snapshot_from_detail(&updated)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn profile_filenames_are_safe_and_deterministic() {
        let a = profile_filename("profile-abc_123");
        let b = profile_filename("../evil/../../中文 档案");
        assert!(valid_backup_filename(&a));
        assert!(valid_backup_filename(&b));
        assert_eq!(a, profile_filename("profile-abc_123"));
        assert_ne!(a, b);
        assert!(!valid_backup_filename("../escape.cupkg.json"));
        assert!(!valid_backup_filename("cuprum-backup-index.json"));
    }

    #[test]
    fn gist_url_validators_enforce_exact_hosts() {
        assert!(valid_gist_html_url("https://gist.github.com/alice/12345").is_some());
        assert!(valid_gist_html_url("http://gist.github.com/alice/12345").is_none());
        assert!(valid_gist_html_url("https://evil.example/alice/12345").is_none());
        assert!(
            valid_gist_raw_url("https://gist.githubusercontent.com/alice/12345/raw/file.json")
                .is_some()
        );
        assert!(valid_gist_raw_url("https://api.github.com/gists/12345").is_none());
    }

    #[test]
    fn index_parsing_filters_invalid_filenames_and_rejects_unknown_schema() {
        let valid_detail = GistDetail {
            id: "abc123".into(),
            html_url: Some("https://gist.github.com/alice/abc123".into()),
            files: BTreeMap::from([(
                INDEX_FILE.into(),
                GistFile {
                    content: Some(
                        r#"{"schemaVersion":1,"profiles":[{"id":"p1","name":"Default","file":"profile-p1-12345678.cupkg.json","updatedAtUtc":"2026-12-29T00:00:00Z","modCount":3,"sha256":"abc"},{"id":"bad","name":"Bad","file":"../evil.json","updatedAtUtc":"2026-12-29T00:00:00Z","modCount":1,"sha256":"def"}]}"#
                            .into(),
                    ),
                    truncated: false,
                    raw_url: None,
                },
            )]),
        };
        let snapshot = snapshot_from_detail(&valid_detail).unwrap();
        assert_eq!(snapshot.backups.len(), 1);
        assert_eq!(snapshot.backups[0].name, "Default");

        let future_detail = GistDetail {
            id: "abc123".into(),
            html_url: None,
            files: BTreeMap::from([(
                INDEX_FILE.into(),
                GistFile {
                    content: Some(r#"{"schemaVersion":99,"profiles":[]}"#.into()),
                    truncated: false,
                    raw_url: None,
                },
            )]),
        };
        assert!(snapshot_from_detail(&future_detail).is_err());
    }
}

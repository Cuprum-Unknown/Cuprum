//! Offline reader for historical GitHub source manifests.
use std::fs;
use std::path::{Path, PathBuf};

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use crate::network::DEFAULT_MAX_BODY_BYTES;

use super::SourceManifest;

pub const DEFAULT_MANIFEST_URL: &str =
    "https://raw.githubusercontent.com/naroxeno/Cuprum-Store/main/manifest.json";
pub const CACHE_FILE: &str = "GithubSourcesCache.json";

const CACHE_SCHEMA_VERSION: u32 = 1;
const MAX_CACHE_BYTES: u64 = 2 * DEFAULT_MAX_BODY_BYTES;

#[derive(Debug)]
pub struct CachedSources {
    pub manifest: SourceManifest,
    pub fetched_at: DateTime<Utc>,
    pub etag: Option<String>,
    pub last_modified: Option<String>,
}

pub struct SourceCache {
    path: PathBuf,
}

impl SourceCache {
    pub fn new(app_data: &Path) -> Self {
        Self {
            path: app_data.join(CACHE_FILE),
        }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn load(&self) -> Option<CachedSources> {
        let metadata = fs::metadata(&self.path).ok()?;
        if metadata.len() > MAX_CACHE_BYTES {
            return None;
        }
        let text = fs::read_to_string(&self.path).ok()?;
        let document: CacheDocument = serde_json::from_str(&text).ok()?;
        if document.schema_version != CACHE_SCHEMA_VERSION
            || document.url != DEFAULT_MANIFEST_URL
            || document.raw.len() as u64 > DEFAULT_MAX_BODY_BYTES
        {
            return None;
        }
        let fetched_at = DateTime::parse_from_rfc3339(&document.fetched_at)
            .ok()?
            .with_timezone(&Utc);
        let manifest = SourceManifest::parse(&document.raw).ok()?;
        Some(CachedSources {
            manifest,
            fetched_at,
            etag: document.etag,
            last_modified: document.last_modified,
        })
    }
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct CacheDocument {
    schema_version: u32,
    url: String,
    fetched_at: String,
    #[serde(default)]
    etag: Option<String>,
    #[serde(default)]
    last_modified: Option<String>,
    raw: String,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::temp_dir;

    const RAW: &str = r#"{"schemaVersion":1,"generatedAt":"2026-11-19T00:00:00Z","mods":[]}"#;
    #[test]
    fn a_different_url_is_ignored() {
        let directory = temp_dir("source-cache-url");
        fs::create_dir_all(&directory).expect("mkdir");
        let cache = SourceCache::new(&directory);
        let document = CacheDocument {
            schema_version: CACHE_SCHEMA_VERSION,
            url: "https://example.com/manifest.json".to_owned(),
            fetched_at: Utc::now().to_rfc3339(),
            etag: None,
            last_modified: None,
            raw: RAW.to_owned(),
        };
        fs::write(cache.path(), serde_json::to_vec(&document).expect("json")).expect("write");
        assert!(cache.load().is_none());
        let mut document = document;
        document.url = DEFAULT_MANIFEST_URL.to_owned();
        fs::write(cache.path(), serde_json::to_vec(&document).unwrap()).unwrap();
        assert!(cache.load().unwrap().manifest.entries.is_empty());
        let _ = fs::remove_dir_all(&directory);
    }
}

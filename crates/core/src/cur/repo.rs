//! CUR v3 static repository catalog and per-package shard parsing with namespace isolation.

use std::collections::BTreeSet;

use reqwest::Url;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use super::{
    MAX_INDEX_BYTES, PackageKind, Recipe,
    dependency::{format_version_key, parse_version_key},
    hosts::valid_public_page_url,
    valid_lower_hex, valid_official_id, valid_segment, valid_text,
};

pub const CATALOG_URL: &str =
    "https://raw.githubusercontent.com/Cuprum-Unknown/Cuprum-Store/cur-v3/cur/v3/catalog.json";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CurSourceConfig {
    pub id: String,
    pub catalog_url: String,
    #[serde(default = "default_enabled")]
    pub enabled: bool,
}

fn default_enabled() -> bool {
    true
}

impl CurSourceConfig {
    pub fn validate(&self) -> Result<(), String> {
        if !valid_repo_id(&self.id) {
            return Err(format!(
                "Invalid CUR source ID {:?} (must be lowercase alphanumeric/hyphen, not official/local)",
                self.id
            ));
        }
        if !valid_catalog_url(&self.catalog_url) {
            return Err(format!(
                "Invalid CUR catalog URL {:?} (must be clean HTTPS ending in /catalog.json)",
                self.catalog_url
            ));
        }
        Ok(())
    }
}

/// Validates a third-party CUR repository ID (forbids reserved `"official"` and `"local"`).
pub fn valid_repo_id(value: &str) -> bool {
    valid_segment(value) && value != "official" && value != "local"
}

/// Validates a clean public HTTPS URL ending in `/catalog.json`.
pub fn valid_catalog_url(value: &str) -> bool {
    valid_public_page_url(value)
        && Url::parse(value)
            .ok()
            .is_some_and(|url| url.path().ends_with("/catalog.json"))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RepoCatalog {
    repo_id: Option<String>,
    revision: String,
    packages: Vec<RepoSummary>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RepoSummary {
    pub id: String,
    pub name: String,
    pub kind: PackageKind,
    #[serde(default)]
    pub latest_version: Option<String>,
    #[serde(default)]
    pub summary: Option<String>,
    #[serde(default)]
    pub tags: Vec<String>,
    pub sha256: String,
}

impl RepoCatalog {
    /// Parses a CUR v3 `catalog.json`.
    /// When `repo_id` is `Some(repo)`, every package ID must belong to `cur:<repo>/<ns>/<name>`.
    /// When `repo_id` is `None`, every package ID must be official `cur:<ns>/<name>`.
    pub fn parse(repo_id: Option<&str>, bytes: &[u8]) -> Result<Self, String> {
        if bytes.len() as u64 > MAX_INDEX_BYTES {
            return Err("CUR v3 catalog exceeds its 2 MiB size limit".into());
        }
        if let Some(repo) = repo_id
            && !valid_repo_id(repo)
        {
            return Err(format!("Invalid CUR repo_id: {repo}"));
        }
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Document {
            schema_version: u32,
            revision: String,
            packages: Vec<RepoSummary>,
        }
        let doc: Document = serde_json::from_slice(bytes)
            .map_err(|error| format!("Invalid CUR v3 catalog: {error}"))?;
        if doc.schema_version != 3 {
            return Err("Unsupported CUR v3 catalog version".into());
        }
        if !valid_lower_hex(&doc.revision, 40) {
            return Err("Invalid CUR v3 catalog revision".into());
        }
        for summary in &doc.packages {
            if !id_matches_scope(repo_id, &summary.id)
                || !valid_text(&summary.name, 128)
                || !valid_lower_hex(&summary.sha256, 64)
                || !summary
                    .latest_version
                    .as_deref()
                    .is_none_or(|v| parse_version_key(v).is_some())
                || summary
                    .summary
                    .as_deref()
                    .is_some_and(|text| !valid_text(text, 200))
                || summary.tags.len() > super::recipe::MAX_TAGS
            {
                return Err(format!("Invalid CUR v3 catalog summary {:?}", summary.id));
            }
        }
        if !doc.packages.windows(2).all(|pair| pair[0].id < pair[1].id) {
            return Err("CUR v3 catalog package IDs must be unique and sorted".into());
        }
        Ok(Self {
            repo_id: repo_id.map(str::to_owned),
            revision: doc.revision,
            packages: doc.packages,
        })
    }

    pub fn repo_id(&self) -> Option<&str> {
        self.repo_id.as_deref()
    }

    pub fn revision(&self) -> &str {
        &self.revision
    }

    pub fn packages(&self) -> &[RepoSummary] {
        &self.packages
    }

    pub fn summary(&self, id: &str) -> Option<&RepoSummary> {
        self.packages
            .binary_search_by_key(&id, |s| s.id.as_str())
            .ok()
            .map(|idx| &self.packages[idx])
    }

    /// Derives the per-package shard URL on the exact same HTTPS host as `catalog_url`.
    /// For the official `cur-v3` branch, pins the shard to the immutable commit `revision`.
    pub fn package_url(&self, catalog_url: &str, id: &str) -> Option<String> {
        let entry = self.summary(id)?;
        let (ns, name) = split_ns_name(self.repo_id.as_deref(), &entry.id)?;
        if self.repo_id.is_none()
            && let Some((base, _)) = catalog_url.split_once("/cur-v3/")
        {
            return Some(format!(
                "{base}/{}/cur/v3/packages/{ns}/{name}.json",
                self.revision
            ));
        }
        let base = catalog_url.strip_suffix("/catalog.json")?;
        Some(format!("{base}/packages/{ns}/{name}.json"))
    }

    /// Convenience helper for official `cur-v3` shard URLs pinned to `self.revision`.
    pub fn official_package_url(&self, id: &str) -> Option<String> {
        self.package_url(CATALOG_URL, id)
    }

    /// Verifies the shard SHA-256 and parses every CUR v3 `Recipe`, enforcing namespace scope.
    pub fn parse_package(&self, id: &str, bytes: &[u8]) -> Result<Vec<Recipe>, String> {
        let summary = self
            .summary(id)
            .ok_or_else(|| format!("CUR package {id:?} is absent from catalog"))?;
        if bytes.len() as u64 > MAX_INDEX_BYTES {
            return Err(format!("CUR shard {id} exceeds its 2 MiB size limit"));
        }
        if format!("{:x}", Sha256::digest(bytes)) != summary.sha256 {
            return Err(format!("CUR shard {id} has a SHA-256 mismatch"));
        }
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Shard {
            schema_version: u32,
            id: String,
            recipes: Vec<Recipe>,
        }
        let shard: Shard = serde_json::from_slice(bytes)
            .map_err(|error| format!("Invalid CUR v3 shard {id}: {error}"))?;
        if shard.schema_version != 3 || shard.id != id || shard.recipes.is_empty() {
            return Err(format!("Invalid v3 shard header for {id}"));
        }
        let mut seen = BTreeSet::new();
        for recipe in &shard.recipes {
            recipe.validate()?;
            if recipe.package.id != id
                || !id_matches_scope(self.repo_id.as_deref(), &recipe.package.id)
            {
                return Err(format!(
                    "Mismatched or out-of-scope recipe ID in shard {id}"
                ));
            }
            let key = format_version_key(&recipe.package.version, recipe.package.revision);
            if !seen.insert(key) {
                return Err(format!("Duplicate recipe version in shard {id}"));
            }
        }
        let latest = shard
            .recipes
            .iter()
            .filter(|recipe| recipe.available())
            .max_by_key(|recipe| recipe.parsed_version());
        if latest.map(Recipe::version_key) != summary.latest_version {
            return Err(format!("Latest release does not match catalog for {id}"));
        }
        let display = latest.or_else(|| {
            shard
                .recipes
                .iter()
                .max_by_key(|recipe| recipe.parsed_version())
        });
        if !display.is_some_and(|recipe| {
            recipe.package.name == summary.name && recipe.package.kind == summary.kind
        }) {
            return Err(format!("Display metadata does not match catalog for {id}"));
        }
        Ok(shard.recipes)
    }
}

fn id_matches_scope(repo_id: Option<&str>, id: &str) -> bool {
    match repo_id {
        None => valid_official_id(id),
        Some(repo) => split_ns_name(Some(repo), id).is_some(),
    }
}

fn split_ns_name<'a>(repo_id: Option<&str>, id: &'a str) -> Option<(&'a str, &'a str)> {
    let rest = id.strip_prefix(super::PREFIX)?;
    let parts: Vec<&str> = rest.split('/').collect();
    match (repo_id, parts.as_slice()) {
        (None, [ns, name]) if valid_segment(ns) && valid_segment(name) => Some((ns, name)),
        (Some(expected), [repo, ns, name])
            if *repo == expected && valid_segment(ns) && valid_segment(name) =>
        {
            Some((ns, name))
        }
        _ => None,
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, reason = "repo catalog unit tests use fixtures")]
mod tests {
    use super::*;
    use serde_json::json;

    const REV: &str = "0123456789abcdef0123456789abcdef01234567";

    #[test]
    fn validates_source_config_and_rejects_reserved_repo_ids() {
        for bad in ["official", "local", "Bad", "../evil", ""] {
            assert!(!valid_repo_id(bad), "expected invalid repo_id: {bad}");
        }
        let good = CurSourceConfig {
            id: "my-group".into(),
            catalog_url: "https://mods.example.org/cur/catalog.json".into(),
            enabled: true,
        };
        assert!(good.validate().is_ok());
        let bad_url = CurSourceConfig {
            id: "my-group".into(),
            catalog_url: "https://mods.example.org/cur/index.json".into(),
            enabled: true,
        };
        assert!(bad_url.validate().is_err());
    }

    #[test]
    fn enforces_namespace_scope_and_prevents_official_spoofing() {
        let sha = "a".repeat(64);
        let recipe = json!({
            "schema_version": 3,
            "package": {
                "id": "cur:friends/alice/hud",
                "version": "1.2.0",
                "revision": 2,
                "kind": "assets",
                "name": "Alice HUD",
                "upstream": "https://github.com/alice/hud",
                "license": "MIT"
            },
            "sources": [{
                "id": "img",
                "kind": "file",
                "filename": "a.png",
                "origin": { "type": "https", "url": "https://raw.githubusercontent.com/alice/hud/main/a.png" },
                "sha256": sha
            }],
            "install": [{
                "from": "img",
                "target": "plugins",
                "directory": "AliceHud"
            }]
        });
        let shard_bytes = serde_json::to_vec(&json!({
            "schema_version": 3,
            "id": "cur:friends/alice/hud",
            "recipes": [recipe]
        }))
        .unwrap();
        let shard_sha = format!("{:x}", Sha256::digest(&shard_bytes));

        let cat_bytes = serde_json::to_vec(&json!({
            "schema_version": 3,
            "revision": REV,
            "packages": [{
                "id": "cur:friends/alice/hud",
                "name": "Alice HUD",
                "kind": "assets",
                "latest_version": "1.2.0-2",
                "summary": "Custom HUD",
                "tags": ["hud"],
                "sha256": shard_sha
            }]
        }))
        .unwrap();

        let catalog = RepoCatalog::parse(Some("friends"), &cat_bytes).unwrap();
        assert_eq!(
            catalog
                .package_url(
                    "https://mods.example.org/cur/catalog.json",
                    "cur:friends/alice/hud"
                )
                .as_deref(),
            Some("https://mods.example.org/cur/packages/alice/hud.json")
        );
        let parsed = catalog
            .parse_package("cur:friends/alice/hud", &shard_bytes)
            .unwrap();
        assert_eq!(parsed.len(), 1);
        assert_eq!(parsed[0].version_key(), "1.2.0-2");

        // Another repo cannot serve cur:friends/alice/hud, nor can a third-party repo spoof official IDs!
        assert!(RepoCatalog::parse(Some("other"), &cat_bytes).is_err());
        let spoofed = serde_json::to_vec(&json!({
            "schema_version": 3,
            "revision": REV,
            "packages": [{
                "id": "cur:cuprum/cuprumbridge",
                "name": "Fake Bridge",
                "kind": "mod",
                "latest_version": "9.9.9",
                "sha256": shard_sha
            }]
        }))
        .unwrap();
        assert!(RepoCatalog::parse(Some("friends"), &spoofed).is_err());
    }
}

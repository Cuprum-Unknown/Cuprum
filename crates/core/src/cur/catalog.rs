//! Strict CUR v2 catalog and immutable per-package snapshot parsing.

use serde::{Deserialize, Deserializer};
use sha2::{Digest, Sha256};

use super::{
    Category, Index, MAX_INDEX_BYTES, PREFIX, Release, dependency::numeric_version,
    valid_lower_hex, valid_text, valid_version,
};

pub const CATALOG_URL: &str =
    "https://raw.githubusercontent.com/Cuprum-Unknown/Cuprum-Store/cur-v2/cur/v2/catalog.json";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Catalog {
    revision: String,
    packages: Vec<Summary>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Summary {
    pub id: String,
    pub name: String,
    pub category: Category,
    #[serde(deserialize_with = "nullable_version")]
    pub latest_version: Option<String>,
    pub sha256: String,
}

impl Catalog {
    pub fn parse(bytes: &[u8]) -> Result<Self, String> {
        if bytes.len() as u64 > MAX_INDEX_BYTES {
            return Err("CUR catalog exceeds its size limit".into());
        }
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct CatalogDocument {
            schema_version: u32,
            revision: String,
            packages: Vec<Summary>,
        }
        let document: CatalogDocument = serde_json::from_slice(bytes)
            .map_err(|error| format!("Invalid CUR catalog: {error}"))?;
        if document.schema_version != 2 {
            return Err("Unsupported CUR catalog version".into());
        }
        if !valid_lower_hex(&document.revision, 40) {
            return Err("Invalid CUR catalog revision".into());
        }
        for summary in &document.packages {
            if !super::valid_id(&summary.id)
                || !valid_text(&summary.name, 128)
                || !valid_lower_hex(&summary.sha256, 64)
                || !summary.latest_version.as_deref().is_none_or(valid_version)
            {
                return Err(format!("Invalid CUR catalog summary {:?}", summary.id));
            }
        }
        if !document
            .packages
            .windows(2)
            .all(|pair| pair[0].id < pair[1].id)
        {
            return Err("CUR catalog package IDs must be unique and sorted".into());
        }
        Ok(Self {
            revision: document.revision,
            packages: document.packages,
        })
    }

    pub fn revision(&self) -> &str {
        &self.revision
    }

    pub fn packages(&self) -> &[Summary] {
        &self.packages
    }

    pub(super) fn summary(&self, id: &str) -> Option<&Summary> {
        self.packages
            .binary_search_by_key(&id, |summary| summary.id.as_str())
            .ok()
            .map(|index| &self.packages[index])
    }

    pub fn package_url(&self, id: &str) -> Option<String> {
        let path = self.summary(id)?.id.strip_prefix(PREFIX)?;
        let (base, _) = CATALOG_URL.split_once("/cur-v2/")?;
        Some(format!(
            "{base}/{}/cur/v2/packages/{path}.json",
            self.revision
        ))
    }

    pub fn parse_package(&self, id: &str, bytes: &[u8]) -> Result<Index, String> {
        let summary = self
            .summary(id)
            .ok_or_else(|| format!("CUR package {id:?} is absent from catalog"))?;
        if bytes.len() as u64 > MAX_INDEX_BYTES {
            return Err(format!("CUR package {id} exceeds its size limit"));
        }
        if format!("{:x}", Sha256::digest(bytes)) != summary.sha256 {
            return Err(format!("CUR package {id} has a SHA-256 mismatch"));
        }
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct PackageDocument {
            schema_version: u32,
            id: String,
            releases: Vec<Release>,
        }
        let package: PackageDocument = serde_json::from_slice(bytes)
            .map_err(|error| format!("Invalid CUR package {id}: {error}"))?;
        if package.schema_version != 2 || package.id != id || package.releases.is_empty() {
            return Err(format!("Invalid shard header for CUR package {id}"));
        }
        if package
            .releases
            .iter()
            .any(|release| release.package.id != id)
        {
            return Err(format!("Mismatched release ID in CUR package {id}"));
        }
        let index = Index::from_releases(package.releases)?;
        let latest = index
            .available()
            .max_by_key(|release| numeric_version(&release.package.version));
        if latest.map(|release| release.package.version.as_str())
            != summary.latest_version.as_deref()
        {
            return Err(format!(
                "Latest release does not match CUR catalog for {id}"
            ));
        }
        let display = latest.or_else(|| {
            index
                .releases
                .iter()
                .max_by_key(|release| numeric_version(&release.package.version))
        });
        if !display.is_some_and(|release| {
            release.package.name == summary.name && release.package.category == summary.category
        }) {
            return Err(format!(
                "Display metadata does not match CUR catalog for {id}"
            ));
        }
        Ok(index)
    }
}

fn nullable_version<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<String>, D::Error> {
    Option::deserialize(deserializer)
}

//! Validated metadata from the static Cuprum User Repo index.

use std::collections::BTreeSet;
use std::path::Path;

use reqwest::Url;
mod catalog;
mod dependency;
pub mod images;
pub(crate) mod metapack;
mod reachable;
pub use catalog::{CATALOG_URL, Catalog, Summary};
pub use dependency::Dependency;
use serde::{Deserialize, Serialize};

pub const PREFIX: &str = "cur:";
pub const BRIDGE_ID: &str = "cur:cuprum/cuprumbridge";
pub const INDEX_URL: &str =
    "https://raw.githubusercontent.com/Cuprum-Unknown/Cuprum-Store/main/cur/index.json";
pub const MAX_DESCRIPTION_BYTES: usize = 16 * 1024;
pub const MAX_INDEX_BYTES: u64 = 2 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Index {
    releases: Vec<Release>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Release {
    pub package: Package,
    pub publication: Publication,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Package {
    pub id: String,
    pub version: String,
    pub name: String,
    pub category: Category,
    pub source: String,
    pub license: String,
    #[serde(default, deserialize_with = "description_field")]
    pub description: Option<String>,
    #[serde(default)]
    pub fork_of: Option<String>,
    #[serde(default)]
    pub dependencies: Vec<String>,
    #[serde(default)]
    pub relations: Relations,
}

#[derive(Debug, Copy, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Category {
    Mod,
    Patch,
    Fork,
}

#[derive(Debug, Default, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Relations {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub provides: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub conflicts: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Publication {
    pub artifact: String,
    pub sha256: String,
    pub published_at: String,
    #[serde(default)]
    pub revoked_at: Option<String>,
}

impl Index {
    pub fn parse(bytes: &[u8]) -> Result<Self, String> {
        if bytes.len() as u64 > MAX_INDEX_BYTES {
            return Err("CUR index exceeds its size limit".into());
        }
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct IndexDocument {
            schema_version: u32,
            releases: Vec<Release>,
        }
        let index: IndexDocument =
            serde_json::from_slice(bytes).map_err(|error| error.to_string())?;
        if index.schema_version != 1 {
            return Err("Unsupported CUR index version".into());
        }
        Self::from_releases(index.releases)
    }

    fn from_releases(releases: Vec<Release>) -> Result<Self, String> {
        let mut seen = BTreeSet::new();
        for release in &releases {
            let package = &release.package;
            let publication = &release.publication;
            if !package.valid()
                || !publication.valid()
                || !seen.insert((&package.id, &package.version))
            {
                return Err(format!(
                    "Invalid or duplicate CUR release {}@{}",
                    package.id, package.version
                ));
            }
        }
        Ok(Self { releases })
    }

    pub fn available(&self) -> impl Iterator<Item = &Release> {
        self.releases.iter().filter(|release| release.available())
    }
}

impl Release {
    fn available(&self) -> bool {
        self.publication.revoked_at.is_none()
    }
}

impl Package {
    fn valid(&self) -> bool {
        valid_id(&self.id)
            && valid_version(&self.version)
            && valid_text(&self.name, 128)
            && valid_text(&self.license, 128)
            && self.description.as_ref().is_none_or(|text| {
                text.len() <= MAX_DESCRIPTION_BYTES
                    && !text
                        .chars()
                        .any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t'))
            })
            && clean_https(&self.source).is_some()
            && self.fork_of.as_ref().is_none_or(|upstream| {
                (valid_id(upstream) && upstream != &self.id) || clean_https(upstream).is_some()
            })
            && (self.category != Category::Fork || self.fork_of.is_some())
            && valid_list(&self.dependencies, |value| {
                Dependency::parse(value).is_some()
            })
            && valid_list(&self.relations.provides, |value| {
                exact(value).is_some_and(|(id, _)| id != self.id)
            })
            && valid_list(&self.relations.conflicts, |id| {
                valid_id(id) && id != self.id
            })
    }

    pub(crate) fn store_id(&self) -> String {
        store_id(&self.id)
    }
}

fn store_id(id: &str) -> String {
    if id == BRIDGE_ID {
        return crate::bridge::install::BRIDGE_DIR.into();
    }
    format!("cur.{}", id[PREFIX.len()..].replace('/', "."))
}

impl Publication {
    fn valid(&self) -> bool {
        let Some(url) = clean_https(&self.artifact) else {
            return false;
        };
        let parts: Vec<_> = url.path().split('/').collect();
        let valid_path = match parts.as_slice() {
            ["", owner, repo, "releases", "download", tag, name] => {
                crate::sources::Repo::parse(&format!("{owner}/{repo}")).is_ok()
                    && !tag.is_empty()
                    && Path::new(name)
                        .extension()
                        .is_some_and(|extension| extension.eq_ignore_ascii_case("zip"))
            }
            _ => false,
        };
        let published = chrono::DateTime::parse_from_rfc3339(&self.published_at);
        url.host_str() == Some("github.com")
            && valid_path
            && published.is_ok_and(|date| {
                self.revoked_at.as_ref().is_none_or(|time| {
                    chrono::DateTime::parse_from_rfc3339(time).is_ok_and(|revoked| revoked >= date)
                })
            })
            && valid_lower_hex(&self.sha256, 64)
    }
}

fn description_field<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<String>, D::Error> {
    String::deserialize(deserializer).map(Some)
}

fn valid_lower_hex(value: &str, width: usize) -> bool {
    value.len() == width
        && value
            .bytes()
            .all(|byte| byte.is_ascii_hexdigit() && !byte.is_ascii_uppercase())
}

fn valid_text(value: &str, max: usize) -> bool {
    !value.is_empty()
        && value.len() <= max
        && value.trim() == value
        && !value.chars().any(char::is_control)
}

fn clean_https(value: &str) -> Option<Url> {
    let url = Url::parse(value).ok()?;
    (valid_text(value, 2048)
        && url.scheme() == "https"
        && url.host_str().is_some()
        && url.username().is_empty()
        && url.password().is_none()
        && url.port().is_none()
        && url.query().is_none()
        && url.fragment().is_none())
    .then_some(url)
}

fn valid_list(values: &[String], valid: impl Fn(&str) -> bool) -> bool {
    let mut seen = BTreeSet::new();
    values.len() <= 64
        && values
            .iter()
            .all(|value| valid(value) && seen.insert(value))
}

pub(crate) fn valid_id(value: &str) -> bool {
    let Some((namespace, name)) = value.strip_prefix(PREFIX).and_then(|id| id.split_once('/'))
    else {
        return false;
    };
    [namespace, name].into_iter().all(|part| {
        let alphanumeric = |byte: u8| byte.is_ascii_lowercase() || byte.is_ascii_digit();
        part.len() <= 48
            && part.bytes().next().is_some_and(alphanumeric)
            && part.bytes().last().is_some_and(alphanumeric)
            && part.bytes().all(|byte| alphanumeric(byte) || byte == b'-')
    })
}

pub(crate) fn exact(value: &str) -> Option<(&str, &str)> {
    let (id, version) = value.split_once('@')?;
    (valid_id(id) && valid_version(version)).then_some((id, version))
}

pub(crate) fn valid_version(version: &str) -> bool {
    dependency::numeric_version(version).is_some()
}

pub(crate) fn conflicts(
    first: &crate::profiles::ProfileEntry,
    second: &crate::profiles::ProfileEntry,
) -> bool {
    fn declares(
        first: &crate::profiles::ProfileEntry,
        second: &crate::profiles::ProfileEntry,
    ) -> bool {
        first
            .cur
            .as_ref()
            .zip(second.source.as_ref())
            .is_some_and(|(relations, source)| relations.conflicts.contains(source))
    }
    first.enabled && second.enabled && (declares(first, second) || declares(second, first))
}

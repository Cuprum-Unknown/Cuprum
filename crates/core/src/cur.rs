//! Validated metadata from the static Cuprum User Repo (CUR v3).

use reqwest::Url;
use serde::{Deserialize, Serialize};

pub mod assemble;
mod dependency;
pub mod glob;
pub mod hosts;
pub mod images;
pub(crate) mod metapack;
pub mod recipe;
pub mod repo;
pub(crate) use dependency::bepinex_version_triplet;
pub use dependency::{
    CurVersion, Dependency, compare_versions, format_version_key, parse_version_key,
};
pub use hosts::HostTrust;
pub use recipe::{
    ArchiveKind, ConfigPolicy, ConflictPolicy, InstallRule, InstallTarget, OptDepend, PackageKind,
    Recipe, RecipePackage, RecipePublication, RecipeRelations, SourceKind, SourceOrigin,
    SourceSpec,
};
pub use repo::{
    CATALOG_URL, CurSourceConfig, RepoCatalog, RepoSummary, valid_catalog_url, valid_repo_id,
};

pub const PREFIX: &str = "cur:";
pub const BRIDGE_ID: &str = "cur:cuprum/cuprumbridge";
pub const MAX_DESCRIPTION_BYTES: usize = 16 * 1024;
pub const MAX_INDEX_BYTES: u64 = 2 * 1024 * 1024;

#[derive(Debug, Default, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Relations {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub provides: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub conflicts: Vec<String>,
}

pub(crate) fn store_id(id: &str) -> String {
    if id == BRIDGE_ID {
        return crate::bridge::install::BRIDGE_DIR.into();
    }
    format!("cur.{}", id[PREFIX.len()..].replace('/', "."))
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

pub(crate) fn valid_segment(part: &str) -> bool {
    let alphanumeric = |byte: u8| byte.is_ascii_lowercase() || byte.is_ascii_digit();
    !part.is_empty()
        && part.len() <= 48
        && part.bytes().next().is_some_and(alphanumeric)
        && part.bytes().last().is_some_and(alphanumeric)
        && part.bytes().all(|byte| alphanumeric(byte) || byte == b'-')
}

/// Validates an official 2-segment CUR ID (`cur:<namespace>/<name>`).
pub fn valid_official_id(value: &str) -> bool {
    let Some(rest) = value.strip_prefix(PREFIX) else {
        return false;
    };
    let mut parts = rest.split('/');
    let (Some(namespace), Some(name), None) = (parts.next(), parts.next(), parts.next()) else {
        return false;
    };
    valid_segment(namespace) && valid_segment(name)
}

/// Validates a local recipe 3-segment CUR ID (`cur:local/<namespace>/<name>`).
pub fn is_local_id(value: &str) -> bool {
    let Some(rest) = value.strip_prefix("cur:local/") else {
        return false;
    };
    let mut parts = rest.split('/');
    let (Some(namespace), Some(name), None) = (parts.next(), parts.next(), parts.next()) else {
        return false;
    };
    valid_segment(namespace) && valid_segment(name)
}

/// Validates any CUR ID: official (`cur:<ns>/<name>`) or repo-scoped (`cur:<repo>/<ns>/<name>`).
pub fn valid_id(value: &str) -> bool {
    let Some(rest) = value.strip_prefix(PREFIX) else {
        return false;
    };
    let parts: Vec<&str> = rest.split('/').collect();
    match parts.as_slice() {
        [namespace, name] => valid_segment(namespace) && valid_segment(name),
        [repo, namespace, name] => {
            *repo != "official"
                && valid_segment(repo)
                && valid_segment(namespace)
                && valid_segment(name)
        }
        _ => false,
    }
}

pub(crate) fn exact(value: &str) -> Option<(&str, &str)> {
    let (id, version) = value.split_once('@')?;
    (valid_id(id) && valid_version(version)).then_some((id, version))
}

pub fn valid_version(version: &str) -> bool {
    parse_version_key(version).is_some()
}

pub(crate) fn conflicts(
    first: &crate::profiles::ProfileEntry,
    second: &crate::profiles::ProfileEntry,
) -> bool {
    fn declares(
        first: &crate::profiles::ProfileEntry,
        second: &crate::profiles::ProfileEntry,
    ) -> bool {
        let (Some(relations), Some(target_source)) = (first.cur.as_ref(), second.source.as_deref())
        else {
            return false;
        };
        relations.conflicts.iter().any(|rule| {
            Dependency::parse(rule).is_some_and(|dep| dep.matches(target_source, &second.version))
                || rule.eq_ignore_ascii_case(target_source)
        })
    }
    first.enabled && second.enabled && (declares(first, second) || declares(second, first))
}

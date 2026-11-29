//! Parse and load the GitHub source manifest.

use std::error::Error;
use std::fmt;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use chrono::{DateTime, Duration, Utc};
use serde::Deserialize;
use serde_json::Value;

use super::{Matcher, Repo};
use crate::catalogs::DependencyRequirement;

pub const SCHEMA_VERSION: u32 = 1;
pub const DEFAULT_SNAPSHOT_MAX_AGE_MINUTES: u64 = 120;
const MAX_TEXT: usize = 200;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceEntry {
    pub nexus_id: Option<u64>,
    pub name: String,
    pub repo: Repo,
    pub matcher: Matcher,
    pub asset: Option<String>,
    pub notes: Option<String>,
    pub depends: Vec<DependencyRequirement>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SkippedEntry {
    pub index: usize,
    pub name: Option<String>,
    pub reason: String,
}

#[derive(Debug)]
pub struct SourceManifest {
    pub generated_at: DateTime<Utc>,
    pub entries: Vec<SourceEntry>,
    pub skipped: Vec<SkippedEntry>,
}

impl SourceManifest {
    pub fn is_stale(&self, now: DateTime<Utc>, max_age: Duration) -> bool {
        now.signed_duration_since(self.generated_at) > max_age
    }

    pub fn parse(text: &str) -> Result<Self, ManifestError> {
        let document: ManifestDocument = serde_json::from_str(text)?;
        if document.schema_version != SCHEMA_VERSION {
            return Err(ManifestError::Schema(document.schema_version));
        }
        let generated_at = parse_timestamp(&document.generated_at)?;
        let mut entries = Vec::new();
        let mut skipped = Vec::new();
        for (index, value) in document.mods.into_iter().enumerate() {
            match parse_entry(index, value) {
                Ok(entry) => entries.push(entry),
                Err(skip) => skipped.push(skip),
            }
        }
        Ok(Self {
            generated_at,
            entries,
            skipped,
        })
    }
}

fn parse_entry(index: usize, value: Value) -> Result<SourceEntry, SkippedEntry> {
    let fallback_name = value.get("name").and_then(Value::as_str).map(str::to_owned);
    parse_entry_fields(value).map_err(|reason| SkippedEntry {
        index,
        name: fallback_name,
        reason,
    })
}

fn parse_timestamp(value: &str) -> Result<DateTime<Utc>, ManifestError> {
    DateTime::parse_from_rfc3339(value)
        .map(|parsed| parsed.with_timezone(&Utc))
        .map_err(|_| ManifestError::Timestamp(value.to_owned()))
}

fn parse_entry_fields(value: Value) -> Result<SourceEntry, String> {
    let document: EntryDocument =
        serde_json::from_value(value).map_err(|error| error.to_string())?;
    let name = clean_text(&document.name).ok_or("entry name is empty or invalid")?;
    let repo = Repo::parse(&document.repo).map_err(|error| error.to_string())?;
    let matcher = build_matcher(document.matcher)?;
    if document.nexus_id == Some(0) {
        return Err("Nexus mod ID must be positive".into());
    }
    let asset = match document.asset.as_deref() {
        Some(value) => Some(clean_asset(value).ok_or("asset name is empty or invalid")?),
        None => None,
    };
    Ok(SourceEntry {
        nexus_id: document
            .nexus_id
            .or_else(|| match repo.slug().to_ascii_lowercase().as_str() {
                "creaturefeaturelarry/casualties-together" => Some(67),
                "jimmyking9999999/cucorelib" => Some(341),
                _ => None,
            }),
        name,
        repo,
        matcher,
        asset,
        notes: document.notes.as_deref().and_then(clean_text),
        depends: clean_dependencies(document.depends),
    })
}

fn build_matcher(document: MatcherDocument) -> Result<Matcher, String> {
    let guid = match document.guid {
        Some(value) => Some(clean_text(&value).ok_or("guid is empty or invalid")?),
        None => None,
    };
    let dll = document
        .dll
        .iter()
        .map(|value| clean_dll(value).ok_or("dll name is empty or invalid"))
        .collect::<Result<Vec<_>, _>>()?;
    let name = document
        .name
        .iter()
        .map(|value| clean_text(value).ok_or("match name is empty or invalid"))
        .collect::<Result<Vec<_>, _>>()?;
    let matcher = Matcher { guid, dll, name };
    if matcher.is_empty() {
        return Err(String::from("entry has no match keys"));
    }
    Ok(matcher)
}

fn clean_text(value: &str) -> Option<String> {
    let trimmed = value.trim();
    if trimmed.is_empty()
        || trimmed.chars().count() > MAX_TEXT
        || trimmed.chars().any(char::is_control)
    {
        return None;
    }
    Some(trimmed.to_owned())
}

fn clean_asset(value: &str) -> Option<String> {
    let trimmed = value.trim();
    if trimmed.is_empty()
        || trimmed.chars().count() > MAX_TEXT
        || trimmed.contains('/')
        || trimmed.contains('\\')
        || trimmed.contains("..")
        || trimmed.chars().any(char::is_control)
    {
        return None;
    }
    Some(trimmed.to_owned())
}

fn clean_dependencies(values: Vec<DependencyRequirement>) -> Vec<DependencyRequirement> {
    values
        .into_iter()
        .filter_map(|mut requirement| {
            let name = clean_text(&requirement.name);
            let guid = requirement.guid.as_deref().and_then(clean_text);
            if name.is_none() && guid.is_none() {
                return None;
            }
            requirement.name = name.or_else(|| guid.clone()).unwrap_or_default();
            requirement.guid = guid;
            requirement.minimum_version =
                requirement.minimum_version.as_deref().and_then(clean_text);
            requirement.note = requirement.note.as_deref().and_then(clean_text);
            Some(requirement)
        })
        .collect()
}

fn clean_dll(value: &str) -> Option<String> {
    let trimmed = value.trim();
    if trimmed.contains('/') || trimmed.contains('\\') || trimmed.contains("..") {
        return None;
    }
    let stem = if trimmed.to_ascii_lowercase().ends_with(".dll") {
        &trimmed[..trimmed.len() - 4]
    } else {
        trimmed
    };
    clean_text(stem)
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ManifestDocument {
    schema_version: u32,
    generated_at: String,
    #[serde(default)]
    mods: Vec<Value>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct EntryDocument {
    #[serde(rename = "nexusId", default)]
    nexus_id: Option<u64>,
    name: String,
    repo: String,
    #[serde(rename = "match")]
    matcher: MatcherDocument,
    #[serde(default)]
    asset: Option<String>,
    #[serde(default)]
    notes: Option<String>,
    #[serde(default)]
    depends: Vec<DependencyRequirement>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct MatcherDocument {
    #[serde(default)]
    guid: Option<String>,
    #[serde(default)]
    dll: Vec<String>,
    #[serde(default)]
    name: Vec<String>,
}

#[derive(Debug)]
pub enum ManifestError {
    Json(serde_json::Error),
    Schema(u32),
    Timestamp(String),
}

impl fmt::Display for ManifestError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Json(error) => write!(formatter, "manifest is not valid JSON: {error}"),
            Self::Timestamp(value) => {
                write!(
                    formatter,
                    "generatedAt is not an RFC 3339 timestamp: {value}"
                )
            }
            Self::Schema(version) => write!(
                formatter,
                "unsupported schemaVersion {version}, this build reads {SCHEMA_VERSION}"
            ),
        }
    }
}

impl Error for ManifestError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Json(error) => Some(error),
            Self::Schema(_) | Self::Timestamp(_) => None,
        }
    }
}

impl From<serde_json::Error> for ManifestError {
    fn from(error: serde_json::Error) -> Self {
        Self::Json(error)
    }
}

pub fn manifest_path(app_data: &Path) -> PathBuf {
    app_data.join("Sources").join("manifest.json")
}

pub fn load_manifest_optional(path: &Path) -> Result<Option<SourceManifest>, LoadError> {
    let text = match fs::read_to_string(path) {
        Ok(text) => text,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(source) => {
            return Err(LoadError::Io {
                path: path.to_path_buf(),
                source,
            });
        }
    };
    SourceManifest::parse(&text)
        .map(Some)
        .map_err(LoadError::Manifest)
}

#[derive(Debug)]
pub enum LoadError {
    Io { path: PathBuf, source: io::Error },
    Manifest(ManifestError),
}

impl fmt::Display for LoadError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io { path, source } => write!(formatter, "{}: {source}", path.display()),
            Self::Manifest(error) => write!(formatter, "manifest: {error}"),
        }
    }
}

impl Error for LoadError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Io { source, .. } => Some(source),
            Self::Manifest(error) => Some(error),
        }
    }
}

#[cfg(test)]
mod tests;

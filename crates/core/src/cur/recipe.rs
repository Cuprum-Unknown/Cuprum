//! CUR v3 declarative recipe schema and TOML/JSON parsing.

use std::collections::BTreeSet;
use std::fs::{self, File};
use std::io::Read;
use std::path::Path;

use serde::{Deserialize, Serialize};

use super::{
    MAX_INDEX_BYTES, Relations,
    dependency::{CurVersion, format_version_key, numeric_version},
    hosts::{HostTrust, classify_https_source},
    is_local_id,
};
use crate::install::ArchiveFormat;
use crate::paths::is_link;

#[cfg(test)]
mod tests;
mod validate;

pub const MAX_SOURCES: usize = 16;
pub const MAX_INSTALL_RULES: usize = 64;
pub const MAX_TAGS: usize = 16;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Recipe {
    #[serde(default = "default_schema_version")]
    pub schema_version: u32,
    pub package: RecipePackage,
    #[serde(default)]
    pub relations: RecipeRelations,
    #[serde(default)]
    pub sources: Vec<SourceSpec>,
    #[serde(default)]
    pub install: Vec<InstallRule>,
    #[serde(default)]
    pub publication: Option<RecipePublication>,
}

fn default_schema_version() -> u32 {
    3
}

fn default_revision() -> u32 {
    1
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RecipePackage {
    pub id: String,
    pub version: String,
    #[serde(default = "default_revision")]
    pub revision: u32,
    pub kind: PackageKind,
    pub name: String,
    pub upstream: String,
    pub license: String,
    #[serde(default)]
    pub summary: Option<String>,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub fork_of: Option<String>,
}

#[derive(Debug, Copy, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PackageKind {
    Mod,
    Patch,
    Fork,
    Assets,
    Localization,
    Metapack,
}

#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RecipeRelations {
    #[serde(default)]
    pub depends: Vec<String>,
    #[serde(default)]
    pub optdepends: Vec<OptDepend>,
    #[serde(default)]
    pub provides: Vec<String>,
    #[serde(default)]
    pub conflicts: Vec<String>,
    #[serde(default)]
    pub replaces: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OptDepend {
    pub requirement: String,
    pub reason: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SourceSpec {
    pub id: String,
    pub kind: SourceKind,
    #[serde(default)]
    pub format: Option<ArchiveKind>,
    #[serde(default)]
    pub filename: Option<String>,
    pub origin: SourceOrigin,
    pub sha256: String,
    #[serde(default)]
    pub size_bytes: Option<u64>,
}

#[derive(Debug, Copy, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SourceKind {
    Archive,
    File,
}

#[derive(Debug, Copy, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ArchiveKind {
    Zip,
    #[serde(rename = "7z")]
    SevenZ,
    Rar,
}

impl ArchiveKind {
    pub fn extension(self) -> &'static str {
        match self {
            Self::Zip => "zip",
            Self::SevenZ => "7z",
            Self::Rar => "rar",
        }
    }

    pub fn archive_format(self) -> ArchiveFormat {
        match self {
            Self::Zip => ArchiveFormat::Zip,
            Self::SevenZ => ArchiveFormat::SevenZ,
            Self::Rar => ArchiveFormat::Rar,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase", deny_unknown_fields)]
pub enum SourceOrigin {
    Https {
        url: String,
    },
    Manual {
        page_url: String,
        filename_hint: String,
        #[serde(default)]
        note: Option<String>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct InstallRule {
    pub from: String,
    #[serde(default)]
    pub strip_prefix: Option<String>,
    #[serde(default)]
    pub include: Vec<String>,
    #[serde(default)]
    pub exclude: Vec<String>,
    pub target: InstallTarget,
    #[serde(default)]
    pub directory: Option<String>,
    #[serde(default)]
    pub into: Option<String>,
    #[serde(default)]
    pub rename: Option<String>,
    #[serde(default)]
    pub on_conflict: ConflictPolicy,
    #[serde(default)]
    pub policy: Option<ConfigPolicy>,
    #[serde(default)]
    pub optional: bool,
}

#[derive(Debug, Copy, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum InstallTarget {
    Plugins,
    Patchers,
    Config,
    Sprites,
    Lang,
}

#[derive(Debug, Copy, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ConflictPolicy {
    #[default]
    Error,
    Replace,
}

#[derive(Debug, Copy, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ConfigPolicy {
    #[default]
    Preserve,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RecipePublication {
    pub published_at: String,
    #[serde(default)]
    pub revoked_at: Option<String>,
}

impl Recipe {
    /// Parses a CUR v3 recipe from JSON bytes and validates every schema & security rule.
    pub fn parse_json(bytes: &[u8]) -> Result<Self, String> {
        if bytes.len() as u64 > MAX_INDEX_BYTES {
            return Err("CUR recipe exceeds its 2 MiB size limit".into());
        }
        let recipe: Self = serde_json::from_slice(bytes)
            .map_err(|error| format!("Invalid CUR recipe: {error}"))?;
        recipe.validate()?;
        Ok(recipe)
    }

    /// Parses a CUR v3 recipe from UTF-8 TOML text and validates every schema & security rule.
    pub fn parse_toml(text: &str) -> Result<Self, String> {
        if text.len() as u64 > MAX_INDEX_BYTES {
            return Err("CUR recipe exceeds its 2 MiB size limit".into());
        }
        let recipe: Self =
            toml::from_str(text).map_err(|error| format!("Invalid CUR TOML recipe: {error}"))?;
        recipe.validate()?;
        Ok(recipe)
    }

    /// Reads and validates a local recipe file (`.toml` or `.json`).
    /// Enforces `cur:local/<ns>/<name>` identity and rejects symlinks / oversized files.
    pub fn parse_local_file(path: &Path) -> Result<Self, String> {
        let meta = fs::symlink_metadata(path)
            .map_err(|error| format!("Cannot read recipe {}: {error}", path.display()))?;
        if is_link(&meta) || !meta.is_file() {
            return Err(format!("Recipe must be a regular file: {}", path.display()));
        }
        let mut bytes = Vec::new();
        File::open(path)
            .map_err(|error| format!("Cannot open recipe {}: {error}", path.display()))?
            .take(MAX_INDEX_BYTES + 1)
            .read_to_end(&mut bytes)
            .map_err(|error| format!("Cannot read recipe {}: {error}", path.display()))?;
        if bytes.len() as u64 > MAX_INDEX_BYTES {
            return Err("CUR recipe exceeds its 2 MiB size limit".into());
        }
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .map(str::to_ascii_lowercase);
        let recipe = match ext.as_deref() {
            Some("toml") => {
                let text = std::str::from_utf8(&bytes)
                    .map_err(|error| format!("Recipe is not valid UTF-8: {error}"))?;
                Self::parse_toml(text)?
            }
            Some("json") => Self::parse_json(&bytes)?,
            _ => {
                return Err("Local CUR recipe must have a .toml or .json extension".into());
            }
        };
        if !is_local_id(&recipe.package.id) {
            return Err(format!(
                "Local recipe package.id must use cur:local/<namespace>/<name>, got {}",
                recipe.package.id
            ));
        }
        if recipe.publication.is_some() {
            return Err("Local recipe must not include a publication block".into());
        }
        Ok(recipe)
    }

    /// Canonical version key used by Store and Profile (`"1.4.0"` for rev 1, `"1.4.0-2"` for rev 2).
    pub fn version_key(&self) -> String {
        format_version_key(&self.package.version, self.package.revision)
    }

    pub fn parsed_version(&self) -> Option<CurVersion> {
        let [major, minor, patch] = numeric_version(&self.package.version)?;
        (self.package.revision >= 1).then_some(CurVersion {
            major,
            minor,
            patch,
            revision: self.package.revision,
        })
    }

    pub fn store_id(&self) -> String {
        super::store_id(&self.package.id)
    }

    pub fn available(&self) -> bool {
        self.publication
            .as_ref()
            .is_none_or(|publication| publication.revoked_at.is_none())
    }

    /// Returns the explicit `Plugins/` directory override if declared on `plugins` install rules.
    pub fn plugin_directory(&self) -> Option<&str> {
        self.install
            .iter()
            .filter(|rule| rule.target == InstallTarget::Plugins)
            .find_map(|rule| rule.directory.as_deref())
    }

    /// Returns all distinct Tier 2 external HTTPS hosts referenced by this recipe's sources.
    pub fn external_hosts(&self) -> BTreeSet<String> {
        let mut hosts = BTreeSet::new();
        for source in &self.sources {
            if let SourceOrigin::Https { url } = &source.origin
                && let Some((parsed, HostTrust::Tier2External)) = classify_https_source(url)
                && let Some(host) = parsed.host_str()
            {
                hosts.insert(host.to_ascii_lowercase());
            }
        }
        hosts
    }

    /// Returns all `manual` sources that require user-supplied local files.
    pub fn manual_sources(&self) -> Vec<&SourceSpec> {
        self.sources
            .iter()
            .filter(|source| matches!(source.origin, SourceOrigin::Manual { .. }))
            .collect()
    }

    /// Returns all install target domains touched by this recipe.
    pub fn target_domains(&self) -> BTreeSet<InstallTarget> {
        self.install.iter().map(|rule| rule.target).collect()
    }

    /// Converts relations into the compact profile `Relations` snapshot stored in `ProfileEntry`.
    pub fn profile_relations(&self) -> Relations {
        Relations {
            provides: self.relations.provides.clone(),
            conflicts: self.relations.conflicts.clone(),
        }
    }
}

//! Explicit cross-source identities and version equivalences, independent of catalogue providers.
use serde::Deserialize;
use std::collections::BTreeSet;
use std::path::Path;

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct VersionMapping {
    pub package_version: String,
    pub plugin_versions: Vec<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PackageIdentity {
    pub id: String,
    pub aliases: Vec<String>,
    pub guid: String,
    pub dll: String,
    pub provides: Vec<VersionMapping>,
    pub conflicts: Vec<String>,
    pub replaces: Vec<String>,
}

impl PackageIdentity {
    pub fn provides(&self, package_version: &str, plugin_version: &str) -> bool {
        self.provides.iter().any(|mapping| {
            mapping.package_version == package_version
                && mapping.plugin_versions.iter().any(|v| v == plugin_version)
        })
    }

    pub fn aliases(&self, source: &str) -> bool {
        self.aliases
            .iter()
            .any(|alias| alias.eq_ignore_ascii_case(source))
    }

    pub fn replaces(&self, source: &str) -> bool {
        self.aliases(source)
            && self
                .replaces
                .iter()
                .any(|alias| alias.eq_ignore_ascii_case(source))
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PackageIdentities {
    packages: Vec<PackageIdentity>,
}

impl Default for PackageIdentities {
    fn default() -> Self {
        Self::parse(include_str!("package_identities.json")).unwrap_or(Self {
            packages: Vec::new(),
        })
    }
}

impl PackageIdentities {
    pub fn conflicting<'a>(&'a self, id: &str) -> impl Iterator<Item = &'a PackageIdentity> {
        let incoming = self.get(id);
        let id = id.to_owned();
        self.packages.iter().filter(move |other| {
            incoming.is_some_and(|entry| {
                entry
                    .conflicts
                    .iter()
                    .any(|target| target.eq_ignore_ascii_case(&other.id))
            }) || other
                .conflicts
                .iter()
                .any(|target| target.eq_ignore_ascii_case(&id))
        })
    }

    pub fn for_alias(&self, source: &str) -> Option<&PackageIdentity> {
        self.packages.iter().find(|entry| entry.aliases(source))
    }

    pub fn get(&self, id: &str) -> Option<&PackageIdentity> {
        self.packages
            .iter()
            .find(|entry| entry.id.eq_ignore_ascii_case(id))
    }

    pub fn parse(text: &str) -> Result<Self, String> {
        let parsed: Self = serde_json::from_str(text).map_err(|e| e.to_string())?;
        let mut ids = BTreeSet::new();
        let mut aliases = BTreeSet::new();
        for entry in &parsed.packages {
            if entry
                .id
                .split_once('-')
                .is_none_or(|(a, b)| a.is_empty() || b.is_empty())
                || entry.guid.trim().is_empty()
                || Path::new(&entry.dll).file_name().and_then(|s| s.to_str()) != Some(&entry.dll)
                || !entry.dll.to_ascii_lowercase().ends_with(".dll")
                || !ids.insert(entry.id.to_ascii_lowercase())
                || entry
                    .aliases
                    .iter()
                    .any(|alias| !valid_alias(alias) || !aliases.insert(alias.to_ascii_lowercase()))
                || entry.replaces.iter().any(|alias| !entry.aliases(alias))
                || entry.provides.iter().any(|mapping| {
                    crate::version::HubVersion::parse(&mapping.package_version).is_none()
                        || mapping.plugin_versions.is_empty()
                        || mapping.plugin_versions.iter().any(|v| v.trim().is_empty())
                })
            {
                return Err(format!(
                    "Invalid or ambiguous package identity: {}",
                    entry.id
                ));
            }
        }
        if parsed.packages.iter().any(|entry| {
            entry
                .conflicts
                .iter()
                .any(|id| id.eq_ignore_ascii_case(&entry.id) || parsed.get(id).is_none())
        }) {
            return Err("Unknown or self-referencing conflict identity".into());
        }
        Ok(parsed)
    }

    pub(super) fn load(path: &Path) -> Result<Self, super::CatalogError> {
        let text = std::fs::read_to_string(path).map_err(|source| super::CatalogError::Io {
            path: path.to_owned(),
            source,
        })?;
        Self::parse(&text).map_err(|error| super::CatalogError::Io {
            path: path.to_owned(),
            source: std::io::Error::new(std::io::ErrorKind::InvalidData, error),
        })
    }
}

fn valid_alias(source: &str) -> bool {
    if let Some(id) = source.strip_prefix("nexus:") {
        return id.parse::<u64>().is_ok_and(|id| id > 0);
    }
    source
        .strip_prefix("github:")
        .is_some_and(|repo| crate::sources::Repo::parse(repo).is_ok())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn explicit_version_equivalence_is_not_numeric_guesswork() {
        let catalogue = PackageIdentities::default();
        let identity = catalogue.get("jimmyking-cucorelib").unwrap();
        assert!(identity.provides("1.1.0", "1.1"));
        assert!(!identity.provides("1.2.0", "1.2.0"));
        assert!(identity.replaces("nexus:341"));
        assert!(!identity.replaces("nexus:342"));
    }
}

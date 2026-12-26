//! Portable package declarations, independent of local profile and Store identifiers.
use super::{ProfileEntry, cupkg_archive, is_valid_name};
use crate::{
    cur, install,
    sources::Repo,
    store::{StoreEntry, StoreFile},
    thunderstore,
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;

mod payload;
pub(crate) use payload::PackageKind;
use payload::first_plugin;

const GAME: &str = "CasualtiesUnknown";
const VERSION: u32 = 1;
const MAX_ENTRIES: usize = 1024;

pub(crate) fn validate_reference_manifest(bytes: &[u8]) -> Result<(), String> {
    #[derive(Deserialize)]
    struct ReferenceManifest {
        format: u32,
        entries: Vec<Entry>,
    }
    #[derive(Deserialize)]
    struct Entry {
        embedded: bool,
    }
    // Serde also accepts positional arrays for structs; a manifest must be an object.
    if !bytes.trim_ascii_start().starts_with(b"{") {
        return Err("expected a JSON object".to_owned());
    }
    let manifest: ReferenceManifest =
        serde_json::from_slice(bytes).map_err(|e| format!("invalid JSON: {e}"))?;
    if manifest.format != VERSION || manifest.entries.iter().any(|entry| entry.embedded) {
        return Err("expected a plain .cupkg v1 without embeds".to_owned());
    }
    Ok(())
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Manifest {
    format: u32,
    game: String,
    pub name: String,
    pub bepinex: u8,
    pub entries: Vec<Locked>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "translations"
    )]
    pub localizations: Option<Vec<Translation>>,
}

fn translations<'de, D: serde::Deserializer<'de>>(
    d: D,
) -> Result<Option<Vec<Translation>>, D::Error> {
    Vec::deserialize(d).map(Some)
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Translation {
    pub file: String,
    pub sha256: String,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Locked {
    pub source: String,
    pub version: String,
    pub enabled: bool,
    pub automatic: bool,
    pub dependencies: Vec<String>,
    pub cur: Option<cur::Relations>,
    pub sha256: String,
    pub embedded: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub directories: Vec<String>,
    #[serde(rename = "plugin", with = "payload::v1")]
    pub kind: PackageKind,
}

pub(crate) fn digest(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

pub(crate) fn payload_digest(entry: &StoreEntry) -> Result<String, String> {
    inventory_digest(
        &entry.files,
        entry.directories.as_deref().unwrap_or_default(),
    )
}

fn inventory_digest(files: &[StoreFile], directories: &[String]) -> Result<String, String> {
    let mut files: Vec<&StoreFile> = files.iter().collect();
    files.sort_by_key(|file| &file.path);
    let mut dirs = directories.to_vec();
    dirs.sort();
    serde_json::to_vec(&(files, dirs))
        .map(|bytes| digest(&bytes))
        .map_err(|e| e.to_string())
}

impl Manifest {
    pub fn new(name: String, bepinex: u8) -> Self {
        Self {
            format: VERSION,
            game: GAME.into(),
            name,
            bepinex,
            entries: vec![],
            localizations: None,
        }
    }

    pub fn attach(&mut self, translation: Translation) {
        self.format = 2;
        self.localizations
            .get_or_insert_with(Vec::new)
            .push(translation);
    }

    pub fn validate(&self) -> Result<(), String> {
        let attachments = match (self.format, &self.localizations) {
            (VERSION, None) => &[][..],
            (2, Some(items)) if !items.is_empty() => items.as_slice(),
            _ => return Err("Unsupported .cupkg format or localization group".into()),
        };
        if self.game != GAME || !matches!(self.bepinex, 5 | 6) {
            return Err("Unsupported .cupkg format, game or BepInEx version".into());
        }
        if !valid_name(&self.name)
            || self.entries.is_empty()
            || self.entries.len() + attachments.len() > MAX_ENTRIES
        {
            return Err("Invalid package name or entry count".into());
        }
        let mut identities = BTreeSet::new();
        for item in attachments {
            PackageKind::Localization {
                file: item.file.clone(),
            }
            .validate()?;
            if item.sha256.len() != 64
                || !item
                    .sha256
                    .bytes()
                    .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
                || !identities.insert(item.sha256.clone())
            {
                return Err("Invalid or duplicate localization digest".into());
            }
        }
        for (i, entry) in self.entries.iter().enumerate() {
            if !matches!(entry.kind, PackageKind::Mod { .. }) {
                return Err("v1 requires a plugin DLL".into());
            }
            entry
                .validate()
                .map_err(|why| format!("#{}: {why}", i + 1))?;
            let identity = if entry.source == "local" {
                &entry.sha256
            } else {
                &entry.source
            };
            if !identities.insert(identity.to_ascii_lowercase()) {
                return Err(format!("Duplicate package: {}", entry.kind.name()));
            }
        }
        Ok(())
    }
}

pub(crate) fn valid_name(name: &str) -> bool {
    !name.trim().is_empty() && name.len() <= 256 && !name.chars().any(char::is_control)
}

impl Locked {
    pub fn from_entry(
        entry: &ProfileEntry,
        stored: &StoreEntry,
        embedded: bool,
    ) -> Result<Self, String> {
        let source = entry.source.as_deref().ok_or("Missing source")?;
        if source != stored.source {
            return Err("Source does not match Store".into());
        }
        let lock = Self {
            source: source.into(),
            version: entry.version.clone(),
            enabled: entry.enabled,
            automatic: entry.automatic,
            dependencies: entry.dependencies.clone(),
            cur: entry.cur.clone(),
            sha256: payload_digest(stored)?,
            embedded,
            directories: if embedded {
                stored.directories.clone().unwrap_or_default()
            } else {
                vec![]
            },
            kind: PackageKind::Mod {
                plugin: first_plugin(stored.files.iter().map(|f| f.path.as_str()))
                    .ok_or("Missing plugin DLL")?
                    .into(),
            },
        };
        lock.validate()?;
        Ok(lock)
    }

    pub fn matches(&self, entry: &StoreEntry) -> bool {
        self.source == entry.source
            && self.kind.matches(entry)
            && payload_digest(entry).is_ok_and(|d| d == self.sha256)
    }

    pub fn resolve(&self, mod_id: String) -> Result<ProfileEntry, String> {
        if !matches!(self.kind, PackageKind::Mod { .. }) {
            return Err("Only plugin packages can enter a mod profile".into());
        }
        Ok(ProfileEntry {
            mod_id,
            version: self.version.clone(),
            enabled: self.enabled,
            automatic: self.automatic,
            dependencies: self.dependencies.clone(),
            source: Some(self.source.clone()),
            cur: self.cur.clone(),
            metapack: false,
            no_plugin_unit: false,
        })
    }

    fn validate(&self) -> Result<(), String> {
        if self.version.len() > 128
            || !is_valid_name(&self.version)
            || !install::is_safe_component(&self.version)
            || self.sha256.len() != 64
            || !self
                .sha256
                .bytes()
                .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
        {
            return Err("Invalid version or SHA-256".into());
        }
        self.kind.validate()?;
        if self.embedded && self.source != "local"
            || !self.embedded && !self.directories.is_empty()
            || self.directories.len() > 4096
            || self
                .directories
                .iter()
                .any(|dir| cupkg_archive::validate_path(dir).is_err())
            || self.directories.windows(2).any(|pair| pair[0] >= pair[1])
        {
            return Err("Only explicitly authorized local plugins may be embedded".into());
        }
        if self.dependencies.len() > 64 || !self.valid_origin() {
            return Err("Unsupported source or invalid dependency declaration".into());
        }
        Ok(())
    }

    fn valid_origin(&self) -> bool {
        let source = self.source.as_str();
        if matches!(self.kind, PackageKind::Localization { .. }) {
            return source == "local"
                && self.directories.is_empty()
                && self.dependencies.is_empty()
                && self.cur.is_none()
                && !self.automatic;
        }
        if cur::valid_id(source) {
            return cur::valid_version(&self.version)
                && self
                    .dependencies
                    .iter()
                    .all(|d| cur::Dependency::parse(d).is_some())
                && self.cur.as_ref().is_some_and(|r| {
                    r.provides.len() <= 64
                        && r.conflicts.len() <= 64
                        && r.provides
                            .iter()
                            .all(|p| cur::exact(p).is_some_and(|(id, _)| id != source))
                        && r.conflicts.iter().all(|rule| {
                            cur::Dependency::parse(rule).is_some_and(|dep| {
                                dep.system_match().is_none()
                                    && !dep.is_bepinex()
                                    && dep.package() != source
                            })
                        })
                });
        }
        if self.cur.is_some() {
            return false;
        }
        if let Some(name) = source.strip_prefix(thunderstore::SOURCE_PREFIX) {
            return thunderstore::dependency(&format!("{name}-{}", self.version)).is_some()
                && self
                    .dependencies
                    .iter()
                    .all(|d| thunderstore::dependency(d).is_some());
        }
        self.dependencies.is_empty()
            && (matches!(source, "local" | "cuprum:bridge")
                || source
                    .strip_prefix("github:")
                    .is_some_and(|slug| Repo::parse(slug).is_ok())
                || source
                    .strip_prefix("nexus:")
                    .is_some_and(|s| s.parse::<u64>().is_ok_and(|n| n > 0 && n.to_string() == s)))
    }
}

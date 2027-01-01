//! Payload identity and type checks shared by Store import and manifest matching.
use super::{Locked, StoreEntry, StoreFile, cupkg_archive, digest, inventory_digest};

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum PackageKind {
    Mod { plugin: String },
    Payload { entry: String },
    Metapack,
    Localization { file: String },
}

impl PackageKind {
    pub fn name(&self) -> &str {
        match self {
            Self::Mod { plugin } => plugin,
            Self::Payload { entry } => entry,
            Self::Metapack => "metapack",
            Self::Localization { file } => file,
        }
    }

    pub(crate) fn validate(&self) -> Result<(), String> {
        match self {
            Self::Mod { plugin } => {
                if plugin.contains('/')
                    || cupkg_archive::validate_path(plugin).is_err()
                    || !plugin.to_ascii_lowercase().ends_with(".dll")
                {
                    return Err("Invalid .dll payload name".into());
                }
            }
            Self::Payload { entry } => {
                if cupkg_archive::validate_path(entry).is_err() {
                    return Err("Invalid payload entry path".into());
                }
            }
            Self::Metapack => {}
            Self::Localization { file } => {
                if file.contains('/')
                    || cupkg_archive::validate_path(file).is_err()
                    || !file.to_ascii_lowercase().ends_with(".json")
                {
                    return Err("Invalid .json payload name".into());
                }
            }
        }
        Ok(())
    }

    pub(super) fn matches(&self, stored: &StoreEntry) -> bool {
        match self {
            Self::Mod { plugin } => {
                first_plugin(stored.files.iter().map(|f| f.path.as_str())) == Some(plugin.as_str())
            }
            Self::Payload { entry } => {
                first_plugin(stored.files.iter().map(|f| f.path.as_str())).is_none()
                    && first_payload_entry(stored.files.iter().map(|f| f.path.as_str()))
                        == Some(entry.as_str())
            }
            Self::Metapack => false,
            Self::Localization { file } => {
                stored.source == "local"
                    && stored.directories.as_ref().is_none_or(Vec::is_empty)
                    && matches!(stored.files.as_slice(), [only] if only.path == *file)
            }
        }
    }
}

pub(super) fn first_plugin<'a>(paths: impl Iterator<Item = &'a str>) -> Option<&'a str> {
    paths
        .filter(|path| path.to_ascii_lowercase().ends_with(".dll"))
        .min()?
        .rsplit('/')
        .next()
}

pub(super) fn first_payload_entry<'a>(paths: impl Iterator<Item = &'a str>) -> Option<&'a str> {
    let all: Vec<&str> = paths.collect();
    if let Some(script) = all
        .iter()
        .copied()
        .filter(|path| {
            let lower = path.to_ascii_lowercase();
            lower.ends_with(".lua") || lower.ends_with(".js")
        })
        .min()
    {
        return Some(script);
    }
    all.into_iter().min()
}

pub(super) fn classify_files<'a>(paths: impl Iterator<Item = &'a str>) -> Option<PackageKind> {
    let all: Vec<&str> = paths.collect();
    if let Some(plugin) = first_plugin(all.iter().copied()) {
        return Some(PackageKind::Mod {
            plugin: plugin.into(),
        });
    }
    first_payload_entry(all.into_iter()).map(|entry| PackageKind::Payload {
        entry: entry.into(),
    })
}

impl Locked {
    pub(crate) fn local_package(
        version: &str,
        directories: Vec<String>,
        files: &[(String, Vec<u8>)],
        no_plugin_unit: bool,
        layout_version: Option<u32>,
        plugin_directory: Option<String>,
    ) -> Result<Self, String> {
        let kind = classify_files(files.iter().map(|(name, _)| name.as_str()))
            .ok_or("Empty package payload")?;
        let records: Vec<_> = files
            .iter()
            .map(|(name, bytes)| StoreFile {
                path: name.clone(),
                sha256: digest(bytes),
                len: bytes.len() as u64,
            })
            .collect();
        let locked = Self {
            source: "local".into(),
            version: version.into(),
            enabled: true,
            automatic: false,
            dependencies: vec![],
            cur: None,
            sha256: inventory_digest(&records, &directories)?,
            embedded: true,
            directories,
            no_plugin_unit,
            layout_version,
            plugin_directory,
            kind,
        };
        locked.validate()?;
        Ok(locked)
    }

    pub(crate) fn local_localization(
        version: &str,
        directories: Vec<String>,
        files: &[(String, Vec<u8>)],
    ) -> Result<Self, String> {
        let [(file, bytes)] = files else {
            return Err("Expected a single local translation JSON".into());
        };
        let kind = PackageKind::Localization { file: file.clone() };
        kind.validate()?;
        if !directories.is_empty() {
            return Err("Translation payload cannot contain directories".into());
        }
        let json = std::str::from_utf8(bytes).map_err(|e| format!("{file}: {e}"))?;
        serde_json::from_str::<serde::de::IgnoredAny>(json.trim_start_matches('\u{feff}'))
            .map_err(|e| format!("{file}: {e}"))?;
        let records = vec![StoreFile {
            path: file.clone(),
            sha256: digest(bytes),
            len: bytes.len() as u64,
        }];
        let locked = Self {
            source: "local".into(),
            version: version.into(),
            enabled: true,
            automatic: false,
            dependencies: vec![],
            cur: None,
            sha256: inventory_digest(&records, &directories)?,
            embedded: true,
            directories,
            no_plugin_unit: false,
            layout_version: None,
            plugin_directory: None,
            kind,
        };
        locked.validate()?;
        Ok(locked)
    }
}

/// Wire representation for `Locked.kind` in `.cupkg` v3 manifests.
/// Explicitly rejects `PackageKind::Localization` and any unknown `kind` tag.
pub(super) mod v3 {
    use super::PackageKind;
    use serde::{Deserialize, Deserializer, Serialize, Serializer};

    #[derive(Serialize, Deserialize)]
    #[serde(tag = "kind", rename_all = "lowercase", deny_unknown_fields)]
    enum Wire {
        Mod { plugin: String },
        Payload { entry: String },
        Metapack,
    }

    pub fn serialize<S: Serializer>(kind: &PackageKind, serializer: S) -> Result<S::Ok, S::Error> {
        let wire = match kind {
            PackageKind::Mod { plugin } => Wire::Mod {
                plugin: plugin.clone(),
            },
            PackageKind::Payload { entry } => Wire::Payload {
                entry: entry.clone(),
            },
            PackageKind::Metapack => Wire::Metapack,
            PackageKind::Localization { .. } => {
                return Err(serde::ser::Error::custom(
                    "Localization attachments cannot enter profile entries",
                ));
            }
        };
        wire.serialize(serializer)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<PackageKind, D::Error> {
        Ok(match Wire::deserialize(deserializer)? {
            Wire::Mod { plugin } => PackageKind::Mod { plugin },
            Wire::Payload { entry } => PackageKind::Payload { entry },
            Wire::Metapack => PackageKind::Metapack,
        })
    }
}

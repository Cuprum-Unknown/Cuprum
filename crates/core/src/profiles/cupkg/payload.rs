//! Payload identity and type checks shared by Store import and manifest matching.
use super::{Locked, StoreEntry, StoreFile, cupkg_archive, digest, inventory_digest};

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum PackageKind {
    Mod { plugin: String },
    Localization { file: String },
}

impl PackageKind {
    pub fn name(&self) -> &str {
        match self {
            Self::Mod { plugin } => plugin,
            Self::Localization { file } => file,
        }
    }

    pub(crate) fn validate(&self) -> Result<(), String> {
        let name = self.name();
        let extension = match self {
            Self::Mod { .. } => ".dll",
            Self::Localization { .. } => ".json",
        };
        if name.contains('/')
            || cupkg_archive::validate_path(name).is_err()
            || !name.to_ascii_lowercase().ends_with(extension)
        {
            return Err(format!("Invalid {extension} payload name"));
        }
        Ok(())
    }

    pub(super) fn matches(&self, stored: &StoreEntry) -> bool {
        match self {
            Self::Mod { plugin } => {
                first_plugin(stored.files.iter().map(|f| f.path.as_str())) == Some(plugin)
            }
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

impl Locked {
    pub(crate) fn local(
        version: &str,
        directories: Vec<String>,
        files: &[(String, Vec<u8>)],
    ) -> Result<Self, String> {
        let kind = if let Some(plugin) = first_plugin(files.iter().map(|(name, _)| name.as_str())) {
            PackageKind::Mod {
                plugin: plugin.into(),
            }
        } else {
            let [(file, bytes)] = files else {
                return Err("Expected a plugin or a single local translation JSON".into());
            };
            let kind = PackageKind::Localization { file: file.clone() };
            kind.validate()?;
            if !directories.is_empty() {
                return Err("Translation payload cannot contain directories".into());
            }
            let json = std::str::from_utf8(bytes).map_err(|e| format!("{file}: {e}"))?;
            serde_json::from_str::<serde::de::IgnoredAny>(json.trim_start_matches('\u{feff}'))
                .map_err(|e| format!("{file}: {e}"))?;
            kind
        };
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
            kind,
        };
        locked.validate()?;
        Ok(locked)
    }
}

// The v1 plugin field is a DLL name. Never encode another payload as a plugin.
pub(super) mod v1 {
    use super::PackageKind;
    use serde::{Deserialize, Deserializer, Serializer};

    pub fn serialize<S: Serializer>(kind: &PackageKind, serializer: S) -> Result<S::Ok, S::Error> {
        match kind {
            PackageKind::Mod { plugin } => serializer.serialize_str(plugin),
            PackageKind::Localization { .. } => {
                Err(serde::ser::Error::custom("v1 requires a plugin DLL"))
            }
        }
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<PackageKind, D::Error> {
        String::deserialize(deserializer).map(|plugin| PackageKind::Mod { plugin })
    }
}

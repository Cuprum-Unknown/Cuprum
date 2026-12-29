//! Nexus and Thunderstore catalogue rows.

use super::install::{DependencyPrompt, PendingInstall, accept_pending};
use super::rows::NexusModRow;
use super::state::Ui;
use cuprum_core::mods::InstalledMod;

mod thunderstore;
pub(super) use thunderstore::append_thunderstore;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RemoteFilter {
    All,
    Installed,
    Missing,
    Updates,
}

impl RemoteFilter {
    pub fn matches(self, row: &RemoteRow) -> bool {
        match self {
            Self::All => true,
            Self::Installed => row.is_installed(),
            Self::Missing => !row.is_installed(),
            Self::Updates => row.has_update(),
        }
    }
}

#[derive(Clone, PartialEq, Eq)]
pub struct RemoteRow {
    pub key: String,
    pub nexus: Option<NexusModRow>,
    pub installed: Option<InstalledMod>,
    pub thunderstore: Option<cuprum_core::thunderstore::Package>,
    pub thunderstore_version: Option<String>,
}

impl RemoteRow {
    pub fn deprecated(&self) -> bool {
        self.thunderstore
            .as_ref()
            .is_some_and(|package| package.is_deprecated)
    }

    pub fn visible_in_store(&self, show_adult: bool, show_deprecated: bool) -> bool {
        self.thunderstore.is_some()
            && (show_adult || !self.adult())
            && (show_deprecated || !self.deprecated())
    }

    pub fn name(&self) -> &str {
        self.nexus
            .as_ref()
            .map(|entry| entry.name.as_str())
            .or_else(|| self.thunderstore.as_ref().map(|entry| entry.name.as_str()))
            .unwrap_or_default()
    }

    pub fn adult(&self) -> bool {
        self.nexus.as_ref().is_some_and(|entry| entry.adult)
            || self
                .thunderstore
                .as_ref()
                .is_some_and(|entry| entry.has_nsfw_content)
    }

    pub fn has_update(&self) -> bool {
        self.thunderstore
            .as_ref()
            .and_then(|package| package.versions.first())
            .is_some_and(|version| self.is_upgrade(&version.version_number))
    }

    pub fn is_upgrade(&self, target: &str) -> bool {
        use cuprum_core::version::HubVersion;
        self.thunderstore_version
            .as_deref()
            .and_then(HubVersion::parse)
            .zip(HubVersion::parse(target))
            .is_some_and(|(installed, available)| available > installed)
    }

    pub fn is_installed(&self) -> bool {
        self.installed.is_some() || self.thunderstore_version.is_some()
    }
}

pub(super) fn remote_nexus_rows(nexus: &[NexusModRow], mods: &[InstalledMod]) -> Vec<RemoteRow> {
    nexus
        .iter()
        .enumerate()
        .map(|(index, row)| RemoteRow {
            key: format!("nexus:{}:{index}", row.id),
            nexus: Some(row.clone()),
            thunderstore: None,
            thunderstore_version: None,
            installed: mods
                .iter()
                .find(|item| item.metadata_id.as_deref() == Some(row.id.as_str()))
                .cloned(),
        })
        .collect()
}

impl Ui {
    pub fn rebuild_remote(&self) {
        let metadata = self.hub().metadata().to_vec();
        self.rebuild_nexus(&metadata);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deprecated_filter_preserves_namespace_and_other_visibility_rules() {
        let make = |owner: &str, deprecated: bool| {
            let full = format!("{owner}-SaveManager");
            let package = cuprum_core::thunderstore::Package {
                name: "SaveManager".into(),
                owner: owner.into(),
                full_name: full.clone(),
                versions: vec![],
                has_nsfw_content: false,
                is_deprecated: deprecated,
            };
            RemoteRow {
                key: format!("thunderstore:{}", full.to_ascii_lowercase()),
                nexus: None,
                installed: None,
                thunderstore: Some(package),
                thunderstore_version: deprecated.then(|| "0.3.2".into()),
            }
        };
        let mut old = make("1101", true);
        let current = make("SuzuAy", false);
        assert!(!old.visible_in_store(false, false));
        assert!(old.visible_in_store(false, true));
        assert!(RemoteFilter::Installed.matches(&old));
        assert!(current.visible_in_store(false, false));
        assert!(RemoteFilter::Missing.matches(&current));
        old.thunderstore.as_mut().unwrap().has_nsfw_content = true;
        assert!(!old.visible_in_store(false, true));
    }
}

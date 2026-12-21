//! Exact installed-provider checks for Thunderstore package operations.
use super::{Hub, Profile, SOURCE_PREFIX};
use crate::profiles::ProfileEntry;
use std::path::{Path, PathBuf};

#[derive(Debug, PartialEq, Eq)]
pub(super) enum DependencyState {
    Satisfied,
    LocalCandidate(PathBuf),
    VerifiedLocal(PathBuf),
    LocalConflict(String),
    DeploymentUnavailable,
}

impl DependencyState {
    pub(super) fn satisfied(&self) -> bool {
        matches!(self, Self::Satisfied | Self::VerifiedLocal(_))
    }
}

impl Hub {
    pub(super) fn installed_thunderstore_dependency(
        &self,
        package: &str,
        version: &str,
        profile: &Profile,
        plugins: &Path,
    ) -> Option<DependencyState> {
        let mod_id = format!("thunderstore.{}", package.to_ascii_lowercase());
        let entry = profile.entries.iter().find(|entry| {
            self.thunderstore_entry_matches(entry, package)
                || entry.mod_id.eq_ignore_ascii_case(&mod_id)
        });
        Some(match entry {
            Some(entry)
                if entry.version == version
                    && self.thunderstore_entry_matches(entry, package)
                    && self.thunderstore_entry_deployed(entry, plugins) =>
            {
                DependencyState::Satisfied
            }
            Some(_) => DependencyState::DeploymentUnavailable,
            None => return self.local_thunderstore_dependency(package, version, profile, plugins),
        })
    }

    pub(super) fn thunderstore_entry_matches(&self, entry: &ProfileEntry, id: &str) -> bool {
        entry
            .source
            .as_deref()
            .and_then(|source| source.strip_prefix(SOURCE_PREFIX))
            .is_some_and(|source| source.eq_ignore_ascii_case(id))
    }

    pub(super) fn thunderstore_entry_deployed(&self, entry: &ProfileEntry, plugins: &Path) -> bool {
        let _ = plugins;
        entry.enabled
            && self.active_runtime(true).is_ok_and(|active| {
                active.is_some_and(|(_, profile)| {
                    profile.entries.iter().any(|candidate| candidate == entry)
                })
            })
    }
}

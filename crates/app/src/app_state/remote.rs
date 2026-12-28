//! Nexus and Thunderstore catalogue rows and Nexus package preparation.

use super::install::{
    DependencyPrompt, PendingInstall, RemoteAttempt, accept_pending, prepare_update,
};
use super::rows::NexusModRow;
use super::state::Ui;
use cuprum_core::hub::{Hub, HubError};
use cuprum_core::mods::InstalledMod;
use nsh_core::prelude::*;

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

fn check_catalogue_package(
    hub: &Hub,
    attempt: RemoteAttempt,
    expected_guid: Option<&str>,
) -> Result<RemoteAttempt, HubError> {
    if let (RemoteAttempt::Ready(pending), Some(guid)) = (&attempt, expected_guid) {
        hub.check_package_guid(&pending.package, guid)?;
    }
    Ok(attempt)
}

impl Ui {
    pub fn rebuild_remote(&self) {
        let metadata = self.hub().metadata().to_vec();
        self.rebuild_nexus(&metadata);
    }

    pub fn prepare_catalogue_nexus(&self, id: String) {
        if self.install_preparing() || self.apply_running.get() || self.profiles.is_busy() {
            self.notice.set(t!("notice.busy"));
            return;
        }
        if self.pending_install.get().is_some() {
            self.notice.set(t!("notice.pending_first"));
            return;
        }
        if self.dependency_prompt.get().is_some() {
            self.notice.set(t!("dependency.resolve_first"));
            return;
        }
        let Some(row) = self
            .remote_all
            .get()
            .into_iter()
            .find(|row| row.nexus.as_ref().is_some_and(|entry| entry.id == id))
        else {
            return;
        };
        let Some(nexus) = row.nexus else {
            return;
        };
        if nexus.adult && !self.settings.get().dashboard_show_adult_mods {
            return;
        }
        let Some(id) = nexus.download_id.and_then(|id| id.parse::<u64>().ok()) else {
            return;
        };
        let expected_guid = row.installed.as_ref().and_then(|item| item.guid.clone());
        let name = nexus.name;
        self.remote_busy
            .set(Some(super::state::RemoteWork::Prepare));
        self.notice.set(t!("remote.preparing", name = name.clone()));
        let hub = self.hub.clone();
        let ui = self.clone();
        self.spawn_worker(async move {
            let result = blocking(move || {
                let hub = hub.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
                let id_string = id.to_string();
                if let Some(installed) = row.installed {
                    let attempt = prepare_update(&hub, &installed, &id_string)?;
                    return check_catalogue_package(&hub, attempt, expected_guid.as_deref());
                }
                let game_running = hub.game_running()?;
                let download = hub.download_nexus_latest_cached(&id_string)?;
                let staged = hub.prepare_nexus_package(&download.path, id, &name);
                hub.discard_download(&download.path);
                let package = match staged {
                    Ok(package) => package,
                    Err(HubError::Dependencies(issues)) => {
                        return Ok(RemoteAttempt::Blocked(issues));
                    }
                    Err(error) => return Err(error),
                };
                if let Some(guid) = expected_guid.as_deref() {
                    hub.check_package_guid(&package, guid)?;
                }
                Ok(RemoteAttempt::Ready(Box::new(PendingInstall {
                    mod_name: name,
                    package,
                    game_running,
                })))
            })
            .await;
            ui.remote_busy.set(None);
            match result {
                Ok(Ok(RemoteAttempt::Ready(pending))) => {
                    ui.clear_task_failure("task.issue_install");
                    let name = pending.mod_name.clone();
                    if accept_pending(&ui, *pending) {
                        ui.notice.set(t!("remote.ready", name = name));
                    }
                }
                Ok(Ok(RemoteAttempt::Blocked(issues))) => {
                    ui.dependency_prompt.set(Some(DependencyPrompt { issues }));
                    ui.notice.set(t!("dependency.blocked"));
                }
                Ok(Err(error)) => {
                    ui.task_failed("task.issue_install", &error);
                    ui.notice.set(t!("remote.failed", error = error));
                }
                Err(error) => {
                    ui.task_failed_with("task.issue_install", "task.reason_failed");
                    ui.notice.set(t!("remote.failed", error = error));
                }
            }
        });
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

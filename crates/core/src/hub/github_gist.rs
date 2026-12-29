//! Hub facade for GitHub OAuth Device Flow and Secret Gist profile manifest backups.

use std::fs;
use std::path::PathBuf;

use super::{Hub, HubError};
use crate::github_gist::{
    self, DeviceFlowStart, DevicePoll, GistBackupEntry, GistBackupSnapshot, GithubAccountState,
    GithubGistError,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GithubStatus {
    pub signed_in: bool,
    pub login: Option<String>,
    pub gist_id: Option<String>,
    pub client_id_configured: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GistBackupOutcome {
    Uploaded(GistBackupSnapshot),
    Blocked(Vec<String>),
}

impl Hub {
    pub fn github_status(&self) -> GithubStatus {
        let state = self.github_auth.load_state();
        GithubStatus {
            signed_in: self.github_auth.is_signed_in(),
            login: state.login,
            gist_id: state.gist_id,
            client_id_configured: github_gist::client_id_configured(),
        }
    }

    pub fn github_start_device_flow(&self) -> Result<DeviceFlowStart, HubError> {
        Ok(github_gist::start_device_flow()?)
    }

    pub fn github_poll_device_flow(&self, device_code: &str) -> Result<DevicePoll, HubError> {
        Ok(github_gist::poll_device_flow(device_code)?)
    }

    pub fn github_complete_login(&self, token: &str) -> Result<GithubStatus, HubError> {
        let login = github_gist::fetch_viewer(token)?;
        self.github_auth.save_token(token)?;
        let mut state = self.github_auth.load_state();
        state.login = Some(login.clone());
        self.github_auth.save_state(&state).map_err(HubError::Io)?;
        self.logs
            .activity("GitHub", &format!("Signed in to GitHub as @{login}."));
        Ok(self.github_status())
    }

    pub fn github_logout(&self) -> Result<(), HubError> {
        self.github_auth.clear()?;
        self.logs.activity("GitHub", "Signed out of GitHub.");
        Ok(())
    }

    pub fn gist_list_backups(&self) -> Result<Option<GistBackupSnapshot>, HubError> {
        let token = self
            .github_auth
            .load_token()
            .ok_or(GithubGistError::NotSignedIn)?;
        let state = self.github_auth.load_state();
        let snapshot = github_gist::list_backups(&token, state.gist_id.as_deref())?;
        if let Some(found) = &snapshot
            && state.gist_id.as_deref() != Some(found.gist_id.as_str())
        {
            let _ = self.github_auth.save_state(&GithubAccountState {
                login: state.login,
                gist_id: Some(found.gist_id.clone()),
            });
        }
        Ok(snapshot)
    }

    pub fn gist_backup_profile(&self, profile_name: &str) -> Result<GistBackupOutcome, HubError> {
        let token = self
            .github_auth
            .load_token()
            .ok_or(GithubGistError::NotSignedIn)?;
        let exported = self.export_cupkg_manifest_bytes(profile_name)?;
        if !exported.blockers.is_empty() {
            return Ok(GistBackupOutcome::Blocked(exported.blockers));
        }
        let state = self.github_auth.load_state();
        let snapshot = github_gist::upload_profile_backup(
            &token,
            state.gist_id.as_deref(),
            &exported.profile_id,
            &exported.profile_name,
            exported.mod_count,
            &exported.manifest_bytes,
        )?;
        let _ = self.github_auth.save_state(&GithubAccountState {
            login: state.login,
            gist_id: Some(snapshot.gist_id.clone()),
        });
        self.logs.activity(
            "GitHub",
            &format!(
                "Backed up profile '{}' ({} mod(s)) to Secret Gist.",
                exported.profile_name, exported.mod_count
            ),
        );
        Ok(GistBackupOutcome::Uploaded(snapshot))
    }

    pub fn gist_prepare_restore(&self, entry: &GistBackupEntry) -> Result<PathBuf, HubError> {
        let token = self
            .github_auth
            .load_token()
            .ok_or(GithubGistError::NotSignedIn)?;
        let state = self.github_auth.load_state();
        let bytes = github_gist::download_backup_manifest(
            &token,
            state.gist_id.as_deref(),
            &entry.file,
            &entry.sha256,
        )?;
        let dir = self.app_data.join("Cache").join("GistRestore");
        fs::create_dir_all(&dir).map_err(HubError::Io)?;
        let safe_stem = entry
            .file
            .strip_suffix(".cupkg.json")
            .unwrap_or(&entry.file)
            .chars()
            .filter(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_'))
            .collect::<String>();
        let path = dir.join(format!("{safe_stem}.cupkg"));
        crate::atomic::replace(&path, &bytes).map_err(HubError::Io)?;
        self.logs.activity(
            "GitHub",
            &format!(
                "Downloaded Gist backup '{}' for import preview.",
                entry.name
            ),
        );
        Ok(path)
    }

    pub fn gist_delete_backup(&self, file: &str) -> Result<GistBackupSnapshot, HubError> {
        let token = self
            .github_auth
            .load_token()
            .ok_or(GithubGistError::NotSignedIn)?;
        let state = self.github_auth.load_state();
        let snapshot = github_gist::delete_backup(&token, state.gist_id.as_deref(), file)?;
        self.logs
            .activity("GitHub", &format!("Deleted Gist backup file '{file}'."));
        Ok(snapshot)
    }
}

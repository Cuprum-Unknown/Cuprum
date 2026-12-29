//! GitHub OAuth Device Flow authentication and Secret Gist profile manifest backups.

mod auth;
mod gist;

pub use auth::{
    DEFAULT_CLIENT_ID, DeviceFlowStart, DevicePoll, GithubAccountState, GithubAuthStore,
    GithubGistError, client_id_configured, fetch_viewer, poll_device_flow, resolve_client_id,
    start_device_flow,
};
pub use gist::{
    GistBackupEntry, GistBackupIndex, GistBackupSnapshot, INDEX_FILE, delete_backup,
    download_backup_manifest, list_backups, profile_filename, upload_profile_backup,
};

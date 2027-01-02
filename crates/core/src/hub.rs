//! Application facade: owns settings, logs, catalogues and the cached community metadata.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::SystemTime;

use chrono::Utc;

use crate::catalogs::Catalogs;
use crate::easytier::Tunnel;
use crate::github_gist::GithubAuthStore;
use crate::install;
use crate::launch;
use crate::logs::Logs;
use crate::metadata::{MetadataCache, MetadataMod};
use crate::multiplayer::{MultiplayerState, PortWatch};
use crate::network::Network;
use crate::paths;
use crate::platform;
use crate::room::RoomCode;
use crate::settings::{Settings, SettingsStore};
use crate::sources::{self, SourceCache, SourceManifest};
use crate::steam;
use crate::store::Store;

use crate::bridge::logs::BridgeLogBuffer;
use crate::bridge::server::BridgeServer;

mod bepinex;
mod bridge_host;
mod catalogues;
mod cupkg;
#[cfg(all(test, any(windows, target_os = "linux")))]
mod cupkg_tests;
mod cur;
pub use cupkg::{CupkgItem, CupkgPlan, CupkgTranslation};
mod delete_mod;
pub use delete_mod::DeleteDrift;
mod dev_mods;
pub use dev_mods::DevModItem;
mod deployment_transaction;
mod store_gc;
pub use store_gc::{StoreGcCandidate, StoreGcPlan};
mod error;
mod github_gist;
pub use github_gist::{GistBackupOutcome, GithubStatus};
mod local_import;
mod localization;
pub use localization::{LanguageInfo, Localization, LocalizationPlan, LocalizationStatus};
mod local_mods;
pub use local_mods::{LocalModSnapshot, LocalTarget};
mod multiplayer;
mod native_migration;
pub use native_migration::{
    MigrationAction, MigrationIdentityMatch, MigrationRemoteTarget, NativeConfigSummary,
    NativeMigrationChoice, NativeMigrationItem, NativeMigrationPlan, NativeMigrationRequest,
    NativeMigrationResult,
};
mod nexus;
mod package_plan;
mod profile_catalog;
pub use profile_catalog::NativeRestorePlan;
mod profile_deployment;
#[cfg(all(test, any(windows, target_os = "linux")))]
mod runtime_tests;
mod thunderstore;
mod toggle;
pub use crate::profiles::catalog::{NativeRestoreMode, NativeRestoreReport};
pub use bepinex::BepInExInstall;
pub use bridge_host::{BridgeInstallStatus, BridgeSnapshot, HubEvent};
pub use catalogues::{FetchedMetadata, MetadataRefresh};
pub use cur::CurRegistry;
pub use deployment_transaction::ProfileSetupPlan;
pub use error::HubError;
pub use multiplayer::EasyTierDownload;

/// Read-only snapshot of `Hub` configuration and shared services for lock-free background work.
pub struct HubContext {
    hub: Hub,
}

impl Clone for HubContext {
    fn clone(&self) -> Self {
        self.hub.snapshot()
    }
}

impl std::ops::Deref for HubContext {
    type Target = Hub;

    fn deref(&self) -> &Self::Target {
        &self.hub
    }
}

type ThunderstoreCacheEntry = (
    u64,
    Option<SystemTime>,
    Arc<Vec<crate::thunderstore::Package>>,
);

pub struct Hub {
    app_data: PathBuf,
    settings_store: SettingsStore,
    settings: Settings,
    logs: Arc<Logs>,
    catalogs: Arc<Catalogs>,
    metadata_cache: MetadataCache,
    metadata: Arc<Vec<MetadataMod>>,
    thunderstore_cache: Arc<Mutex<Option<ThunderstoreCacheEntry>>>,
    network: Option<Network>,
    github_auth: GithubAuthStore,
    sources: Option<Arc<SourceManifest>>,
    store: Store,
    multiplayer: MultiplayerState,
    tunnel: Option<Tunnel>,
    room: Option<RoomCode>,
    tunnel_failure: Option<String>,
    port_watch: PortWatch,
    bridge: Option<BridgeServer>,
    bridge_logs: Arc<Mutex<BridgeLogBuffer>>,
    bridge_seen_game: bool,
}

impl Hub {
    pub fn open() -> Self {
        Self::open_at(platform::app_data_root())
    }

    fn open_at(app_data: PathBuf) -> Self {
        let _ = fs::create_dir_all(&app_data);
        let settings_store = SettingsStore::new(app_data.clone());
        let loaded = settings_store.load();
        let logs = Arc::new(Logs::start(&app_data));
        if let Some(warning) = &loaded.warning {
            logs.error("Settings", &io::Error::other(warning.clone()));
        }
        logs.info(&format!("Cuprum {} started.", env!("CARGO_PKG_VERSION")));

        let catalogs = Catalogs::load(&app_data);
        for error in &catalogs.errors {
            logs.error("Catalog", error);
        }

        let metadata_cache = MetadataCache::new(&app_data);
        let metadata = metadata_cache.load_cached().unwrap_or_default();
        if !metadata.is_empty() {
            logs.info(&format!(
                "Loaded {} cached catalogue entries.",
                metadata.len()
            ));
        }

        let network = match Network::new() {
            Ok(network) => Some(network),
            Err(error) => {
                logs.error("Network", &error);
                None
            }
        };

        let sources_cache = SourceCache::new(&app_data);
        let sources = match sources_cache.load() {
            Some(cached) => {
                logs.info(&format!(
                    "Loaded {} cached GitHub source entries.",
                    cached.manifest.entries.len()
                ));
                Some(cached.manifest)
            }
            None => match sources::load_manifest_optional(&sources::manifest_path(&app_data)) {
                Ok(manifest) => manifest,
                Err(error) => {
                    logs.error("Sources", &io::Error::other(error.to_string()));
                    None
                }
            },
        };

        let github_auth = GithubAuthStore::new(&app_data);
        let store = Store::new(loaded.settings.store_dir(&app_data));
        let multiplayer = MultiplayerState::load(&app_data);

        let hub = Self {
            app_data,
            settings_store,
            settings: loaded.settings,
            logs,
            catalogs: Arc::new(catalogs),
            metadata_cache,
            metadata: Arc::new(metadata),
            thunderstore_cache: Arc::new(Mutex::new(None)),
            network,
            github_auth,
            sources: sources.map(Arc::new),
            store,
            multiplayer,
            tunnel: None,
            room: None,
            tunnel_failure: None,
            port_watch: PortWatch::new(),
            bridge: None,
            bridge_logs: Arc::new(Mutex::new(BridgeLogBuffer::default())),
            bridge_seen_game: false,
        };
        if let Err(error) = hub.recover_joint_transaction() {
            hub.logs.error("Joint deployment", &error);
        }
        hub
    }

    pub fn snapshot(&self) -> HubContext {
        HubContext {
            hub: Self {
                app_data: self.app_data.clone(),
                settings_store: self.settings_store.clone(),
                settings: self.settings.clone(),
                logs: Arc::clone(&self.logs),
                catalogs: Arc::clone(&self.catalogs),
                metadata_cache: self.metadata_cache.clone(),
                metadata: Arc::clone(&self.metadata),
                thunderstore_cache: Arc::clone(&self.thunderstore_cache),
                network: self.network.clone(),
                github_auth: self.github_auth.clone(),
                sources: self.sources.as_ref().map(Arc::clone),
                store: self.store.clone(),
                multiplayer: self.multiplayer.clone(),
                tunnel: None,
                room: None,
                tunnel_failure: None,
                port_watch: PortWatch::new(),
                bridge: None,
                bridge_logs: Arc::clone(&self.bridge_logs),
                bridge_seen_game: false,
            },
        }
    }

    pub fn app_data(&self) -> &Path {
        &self.app_data
    }

    pub(in crate::hub) fn cached_thunderstore_packages(
        &self,
    ) -> io::Result<Arc<Vec<crate::thunderstore::Package>>> {
        let path = self.app_data.join("Cache/Thunderstore/packages.json");
        let meta = fs::metadata(&path)?;
        let len = meta.len();
        let modified = meta.modified().ok();
        if let Ok(guard) = self.thunderstore_cache.lock()
            && let Some((cached_len, cached_mod, packages)) = guard.as_ref()
            && *cached_len == len
            && *cached_mod == modified
        {
            return Ok(Arc::clone(packages));
        }
        let packages = Arc::new(self.thunderstore_catalogue().cached()?);
        if let Ok(mut guard) = self.thunderstore_cache.lock() {
            *guard = Some((len, modified, Arc::clone(&packages)));
        }
        Ok(packages)
    }

    pub fn download_cache(&self) -> PathBuf {
        self.app_data.join("Cache").join("Downloads")
    }

    pub fn settings(&self) -> &Settings {
        &self.settings
    }

    pub fn custom_theme(&self) -> io::Result<Option<String>> {
        self.settings_store.custom_theme()
    }

    pub fn save_settings(&mut self, settings: &Settings) -> io::Result<()> {
        if self.joint_recovery_pending()
            && (settings.game_path != self.settings.game_path
                || settings.store_path != self.settings.store_path)
        {
            return Err(io::Error::other(
                "Recover the interrupted deployment before changing game or Store paths",
            ));
        }
        let mut normalized = settings.clone();
        normalized.clamp_ui_scale();
        self.settings_store.save(&normalized)?;
        self.settings = normalized;
        self.store = Store::new(self.settings.store_dir(&self.app_data));
        self.logs.activity("Settings", "Settings saved.");
        Ok(())
    }

    pub fn store(&self) -> &Store {
        &self.store
    }

    pub fn game_folder(&self) -> Option<PathBuf> {
        let path = self.settings.game_path.trim();
        (!path.is_empty()).then(|| PathBuf::from(path))
    }

    pub fn game_icon_path(&self) -> Option<PathBuf> {
        let game_root = self.game_folder()?;
        crate::game_icon::resolve_game_icon(&game_root, &self.app_data)
    }

    pub fn set_game_folder(&mut self, selected: &Path) -> Result<PathBuf, HubError> {
        let root = paths::game_paths(selected)?;
        let mut settings = self.settings.clone();
        settings.game_path = root.to_string_lossy().into_owned();
        self.save_settings(&settings).map_err(HubError::Settings)?;
        self.logs
            .activity("Game", &format!("Game folder set to {}.", root.display()));
        Ok(root)
    }

    pub fn detect_game_folder(&mut self) -> Option<PathBuf> {
        let Some(root) = steam::find_game_install() else {
            self.logs
                .info("No Casualties Unknown install was found in the Steam libraries.");
            return None;
        };
        match self.set_game_folder(&root) {
            Ok(path) => Some(path),
            Err(error) => {
                self.logs.error("Game", &error);
                None
            }
        }
    }

    pub fn launch_game(&self) -> Result<String, HubError> {
        let _lock = self.deployment_lock()?;
        self.check_pending_install()?;
        let game = self.game_folder().ok_or(HubError::NoGameFolder)?;
        self.profile_catalog().selected_for_game(&game)?;
        let app_id = launch::launch_game(&game)?;
        self.logs.activity(
            "Game",
            &format!("Asked Steam to launch Casualties Unknown (app {app_id})."),
        );
        Ok(app_id)
    }

    fn ensure_game_closed(&self) -> Result<(), HubError> {
        if !self.generation_active()? {
            self.check_pending_install()?;
        }
        if self.game_running()? {
            return Err(HubError::GameRunning);
        }
        Ok(())
    }

    fn check_pending_install(&self) -> Result<(), HubError> {
        if self.joint_recovery_pending() {
            return Err(HubError::Plan(
                "Recover the interrupted deployment first".into(),
            ));
        }
        Ok(())
    }

    fn require_generation_deployment(&self) -> Result<(), HubError> {
        self.check_pending_install()?;
        if !self.generation_active()? {
            return Err(HubError::Plan(
                "Open Mod Profiles and select a v2 profile to initialize deployment".into(),
            ));
        }
        Ok(())
    }
    pub fn game_running(&self) -> Result<bool, HubError> {
        let game = self.game_folder().ok_or(HubError::NoGameFolder)?;
        install::game_running(&game).map_err(HubError::Io)
    }

    pub fn backup_root(&self) -> PathBuf {
        let configured = self.settings.backup_path.trim();
        let path = if configured.is_empty() {
            PathBuf::from("Backups")
        } else {
            PathBuf::from(configured)
        };
        if path.is_absolute() {
            path
        } else {
            self.app_data.join(path)
        }
    }

    pub fn staging_root(&self) -> PathBuf {
        let stamp = Utc::now()
            .timestamp_nanos_opt()
            .unwrap_or_default()
            .to_string();
        self.app_data
            .join("Staging")
            .join(format!("{stamp}-{}", std::process::id()))
    }

    pub fn discard_staging(&self, staging: &Path) {
        if let Err(error) = crate::links::remove_dir_all(staging)
            && error.kind() != io::ErrorKind::NotFound
        {
            self.logs.error("Install", &error);
        }
    }

    pub fn discard_download(&self, archive: &Path) {
        let cache = self.download_cache();
        let Some(directory) = archive.parent() else {
            return;
        };
        if directory == cache || !crate::paths::is_inside(directory, &cache) {
            return;
        }
        if let Err(error) = crate::links::remove_dir_all(directory)
            && error.kind() != io::ErrorKind::NotFound
        {
            self.logs.error("Download", &error);
        }
    }

    pub fn logs(&self) -> &Logs {
        &self.logs
    }
}

fn unique_download_dir(directory: &Path) -> Result<PathBuf, HubError> {
    fs::create_dir_all(directory).map_err(HubError::Io)?;
    let stamp = Utc::now().timestamp_nanos_opt().unwrap_or_default();
    let pid = std::process::id();
    for attempt in 0..1000 {
        let name = if attempt == 0 {
            format!("{stamp}-{pid}")
        } else {
            format!("{stamp}-{pid}-{attempt}")
        };
        let candidate = directory.join(name);
        match fs::create_dir(&candidate) {
            Ok(()) => return Ok(candidate),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(HubError::Io(error)),
        }
    }
    Err(HubError::Io(io::Error::new(
        io::ErrorKind::AlreadyExists,
        format!(
            "could not create a unique download directory under {}",
            directory.display()
        ),
    )))
}

pub(super) fn check_cancel(cancel: Option<&AtomicBool>) -> Result<(), HubError> {
    if cancel.is_some_and(|flag| flag.load(Ordering::Relaxed)) {
        return Err(HubError::Cancelled);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::temp_dir;

    #[test]
    fn unique_download_directories_do_not_collide() {
        let root = temp_dir("download-cache");
        let first = unique_download_dir(&root).unwrap();
        let second = unique_download_dir(&root).unwrap();
        assert!(first.is_dir());
        assert!(second.is_dir());
        assert_ne!(first, second);
        assert_eq!(first.parent(), Some(root.as_path()));
        let _ = fs::remove_dir_all(root);
    }
}

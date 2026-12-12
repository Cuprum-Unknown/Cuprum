//! Application facade: owns settings, logs, catalogues and the cached community metadata.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use chrono::Utc;

use crate::catalogs::Catalogs;
use crate::easytier::Tunnel;
use crate::hubconfig::{HubConfig, HubConfigChannel, HubConfigResult, HubConfigService};
use crate::install;
use crate::launch;
use crate::links::LinkIndex;
use crate::logs::Logs;
use crate::metadata::{MetadataCache, MetadataMod};
use crate::multiplayer::{MultiplayerState, PortWatch};
use crate::network::Network;
use crate::nexus::Nexus;
use crate::nexus_auth::GithubTokenStore;
use crate::paths;
use crate::platform;
use crate::profiles::{ProfileStore, generations::GenerationStore};
use crate::room::RoomCode;
use crate::settings::{Settings, SettingsStore};
use crate::source_choice::SourceChoices;
use crate::sources::{self, SourceCache, SourceManifest};
use crate::steam;
use crate::store::Store;
use crate::version::HubVersion;

use crate::bridge::server::BridgeServer;

mod bepinex;
mod bridge_host;
mod catalogues;
mod cur;
mod delete_mod;
pub use delete_mod::DeleteDrift;
mod deployment_transaction;
mod store_gc;
pub use store_gc::{StoreGcCandidate, StoreGcPlan};
mod error;
mod github;
mod local_import;
mod local_mods;
mod multiplayer;
mod nexus;
mod package_plan;
mod profile_catalog;
mod profile_deployment;
#[cfg(all(test, any(windows, target_os = "linux")))]
mod runtime_tests;
mod thunderstore;
mod toggle;
pub use bepinex::BepInExInstall;
pub use bridge_host::{BridgeInstallReport, BridgeInstallStatus, BridgeSnapshot, HubEvent};
pub use catalogues::{MetadataRefresh, SourcesRefresh};
pub use cur::CurRegistry;
pub use deployment_transaction::{LegacyMigrationPlan, ProfileSetupPlan};
pub use error::HubError;
pub use github::CheckOutcome;
pub use multiplayer::EasyTierDownload;
pub use package_plan::RemoteInstall;
pub use thunderstore::{DependencyPlan, DependencyState, PlannedDependency};

pub struct Hub {
    app_data: PathBuf,
    settings_store: SettingsStore,
    settings: Settings,
    logs: Arc<Logs>,
    catalogs: Catalogs,
    metadata_cache: MetadataCache,
    metadata: Vec<MetadataMod>,
    network: Option<Network>,
    hub_config: Option<HubConfigService>,
    nexus: Option<Nexus>,
    github_tokens: GithubTokenStore,
    sources: Option<SourceManifest>,
    sources_cache: SourceCache,
    source_choices: SourceChoices,
    store: Store,
    links: LinkIndex,
    profiles: ProfileStore,
    multiplayer: MultiplayerState,
    tunnel: Option<Tunnel>,
    room: Option<RoomCode>,
    tunnel_failure: Option<String>,
    port_watch: PortWatch,
    bridge: Option<BridgeServer>,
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

        let nexus = network
            .as_ref()
            .map(|network| Nexus::new(network.clone(), app_data.clone()));

        let hub_config = network.as_ref().map(|network| {
            let channel = HubVersion::parse(env!("CARGO_PKG_VERSION"))
                .map(|version| HubConfigChannel::for_version(&version))
                .unwrap_or(HubConfigChannel::Stable);
            HubConfigService::new(network.clone(), app_data.clone(), channel)
        });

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
        let source_choices = match SourceChoices::load(&app_data) {
            Ok(choices) => choices,
            Err(error) => {
                logs.error("Sources", &io::Error::other(error.to_string()));
                SourceChoices::empty(&app_data)
            }
        };

        let github_tokens = GithubTokenStore::new(app_data.clone());
        let store = Store::new(loaded.settings.store_dir(&app_data));
        let links = LinkIndex::load(&app_data);
        let profiles = ProfileStore::new(app_data.clone()).with_logs(logs.clone());
        let multiplayer = MultiplayerState::load(&app_data);

        let hub = Self {
            app_data,
            settings_store,
            settings: loaded.settings,
            logs,
            catalogs,
            metadata_cache,
            metadata,
            network,
            hub_config,
            nexus,
            github_tokens,
            sources,
            sources_cache,
            source_choices,
            store,
            links,
            profiles,
            multiplayer,
            tunnel: None,
            room: None,
            tunnel_failure: None,
            port_watch: PortWatch::new(),
            bridge: None,
            bridge_seen_game: false,
        };
        if let Err(error) = hub.recover_joint_transaction() {
            hub.logs.error("Joint deployment", &error);
        }
        hub
    }

    pub fn app_data(&self) -> &Path {
        &self.app_data
    }

    pub fn download_cache(&self) -> PathBuf {
        self.app_data.join("Cache").join("Downloads")
    }

    pub fn settings(&self) -> &Settings {
        &self.settings
    }

    pub fn settings_path(&self) -> &Path {
        self.settings_store.path()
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
        if settings.game_path != self.settings.game_path
            && let Some(game) = self.game_folder()
            && GenerationStore::managed_installation(&game).map_err(io::Error::other)?
        {
            let _lock = self.thunderstore_apply_lock().map_err(io::Error::other)?;
            self.remember_deployment_root(&game)
                .map_err(io::Error::other)?;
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

    pub fn links(&self) -> &LinkIndex {
        &self.links
    }

    pub fn profiles(&self) -> &ProfileStore {
        &self.profiles
    }

    pub fn set_active_profile(&mut self, name: Option<&str>) -> Result<(), HubError> {
        self.check_pending_install()?;
        self.check_legacy_deployment()?;
        self.profiles.set_active(name).map_err(HubError::Io)?;
        Ok(())
    }

    pub fn hub_config_cached(&self) -> HubConfigResult {
        match &self.hub_config {
            Some(service) => service.load_cached(),
            None => HubConfigResult {
                config: HubConfig::default(),
                is_online: false,
                is_cached: false,
                config_changed: false,
                next_check_utc: None,
            },
        }
    }

    pub fn game_folder(&self) -> Option<PathBuf> {
        let path = self.settings.game_path.trim();
        (!path.is_empty()).then(|| PathBuf::from(path))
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
        let _lock = self.thunderstore_apply_lock()?;
        self.check_pending_install()?;
        let game = self.game_folder().ok_or(HubError::NoGameFolder)?;
        if !crate::profiles::catalog::ProfileCatalog::new(&self.app_data)
            .selected_for_game(&game)?
        {
            GenerationStore::managed_installation(&game)?;
        }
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

    fn check_legacy_deployment(&self) -> Result<(), HubError> {
        if self.generation_active()? {
            return Err(HubError::ManagedByProfile);
        }
        if let Some(game) = self.game_folder()
            && GenerationStore::managed_installation(&game)?
        {
            return Err(HubError::Plan(String::from(
                "This game folder uses an isolated deployment. Existing installation actions are unavailable for it.",
            )));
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
        if let Err(error) = fs::remove_dir_all(staging)
            && error.kind() != io::ErrorKind::NotFound
        {
            self.logs.error("Install", &error);
        }
    }

    pub fn log_entries(&self) -> Vec<String> {
        self.logs.entries()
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

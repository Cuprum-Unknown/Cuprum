//! Hub-backed UI state, its constructor and page refresh entry points.

use super::delete::DeletePrompt;
use super::install::{DependencyPrompt, PendingInstall};
use super::multiplayer::MultiplayerUi;
use super::profiles::ProfilesUi;
use super::remote::{RemoteRow, append_thunderstore, remote_nexus_rows};
use super::rows::LocalModRow;
use super::rows::NexusModRow;
use super::rows::build_local_rows;
use super::rows::build_nexus_rows;
use super::task_issues::TaskFailure;
use super::tasks::DownloadTrack;
use super::thunderstore_docs::ThunderstoreDocuments;
use crate::i18n;
use crate::palette::{Palette, Theme, apply_theme};
use crate::setup::Setup;
use crate::shell::nav;
use cuprum_core::hub::{BepInExInstall, BridgeInstallStatus, BridgeSnapshot, Hub};
use cuprum_core::install::{Flavor, Status as BepInExStatus};
use cuprum_core::metadata::MetadataMod;
use cuprum_core::mods::InstalledMod;
use cuprum_core::settings::Settings;
use nsh_core::prelude::*;
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::future::Future;
use std::io;
use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Instant;

use super::batch::BatchProgress;

const STORE_PROBE_FILE: &str = ".cuprum-write-check";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum RemoteWork {
    Batch,
    CurPreview,
    StorePreview,
    StoreCleanup,
    RollbackPreview,
    Rollback,
    JointApply,
    ConflictRefresh,
    Alternatives,
    Prepare,
}

#[derive(Clone)]
pub struct Ui {
    pub page: Signal<&'static str>,
    pub nav_collapsed: Signal<bool>,
    pub local_monitor: Signal<bool>,
    pub local_detail: Signal<Option<String>>,
    pub open_multiplayer_settings: Signal<bool>,
    pub nav_closed_group: Signal<&'static str>,
    pub zoom: Signal<u8>,
    pub dev: Signal<bool>,
    pub taps: Signal<u32>,
    pub last_tap: Signal<Option<Instant>>,
    pub notice: Signal<String>,
    pub hub: Arc<Mutex<Hub>>,
    pub settings: Signal<Settings>,
    pub(crate) custom_theme: Option<Palette>,
    pub mods: Signal<Vec<InstalledMod>>,
    pub(super) catalogue_covers: super::covers::CatalogueCovers,
    pub(crate) description_images: Signal<BTreeMap<String, String>>,
    pub nexus_rows: Signal<Vec<NexusModRow>>,
    pub nexus_total: Signal<usize>,
    pub nexus_refreshing: Signal<bool>,
    pub nexus_error: Signal<String>,
    pub local_rows: Signal<Vec<LocalModRow>>,
    pub(super) thunderstore_packages: Signal<Vec<cuprum_core::thunderstore::Package>>,
    pub thunderstore_refreshing: Signal<bool>,
    pub thunderstore_error: Signal<Option<String>>,
    pub thunderstore_docs: ThunderstoreDocuments,
    pub(crate) cur_browser: super::cur::CurBrowser,
    pub cur_refreshing: Signal<bool>,
    pub cur_error: Signal<Option<String>>,
    pub remote_all: Signal<Vec<RemoteRow>>,
    pub remote_query: Signal<String>,
    pub announcement: Signal<Option<String>>,
    pub joint_cancel: Arc<std::sync::atomic::AtomicBool>,
    pub(crate) remote_busy: Signal<Option<RemoteWork>>,
    pub(super) launch_busy: Signal<bool>,
    pub local_import_busy: Signal<bool>,
    pub pending_install: Signal<Option<PendingInstall>>,
    pub store_gc: Signal<Option<Result<cuprum_core::hub::StoreGcPlan, String>>>,
    pub(crate) joint_rollback: Signal<Option<super::rollback::Rollback>>,
    pub enable_preview: Signal<Option<cuprum_core::transactions::TransactionPlan>>,
    pub joint_preview: Signal<Option<Result<cuprum_core::transactions::TransactionPlan, String>>>,
    pub dependency_prompt: Signal<Option<DependencyPrompt>>,
    pub update_busy: Signal<Option<String>>,
    pub toggle_busy: Signal<Option<String>>,
    pub bulk_busy: Signal<bool>,
    pub delete_prompt: Signal<Option<DeletePrompt>>,
    pub delete_busy: Signal<bool>,
    pub apply_running: Signal<bool>,
    pub apply_cancel: Signal<bool>,
    pub apply_status: Signal<String>,
    pub task_open: Signal<bool>,
    pub task_focus: Signal<Option<&'static str>>,
    pub(super) task_failures: Signal<BTreeMap<&'static str, TaskFailure>>,
    pub(super) reports: Signal<BTreeMap<super::reports::Operation, super::reports::Report>>,
    pub(crate) report_notice: Signal<Option<(String, super::reports::Operation)>>,
    pub(crate) report_details: Signal<Option<super::reports::Operation>>,
    pub downloads: Signal<Vec<DownloadTrack>>,
    pub batch_selection: Signal<BTreeSet<String>>,
    pub batch_progress: Signal<Option<BatchProgress>>,
    pub bepinex: Signal<Option<BepInExStatus>>,
    pub bepinex_flavor: Signal<Flavor>,
    pub bepinex_busy: Signal<bool>,
    pub bepinex_pending: Signal<Option<BepInExInstall>>,
    pub bepinex_confirm: Signal<bool>,
    pub bepinex_status_text: Signal<String>,
    pub metadata_synced: Signal<String>,
    pub nexus_key_saved: Signal<bool>,
    pub nexus_key_draft: Signal<String>,
    pub nexus_key_check: Signal<String>,
    pub github_token_saved: Signal<bool>,
    pub github_token_draft: Signal<String>,
    pub github_token_check: Signal<String>,
    pub store_draft: Signal<String>,
    pub store_error: Signal<String>,
    pub bridge: Signal<BridgeSnapshot>,
    pub bridge_install: Signal<Option<BridgeInstallStatus>>,
    pub bridge_install_busy: Signal<bool>,
    pub bridge_install_text: Signal<String>,
    pub mp: MultiplayerUi,
    pub profiles: ProfilesUi,
    pub(crate) languages: super::localization::LocalizationUi,
    pub app_data: String,
    pub setup: Setup,
    owner: Owner,
}

impl Ui {
    pub fn new() -> Self {
        let mut hub = Hub::open();
        let setup_due = hub.settings().setup_due();
        if !setup_due && hub.settings().game_path.trim().is_empty() {
            hub.detect_game_folder();
        }
        let settings = hub.settings().clone();
        let initial = i18n::initial_locale(&settings.language);
        let language = initial.as_str();
        i18n::set_language(&settings.language);
        let (custom_theme, theme_warning) = match hub
            .custom_theme()
            .map_err(|error| error.to_string())
            .and_then(|raw| raw.as_deref().map(Palette::custom).transpose())
        {
            Ok(palette) => (palette, None),
            Err(error) => (
                None,
                Some(t!("notice.theme_invalid", locale = language, error = error)),
            ),
        };
        apply_theme(Theme::selected(&settings.theme, custom_theme).palette(custom_theme));
        let zoom = settings.ui_scale;
        let mods = hub.scan_mods().unwrap_or_default();
        let local_rows = build_local_rows(&hub, &mods, &BTreeSet::new());
        let mut nexus_rows = build_nexus_rows(
            hub.metadata(),
            &mods,
            &hub.legacy_github_targets(),
            language,
        );
        for row in &mut nexus_rows {
            row.dependencies = hub.nexus_dependencies(&row.name);
        }
        let nexus_total = nexus_rows.len();
        let thunderstore_packages = hub.thunderstore_catalogue().cached().unwrap_or_default();
        let mut remote_all = remote_nexus_rows(&nexus_rows, &mods);
        append_thunderstore(
            &mut remote_all,
            &thunderstore_packages,
            &hub.thunderstore_installed(),
            &hub,
            &mods,
        );
        let metadata_synced = hub
            .metadata_last_synced_label()
            .unwrap_or_else(|| t!("common.never", locale = language));
        let nexus_key_saved = hub.nexus_has_key();
        let nexus_key_check = if nexus_key_saved {
            t!("notice.saved_not_checked", locale = language)
        } else {
            t!("notice.no_key_saved", locale = language)
        };
        let github_token_saved = hub.github_token_saved();
        let github_token_check = if github_token_saved {
            t!("notice.saved_not_checked", locale = language)
        } else {
            t!("notice.no_token_saved", locale = language)
        };
        let announcement = hub
            .hub_config_cached()
            .config
            .current_announcement
            .map(|item| item.message);
        let app_data = hub.app_data().display().to_string();
        let store_draft = signal(settings.store_path.clone());
        let store_error = signal(String::new());
        let bepinex = hub.bepinex_status().ok();
        let bridge_install = hub.bridge_install_status().ok();
        let owner = Owner::current();
        let setup = Setup::new(&settings, setup_due);
        let notice = if let Some(warning) = theme_warning {
            warning
        } else if settings.game_path.trim().is_empty() {
            t!("notice.no_game_folder", locale = language)
        } else {
            t!("notice.mods_found", locale = language, count = mods.len())
        };
        Self {
            page: signal(nav::HOME),
            custom_theme,
            zoom: signal(zoom),
            dev: signal(false),
            taps: signal(0u32),
            last_tap: signal(None),
            notice: signal(notice),
            bridge: signal(BridgeSnapshot::default()),
            bridge_install: signal(bridge_install),
            bridge_install_busy: signal(false),
            bridge_install_text: signal(String::new()),
            mp: MultiplayerUi::new(&hub),
            profiles: ProfilesUi::new(),
            languages: super::localization::LocalizationUi::new(),
            catalogue_covers: super::covers::CatalogueCovers::new(hub.catalogue_covers()),
            hub: Arc::new(Mutex::new(hub)),
            settings: signal(settings),
            mods: signal(mods),
            description_images: signal(BTreeMap::new()),
            nexus_rows: signal(nexus_rows),
            nexus_total: signal(nexus_total),
            nexus_refreshing: signal(false),
            nexus_error: signal(String::new()),
            local_rows: signal(local_rows),
            nav_collapsed: signal(false),
            local_monitor: signal(true),
            local_detail: signal(None),
            open_multiplayer_settings: signal(false),
            nav_closed_group: signal(""),
            thunderstore_packages: signal(thunderstore_packages),
            thunderstore_refreshing: signal(false),
            thunderstore_error: signal(None),
            thunderstore_docs: ThunderstoreDocuments::new(),
            remote_all: signal(remote_all),
            cur_browser: super::cur::CurBrowser::new(),
            cur_refreshing: signal(false),
            cur_error: signal(None),
            remote_query: signal(String::new()),
            announcement: signal(announcement),
            joint_cancel: Arc::new(std::sync::atomic::AtomicBool::new(false)),
            remote_busy: signal(None),
            launch_busy: signal(false),
            local_import_busy: signal(false),
            pending_install: signal(None::<PendingInstall>),
            store_gc: signal(None),
            joint_rollback: signal(None),
            enable_preview: signal(None),
            joint_preview: signal(None),
            dependency_prompt: signal(None::<DependencyPrompt>),
            update_busy: signal(None::<String>),
            toggle_busy: signal(None::<String>),
            bulk_busy: signal(false),
            delete_prompt: signal(None::<DeletePrompt>),
            delete_busy: signal(false),
            apply_running: signal(false),
            apply_cancel: signal(false),
            apply_status: signal(String::new()),
            task_open: signal(false),
            task_focus: signal(None),
            task_failures: signal(BTreeMap::new()),
            reports: signal(BTreeMap::new()),
            report_notice: signal(None),
            report_details: signal(None),
            downloads: signal(Vec::new()),
            batch_selection: signal(BTreeSet::new()),
            batch_progress: signal(None::<BatchProgress>),
            bepinex: signal(bepinex),
            bepinex_flavor: signal(Flavor::Lts),
            bepinex_busy: signal(false),
            bepinex_pending: signal_with(None::<BepInExInstall>, SignalEquals::Never),
            bepinex_confirm: signal(false),
            bepinex_status_text: signal(String::new()),
            metadata_synced: signal(metadata_synced),
            nexus_key_saved: signal(nexus_key_saved),
            nexus_key_draft: signal(String::new()),
            nexus_key_check: signal(nexus_key_check),
            github_token_saved: signal(github_token_saved),
            github_token_draft: signal(String::new()),
            github_token_check: signal(github_token_check),
            store_draft,
            store_error,
            app_data,
            setup,
            owner,
        }
    }

    // A handler's task belongs to the view that handled it; swapping that
    // view out (a button replaced by its disabled twin) cancels the task and
    // leaves its busy signal set. Workers live with the app instead.

    pub(crate) fn spawn_worker(&self, future: impl Future<Output = ()> + 'static) {
        self.owner.run(|| spawn(future));
    }

    pub(crate) fn hub(&self) -> MutexGuard<'_, Hub> {
        self.hub
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    pub fn start_background_tasks(&self) {
        self.warm_catalogue_covers();
        let needs_refresh = {
            let hub = self.hub();
            hub.metadata_needs_refresh()
        };
        if needs_refresh {
            self.refresh_metadata(false);
        }
        self.refresh_thunderstore();
        self.profiles_refresh();
        self.watch_downloads();
        self.watch_bridge();
        self.watch_mp_control();
        self.refresh_bridge_install();
    }

    pub fn open_link(&self, url: &str) {
        let result = {
            let hub = self.hub();
            hub.open_external_link(url)
        };
        match result {
            Ok(()) => self.notice.set(t!("notice.link_opened")),
            Err(error) => self.notice.set(t!("notice.link_failed", error = error)),
        }
    }

    pub fn refresh_mods(&self) {
        let (result, metadata) = {
            let hub = self.hub();
            (hub.scan_mods(), hub.metadata().to_vec())
        };
        match result {
            Ok(mods) => {
                let count = mods.len();
                self.apply_scanned_mods(mods, &metadata);
                self.notice.set(t!("notice.scanned", count = count));
            }
            Err(error) => self.notice.set(t!("notice.scan_failed", error = error)),
        }
    }

    pub(super) fn apply_scanned_mods(&self, mods: Vec<InstalledMod>, metadata: &[MetadataMod]) {
        self.mods.set(mods);
        self.rebuild_nexus(metadata);
        self.rebuild_local_rows();
        self.refresh_bridge_install();
    }

    pub(super) fn rebuild_nexus(&self, metadata: &[MetadataMod]) {
        let mods = self.mods.get();
        let (rows, remote) = {
            let hub = self.hub();
            let mut rows = build_nexus_rows(
                metadata,
                &mods,
                &hub.legacy_github_targets(),
                i18n::current_locale().as_str(),
            );
            for row in &mut rows {
                row.dependencies = hub.nexus_dependencies(&row.name);
            }
            let mut remote = remote_nexus_rows(&rows, &mods);
            append_thunderstore(
                &mut remote,
                &self.thunderstore_packages.get(),
                &hub.thunderstore_installed(),
                &hub,
                &mods,
            );
            (rows, remote)
        };
        let total = rows.len();
        self.nexus_rows.set(rows);
        self.nexus_total.set(total);
        self.remote_all.set(remote);
    }

    pub(crate) fn save_setup_game(&self, draft: &str) -> Result<(), String> {
        if draft.trim().is_empty() {
            return Ok(());
        }
        let saved = {
            let mut hub = self.hub();
            hub.set_game_folder(Path::new(draft.trim()))
                .map(|_| hub.settings().clone())
                .map_err(|error| error.to_string())
        };
        match saved {
            Ok(settings) => {
                self.clear_task_failure("task.issue_settings");
                self.settings.set(settings);
                self.profiles_refresh();
                self.refresh_mods();
                self.refresh_bepinex();
                self.refresh_bridge_install();
                Ok(())
            }
            Err(error) => {
                self.task_failed_with("task.issue_settings", "task.reason_io");
                Err(error)
            }
        }
    }

    pub(crate) fn detect_setup_game(&self) -> Option<String> {
        self.hub().detect_game_folder()?;
        let settings = self.hub().settings().clone();
        let path = settings.game_path.clone();
        self.settings.set(settings);
        self.refresh_mods();
        self.refresh_bepinex();
        self.refresh_bridge_install();
        Some(path)
    }

    pub(crate) fn save_setup_download(&self, draft: &str) -> Result<(), String> {
        let trimmed = draft.trim();
        if !trimmed.is_empty() {
            let path = Path::new(trimmed);
            if !path.is_absolute() || !path.is_dir() {
                return Err(t!("wizard.downloads.invalid"));
            }
        }
        let saved = {
            let mut hub = self.hub();
            let mut settings = hub.settings().clone();
            settings.download_path = trimmed.to_owned();
            hub.save_settings(&settings)
                .map(|()| hub.settings().clone())
                .map_err(|error| error.to_string())
        };
        match saved {
            Ok(settings) => {
                self.clear_task_failure("task.issue_settings");
                self.settings.set(settings);
                Ok(())
            }
            Err(error) => {
                self.task_failed_with("task.issue_settings", "task.reason_io");
                Err(error)
            }
        }
    }

    pub(crate) fn store_folder_path(&self) -> String {
        self.settings
            .get()
            .store_dir(Path::new(&self.app_data))
            .display()
            .to_string()
    }

    pub(crate) fn save_store(&self, draft: &str) -> Result<(), String> {
        let trimmed = draft.trim();
        if !trimmed.is_empty() {
            let path = Path::new(trimmed);
            if !path.is_absolute() {
                return Err(t!("settings.store_invalid"));
            }
            prepare_store_dir(path)?;
        }
        let saved = {
            let mut hub = self.hub();
            let mut settings = hub.settings().clone();
            settings.store_path = trimmed.to_owned();
            hub.save_settings(&settings)
                .map(|()| hub.settings().clone())
                .map_err(|error| t!("settings.store_save_failed", error = error.to_string()))
        };
        match saved {
            Ok(settings) => {
                self.clear_task_failure("task.issue_settings");
                self.settings.set(settings);
                self.store_draft.set(trimmed.to_owned());
                Ok(())
            }
            Err(error) => {
                self.task_failed_with("task.issue_settings", "task.reason_io");
                Err(error)
            }
        }
    }

    pub(crate) fn save_home_order(&self, order: Vec<String>) {
        let saved = {
            let mut hub = self.hub();
            let mut settings = hub.settings().clone();
            settings.home_order = order;
            hub.save_settings(&settings)
                .map(|()| hub.settings().clone())
        };
        match saved {
            Ok(settings) => {
                self.clear_task_failure("task.issue_settings");
                self.settings.set(settings);
            }
            Err(error) => {
                self.task_failed_with("task.issue_settings", "task.reason_io");
                self.notice
                    .set(t!("notice.save_settings_failed", error = error.to_string()));
            }
        }
    }

    pub(crate) fn mark_setup_completed(&self) -> Result<(), String> {
        let saved = {
            let mut hub = self.hub();
            let mut settings = hub.settings().clone();
            settings.setup_completed = true;
            hub.save_settings(&settings)
                .map(|()| hub.settings().clone())
                .map_err(|error| error.to_string())
        };
        match saved {
            Ok(settings) => {
                self.clear_task_failure("task.issue_settings");
                self.settings.set(settings);
                Ok(())
            }
            Err(error) => {
                self.task_failed_with("task.issue_settings", "task.reason_io");
                Err(error)
            }
        }
    }

    pub fn set_language(&self, code: &str) {
        let code = if i18n::is_known_language(code) {
            code
        } else {
            i18n::FOLLOW_SYSTEM
        };
        i18n::set_language(code);
        let saved = {
            let mut hub = self.hub();
            let mut settings = hub.settings().clone();
            settings.language = code.to_owned();
            hub.save_settings(&settings)
                .map(|()| hub.settings().clone())
                .map_err(|error| error.to_string())
        };
        match saved {
            Ok(settings) => {
                self.clear_task_failure("task.issue_settings");
                self.settings.set(settings);
                self.rebuild_local_rows();
                // Resolve cached labels after NSH has applied the language,
                // including when the user switches back to the system language.
                let ui = self.clone();
                self.owner.run(|| {
                    after_answer(move || {
                        ui.reset_credential_checks();
                        ui.rebuild_remote();
                        let language = ui.settings.with(|s| i18n::language_label(&s.language));
                        ui.notice
                            .set(t!("notice.language_set", language = language));
                    })
                });
            }
            Err(error) => {
                self.task_failed_with("task.issue_settings", "task.reason_io");
                let notice = self.notice;
                self.owner.run(|| {
                    after_answer(move || {
                        notice.set(t!("notice.save_language_failed", error = error));
                    })
                });
            }
        }
    }

    fn reset_credential_checks(&self) {
        let key_saved = self.nexus_key_saved.get();
        self.nexus_key_check.set(if key_saved {
            t!("notice.saved_not_checked")
        } else {
            t!("notice.no_key_saved")
        });
        let token_saved = self.github_token_saved.get();
        self.github_token_check.set(if token_saved {
            t!("notice.saved_not_checked")
        } else {
            t!("notice.no_token_saved")
        });
    }

    pub(crate) fn set_theme(&self, theme: Theme) {
        let saved = {
            let mut hub = self.hub();
            let mut settings = hub.settings().clone();
            if settings.theme == theme.id() {
                return;
            }
            settings.theme = theme.id().to_owned();
            hub.save_settings(&settings).map(|()| settings)
        };
        match saved {
            Ok(settings) => {
                self.clear_task_failure("task.issue_settings");
                apply_theme(theme.palette(self.custom_theme));
                self.settings.set(settings);
            }
            Err(error) => {
                self.task_failed_with("task.issue_settings", "task.reason_io");
                self.notice
                    .set(t!("notice.save_settings_failed", error = error.to_string()));
            }
        }
    }

    pub fn set_ui_scale(&self, level: u8) {
        let result = {
            let mut hub = self.hub();
            let mut settings = hub.settings().clone();
            if settings.ui_scale == level {
                Ok(settings)
            } else {
                settings.ui_scale = level;
                match hub.save_settings(&settings) {
                    Ok(()) => Ok(hub.settings().clone()),
                    Err(error) => Err(error.to_string()),
                }
            }
        };
        match result {
            Ok(settings) => {
                self.clear_task_failure("task.issue_settings");
                self.zoom.set(settings.ui_scale);
                self.settings.set(settings);
                self.notice.set(t!("notice.ui_scale_set", level = level));
            }
            Err(error) => {
                self.task_failed_with("task.issue_settings", "task.reason_io");
                self.notice
                    .set(t!("notice.save_settings_failed", error = error));
            }
        }
    }
}

fn prepare_store_dir(path: &Path) -> Result<(), String> {
    fs::create_dir_all(path).map_err(|error| store_dir_error(path, error))?;
    let probe = path.join(STORE_PROBE_FILE);
    let written = fs::write(&probe, b"cuprum").map_err(|error| store_dir_error(path, error));
    let _ = fs::remove_file(&probe);
    written
}

fn store_dir_error(path: &Path, error: io::Error) -> String {
    t!(
        "settings.store_unusable",
        path = path.display().to_string(),
        error = error.to_string()
    )
}

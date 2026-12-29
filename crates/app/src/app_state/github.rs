//! GitHub OAuth Device Flow, download proxy fallback, and Secret Gist profile backup state.

use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
use std::time::{Duration, Instant};

use cuprum_core::github_gist::{DeviceFlowStart, DevicePoll, GistBackupEntry};
use cuprum_core::hub::{GistBackupOutcome, GithubStatus, Hub};
use nsh_core::prelude::*;

use super::state::Ui;

#[derive(Clone)]
pub struct GithubUi {
    pub signed_in: Signal<bool>,
    pub login: Signal<Option<String>>,
    pub gist_id: Signal<Option<String>>,
    pub gist_url: Signal<Option<String>>,
    pub client_id_configured: Signal<bool>,
    pub device_flow: Signal<Option<DeviceFlowStart>>,
    pub auth_busy: Signal<bool>,
    pub auth_error: Signal<String>,
    pub gist_busy: Signal<bool>,
    pub gist_error: Signal<String>,
    pub backups: Signal<Vec<GistBackupEntry>>,
    pub backups_loaded: Signal<bool>,
    pub backup_blockers: Signal<Vec<String>>,
    pub delete_confirm: Signal<Option<String>>,
    login_cancel: Signal<Option<Arc<AtomicBool>>>,
}

impl GithubUi {
    pub(super) fn new(hub: &Hub) -> Self {
        let status = hub.github_status();
        Self {
            signed_in: signal(status.signed_in),
            login: signal(status.login),
            gist_id: signal(status.gist_id),
            gist_url: signal(None),
            client_id_configured: signal(status.client_id_configured),
            device_flow: signal(None),
            auth_busy: signal(false),
            auth_error: signal(String::new()),
            gist_busy: signal(false),
            gist_error: signal(String::new()),
            backups: signal(Vec::new()),
            backups_loaded: signal(false),
            backup_blockers: signal(Vec::new()),
            delete_confirm: signal(None),
            login_cancel: signal_with(None, SignalEquals::Never),
        }
    }

    fn apply_status(&self, status: GithubStatus) {
        self.signed_in.set(status.signed_in);
        self.login.set(status.login);
        self.gist_id.set(status.gist_id);
        self.client_id_configured.set(status.client_id_configured);
    }
}

impl Ui {
    pub(crate) fn toggle_github_proxy_fallback(&self) {
        let result = {
            let mut hub = self.hub();
            let mut settings = hub.settings().clone();
            settings.github_proxy_fallback = !settings.github_proxy_fallback;
            hub.save_settings(&settings).map(|()| settings)
        };
        match result {
            Ok(settings) => self.settings.set(settings),
            Err(error) => self
                .notice
                .set(t!("notice.save_settings_failed", error = error)),
        }
    }

    pub fn github_start_login(&self) {
        if self.github.auth_busy.get() || self.github.device_flow.with(Option::is_some) {
            return;
        }
        self.github.auth_busy.set(true);
        self.github.auth_error.set(String::new());
        let ctx = self.hub_snapshot();
        let ui = self.clone();
        self.spawn_worker(async move {
            let started = blocking(move || ctx.github_start_device_flow()).await;
            match started {
                Ok(Ok(flow)) => {
                    let cancel = Arc::new(AtomicBool::new(false));
                    ui.github.login_cancel.set(Some(Arc::clone(&cancel)));
                    ui.github.device_flow.set(Some(flow.clone()));
                    ui.github.auth_busy.set(false);
                    ui.poll_github_device_flow(flow, cancel);
                }
                Ok(Err(error)) => {
                    ui.github.auth_busy.set(false);
                    ui.github.auth_error.set(error.to_string());
                }
                Err(error) => {
                    ui.github.auth_busy.set(false);
                    ui.github.auth_error.set(error.to_string());
                }
            }
        });
    }

    fn poll_github_device_flow(&self, flow: DeviceFlowStart, cancel: Arc<AtomicBool>) {
        let ui = self.clone();
        self.spawn_worker(async move {
            let deadline = Instant::now() + Duration::from_secs(flow.expires_in);
            let mut interval = flow.interval.max(5);
            loop {
                timer(Duration::from_secs(interval)).await;
                if cancel.load(Ordering::Relaxed) {
                    return;
                }
                if Instant::now() >= deadline {
                    ui.finish_device_flow();
                    ui.github.auth_error.set(t!("github.auth_expired"));
                    return;
                }
                let ctx = ui.hub_snapshot();
                let code = flow.device_code.clone();
                let poll = blocking(move || ctx.github_poll_device_flow(&code)).await;
                if cancel.load(Ordering::Relaxed) {
                    return;
                }
                match poll {
                    Ok(Ok(DevicePoll::Pending)) => {}
                    Ok(Ok(DevicePoll::SlowDown(next))) => {
                        interval = next.max(interval + 5).min(60);
                    }
                    Ok(Ok(DevicePoll::Authorized(token))) => {
                        let ctx = ui.hub_snapshot();
                        let completed = blocking(move || ctx.github_complete_login(&token)).await;
                        ui.finish_device_flow();
                        match completed {
                            Ok(Ok(status)) => {
                                let login = status.login.clone().unwrap_or_default();
                                ui.github.apply_status(status);
                                ui.github.auth_error.set(String::new());
                                ui.notice.set(t!("github.signed_in_notice", login = login));
                                ui.gist_refresh_backups();
                            }
                            Ok(Err(error)) => ui.github.auth_error.set(error.to_string()),
                            Err(error) => ui.github.auth_error.set(error.to_string()),
                        }
                        return;
                    }
                    Ok(Ok(DevicePoll::AccessDenied)) => {
                        ui.finish_device_flow();
                        ui.github.auth_error.set(t!("github.auth_denied"));
                        return;
                    }
                    Ok(Ok(DevicePoll::Expired)) => {
                        ui.finish_device_flow();
                        ui.github.auth_error.set(t!("github.auth_expired"));
                        return;
                    }
                    Ok(Err(error)) => {
                        ui.finish_device_flow();
                        ui.github.auth_error.set(error.to_string());
                        return;
                    }
                    Err(error) => {
                        ui.finish_device_flow();
                        ui.github.auth_error.set(error.to_string());
                        return;
                    }
                }
            }
        });
    }

    fn finish_device_flow(&self) {
        if let Some(flag) = self.github.login_cancel.get() {
            flag.store(true, Ordering::Relaxed);
        }
        self.github.login_cancel.set(None);
        self.github.device_flow.set(None);
        self.github.auth_busy.set(false);
    }

    pub fn github_cancel_login(&self) {
        self.finish_device_flow();
        self.github.auth_error.set(String::new());
    }

    pub fn github_copy_and_open_device(&self) {
        let Some(flow) = self.github.device_flow.get() else {
            return;
        };
        let ui = self.clone();
        self.spawn_worker(async move {
            let _ = set_clipboard_text(flow.user_code.clone()).await;
            ui.open_link(&flow.verification_uri);
            ui.notice
                .set(t!("github.code_copied", code = flow.user_code));
        });
    }

    pub fn github_logout(&self) {
        self.finish_device_flow();
        let result = {
            let hub = self.hub();
            hub.github_logout()
        };
        match result {
            Ok(()) => {
                self.github.signed_in.set(false);
                self.github.login.set(None);
                self.github.gist_id.set(None);
                self.github.gist_url.set(None);
                self.github.backups.set(Vec::new());
                self.github.backups_loaded.set(false);
                self.github.backup_blockers.set(Vec::new());
                self.github.delete_confirm.set(None);
                self.github.auth_error.set(String::new());
                self.github.gist_error.set(String::new());
                self.notice.set(t!("github.signed_out"));
            }
            Err(error) => self.github.auth_error.set(error.to_string()),
        }
    }

    pub fn gist_refresh_backups(&self) {
        if !self.github.signed_in.get() || self.github.gist_busy.get() {
            return;
        }
        self.github.gist_busy.set(true);
        self.github.gist_error.set(String::new());
        let ctx = self.hub_snapshot();
        let ui = self.clone();
        self.spawn_worker(async move {
            let result = blocking(move || ctx.gist_list_backups()).await;
            ui.github.gist_busy.set(false);
            match result {
                Ok(Ok(Some(snapshot))) => {
                    ui.github.gist_id.set(Some(snapshot.gist_id));
                    ui.github.gist_url.set(snapshot.html_url);
                    ui.github.backups.set(snapshot.backups);
                    ui.github.backups_loaded.set(true);
                }
                Ok(Ok(None)) => {
                    ui.github.backups.set(Vec::new());
                    ui.github.backups_loaded.set(true);
                }
                Ok(Err(error)) => ui.github.gist_error.set(error.to_string()),
                Err(error) => ui.github.gist_error.set(error.to_string()),
            }
        });
    }

    pub fn gist_backup_profile(&self, profile_name: String) {
        if !self.github.signed_in.get() {
            self.open_cur_sources_settings();
            return;
        }
        if self.github.gist_busy.get() || self.mod_files_busy() || self.profiles.is_busy() {
            self.notice.set(t!("notice.busy"));
            return;
        }
        self.github.gist_busy.set(true);
        self.github.gist_error.set(String::new());
        self.github.backup_blockers.set(Vec::new());
        let ctx = self.hub_snapshot();
        let ui = self.clone();
        let label = profile_name.clone();
        self.spawn_worker(async move {
            let result = blocking(move || ctx.gist_backup_profile(&profile_name)).await;
            ui.github.gist_busy.set(false);
            match result {
                Ok(Ok(GistBackupOutcome::Uploaded(snapshot))) => {
                    ui.github.gist_id.set(Some(snapshot.gist_id));
                    ui.github.gist_url.set(snapshot.html_url);
                    ui.github.backups.set(snapshot.backups);
                    ui.github.backups_loaded.set(true);
                    ui.notice.set(t!("gist.backed_up", name = label));
                }
                Ok(Ok(GistBackupOutcome::Blocked(blockers))) => {
                    ui.github.backup_blockers.set(blockers);
                    ui.github.gist_error.set(t!("gist.backup_blocked"));
                }
                Ok(Err(error)) => ui.github.gist_error.set(error.to_string()),
                Err(error) => ui.github.gist_error.set(error.to_string()),
            }
        });
    }

    pub fn gist_restore_backup(&self, entry: GistBackupEntry) {
        if !self.github.signed_in.get()
            || self.github.gist_busy.get()
            || self.mod_files_busy()
            || self.profiles.is_busy()
        {
            return;
        }
        self.github.gist_busy.set(true);
        self.github.gist_error.set(String::new());
        let ctx = self.hub_snapshot();
        let ui = self.clone();
        let name = entry.name.clone();
        self.spawn_worker(async move {
            let result = blocking(move || ctx.gist_prepare_restore(&entry)).await;
            ui.github.gist_busy.set(false);
            match result {
                Ok(Ok(path)) => ui.open_cupkg_import_file(path, name),
                Ok(Err(error)) => ui.github.gist_error.set(error.to_string()),
                Err(error) => ui.github.gist_error.set(error.to_string()),
            }
        });
    }

    pub fn gist_delete_backup(&self, file: String) {
        if !self.github.signed_in.get() || self.github.gist_busy.get() {
            return;
        }
        self.github.delete_confirm.set(None);
        self.github.gist_busy.set(true);
        self.github.gist_error.set(String::new());
        let ctx = self.hub_snapshot();
        let ui = self.clone();
        self.spawn_worker(async move {
            let result = blocking(move || ctx.gist_delete_backup(&file)).await;
            ui.github.gist_busy.set(false);
            match result {
                Ok(Ok(snapshot)) => {
                    ui.github.gist_id.set(Some(snapshot.gist_id));
                    ui.github.gist_url.set(snapshot.html_url);
                    ui.github.backups.set(snapshot.backups);
                    ui.github.backups_loaded.set(true);
                    ui.notice.set(t!("gist.deleted"));
                }
                Ok(Err(error)) => ui.github.gist_error.set(error.to_string()),
                Err(error) => ui.github.gist_error.set(error.to_string()),
            }
        });
    }
}

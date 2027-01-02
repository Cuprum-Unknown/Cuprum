//! Developer mode setting and per-profile developer mods worker actions.

use std::path::PathBuf;

use nsh_core::file_dialog::FileFilter;
use nsh_core::prelude::*;

use super::state::Ui;

impl Ui {
    pub(crate) fn set_developer_mode(&self, enabled: bool) {
        if self
            .save_setting_with(|settings| {
                if settings.developer_mode == enabled {
                    return false;
                }
                settings.developer_mode = enabled;
                true
            })
            .is_some()
        {
            self.developer_mode.set(enabled);
            if enabled {
                self.refresh_dev_mods();
            } else if self.page.get_untracked() == crate::shell::nav::LOGS {
                self.page.set(crate::shell::nav::HOME);
            }
        }
    }

    pub fn can_manage_dev_mods(&self) -> bool {
        !self.settings.get().game_path.trim().is_empty()
            && !self.dev_mods_busy.get()
            && !self.mod_files_busy()
            && !self.profiles.is_busy()
    }

    pub fn refresh_dev_mods(&self) {
        let ctx = self.hub_snapshot();
        let target = self.dev_mods;
        self.spawn_worker(async move {
            if let Ok(Ok(items)) = blocking(move || ctx.list_dev_mods()).await {
                target.set(items);
            }
        });
    }

    pub fn pick_and_import_dev_mod(&self) {
        if !self.can_manage_dev_mods() {
            return;
        }
        self.dev_mods_busy.set(true);
        let picked = file_dialog()
            .filter(FileFilter::new(
                t!("local.import_filter"),
                ["dll", "zip", "7z", "rar"],
            ))
            .title(t!("dev_mods.import_title"))
            .open_file();
        let ui = self.clone();
        self.spawn_worker(async move {
            match picked.await {
                Ok(Some(path)) => {
                    ui.dev_mods_busy.set(false);
                    ui.import_dev_mod(path);
                }
                Ok(None) => ui.dev_mods_busy.set(false),
                Err(error) => {
                    ui.dev_mods_busy.set(false);
                    ui.notice
                        .set(t!("common.file_picker_failed", error = error));
                }
            }
        });
    }

    pub fn import_dev_mod(&self, path: PathBuf) {
        if !self.can_manage_dev_mods() {
            return;
        }
        self.dev_mods_busy.set(true);
        self.notice.set(t!("dev_mods.importing"));
        let hub = self.hub.clone();
        let ui = self.clone();
        self.spawn_worker(async move {
            let result = blocking(move || {
                let mut hub = hub.lock().unwrap_or_else(|e| e.into_inner());
                let item = hub.import_dev_mod(&path)?;
                let list = hub.list_dev_mods().unwrap_or_default();
                Ok::<_, cuprum_core::hub::HubError>((item, list))
            })
            .await;
            ui.dev_mods_busy.set(false);
            match result {
                Ok(Ok((item, list))) => {
                    ui.dev_mods.set(list);
                    ui.refresh_mods_quiet();
                    ui.notice.set(t!("dev_mods.imported", name = item.name));
                }
                Ok(Err(error)) => ui
                    .notice
                    .set(t!("dev_mods.import_failed", error = error.to_string())),
                Err(error) => ui
                    .notice
                    .set(t!("dev_mods.import_failed", error = error.to_string())),
            }
        });
    }

    pub fn toggle_dev_mod(&self, name: String, enabled: bool) {
        if !self.can_manage_dev_mods() {
            return;
        }
        self.dev_mods_busy.set(true);
        let hub = self.hub.clone();
        let ui = self.clone();
        let label = name.clone();
        self.spawn_worker(async move {
            let result = blocking(move || {
                let mut hub = hub.lock().unwrap_or_else(|e| e.into_inner());
                hub.toggle_dev_mod(&name, enabled)?;
                let list = hub.list_dev_mods().unwrap_or_default();
                Ok::<_, cuprum_core::hub::HubError>(list)
            })
            .await;
            ui.dev_mods_busy.set(false);
            match result {
                Ok(Ok(list)) => {
                    ui.dev_mods.set(list);
                    ui.refresh_mods_quiet();
                    ui.notice.set(if enabled {
                        t!("dev_mods.enabled_notice", name = label)
                    } else {
                        t!("dev_mods.disabled_notice", name = label)
                    });
                }
                Ok(Err(error)) => ui
                    .notice
                    .set(t!("dev_mods.toggle_failed", error = error.to_string())),
                Err(error) => ui
                    .notice
                    .set(t!("dev_mods.toggle_failed", error = error.to_string())),
            }
        });
    }

    pub fn remove_dev_mod(&self, name: String) {
        if !self.can_manage_dev_mods() {
            return;
        }
        self.dev_mods_busy.set(true);
        let hub = self.hub.clone();
        let ui = self.clone();
        let label = name.clone();
        self.spawn_worker(async move {
            let result = blocking(move || {
                let mut hub = hub.lock().unwrap_or_else(|e| e.into_inner());
                hub.remove_dev_mod(&name)?;
                let list = hub.list_dev_mods().unwrap_or_default();
                Ok::<_, cuprum_core::hub::HubError>(list)
            })
            .await;
            ui.dev_mods_busy.set(false);
            match result {
                Ok(Ok(list)) => {
                    ui.dev_mods.set(list);
                    ui.refresh_mods_quiet();
                    ui.notice.set(t!("dev_mods.removed", name = label));
                }
                Ok(Err(error)) => ui
                    .notice
                    .set(t!("dev_mods.remove_failed", error = error.to_string())),
                Err(error) => ui
                    .notice
                    .set(t!("dev_mods.remove_failed", error = error.to_string())),
            }
        });
    }

    pub fn sync_dev_mods(&self) {
        if !self.can_manage_dev_mods() {
            return;
        }
        self.dev_mods_busy.set(true);
        let hub = self.hub.clone();
        let ui = self.clone();
        self.spawn_worker(async move {
            let result = blocking(move || {
                let mut hub = hub.lock().unwrap_or_else(|e| e.into_inner());
                hub.sync_dev_mods()?;
                let list = hub.list_dev_mods().unwrap_or_default();
                Ok::<_, cuprum_core::hub::HubError>(list)
            })
            .await;
            ui.dev_mods_busy.set(false);
            match result {
                Ok(Ok(list)) => {
                    ui.dev_mods.set(list);
                    ui.refresh_mods_quiet();
                    ui.notice.set(t!("dev_mods.synced_notice"));
                }
                Ok(Err(error)) => ui
                    .notice
                    .set(t!("dev_mods.sync_failed", error = error.to_string())),
                Err(error) => ui
                    .notice
                    .set(t!("dev_mods.sync_failed", error = error.to_string())),
            }
        });
    }

    pub fn open_dev_mods_dir(&self) {
        let hub = self.hub.clone();
        let notice = self.notice;
        self.spawn_worker(async move {
            let dir = blocking(move || {
                let hub = hub.lock().unwrap_or_else(|e| e.into_inner());
                hub.dev_mods_dir().map_err(|error| error.to_string())
            })
            .await;
            match dir {
                Ok(Ok(path)) => {
                    if let Err(error) = open_path(path).await {
                        notice.set(t!("dev_mods.open_dir_failed", error = error.to_string()));
                    }
                }
                Ok(Err(error)) => notice.set(t!("dev_mods.open_dir_failed", error = error)),
                Err(error) => notice.set(t!("dev_mods.open_dir_failed", error = error.to_string())),
            }
        });
    }
}

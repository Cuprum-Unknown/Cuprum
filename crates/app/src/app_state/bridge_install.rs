//! Bridge installation opens the ordinary CUR transaction preview.

use std::sync::Arc;

use cuprum_core::cur::BRIDGE_ID;
use cuprum_core::hub::Hub;
use cuprum_core::version::HubVersion;
use nsh_core::prelude::*;

use super::state::Ui;

impl Ui {
    pub fn refresh_bridge_install(&self) {
        let hub = Arc::clone(&self.hub);
        let ui = self.clone();
        self.spawn_worker(async move {
            let result = blocking(move || {
                let hub = hub.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
                hub.bridge_install_status()
            })
            .await;
            match result {
                Ok(Ok(status)) => ui.bridge_install.set(Some(status)),
                Ok(Err(_)) | Err(_) => ui.bridge_install.set(None),
            }
        });
    }

    pub fn start_bridge_install(&self) {
        if self.bridge_install_busy.get() || self.mod_files_busy() || self.profiles.is_busy() {
            return;
        }
        if self.settings.get().game_path.trim().is_empty() {
            self.bridge_install_text
                .set(t!("local.bridge_no_game_folder"));
            return;
        }
        self.bridge_install_busy.set(true);
        self.bridge_install_text.set(String::new());
        let ui = self.clone();
        self.spawn_worker(async move {
            let index = blocking(Hub::fetch_cur_index).await;
            ui.bridge_install_busy.set(false);
            let index = match index {
                Ok(Ok(index)) => Arc::new(index),
                Ok(Err(error)) => {
                    ui.bridge_install_text.set(error.to_string());
                    return;
                }
                Err(error) => {
                    ui.bridge_install_text.set(error.to_string());
                    return;
                }
            };
            let version = index
                .available()
                .filter(|release| release.package.id == BRIDGE_ID)
                .max_by_key(|release| HubVersion::parse(&release.package.version))
                .map(|release| release.package.version.clone());
            ui.cur_index.set(Some(index.clone()));
            if let Some(version) = version {
                ui.preview_cur(index, BRIDGE_ID.into(), version);
            } else {
                ui.bridge_install_text
                    .set(t!("local.bridge_cur_unavailable"));
            }
        });
    }

    pub fn bridge_install_label(&self) -> String {
        match self.bridge_install.get() {
            Some(status) if status.installed => match status.version {
                Some(version) => t!("local.bridge_status_installed", version = version),
                None => t!("local.bridge_status_installed_unknown"),
            },
            _ => t!("local.bridge_status_not_installed"),
        }
    }
}

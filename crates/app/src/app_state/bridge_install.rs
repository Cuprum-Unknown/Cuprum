//! Bridge installation opens the ordinary CUR transaction preview.

use std::sync::Arc;

use cuprum_core::cur::BRIDGE_ID;
use cuprum_core::hub::HubError;
use cuprum_core::version::HubVersion;
use nsh_core::prelude::*;

use super::{cur::cur_registry, state::Ui};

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
            let hub = ui.hub.clone();
            let result = blocking(move || {
                let registry = cur_registry(&hub);
                let catalog = registry.fetch_catalog()?;
                let version = if catalog
                    .packages()
                    .iter()
                    .any(|package| package.id == BRIDGE_ID)
                {
                    registry
                        .fetch_package(&catalog, BRIDGE_ID)?
                        .available()
                        .max_by_key(|release| HubVersion::parse(&release.package.version))
                        .map(|release| release.package.version.clone())
                } else {
                    None
                };
                Ok::<_, HubError>((catalog, version))
            })
            .await;
            ui.bridge_install_busy.set(false);
            match result {
                Ok(Ok((catalog, Some(version)))) => {
                    ui.preview_cur_bridge(Arc::new(catalog), version)
                }
                Ok(Ok((_, None))) => ui
                    .bridge_install_text
                    .set(t!("local.bridge_cur_unavailable")),
                Ok(Err(error)) => ui
                    .bridge_install_text
                    .set(t!("local.bridge_check_failed", error = error)),
                Err(error) => ui
                    .bridge_install_text
                    .set(t!("local.bridge_check_failed", error = error)),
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

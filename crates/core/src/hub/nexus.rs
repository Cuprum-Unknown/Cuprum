//! Nexus credentials, downloads and browser hand-off.

use std::path::PathBuf;
use std::{fs, thread};

use super::{Hub, HubError, unique_download_dir};
use crate::metadata;
use crate::network::DownloadProgress;
use crate::nexus::{Nexus, NexusAccount, NexusDownload};
use crate::platform;

impl Hub {
    pub fn nexus_has_key(&self) -> bool {
        self.nexus.as_ref().is_some_and(|nexus| nexus.has_key())
    }

    pub fn nexus(&self) -> Result<&Nexus, HubError> {
        self.nexus.as_ref().ok_or(HubError::NetworkUnavailable)
    }

    pub fn save_nexus_key(&mut self, key: &str) -> Result<(), HubError> {
        let nexus = self.nexus.as_ref().ok_or(HubError::NetworkUnavailable)?;
        nexus.save_key(key)?;
        self.logs.activity("Nexus", "Personal Nexus API key saved.");
        Ok(())
    }

    pub fn clear_nexus_key(&mut self) -> Result<(), HubError> {
        let nexus = self.nexus.as_ref().ok_or(HubError::NetworkUnavailable)?;
        nexus.clear_key()?;
        self.logs
            .activity("Nexus", "Personal Nexus API key cleared.");
        Ok(())
    }

    pub fn validate_nexus_key(&self) -> Result<NexusAccount, HubError> {
        Ok(self.nexus()?.validate_key()?)
    }

    pub fn download_nexus_latest(&self, mod_id: &str) -> Result<NexusDownload, HubError> {
        self.download_nexus_latest_with_progress(mod_id, &mut |_| {})
    }

    pub fn download_nexus_latest_with_progress(
        &self,
        mod_id: &str,
        progress: &mut dyn FnMut(DownloadProgress),
    ) -> Result<NexusDownload, HubError> {
        let destination = if self.settings.download_path.trim().is_empty() {
            platform::downloads_dir()
        } else {
            PathBuf::from(self.settings.download_path.trim())
        };
        let download =
            self.nexus()?
                .download_latest_with_progress(mod_id, &destination, progress)?;
        self.logs.activity(
            "Nexus",
            &format!(
                "Downloaded {} for mod {mod_id} to {}.",
                download.file_name,
                download.path.display()
            ),
        );
        Ok(download)
    }

    pub fn download_nexus_latest_cached(&self, mod_id: &str) -> Result<NexusDownload, HubError> {
        self.download_nexus_latest_cached_with_progress(mod_id, &mut |_| {})
    }

    pub fn download_nexus_latest_cached_with_progress(
        &self,
        mod_id: &str,
        progress: &mut dyn FnMut(DownloadProgress),
    ) -> Result<NexusDownload, HubError> {
        let nexus = self.nexus()?;
        let destination = unique_download_dir(&self.download_cache())?;
        let download = match nexus.download_latest_with_progress(mod_id, &destination, progress) {
            Ok(download) => download,
            Err(error) => {
                let _ = fs::remove_dir_all(&destination);
                return Err(HubError::Nexus(error));
            }
        };
        self.logs.activity(
            "Nexus",
            &format!(
                "Downloaded {} for mod {mod_id} to {}.",
                download.file_name,
                download.path.display()
            ),
        );
        Ok(download)
    }

    pub fn open_nexus_download_page(&self, mod_id: &str) -> Result<(), HubError> {
        let link = self
            .metadata
            .iter()
            .find(|entry| entry.id == mod_id)
            .and_then(|entry| entry.nexus_url())
            .ok_or(HubError::MissingMetadataLink)?;
        let mut url = metadata::nexus_public_page(link).ok_or(HubError::UnsafeMetadataLink)?;
        url.set_query(Some("tab=files"));
        let mut child = platform::open_url(url.as_str()).map_err(HubError::OpenLink)?;
        thread::spawn(move || {
            let _ = child.wait();
        });
        self.logs.activity(
            "Nexus",
            &format!("Opened the Nexus download page for mod {mod_id}."),
        );
        Ok(())
    }
}

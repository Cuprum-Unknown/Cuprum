//! Nexus browser hand-off.

use std::thread;

use super::{Hub, HubError};
use crate::metadata;
use crate::platform;

impl Hub {
    pub fn open_nexus_download_page(&self, mod_id: &str) -> Result<(), HubError> {
        let link = self
            .metadata
            .iter()
            .find(|entry| entry.id == mod_id)
            .and_then(|entry| entry.nexus_url())
            .ok_or(HubError::MissingMetadataLink)?;
        let mut url = metadata::nexus_public_page(link).ok_or(HubError::UnsafeMetadataLink)?;
        url.set_query(Some("tab=files"));
        if let Some(mut child) = platform::open_url(url.as_str()).map_err(HubError::OpenLink)? {
            thread::spawn(move || {
                let _ = child.wait();
            });
        }
        self.logs.activity(
            "Nexus",
            &format!("Opened the Nexus download page for mod {mod_id}."),
        );
        Ok(())
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, reason = "disposable download cache fixture")]
mod tests {
    use std::fs;

    use super::*;
    use crate::test_support::temp_dir;

    #[test]
    fn discard_download_removes_only_subdirs_inside_download_cache() {
        let root = temp_dir("discard-download");
        let hub = Hub::open_at(root.join("app"));
        let cache = hub.download_cache();
        let job_dir = cache.join("12345-99");
        fs::create_dir_all(&job_dir).unwrap();
        let archive = job_dir.join("mod.zip");
        fs::write(&archive, b"zip").unwrap();
        let root_file = cache.join("keep.zip");
        fs::write(&root_file, b"keep").unwrap();
        let outside = root.join("outside/file.zip");
        fs::create_dir_all(outside.parent().unwrap()).unwrap();
        fs::write(&outside, b"outside").unwrap();

        hub.discard_download(&outside);
        assert!(outside.is_file());
        hub.discard_download(&root_file);
        assert!(root_file.is_file());
        hub.discard_download(&archive);
        assert!(!job_dir.exists());
        assert!(cache.is_dir());
        assert!(root_file.is_file());
        fs::remove_dir_all(root).unwrap();
    }
}

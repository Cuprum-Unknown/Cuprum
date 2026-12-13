//! Community catalogue snapshots with conditional refresh.

use chrono::{DateTime, Utc};
use std::{fs, thread};

use super::{Hub, HubError};
use crate::metadata::{self, HttpState, MetadataMod};
use crate::network::{self, Fetch};
use crate::platform;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MetadataRefresh {
    NotModified,
    Updated(usize),
}

impl Hub {
    pub fn metadata(&self) -> &[MetadataMod] {
        &self.metadata
    }

    pub fn catalogue_covers(&self) -> Option<crate::metadata::CoverCache> {
        Some(crate::metadata::CoverCache::new(
            &self.app_data,
            self.network.clone()?,
        ))
    }

    pub fn nexus_dependencies(&self, name: &str) -> Vec<String> {
        self.catalogs
            .dependencies
            .requirements_for(&[name])
            .iter()
            .map(|requirement| requirement.display_label())
            .collect()
    }

    pub fn metadata_last_synced(&self) -> Option<DateTime<Utc>> {
        fs::metadata(self.metadata_cache.cache_path())
            .ok()?
            .modified()
            .ok()
            .map(DateTime::<Utc>::from)
    }

    pub fn metadata_last_synced_label(&self) -> Option<String> {
        self.metadata_last_synced()
            .map(|synced| synced.format("%Y-%m-%d %H:%M").to_string())
    }

    pub fn metadata_needs_refresh(&self) -> bool {
        self.metadata.is_empty() || self.metadata_cache.is_stale()
    }

    pub fn open_external_link(&self, url: &str) -> Result<(), HubError> {
        if !network::is_https_url(url) {
            return Err(HubError::UnsafeLink);
        }
        let mut child = platform::open_url(url).map_err(HubError::OpenLink)?;
        thread::spawn(move || {
            let _ = child.wait();
        });
        self.logs.activity("Link", &format!("Opened {url}."));
        Ok(())
    }

    pub fn refresh_metadata(&mut self, force: bool) -> Result<MetadataRefresh, HubError> {
        let network = self.network.as_ref().ok_or(HubError::NetworkUnavailable)?;
        let state = if force {
            HttpState::default()
        } else {
            self.metadata_cache.load_state()
        };
        let fetch = network.get(
            metadata::METADATA_URL,
            state.etag.as_deref(),
            state.last_modified.as_deref(),
            network::DEFAULT_MAX_BODY_BYTES,
        )?;
        match fetch {
            Fetch::NotModified => {
                self.logs
                    .activity("Metadata", "The community catalogue is already current.");
                Ok(MetadataRefresh::NotModified)
            }
            Fetch::Fetched {
                body,
                etag,
                last_modified,
            } => {
                let raw = String::from_utf8(body).map_err(|_| HubError::UnexpectedContent)?;
                let mods = metadata::parse_mods(&raw)?;
                let count = mods.len();
                self.metadata_cache.store(
                    &raw,
                    &HttpState {
                        etag,
                        last_modified,
                    },
                )?;
                self.metadata = mods;
                self.logs.activity(
                    "Metadata",
                    &format!("Community catalogue refreshed with {count} entries."),
                );
                Ok(MetadataRefresh::Updated(count))
            }
        }
    }
}

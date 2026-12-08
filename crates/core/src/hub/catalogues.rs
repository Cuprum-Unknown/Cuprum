//! Community and source catalogue snapshots with conditional refresh.

use chrono::{DateTime, Utc};
use std::{fs, thread};

use super::{Hub, HubError};
use crate::metadata::{self, HttpState, MetadataMod};
use crate::network::{self, Fetch};
use crate::platform;
use crate::sources::{self, DEFAULT_MANIFEST_URL, SourceKind, SourceManifest};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MetadataRefresh {
    NotModified,
    Updated(usize),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SourcesRefresh {
    NotModified,
    Updated { count: usize, skipped: usize },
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

    pub fn sources(&self) -> Option<&SourceManifest> {
        self.sources.as_ref()
    }

    pub fn sources_needs_refresh(&self) -> bool {
        self.sources_cache.is_stale()
    }

    pub fn refresh_sources(&mut self, force: bool) -> Result<SourcesRefresh, HubError> {
        let network = self.network.as_ref().ok_or(HubError::NetworkUnavailable)?;
        let cached = if force {
            None
        } else {
            self.sources_cache.load()
        };
        let (etag, last_modified) = cached
            .as_ref()
            .map(|cached| (cached.etag.as_deref(), cached.last_modified.as_deref()))
            .unwrap_or((None, None));
        match network.get(
            DEFAULT_MANIFEST_URL,
            etag,
            last_modified,
            network::DEFAULT_MAX_BODY_BYTES,
        )? {
            Fetch::NotModified => {
                let cached = cached.ok_or(HubError::UnexpectedContent)?;
                let count = cached.manifest.entries.len();
                self.sources = Some(cached.manifest);
                self.logs.activity(
                    "Sources",
                    &format!("GitHub source manifest is current ({count} entries)."),
                );
                Ok(SourcesRefresh::NotModified)
            }
            Fetch::Fetched {
                body,
                etag,
                last_modified,
            } => {
                let raw = String::from_utf8(body).map_err(|_| HubError::UnexpectedContent)?;
                let manifest = SourceManifest::parse(&raw)
                    .map_err(|error| HubError::Sources(sources::LoadError::Manifest(error)))?;
                let count = manifest.entries.len();
                let skipped = manifest.skipped.len();
                self.sources_cache
                    .store(&raw, etag, last_modified)
                    .map_err(HubError::SourceCache)?;
                self.sources = Some(manifest);
                self.logs.activity(
                    "Sources",
                    &format!(
                        "GitHub source manifest refreshed with {count} entries ({skipped} skipped)."
                    ),
                );
                Ok(SourcesRefresh::Updated { count, skipped })
            }
        }
    }

    pub fn source_choice(&self, key: &str) -> Option<SourceKind> {
        self.source_choices.choice(key)
    }

    pub fn pin_source(&mut self, key: &str, kind: SourceKind) -> Result<(), HubError> {
        self.source_choices.set(key, kind)?;
        self.logs
            .activity("Sources", &format!("Source choice saved for {key}."));
        Ok(())
    }

    pub fn clear_source_pin(&mut self, key: &str) -> Result<(), HubError> {
        self.source_choices.clear(key)?;
        self.logs
            .activity("Sources", &format!("Source choice cleared for {key}."));
        Ok(())
    }
}

//! Fetch CUR v3 catalogs and per-package recipe shards (official and third-party).

use super::{Hub, HubError};
use crate::cur::{CATALOG_URL, CurSourceConfig, MAX_INDEX_BYTES, Recipe, RepoCatalog};
use crate::logs::Logs;
use crate::network::{Fetch, Network};
use std::fs::File;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::sync::Arc;

pub(super) const REGISTRY_HOST: &str = "raw.githubusercontent.com";

#[derive(Clone)]
pub struct CurRegistry {
    cache: PathBuf,
    cache_dir: PathBuf,
    logs: Arc<Logs>,
    github_proxy: bool,
}

impl Hub {
    pub fn cur_registry(&self) -> CurRegistry {
        let cache_dir = self.app_data().join("Cache");
        CurRegistry {
            cache: cache_dir.join("CurCatalog-v3.json"),
            cache_dir,
            logs: Arc::clone(&self.logs),
            github_proxy: self.settings.github_proxy_fallback,
        }
    }

    pub fn add_cur_source(&mut self, id: String, catalog_url: String) -> Result<(), HubError> {
        let config = CurSourceConfig {
            id: id.trim().to_ascii_lowercase(),
            catalog_url: catalog_url.trim().to_owned(),
            enabled: true,
        };
        config.validate().map_err(HubError::Plan)?;
        if self.settings.cur_sources.len() >= 16 {
            return Err(HubError::Plan(
                "At most 16 custom CUR repositories can be configured".into(),
            ));
        }
        if self
            .settings
            .cur_sources
            .iter()
            .any(|existing| existing.id == config.id)
        {
            return Err(HubError::Plan(format!(
                "CUR repository '{}' already exists",
                config.id
            )));
        }
        let mut next = self.settings.clone();
        next.cur_sources.push(config);
        self.save_settings(&next).map_err(HubError::Io)
    }

    pub fn toggle_cur_source(&mut self, id: &str, enabled: bool) -> Result<(), HubError> {
        let mut next = self.settings.clone();
        let Some(entry) = next.cur_sources.iter_mut().find(|source| source.id == id) else {
            return Err(HubError::Plan(format!("Unknown CUR repository '{id}'")));
        };
        entry.enabled = enabled;
        self.save_settings(&next).map_err(HubError::Io)
    }

    pub fn remove_cur_source(&mut self, id: &str) -> Result<(), HubError> {
        let mut next = self.settings.clone();
        let before = next.cur_sources.len();
        next.cur_sources.retain(|source| source.id != id);
        if next.cur_sources.len() == before {
            return Err(HubError::Plan(format!("Unknown CUR repository '{id}'")));
        }
        self.save_settings(&next).map_err(HubError::Io)?;
        if crate::cur::valid_repo_id(id) {
            let _ = std::fs::remove_file(
                self.app_data()
                    .join("Cache")
                    .join(format!("CurCatalog-v3-{id}.json")),
            );
        }
        Ok(())
    }
}

impl CurRegistry {
    pub fn fetch_catalog(&self) -> Result<RepoCatalog, HubError> {
        let network = Network::same_host(REGISTRY_HOST)?.with_github_proxy(self.github_proxy);
        self.refresh_with(|| fetch_catalog_bytes(&network))
    }

    pub(super) fn refresh_with(
        &self,
        fetch: impl FnOnce() -> Result<Vec<u8>, HubError>,
    ) -> Result<RepoCatalog, HubError> {
        let body = fetch()?;
        let catalog = parse_catalog(&body)?;
        if let Err(error) = crate::atomic::replace(&self.cache, &body) {
            self.logs.error(
                &format!("Could not save CUR catalogue {}", self.cache.display()),
                &error,
            );
        }
        Ok(catalog)
    }

    pub fn cached_catalog(&self) -> Result<Option<RepoCatalog>, HubError> {
        let body = match File::open(&self.cache) {
            Ok(file) => read_catalog_file(file, &self.cache)?,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(cache_error(&self.cache, &error)),
        };
        RepoCatalog::parse(None, &body)
            .map(Some)
            .map_err(|error| cache_error(&self.cache, &error))
    }

    pub fn fetch_package(&self, catalog: &RepoCatalog, id: &str) -> Result<Vec<Recipe>, HubError> {
        let network = Network::same_host(REGISTRY_HOST)?.with_github_proxy(self.github_proxy);
        fetch_package(&network, catalog, id)
    }

    pub fn fetch_repo_catalog(&self, source: &CurSourceConfig) -> Result<RepoCatalog, HubError> {
        source.validate().map_err(HubError::CurRegistry)?;
        let network =
            Network::cur_source(&source.catalog_url, false)?.with_github_proxy(self.github_proxy);
        let body = fetched(if crate::network::public_raw_github_url(&source.catalog_url) {
            network.get_raw_github(&source.catalog_url, true, MAX_INDEX_BYTES)?
        } else {
            network.get_with_headers(
                &source.catalog_url,
                &[("Cache-Control", "no-cache")],
                MAX_INDEX_BYTES,
            )?
        })?;
        let catalog = RepoCatalog::parse(Some(&source.id), &body).map_err(|error| {
            HubError::CurRegistry(format!("Invalid CUR repository {}: {error}", source.id))
        })?;
        let cache = self.repo_cache_path(&source.id);
        if let Err(error) = crate::atomic::replace(&cache, &body) {
            self.logs.error(
                &format!("Could not save CUR repository cache {}", cache.display()),
                &error,
            );
        }
        Ok(catalog)
    }

    pub fn cached_repo_catalog(&self, repo_id: &str) -> Result<Option<RepoCatalog>, HubError> {
        if !crate::cur::valid_repo_id(repo_id) {
            return Err(HubError::CurRegistry(format!(
                "Invalid CUR repository ID {repo_id:?}"
            )));
        }
        let path = self.repo_cache_path(repo_id);
        let body = match File::open(&path) {
            Ok(file) => read_catalog_file(file, &path)?,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(cache_error(&path, &error)),
        };
        RepoCatalog::parse(Some(repo_id), &body)
            .map(Some)
            .map_err(|error| cache_error(&path, &error))
    }

    pub fn fetch_repo_package(
        &self,
        source: &CurSourceConfig,
        catalog: &RepoCatalog,
        id: &str,
    ) -> Result<Vec<Recipe>, HubError> {
        source.validate().map_err(HubError::CurRegistry)?;
        let url = catalog
            .package_url(&source.catalog_url, id)
            .ok_or_else(|| {
                HubError::CurRegistry(format!("Package {id} is not in repository {}", source.id))
            })?;
        let network = Network::cur_source(&url, false)?.with_github_proxy(self.github_proxy);
        let body = fetched(if crate::network::public_raw_github_url(&url) {
            network.get_raw_github(&url, false, MAX_INDEX_BYTES)?
        } else {
            network.get(&url, None, None, MAX_INDEX_BYTES)?
        })?;
        catalog.parse_package(id, &body).map_err(|error| {
            HubError::CurRegistry(format!(
                "Invalid CUR v3 shard {id} in {}: {error}",
                source.id
            ))
        })
    }

    fn repo_cache_path(&self, repo_id: &str) -> PathBuf {
        self.cache_dir.join(format!("CurCatalog-v3-{repo_id}.json"))
    }
}

pub(super) fn fetch_catalog_bytes(network: &Network) -> Result<Vec<u8>, HubError> {
    fetched(network.get_raw_github(CATALOG_URL, true, MAX_INDEX_BYTES)?)
}

pub(super) fn parse_catalog(body: &[u8]) -> Result<RepoCatalog, HubError> {
    RepoCatalog::parse(None, body)
        .map_err(|error| HubError::CurRegistry(format!("Invalid CUR catalogue: {error}")))
}

pub(super) fn fetch_package(
    network: &Network,
    catalog: &RepoCatalog,
    id: &str,
) -> Result<Vec<Recipe>, HubError> {
    let url = catalog.official_package_url(id).ok_or_else(|| {
        HubError::CurRegistry(format!("Package {id} is not in the CUR catalogue"))
    })?;
    let body = fetched(network.get_raw_github(&url, false, MAX_INDEX_BYTES)?)?;
    catalog.parse_package(id, &body).map_err(|error| {
        HubError::CurRegistry(format!(
            "Invalid CUR package index {id} at {}: {error}",
            catalog.revision()
        ))
    })
}

fn fetched(response: Fetch) -> Result<Vec<u8>, HubError> {
    match response {
        Fetch::Fetched { body, .. } => Ok(body),
        Fetch::NotModified => Err(HubError::CurRegistry(
            "CUR registry returned no content".into(),
        )),
    }
}

fn read_catalog_file(file: File, path: &Path) -> Result<Vec<u8>, HubError> {
    let mut body = Vec::new();
    file.take(MAX_INDEX_BYTES + 1)
        .read_to_end(&mut body)
        .map_err(|error| cache_error(path, &error))?;
    Ok(body)
}

fn cache_error(path: &Path, error: &dyn std::fmt::Display) -> HubError {
    HubError::CurRegistry(format!(
        "Cannot read cached CUR catalogue {}: {error}",
        path.display()
    ))
}

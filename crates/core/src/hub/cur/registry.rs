//! Fetch the CUR directory and shards pinned to its immutable revision.

use super::{Hub, HubError};
use crate::cur::{CATALOG_URL, Catalog, Index, MAX_INDEX_BYTES};
use crate::logs::Logs;
use crate::network::{Fetch, Network};
use crate::profiles::Profile;
use std::fs::File;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::sync::Arc;

pub(super) const REGISTRY_HOST: &str = "raw.githubusercontent.com";

#[derive(Clone)]
pub struct CurRegistry {
    cache: PathBuf,
    logs: Arc<Logs>,
}

impl Hub {
    pub fn cur_registry(&self) -> CurRegistry {
        CurRegistry {
            cache: self.app_data().join("Cache").join("CurCatalog-v2.json"),
            logs: Arc::clone(&self.logs),
        }
    }
}

impl CurRegistry {
    pub fn fetch_catalog(&self) -> Result<Catalog, HubError> {
        let network = Network::same_host(REGISTRY_HOST)?;
        self.refresh_with(|| fetch_catalog_bytes(&network))
    }

    pub(super) fn refresh_with(
        &self,
        fetch: impl FnOnce() -> Result<Vec<u8>, HubError>,
    ) -> Result<Catalog, HubError> {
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

    pub fn cached_catalog(&self) -> Result<Option<Catalog>, HubError> {
        let body = match File::open(&self.cache) {
            Ok(file) => read_catalog_file(file, &self.cache)?,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(cache_error(&self.cache, &error)),
        };
        Catalog::parse(&body)
            .map(Some)
            .map_err(|error| cache_error(&self.cache, &error))
    }

    pub fn fetch_package(&self, catalog: &Catalog, id: &str) -> Result<Index, HubError> {
        fetch_package(&Network::same_host(REGISTRY_HOST)?, catalog, id)
    }

    pub(super) fn load_candidates(
        &self,
        catalog: &Catalog,
        id: &str,
        version: &str,
        before: &Profile,
        mut check: impl FnMut() -> Result<(), HubError>,
    ) -> Result<Index, HubError> {
        let network = Network::same_host(REGISTRY_HOST)?;
        catalog.resolve_index_for_profile(id, version, before, |id| {
            check()?;
            fetch_package(&network, catalog, id)
        })
    }
}

pub(super) fn fetch_catalog_bytes(network: &Network) -> Result<Vec<u8>, HubError> {
    fetched(network.get_with_headers(
        CATALOG_URL,
        &[("Cache-Control", "no-cache")],
        MAX_INDEX_BYTES,
    )?)
}

pub(super) fn parse_catalog(body: &[u8]) -> Result<Catalog, HubError> {
    Catalog::parse(body)
        .map_err(|error| HubError::CurRegistry(format!("Invalid CUR catalogue: {error}")))
}

pub(super) fn fetch_package(
    network: &Network,
    catalog: &Catalog,
    id: &str,
) -> Result<Index, HubError> {
    let url = catalog.package_url(id).ok_or_else(|| {
        HubError::CurRegistry(format!("Package {id} is not in the CUR catalogue"))
    })?;
    let body = fetched(network.get(&url, None, None, MAX_INDEX_BYTES)?)?;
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

//! Resolve one locked CUR release and import only into the supplied temporary Store.

use std::fs;
use std::path::Path;
use std::sync::atomic::AtomicBool;
use std::time::Duration;

use super::{Hub, HubError, registry, unique_download_dir};
use crate::cur::{self, Index, Release};
use crate::install;
use crate::network::{Network, ReleaseAsset};
use crate::profiles::cupkg::Locked;
use crate::store::Store;

impl Hub {
    pub(in crate::hub) fn cupkg_fetch_cur(
        &self,
        locked: &Locked,
        scratch: &Path,
        store: &Store,
        cancel: Option<&AtomicBool>,
    ) -> Result<String, HubError> {
        if !cur::valid_id(&locked.source) || !cur::valid_version(&locked.version) {
            return Err(HubError::Plan(
                "Invalid locked CUR identity or version".into(),
            ));
        }
        let network = Network::same_host_direct(registry::REGISTRY_HOST)?;
        let catalog = registry::parse_catalog(&registry::fetch_catalog_bytes(&network)?)?;
        let package = registry::fetch_package(&network, &catalog, &locked.source)?;
        let release = locked_release(&package, locked)?;
        if let Some(cancel) = cancel {
            super::check_cancel(cancel)?;
        }
        let network =
            Network::cur_artifacts_direct()?.with_github_proxy(self.settings.github_proxy_fallback);
        let directory = unique_download_dir(scratch)?;
        let result = (|| {
            let archive = directory.join("artifact.zip");
            network
                .download_release(
                    ReleaseAsset {
                        url: &release.publication.artifact,
                        sha256: &release.publication.sha256,
                    },
                    &archive,
                    install::MAX_ARCHIVE_BYTES,
                    Duration::from_secs(180),
                    &mut |_| {},
                    cancel,
                )
                .map_err(|error| error.without_url_parameters())?;
            if let Some(cancel) = cancel {
                super::check_cancel(cancel)?;
            }
            self.import_cur_zip_into(release, &archive, &directory, store, || {
                Ok(directory.join("target"))
            })
        })();
        let _ = fs::remove_dir_all(directory);
        result
    }
}

fn locked_release<'a>(index: &'a Index, locked: &Locked) -> Result<&'a Release, HubError> {
    let release = index
        .available()
        .find(|release| {
            release.package.id == locked.source && release.package.version == locked.version
        })
        .ok_or_else(|| {
            HubError::CurRegistry(format!(
                "Unavailable CUR release {}@{}",
                locked.source, locked.version
            ))
        })?;
    let package = &release.package;
    if !same_declarations(&package.dependencies, &locked.dependencies)
        || !locked.cur.as_ref().is_some_and(|relations| {
            same_declarations(&package.relations.provides, &relations.provides)
                && same_declarations(&package.relations.conflicts, &relations.conflicts)
        })
    {
        return Err(HubError::Plan(format!(
            "CUR registry declarations do not match {}@{}",
            locked.source, locked.version
        )));
    }
    Ok(release)
}

fn same_declarations(left: &[String], right: &[String]) -> bool {
    let mut left: Vec<_> = left.iter().collect();
    let mut right: Vec<_> = right.iter().collect();
    left.sort_unstable();
    right.sort_unstable();
    left == right
}

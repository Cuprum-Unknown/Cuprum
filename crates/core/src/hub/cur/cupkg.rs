//! Resolve one locked CUR v3 recipe and import only into the supplied temporary Store.

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use std::sync::atomic::AtomicBool;
use std::time::Duration;

use super::{Hub, HubError, registry, unique_download_dir};
use crate::cur::{self, PackageKind, Recipe, SourceKind, SourceOrigin};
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
        if !cur::valid_official_id(&locked.source) || !cur::valid_version(&locked.version) {
            return Err(HubError::Plan(
                "Invalid locked CUR identity or version".into(),
            ));
        }
        let network = Network::same_host_direct(registry::REGISTRY_HOST)?
            .with_github_proxy(self.settings.github_proxy_fallback);
        let catalog = registry::parse_catalog(&registry::fetch_catalog_bytes(&network)?)?;
        let recipes = registry::fetch_package(&network, &catalog, &locked.source)?;
        let recipe = locked_recipe(&recipes, locked)?;
        if recipe.package.kind == PackageKind::Metapack {
            return Ok(recipe.store_id());
        }
        if let Some(cancel) = cancel {
            super::check_cancel(cancel)?;
        }
        let directory = unique_download_dir(scratch)?;
        let result = (|| {
            let downloads_dir = directory.join("downloads");
            let mut local_sources = BTreeMap::new();
            for source in &recipe.sources {
                if let Some(cancel) = cancel {
                    super::check_cancel(cancel)?;
                }
                match &source.origin {
                    SourceOrigin::Https { url } => {
                        fs::create_dir_all(&downloads_dir).map_err(HubError::Io)?;
                        let max_bytes = super::local::source_max_bytes(source)?;
                        let is_github = matches!(
                            reqwest::Url::parse(url)
                                .ok()
                                .and_then(|u| u.host_str().map(str::to_ascii_lowercase))
                                .as_deref(),
                            Some("github.com" | "raw.githubusercontent.com")
                        );
                        let net = Network::cur_source(url, true)?
                            .with_github_proxy(is_github && self.settings.github_proxy_fallback);
                        let ext = match source.kind {
                            SourceKind::Archive => {
                                source.format.map_or("bin", |f| f.extension()).to_owned()
                            }
                            SourceKind::File => "bin".to_owned(),
                        };
                        let dest = downloads_dir.join(format!("{}.{ext}", source.id));
                        let written = net
                            .download_release(
                                ReleaseAsset {
                                    url,
                                    sha256: &source.sha256,
                                },
                                &dest,
                                max_bytes,
                                Duration::from_secs(180),
                                &mut |_| {},
                                cancel,
                            )
                            .map_err(|error| super::local::map_download_error(error, cancel))?;
                        super::local::verify_downloaded_size(source, written)?;
                        local_sources.insert(source.id.clone(), dest);
                    }
                    SourceOrigin::Manual { filename_hint, .. } => {
                        return Err(HubError::Plan(format!(
                            "Locked CUR recipe {}@{} requires manual source '{}' ({filename_hint})",
                            locked.source, locked.version, source.id
                        )));
                    }
                }
            }
            if let Some(cancel) = cancel {
                super::check_cancel(cancel)?;
            }
            self.import_assembled_recipe_into(recipe, &local_sources, &directory, store, || {
                Ok(directory.join("target"))
            })
        })();
        let _ = fs::remove_dir_all(directory);
        result
    }
}

fn locked_recipe<'a>(recipes: &'a [Recipe], locked: &Locked) -> Result<&'a Recipe, HubError> {
    let recipe = recipes
        .iter()
        .find(|recipe| {
            recipe.available()
                && recipe.package.id == locked.source
                && recipe.version_key() == locked.version
        })
        .ok_or_else(|| {
            HubError::CurRegistry(format!(
                "Unavailable CUR release {}@{}",
                locked.source, locked.version
            ))
        })?;
    if !same_declarations(&recipe.relations.depends, &locked.dependencies)
        || !locked.cur.as_ref().is_some_and(|relations| {
            same_declarations(&recipe.relations.provides, &relations.provides)
                && same_declarations(&recipe.relations.conflicts, &relations.conflicts)
        })
    {
        return Err(HubError::Plan(format!(
            "CUR registry declarations do not match {}@{}",
            locked.source, locked.version
        )));
    }
    Ok(recipe)
}

fn same_declarations(left: &[String], right: &[String]) -> bool {
    let mut left: Vec<_> = left.iter().collect();
    let mut right: Vec<_> = right.iter().collect();
    left.sort_unstable();
    right.sort_unstable();
    left == right
}

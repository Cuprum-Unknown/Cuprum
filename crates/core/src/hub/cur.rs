//! Read-only CUR preview and confirmed Profile v2 deployment.

use super::{Hub, HubError, unique_download_dir};
use crate::cur::{BRIDGE_ID, Catalog, Index, PREFIX, Release};
use crate::install::{self, PackageFile, StagedArchive};
use crate::network::{DownloadProgress, Network, ReleaseAsset};
use crate::packages::{self, PackagePlan};
use crate::profiles::{Profile, ProfileError};
use crate::store::Store;
use crate::transactions::{
    DependencyState, PackageAction, TransactionPlan, solver,
    universe::{CandidateUniverse, ExactRequirement, VerifiedProvider},
};
use crate::version::HubVersion;
use std::borrow::Borrow;
use std::fs;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

mod cupkg;
mod registry;
pub use registry::CurRegistry;

impl Hub {
    pub fn preview_cur_snapshot(
        &self,
        catalog: &Catalog,
        id: &str,
        version: &str,
    ) -> Result<TransactionPlan, HubError> {
        self.preview_cur_with(id, version, |before| {
            self.cur_registry()
                .load_candidates(catalog, id, version, before, || Ok(()))
        })
    }

    pub fn preview_cur_transaction(
        &self,
        index: &Index,
        id: &str,
        version: &str,
    ) -> Result<TransactionPlan, HubError> {
        self.preview_cur_with(id, version, |_| Ok(index))
    }

    fn preview_cur_with<I: Borrow<Index>>(
        &self,
        id: &str,
        version: &str,
        load: impl FnOnce(&Profile) -> Result<I, HubError>,
    ) -> Result<TransactionPlan, HubError> {
        self.require_generation_deployment()?;
        let (_, before) = self
            .active_runtime(true)?
            .ok_or(ProfileError::PlanChanged)?;
        let mut current = TransactionPlan::between(&before, &before).map_err(HubError::Plan)?;
        if let Some(old) = before.entries.iter().find(|entry| {
            entry.enabled
                && entry.source.as_deref() == Some(id)
                && crate::cur::valid_id(id)
                && HubVersion::parse(version)
                    .zip(HubVersion::parse(&entry.version))
                    .is_some_and(|(new, old)| new > old)
        }) {
            // Only the outgoing release's host constraints may be stale. Keep the
            // original profile intact for solving, confirmation and publication.
            current.dependencies.retain(|edge| {
                !(edge.dependent == old.mod_id
                    && matches!(edge.state, DependencyState::VersionMismatch { .. })
                    && crate::cur::Dependency::parse(&edge.requirement)
                        .is_some_and(|dep| dep.system_match().is_some()))
            });
        }
        self.validate_generation_plan(&current)?;
        let context = (self.plugins_dir()?, self.store.root().to_owned());
        let index = load(&before)?;
        let mut plan = self.solve_cur(index.borrow(), &current, id, version)?;
        self.validate_generation_plan(&plan)?;
        plan.generation_active = true;
        plan.unmanaged = self.unmanaged_plugins()?;
        plan.deployment_context = Some(context);
        Ok(plan)
    }

    fn solve_cur(
        &self,
        index: &Index,
        current: &TransactionPlan,
        id: &str,
        version: &str,
    ) -> Result<TransactionPlan, HubError> {
        if !index
            .available()
            .any(|release| release.package.id == id && release.package.version == version)
        {
            return Err(HubError::Plan(format!(
                "Unavailable CUR release {id}@{version}"
            )));
        }
        let request =
            ExactRequirement::parse(&format!("{id}@{version}")).map_err(HubError::Plan)?;
        let mut external = std::collections::BTreeMap::new();
        for edge in &current.dependencies {
            if edge.requirement.starts_with(PREFIX)
                || matches!(
                    edge.state,
                    DependencyState::Matched { .. } | DependencyState::ExternalVerified { .. }
                )
            {
                continue;
            }
            // Preview requires the existing profile's runtime and external evidence to pass validation first.
            let requirement = ExactRequirement::parse(&edge.requirement).map_err(HubError::Plan)?;
            external.insert(
                requirement.clone(),
                VerifiedProvider {
                    requirement,
                    evidence: edge.requirement.clone(),
                },
            );
        }
        let universe = CandidateUniverse::build_cur(
            &current.after,
            index,
            request,
            external.into_values().collect(),
            &self.catalogs.identities,
        )
        .map_err(HubError::Plan)?;
        let mut plan = solver::solve(&universe).map_err(HubError::DependencyResolution)?;
        plan.request = Some((id.to_owned(), version.to_owned()));
        for change in &plan.changes {
            if !matches!(
                change.action,
                PackageAction::Install | PackageAction::Upgrade | PackageAction::Replace
            ) {
                continue;
            }
            let entry = change.after.as_ref().ok_or(ProfileError::PlanChanged)?;
            let release = index
                .available()
                .find(|release| {
                    Some(&release.package.id) == entry.source.as_ref()
                        && release.package.version == entry.version
                })
                .ok_or(ProfileError::PlanChanged)?;
            plan.cur_releases.push(release.clone());
        }
        Ok(plan)
    }

    pub fn apply_cur_transaction(
        &self,
        confirmed: &TransactionPlan,
        progress: &mut dyn FnMut(DownloadProgress),
        cancel: &AtomicBool,
    ) -> Result<(), HubError> {
        let registry = self.cur_registry();
        let refresh = |before: &Profile, id: &str, version: &str| {
            let catalog = registry.fetch_catalog()?;
            registry.load_candidates(&catalog, id, version, before, || check_cancel(cancel))
        };
        self.apply_cur_with(confirmed, cancel, refresh, |release| {
            let network =
                Network::cur_artifacts()?.with_github_proxy(self.settings.github_proxy_fallback);
            let dir = unique_download_dir(&self.download_cache())?;
            let result = (|| {
                let file = dir.join("artifact.zip");
                network.download_release(
                    ReleaseAsset {
                        url: &release.publication.artifact,
                        sha256: &release.publication.sha256,
                    },
                    &file,
                    install::MAX_ARCHIVE_BYTES,
                    Duration::from_secs(180),
                    progress,
                    Some(cancel),
                )?;
                check_cancel(cancel)?;
                self.import_cur_zip(release, &file, &dir)
            })();
            let _ = fs::remove_dir_all(&dir);
            result
        })
    }

    fn apply_cur_with(
        &self,
        confirmed: &TransactionPlan,
        cancel: &AtomicBool,
        refresh: impl FnOnce(&Profile, &str, &str) -> Result<Index, HubError>,
        mut import: impl FnMut(&Release) -> Result<(), HubError>,
    ) -> Result<(), HubError> {
        check_cancel(cancel)?;
        let _lock = self.deployment_lock()?;
        self.ensure_game_closed()?;
        let (id, version) = confirmed
            .request
            .as_ref()
            .ok_or(ProfileError::PlanChanged)?;
        let current =
            match self.preview_cur_with(id, version, |before| refresh(before, id, version)) {
                Err(HubError::Plan(_) | HubError::DependencyResolution(_)) => {
                    return Err(ProfileError::PlanChanged.into());
                }
                result => result?,
            };
        if current != *confirmed {
            return Err(ProfileError::PlanChanged.into());
        }
        if current
            .changes
            .iter()
            .all(|change| change.action == PackageAction::Keep)
        {
            return Ok(());
        }
        for release in &current.cur_releases {
            check_cancel(cancel)?;
            import(release)?;
        }
        self.publish_v2(Some(&current.before), &current.after, || {
            check_cancel(cancel)
        })
    }

    fn import_cur_zip(&self, release: &Release, zip: &Path, dir: &Path) -> Result<(), HubError> {
        self.import_cur_zip_into(release, zip, dir, &self.store, || self.plugins_dir())
            .map(|_| ())
    }

    fn import_cur_zip_into(
        &self,
        release: &Release,
        zip: &Path,
        dir: &Path,
        store: &Store,
        target_root: impl FnOnce() -> Result<std::path::PathBuf, HubError>,
    ) -> Result<String, HubError> {
        install::verify_sha256(zip, &release.publication.sha256)
            .map_err(|error| HubError::Install(error.to_string()))?;
        let staged = self.stage_download(zip, &dir.join("archive"))?;
        let package = &release.package;
        let files = if package.id == BRIDGE_ID {
            bridge_payload(&staged, &package.version)?
        } else {
            plugin_payload(&staged)?
        };
        let deployment = crate::profiles::deployment_from_paths(
            files.iter().filter_map(|file| file.relative.to_str()),
        );
        let mod_id = package.store_id();
        let plan = PackagePlan {
            target: deployment.target(&mod_id, &target_root()?),
            target_existed: false,
            previous: None,
            managed_previous: None,
            replacement: None,
            mod_id,
            version: package.version.clone(),
            source: package.id.clone(),
            staging: dir.to_owned(),
            files,
            single: matches!(deployment, crate::profiles::Deployment::File(_)),
            warnings: Vec::new(),
            dependencies: package.dependencies.clone(),
        };
        let imported = packages::import_package(&plan, store)?;
        if !store
            .read_entry(&plan.mod_id, &plan.version)
            .is_some_and(|entry| entry.source == plan.source)
        {
            return Err(ProfileError::PlanChanged.into());
        }
        Ok(imported.mod_id)
    }
}

fn plugin_payload(archive: &StagedArchive) -> Result<Vec<PackageFile>, HubError> {
    let mut files = Vec::new();
    for file in &archive.files {
        if let Ok(relative) = file.relative.strip_prefix("BepInEx/plugins")
            && !relative.as_os_str().is_empty()
        {
            files.push(PackageFile {
                relative: relative.to_owned(),
                staged: file.path.clone(),
                size: file.size,
            });
            continue;
        }
        if !["cuprum.toml", "README.md", "LICENSE", "LICENSE.txt"]
            .iter()
            .any(|name| file.relative == Path::new(name))
        {
            return Err(HubError::Plan(format!(
                "Unsupported CUR payload path {}",
                file.relative.display()
            )));
        }
    }
    if !files
        .iter()
        .any(|file| install::is_dll_file(&file.relative))
    {
        return Err(HubError::Plan("CUR ZIP must contain a plugin DLL".into()));
    }
    Ok(files)
}

fn bridge_payload(archive: &StagedArchive, version: &str) -> Result<Vec<PackageFile>, HubError> {
    use crate::bridge::{BRIDGE_GUID, install as bridge, proto};
    use crate::mods;

    let payload =
        install::plan_package(archive).map_err(|error| HubError::Plan(error.to_string()))?;
    let files = bridge::validate_payload(&payload).map_err(HubError::Plan)?;
    let guid = mods::read_identity(&files.plugin).and_then(|(_, guid)| guid);
    let protocol = mods::bridge_protocol(&files.core);
    if guid.as_deref() != Some(BRIDGE_GUID)
        || mods::read_mod_version(&files.plugin).as_deref() != Some(version)
    {
        return Err(HubError::Plan(format!(
            "CuprumBridge payload does not match version {version} or GUID {BRIDGE_GUID}"
        )));
    }
    if !protocol.is_some_and(|(major, _)| major == proto::PROTO_MAJOR) {
        return Err(HubError::Plan(format!(
            "CuprumBridge {version} protocol {protocol:?} is incompatible: host requires {}.{} or newer minor with the same major",
            proto::PROTO_MAJOR,
            proto::PROTO_MINOR
        )));
    }
    Ok(payload.files)
}

fn check_cancel(cancel: &AtomicBool) -> Result<(), HubError> {
    if cancel.load(Ordering::Relaxed) {
        return Err(HubError::Cancelled);
    }
    Ok(())
}

#[cfg(all(test, any(windows, target_os = "linux")))]
mod tests;

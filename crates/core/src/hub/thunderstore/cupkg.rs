//! Check exact Thunderstore releases for offline export and confirmed downloads.

use std::fs;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

use super::{
    Hub, HubError, Network, Package, SOURCE_PREFIX, Version, packages, plan_error,
    unique_download_dir,
};
use crate::profiles::cupkg::Locked;
use crate::store::Store;
use crate::thunderstore;

impl Hub {
    pub(in crate::hub) fn complete_cupkg_thunderstore(
        &self,
        entries: &mut [Locked],
    ) -> Result<(), HubError> {
        let mut snapshot = None;
        for locked in entries {
            let Some(id) = locked.source.strip_prefix(SOURCE_PREFIX) else {
                continue;
            };
            let catalogue = snapshot
                .get_or_insert_with(|| self.thunderstore_catalogue().cached())
                .as_ref()
                .map_err(|_| unavailable(id, locked))?;
            let (_, version) = exact_release(catalogue, id, locked)?;
            let (missing, extra) = dependency_delta(locked, version);
            if !extra.is_empty() {
                return Err(mismatch(id, locked, missing, extra));
            }
            // Only the outgoing manifest changes. The plan keeps the original profile
            // and binds the completed declarations through its manifest digest.
            locked.dependencies.extend(missing);
        }
        Ok(())
    }

    pub(in crate::hub) fn cupkg_fetch_thunderstore(
        &self,
        locked: &Locked,
        scratch: &Path,
        store: &Store,
        cancel: Option<&AtomicBool>,
        snapshot: &mut Option<Vec<Package>>,
    ) -> Result<String, HubError> {
        let package_id = locked
            .source
            .strip_prefix(SOURCE_PREFIX)
            .filter(|id| {
                thunderstore::dependency(&format!("{id}-{}", locked.version))
                    .is_some_and(|(name, version)| name == *id && version == locked.version)
            })
            .ok_or_else(|| plan_error("Invalid locked Thunderstore identity or version".into()))?;
        let network = Network::thunderstore_direct()?;
        if snapshot.is_none() {
            *snapshot = Some(thunderstore::fetch_catalogue(&network).map_err(HubError::Io)?);
        }
        let (package, version) =
            locked_release(snapshot.as_deref().unwrap_or_default(), package_id, locked)?;
        check_cancel(cancel)?;
        let directory = unique_download_dir(scratch)?;
        let result = (|| {
            let archive = directory.join("package.zip");
            Self::download_thunderstore_zip(
                &network,
                package,
                version,
                &archive,
                &mut |_| {},
                cancel,
            )?;
            check_cancel(cancel)?;
            let staged = self.stage_download(&archive, &directory.join("archive"))?;
            let plan = Self::plan_thunderstore_into(package, version, &staged, || {
                Ok(directory.join("target"))
            })?;
            let imported = packages::import_package(&plan, store)?;
            if !store
                .read_entry(&imported.mod_id, &plan.version)
                .is_some_and(|entry| entry.source == plan.source)
            {
                return Err(plan_error(format!(
                    "{}@{} belongs to a different source",
                    plan.mod_id, plan.version
                )));
            }
            Ok(imported.mod_id)
        })();
        let _ = fs::remove_dir_all(directory);
        result
    }
}

fn unavailable(id: &str, locked: &Locked) -> HubError {
    HubError::CupkgReleaseUnavailable(format!("{id}@{}", locked.version))
}

fn exact_release<'a>(
    catalogue: &'a [Package],
    package_id: &str,
    locked: &Locked,
) -> Result<(&'a Package, &'a Version), HubError> {
    let package = catalogue
        .iter()
        .find(|package| package.full_name == package_id);
    package
        .and_then(|package| {
            package
                .versions
                .iter()
                .find(|version| version.version_number == locked.version)
                .map(|version| (package, version))
        })
        .ok_or_else(|| unavailable(package_id, locked))
}

// A dependency can only satisfy one declaration. Preserve duplicate counts even
// though the order of declarations is irrelevant. Locks contain at most 64.
fn dependency_delta(locked: &Locked, version: &Version) -> (Vec<String>, Vec<String>) {
    let mut extra = locked.dependencies.clone();
    let mut missing = Vec::new();
    for dependency in &version.dependencies {
        if let Some(index) = extra.iter().position(|d| d == dependency) {
            extra.swap_remove(index);
        } else {
            missing.push(dependency.clone());
        }
    }
    (missing, extra)
}

fn mismatch(id: &str, locked: &Locked, missing: Vec<String>, extra: Vec<String>) -> HubError {
    HubError::CupkgDependencyMismatch {
        release: format!("{id}@{}", locked.version),
        missing,
        extra,
    }
}

fn locked_release<'a>(
    catalogue: &'a [Package],
    package_id: &str,
    locked: &Locked,
) -> Result<(&'a Package, &'a Version), HubError> {
    let (package, version) = exact_release(catalogue, package_id, locked)?;
    if locked.cur.is_some() {
        return Err(plan_error(
            "Unexpected CUR relations on a Thunderstore entry".into(),
        ));
    }
    let (missing, extra) = dependency_delta(locked, version);
    if !missing.is_empty() || !extra.is_empty() {
        return Err(mismatch(package_id, locked, missing, extra));
    }
    Ok((package, version))
}

fn check_cancel(cancel: Option<&AtomicBool>) -> Result<(), HubError> {
    if cancel.is_some_and(|flag| flag.load(Ordering::Relaxed)) {
        return Err(HubError::Cancelled);
    }
    Ok(())
}

#[test]
fn locked_release_requires_all_dependencies_with_exact_multiplicity() {
    let host = "BepInEx-BepInExPack-5.4.2305";
    let id = "1101-SaveManager";
    let mut catalogue = [super::tests::catalogue_package(
        "1101",
        "SaveManager",
        "0.3.2",
        &[host],
    )];
    let mut locked = Locked {
        source: format!("{SOURCE_PREFIX}{id}"),
        version: "0.3.2".into(),
        enabled: true,
        automatic: false,
        dependencies: vec![],
        cur: None,
        sha256: "a".repeat(64),
        embedded: false,
        directories: vec![],
        kind: crate::profiles::cupkg::PackageKind::Mod {
            plugin: "SaveManager.dll".into(),
        },
    };
    assert!(matches!(
        locked_release(&catalogue, id, &locked),
        Err(HubError::CupkgDependencyMismatch { release, missing, extra })
            if release == "1101-SaveManager@0.3.2" && missing == [host] && extra.is_empty()
    ));
    locked.dependencies.push(host.into());
    assert!(locked_release(&catalogue, id, &locked).is_ok());
    locked.dependencies.push(host.into());
    assert!(matches!(
        locked_release(&catalogue, id, &locked),
        Err(HubError::CupkgDependencyMismatch { missing, extra, .. })
            if missing.is_empty() && extra == [host]
    ));
    catalogue[0].versions[0]
        .dependencies
        .push("Team-Lib-1.0.0".into());
    locked.dependencies[0] = "Team-Lib-1.0.0".into();
    assert!(locked_release(&catalogue, id, &locked).is_ok());
}

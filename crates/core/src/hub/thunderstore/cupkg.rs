//! Resolve one locked Thunderstore release and import only into the supplied temporary Store.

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

fn locked_release<'a>(
    catalogue: &'a [Package],
    package_id: &str,
    locked: &Locked,
) -> Result<(&'a Package, &'a Version), HubError> {
    let package = catalogue
        .iter()
        .find(|package| package.full_name == package_id);
    let (package, version) = package
        .and_then(|package| {
            package
                .versions
                .iter()
                .find(|version| version.version_number == locked.version)
                .map(|version| (package, version))
        })
        .ok_or_else(|| {
            plan_error(format!(
                "Unavailable Thunderstore release {package_id}@{}",
                locked.version
            ))
        })?;
    let mut indexed = version.dependencies.clone();
    let mut declared = locked.dependencies.clone();
    indexed.sort_unstable();
    declared.sort_unstable();
    if locked.cur.is_some() || indexed != declared {
        return Err(plan_error(format!(
            "Thunderstore catalogue declarations do not match {package_id}@{}",
            locked.version
        )));
    }
    Ok((package, version))
}

fn check_cancel(cancel: Option<&AtomicBool>) -> Result<(), HubError> {
    if cancel.is_some_and(|flag| flag.load(Ordering::Relaxed)) {
        return Err(HubError::Cancelled);
    }
    Ok(())
}

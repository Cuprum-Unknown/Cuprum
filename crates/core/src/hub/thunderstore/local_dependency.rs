//! Resolves explicit package providers and verifies cached payload equivalence.

use std::path::{Path, PathBuf};

use super::{DependencyState, Hub, Profile, dependencies::LocalDependency, profiles};
use crate::{mods, paths, store};

impl Hub {
    pub(super) fn local_thunderstore_dependency(
        &self,
        package: &str,
        version: &str,
        profile: &Profile,
        plugins: &Path,
    ) -> Option<DependencyState> {
        let Some(identity) = self.catalogs.identities.get(package) else {
            return self.cached_provider(package, version, profile, plugins);
        };
        let mut disabled = Vec::new();
        let mut candidates = Vec::new();
        let mut unverified_deployment = Vec::new();
        for path in mods::collect_dlls(plugins) {
            let evidence = mods::read_dll_evidence(&path);
            let plugin_version = evidence.as_ref().filter(|dll| {
                dll.plugin_guid
                    .as_deref()
                    .is_some_and(|guid| guid.eq_ignore_ascii_case(&identity.guid))
            });
            let named = path
                .file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| {
                    name.eq_ignore_ascii_case(&identity.dll)
                        || name.eq_ignore_ascii_case(&format!("{}.disabled", identity.dll))
                });
            if plugin_version.is_none() && !named {
                continue;
            }
            let managed = profile.entries.iter().find(|entry| {
                profiles::entry_target(entry, &self.store, plugins).is_some_and(|target| {
                    paths::same_target(&path, &target) || path.starts_with(&target)
                })
            });
            if mods::is_disabled_path(&path) || managed.is_some_and(|entry| !entry.enabled) {
                disabled.push(path);
            } else if managed.is_some_and(|entry| !self.thunderstore_entry_deployed(entry, plugins))
            {
                unverified_deployment.push(path);
            } else {
                candidates.push((
                    path,
                    plugin_version.and_then(|dll| dll.plugin_version.clone()),
                ));
            }
        }
        if !unverified_deployment.is_empty() {
            return Some(conflict(
                "Cannot verify the managed package provider deployment",
                unverified_deployment,
            ));
        }
        match candidates.as_slice() {
            [] if disabled.is_empty() => None,
            [] => Some(conflict(
                "Only disabled provider files were found",
                disabled,
            )),
            [(path, Some(installed))] if identity.provides(version, installed) => {
                Some(self.identify_local_dependency(package, path, installed, version, plugins))
            }
            [(path, Some(installed))] => self
                .cached_provider(package, version, profile, plugins)
                .or_else(|| {
                    Some(conflict(
                        &format!("Provider plugin version {installed} does not match {version}"),
                        [path.clone()],
                    ))
                }),
            [(path, None)] => Some(conflict(
                "Cannot verify the provider plugin GUID and version",
                [path.clone()],
            )),
            _ => Some(conflict(
                "Multiple enabled package provider candidates were found",
                candidates.into_iter().map(|(path, _)| path),
            )),
        }
    }

    fn cached_provider(
        &self,
        package: &str,
        version: &str,
        profile: &Profile,
        plugins: &Path,
    ) -> Option<DependencyState> {
        let mod_id = format!("thunderstore.{}", package.to_ascii_lowercase());
        let manifest = self.store.read_entry(&mod_id, version)?;
        let payload = self.store.resolve(&mod_id, version)?;
        if !manifest
            .source
            .eq_ignore_ascii_case(&format!("thunderstore:{package}"))
            || store::verify_payload(&payload, &manifest).is_err()
        {
            return None;
        }
        let dll = manifest
            .files
            .iter()
            .find(|file| crate::install::is_dll_file(Path::new(&file.path)))?;
        let mut found = Vec::new();
        for item in self
            .scan_mods()
            .ok()?
            .into_iter()
            .filter(|item| !item.disabled)
        {
            let root = &item.source_path;
            if !root.starts_with(plugins) {
                continue;
            }
            let managed = profile.entries.iter().find(|entry| {
                profiles::entry_target(entry, &self.store, plugins)
                    .is_some_and(|target| paths::same_target(root, &target))
            });
            if managed.is_some_and(|entry| !self.thunderstore_entry_deployed(entry, plugins)) {
                continue;
            }
            let path = if root.is_file() {
                if manifest.files.len() != 1
                    || root.file_name() != Path::new(&dll.path).file_name()
                    || store::hash_file(root).ok().as_ref() != Some(&dll.sha256)
                {
                    continue;
                }
                root.clone()
            } else {
                if store::verify_payload(root, &manifest).is_err() {
                    continue;
                }
                root.join(&dll.path)
            };
            found.push(LocalDependency {
                path,
                version: version.to_owned(),
                sha256: dll.sha256.clone(),
            });
        }
        match found.as_slice() {
            [] => None,
            [local] => Some(DependencyState::VerifiedLocal(local.clone())),
            _ => Some(conflict(
                "Multiple matching cached package providers",
                found.into_iter().map(|local| local.path),
            )),
        }
    }

    fn identify_local_dependency(
        &self,
        package: &str,
        path: &Path,
        installed: &str,
        version: &str,
        plugins: &Path,
    ) -> DependencyState {
        let Ok(sha256) = store::hash_file(path) else {
            return conflict(
                "Cannot read the provider DLL for verification",
                [path.to_owned()],
            );
        };
        let local = LocalDependency {
            path: path.to_owned(),
            version: installed.into(),
            sha256,
        };
        if self.matches_cached_provider(package, &local, version, plugins) {
            DependencyState::VerifiedLocal(local)
        } else {
            DependencyState::LocalCandidate(local)
        }
    }

    fn matches_cached_provider(
        &self,
        package: &str,
        local: &LocalDependency,
        version: &str,
        plugins: &Path,
    ) -> bool {
        let mod_id = format!("thunderstore.{}", package.to_ascii_lowercase());
        let source = format!("thunderstore:{package}");
        let Some(entry) = self.store.read_entry(&mod_id, version) else {
            return false;
        };
        let Some(payload) = self.store.resolve(&mod_id, version) else {
            return false;
        };
        if !entry.source.eq_ignore_ascii_case(&source)
            || store::verify_payload(&payload, &entry).is_err()
        {
            return false;
        }
        let Ok(relative) = local.path.strip_prefix(plugins) else {
            return false;
        };
        let Some(first) = relative.components().next() else {
            return false;
        };
        let root = plugins.join(first.as_os_str());
        if root == local.path {
            return entry.files.len() == 1
                && entry
                    .files
                    .iter()
                    .any(|file| Path::new(&file.path) == relative && file.sha256 == local.sha256);
        }
        local.path.strip_prefix(&root).is_ok_and(|dll| {
            entry
                .files
                .iter()
                .any(|file| Path::new(&file.path) == dll && file.sha256 == local.sha256)
        }) && store::verify_payload(&root, &entry).is_ok()
    }
}

fn conflict(reason: &str, paths: impl IntoIterator<Item = PathBuf>) -> DependencyState {
    let files = paths
        .into_iter()
        .map(|path| path.display().to_string())
        .collect::<Vec<_>>();
    DependencyState::LocalConflict(format!("{reason} ({})", files.join(", ")))
}

//! Resolves explicit package providers and verifies cached payload equivalence.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use super::{DependencyState, Hub, Profile, profiles};
use crate::{mods, paths, store};

/// Per-solve cache avoiding repeated full directory scans, DLL parses, and runtime hashes.
#[derive(Default)]
pub(super) struct LocalDepCache {
    dlls: Option<Vec<(PathBuf, Option<mods::DllEvidence>)>>,
    scanned: Option<Vec<mods::InstalledMod>>,
    entry_targets: Option<Vec<Option<PathBuf>>>,
    verified_active: Option<Option<Profile>>,
}

impl LocalDepCache {
    fn entry_targets<'a>(
        &'a mut self,
        hub: &Hub,
        profile: &Profile,
        plugins: &Path,
    ) -> &'a [Option<PathBuf>] {
        self.entry_targets.get_or_insert_with(|| {
            profile
                .entries
                .iter()
                .map(|entry| profiles::entry_target(entry, &hub.store, plugins))
                .collect()
        })
    }

    fn dlls<'a>(&'a mut self, plugins: &Path) -> &'a [(PathBuf, Option<mods::DllEvidence>)] {
        self.dlls.get_or_insert_with(|| {
            mods::collect_dlls(plugins)
                .into_iter()
                .map(|path| {
                    let evidence = mods::read_dll_evidence(&path);
                    (path, evidence)
                })
                .collect()
        })
    }

    fn scanned<'a>(&'a mut self, hub: &Hub) -> Option<&'a [mods::InstalledMod]> {
        if self.scanned.is_none() {
            self.scanned = hub.scan_mods().ok();
        }
        self.scanned.as_deref()
    }

    fn entry_deployed(&mut self, hub: &Hub, entry: &profiles::ProfileEntry) -> bool {
        if !entry.enabled {
            return false;
        }
        let active = self.verified_active.get_or_insert_with(|| {
            hub.active_runtime(true)
                .ok()
                .flatten()
                .map(|(_, profile)| profile)
        });
        active
            .as_ref()
            .is_some_and(|profile| profile.entries.iter().any(|candidate| candidate == entry))
    }

    pub(super) fn seed_verified(&mut self, verified: Option<&Profile>) {
        if let Some(profile) = verified {
            self.verified_active = Some(Some(profile.clone()));
        }
    }
}

impl Hub {
    pub(super) fn local_thunderstore_dependency(
        &self,
        package: &str,
        version: &str,
        profile: &Profile,
        plugins: &Path,
    ) -> Option<DependencyState> {
        let mut cache = LocalDepCache::default();
        self.local_thunderstore_dependency_with(package, version, profile, plugins, &mut cache)
    }

    pub(super) fn local_thunderstore_dependency_with(
        &self,
        package: &str,
        version: &str,
        profile: &Profile,
        plugins: &Path,
        cache: &mut LocalDepCache,
    ) -> Option<DependencyState> {
        let Some(identity) = self.catalogs.identities.get(package) else {
            return self.cached_provider_with(package, version, profile, plugins, cache);
        };
        let mut disabled = Vec::new();
        let mut candidates = Vec::new();
        let mut unverified_deployment = Vec::new();
        let targets: Vec<Option<PathBuf>> = cache.entry_targets(self, profile, plugins).to_vec();
        let dlls: Vec<(PathBuf, Option<mods::DllEvidence>)> = cache.dlls(plugins).to_vec();
        for (path, evidence) in dlls {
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
            let managed = profile.entries.iter().zip(&targets).find_map(|(entry, t)| {
                t.as_ref()
                    .is_some_and(|target| {
                        paths::same_target(&path, target) || path.starts_with(target)
                    })
                    .then_some(entry)
            });
            if mods::is_disabled_path(&path) || managed.is_some_and(|entry| !entry.enabled) {
                disabled.push(path);
            } else if managed.is_some_and(|entry| !cache.entry_deployed(self, entry)) {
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
                Some(self.identify_local_dependency(package, path, version, plugins))
            }
            [(path, Some(installed))] => self
                .cached_provider_with(package, version, profile, plugins, cache)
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

    fn cached_provider_with(
        &self,
        package: &str,
        version: &str,
        profile: &Profile,
        plugins: &Path,
        cache: &mut LocalDepCache,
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
        let targets: Vec<Option<PathBuf>> = cache.entry_targets(self, profile, plugins).to_vec();
        let scanned_roots: Vec<PathBuf> = cache
            .scanned(self)?
            .iter()
            .filter(|item| !item.disabled && item.source_path.starts_with(plugins))
            .map(|item| item.source_path.clone())
            .collect();
        let mut found = Vec::new();
        let mut target_index: BTreeMap<&Path, &profiles::ProfileEntry> = BTreeMap::new();
        for (entry, target) in profile.entries.iter().zip(&targets) {
            if let Some(target) = target.as_deref() {
                target_index.insert(target, entry);
            }
        }
        for root in scanned_roots {
            let managed = target_index.get(root.as_path()).copied().or_else(|| {
                profile.entries.iter().zip(&targets).find_map(|(entry, t)| {
                    t.as_ref()
                        .is_some_and(|target| paths::same_target(&root, target))
                        .then_some(entry)
                })
            });
            if managed.is_some_and(|entry| !cache.entry_deployed(self, entry)) {
                continue;
            }
            let path = if root.is_file() {
                if manifest.files.len() != 1
                    || root.file_name() != Path::new(&dll.path).file_name()
                    || store::hash_file(&root).ok().as_ref() != Some(&dll.sha256)
                {
                    continue;
                }
                root
            } else {
                if store::verify_payload(&root, &manifest).is_err() {
                    continue;
                }
                root.join(&dll.path)
            };
            found.push(path);
        }
        match found.as_slice() {
            [] => None,
            [local] => Some(DependencyState::VerifiedLocal(local.clone())),
            _ => Some(conflict(
                "Multiple matching cached package providers",
                found,
            )),
        }
    }

    fn identify_local_dependency(
        &self,
        package: &str,
        path: &Path,
        version: &str,
        plugins: &Path,
    ) -> DependencyState {
        let Ok(sha256) = store::hash_file(path) else {
            return conflict(
                "Cannot read the provider DLL for verification",
                [path.to_owned()],
            );
        };
        if self.matches_cached_provider(package, path, &sha256, version, plugins) {
            DependencyState::VerifiedLocal(path.to_owned())
        } else {
            DependencyState::LocalCandidate(path.to_owned())
        }
    }

    fn matches_cached_provider(
        &self,
        package: &str,
        path: &Path,
        sha256: &str,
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
        let Ok(relative) = path.strip_prefix(plugins) else {
            return false;
        };
        let Some(first) = relative.components().next() else {
            return false;
        };
        let root = plugins.join(first.as_os_str());
        if root == path {
            return entry.files.len() == 1
                && entry
                    .files
                    .iter()
                    .any(|file| Path::new(&file.path) == relative && file.sha256 == sha256);
        }
        path.strip_prefix(&root).is_ok_and(|dll| {
            entry
                .files
                .iter()
                .any(|file| Path::new(&file.path) == dll && file.sha256 == sha256)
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

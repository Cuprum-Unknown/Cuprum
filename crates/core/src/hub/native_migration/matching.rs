//! Layered CUR / Thunderstore identity matching for scanned native plugins.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

use serde::Deserialize;

use super::scan::{ScannedNativeUnit, strip_plugin_suffix};
use super::{Hub, MigrationIdentityMatch, MigrationRemoteTarget};
use crate::catalogs::PackageIdentity;
use crate::cur::{self, RepoSummary};
use crate::mods;
use crate::thunderstore;

pub(super) struct MatcherContext {
    identities: Vec<PackageIdentity>,
    store_by_sha: BTreeMap<String, MigrationRemoteTarget>,
    store_by_guid: BTreeMap<String, MigrationRemoteTarget>,
    cur_packages: Vec<RepoSummary>,
    ts_packages: Vec<thunderstore::Package>,
}

impl Hub {
    pub(super) fn build_matcher_context(&self) -> MatcherContext {
        let identities = load_package_identities(&self.app_data);
        let mut store_by_sha = BTreeMap::new();
        let mut store_by_guid = BTreeMap::new();

        if let Ok(items) = self.store.list() {
            for item in items {
                let Some(entry) = self.store.read_entry(&item.mod_id, &item.version) else {
                    continue;
                };
                let target = if cur::valid_id(&entry.source) {
                    MigrationRemoteTarget::Cur {
                        id: entry.source.clone(),
                        name: item.mod_id.clone(),
                        version: Some(item.version.clone()),
                    }
                } else if let Some(full_name) =
                    entry.source.strip_prefix(thunderstore::SOURCE_PREFIX)
                {
                    let name = full_name
                        .split_once('-')
                        .map_or(full_name, |(_, name)| name)
                        .to_owned();
                    MigrationRemoteTarget::Thunderstore {
                        full_name: full_name.to_owned(),
                        name,
                        version: Some(item.version.clone()),
                    }
                } else {
                    continue;
                };
                let payload = self.store.resolve(&item.mod_id, &item.version);
                for file in &entry.files {
                    if !file.path.to_ascii_lowercase().ends_with(".dll") {
                        continue;
                    }
                    store_by_sha
                        .entry(file.sha256.to_ascii_lowercase())
                        .or_insert_with(|| target.clone());
                    if let Some(root) = payload.as_deref()
                        && let Some((_, Some(guid))) = mods::read_identity(&root.join(&file.path))
                    {
                        store_by_guid
                            .entry(guid.to_ascii_lowercase())
                            .or_insert_with(|| target.clone());
                    }
                }
            }
        }

        let registry = self.cur_registry();
        let mut cur_packages = registry
            .cached_catalog()
            .ok()
            .flatten()
            .map(|catalog| catalog.packages().to_vec())
            .unwrap_or_default();
        for source in self.settings.cur_sources.iter().filter(|s| s.enabled) {
            if let Ok(Some(catalog)) = registry.cached_repo_catalog(&source.id) {
                cur_packages.extend(catalog.packages().iter().cloned());
            }
        }

        let ts_packages = self
            .cached_thunderstore_packages()
            .map(|arc| arc.as_ref().clone())
            .unwrap_or_default();

        MatcherContext {
            identities,
            store_by_sha,
            store_by_guid,
            cur_packages,
            ts_packages,
        }
    }

    pub(super) fn match_native_unit(
        &self,
        unit: &ScannedNativeUnit,
        ctx: &MatcherContext,
    ) -> MigrationIdentityMatch {
        // 1. Strong: package_identities.json (GUID + DLL)
        for (dll_name, guid, _) in &unit.dlls {
            if let Some(guid) = guid
                && let Some(identity) = ctx.identities.iter().find(|id| {
                    id.guid.eq_ignore_ascii_case(guid) && id.dll.eq_ignore_ascii_case(dll_name)
                })
            {
                let name = identity
                    .id
                    .split_once('-')
                    .map_or(identity.id.as_str(), |(_, n)| n)
                    .to_owned();
                return MigrationIdentityMatch::Strong {
                    target: MigrationRemoteTarget::Thunderstore {
                        full_name: identity.id.clone(),
                        name,
                        version: None,
                    },
                    reason: format!("package_identities GUID {guid} + {dll_name}"),
                };
            }
        }

        // 2. Strong: local Store v2 TS/CUR entry (SHA-256 or GUID)
        for (_, _, sha) in &unit.dlls {
            if let Some(sha) = sha
                && let Some(target) = ctx.store_by_sha.get(&sha.to_ascii_lowercase())
            {
                return MigrationIdentityMatch::Strong {
                    target: target.clone(),
                    reason: "exact Store SHA-256 match".to_owned(),
                };
            }
        }
        for (_, guid, _) in &unit.dlls {
            if let Some(guid) = guid
                && let Some(target) = ctx.store_by_guid.get(&guid.to_ascii_lowercase())
            {
                return MigrationIdentityMatch::Strong {
                    target: target.clone(),
                    reason: format!("Store GUID match ({guid})"),
                };
            }
        }

        // 3. Candidate: normalized name / DLL stem / UniversalMetadataCache -> unique CUR (preferred) or TS
        let mut keys = BTreeSet::new();
        insert_norm_key(&mut keys, &unit.display_name);
        insert_norm_key(&mut keys, strip_plugin_suffix(&unit.name));
        for (dll_name, guid, sha) in &unit.dlls {
            insert_norm_key(&mut keys, strip_plugin_suffix(dll_name));
            for meta in self.metadata.iter() {
                let matched_meta = guid.as_deref().is_some_and(|g| {
                    meta.plugin_guid()
                        .is_some_and(|mg| mg.eq_ignore_ascii_case(g))
                        || meta
                            .bepinex_plugins
                            .keys()
                            .any(|k| k.eq_ignore_ascii_case(g))
                }) || sha.as_deref().is_some_and(|s| {
                    meta.dll_sha256s
                        .values()
                        .any(|ms| ms.eq_ignore_ascii_case(s))
                }) || meta
                    .dll_names
                    .iter()
                    .any(|dn| dn.eq_ignore_ascii_case(dll_name));
                if matched_meta {
                    insert_norm_key(&mut keys, &meta.name);
                }
            }
        }

        let cur_hits: Vec<&RepoSummary> = ctx
            .cur_packages
            .iter()
            .filter(|pkg| {
                let slug = pkg.id.rsplit('/').next().unwrap_or(&pkg.id);
                keys.contains(&normalize_key(&pkg.name)) || keys.contains(&normalize_key(slug))
            })
            .collect();
        if let [pkg] = cur_hits.as_slice() {
            return MigrationIdentityMatch::Candidate {
                target: MigrationRemoteTarget::Cur {
                    id: pkg.id.clone(),
                    name: pkg.name.clone(),
                    version: pkg.latest_version.clone(),
                },
                reason: "unique CUR catalog name match".to_owned(),
            };
        }

        let ts_hits: Vec<&thunderstore::Package> = ctx
            .ts_packages
            .iter()
            .filter(|pkg| {
                keys.contains(&normalize_key(&pkg.name))
                    || keys.contains(&normalize_key(&pkg.full_name))
            })
            .collect();
        if let [pkg] = ts_hits.as_slice() {
            return MigrationIdentityMatch::Candidate {
                target: MigrationRemoteTarget::Thunderstore {
                    full_name: pkg.full_name.clone(),
                    name: pkg.name.clone(),
                    version: pkg.versions.first().map(|v| v.version_number.clone()),
                },
                reason: "unique Thunderstore catalog name match".to_owned(),
            };
        }

        MigrationIdentityMatch::None
    }
}

fn load_package_identities(app_data: &Path) -> Vec<PackageIdentity> {
    #[derive(Deserialize)]
    struct Doc {
        packages: Vec<PackageIdentity>,
    }
    let override_path = app_data.join("Catalogs/package_identities.json");
    if let Ok(text) = fs::read_to_string(&override_path)
        && let Ok(doc) = serde_json::from_str::<Doc>(&text)
    {
        return doc.packages;
    }
    serde_json::from_str::<Doc>(include_str!("../../catalogs/package_identities.json"))
        .map(|doc| doc.packages)
        .unwrap_or_default()
}

fn normalize_key(value: &str) -> String {
    value
        .chars()
        .filter(|ch| ch.is_ascii_alphanumeric())
        .map(|ch| ch.to_ascii_lowercase())
        .collect()
}

fn insert_norm_key(keys: &mut BTreeSet<String>, value: &str) {
    let norm = normalize_key(value);
    if norm.len() >= 3 {
        keys.insert(norm);
    }
}

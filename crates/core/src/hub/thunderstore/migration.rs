use super::*;
use crate::{mods, paths, profiles::ProfileEntry};

impl Hub {
    /// Resolves all unique Thunderstore migration candidates in a single pass for browse UI badges.
    pub fn thunderstore_migration_candidates(
        &self,
        packages: &[Package],
        items: &[mods::InstalledMod],
    ) -> std::collections::BTreeMap<String, mods::InstalledMod> {
        let mut result = std::collections::BTreeMap::new();
        let Some((_, profile)) = self.active_profile() else {
            return result;
        };
        let Ok(plugins) = self.plugins_dir() else {
            return result;
        };
        let verified = std::cell::LazyCell::new(|| {
            self.active_runtime_lightweight()
                .is_ok_and(|active| active.is_some_and(|(_, current)| current == profile))
        });
        let enabled_targets: Vec<(&ProfileEntry, PathBuf)> = profile
            .entries
            .iter()
            .filter(|entry| entry.enabled && entry.source.is_some())
            .filter_map(|entry| {
                let target = profiles::entry_target(entry, &self.store, &plugins)?;
                Some((entry, target))
            })
            .collect();
        if enabled_targets.is_empty() {
            return result;
        }
        for package in packages {
            let Some(identity) = self.catalogs.identities.get(&package.full_name) else {
                continue;
            };
            let mut candidates = enabled_targets
                .iter()
                .filter(|(entry, _)| {
                    entry
                        .source
                        .as_deref()
                        .is_some_and(|source| identity.replaces(source))
                })
                .filter_map(|(_, target)| {
                    if !*verified {
                        return None;
                    }
                    let item = items
                        .iter()
                        .find(|item| paths::same_target(&item.source_path, target))?;
                    let guid_matches = item
                        .guid
                        .as_deref()
                        .is_some_and(|guid| guid.eq_ignore_ascii_case(&identity.guid))
                        || item.dll_paths.iter().any(|dll| {
                            mods::read_identity(dll)
                                .and_then(|(_, guid)| guid)
                                .is_some_and(|guid| guid.eq_ignore_ascii_case(&identity.guid))
                        });
                    guid_matches.then(|| item.clone())
                });
            if let Some(candidate) = candidates.next()
                && candidates.next().is_none()
            {
                result.insert(package.full_name.to_ascii_lowercase(), candidate);
            }
        }
        result
    }

    pub fn thunderstore_migration_candidate(
        &self,
        package: &str,
        items: &[mods::InstalledMod],
    ) -> Option<mods::InstalledMod> {
        let identity = self.catalogs.identities.get(package)?;
        let (_, profile) = self.active_profile()?;
        let plugins = self.plugins_dir().ok()?;
        let mut candidates = profile
            .entries
            .iter()
            .filter(|entry| {
                entry.enabled
                    && entry
                        .source
                        .as_deref()
                        .is_some_and(|source| identity.replaces(source))
            })
            .filter_map(|entry| {
                let target = profiles::entry_target(entry, &self.store, &plugins)?;
                if !self.thunderstore_entry_deployed(entry, &plugins) {
                    return None;
                }
                let item = items
                    .iter()
                    .find(|item| paths::same_target(&item.source_path, &target))?;
                item.dll_paths
                    .iter()
                    .any(|dll| {
                        mods::read_identity(dll)
                            .and_then(|(_, guid)| guid)
                            .is_some_and(|guid| guid.eq_ignore_ascii_case(&identity.guid))
                    })
                    .then(|| item.clone())
            });
        let candidate = candidates.next()?;
        candidates.next().is_none().then_some(candidate)
    }

    pub(super) fn bind_thunderstore_migration(
        &self,
        plan: &mut PackagePlan,
        profile: &Profile,
        plugins: &Path,
    ) -> Result<(), HubError> {
        let id = plan
            .source
            .strip_prefix(SOURCE_PREFIX)
            .ok_or_else(|| plan_error("Invalid source".into()))?;
        let identity = self
            .catalogs
            .identities
            .get(id)
            .ok_or_else(|| plan_error(format!("No explicit migration mapping for {id}")))?;
        if profile
            .entries
            .iter()
            .any(|entry| entry.mod_id.eq_ignore_ascii_case(&plan.mod_id))
        {
            return Err(plan_error(format!("{id} already belongs to this profile")));
        }
        let mut candidates = profile.entries.iter().filter(|entry| {
            entry.enabled
                && entry
                    .source
                    .as_deref()
                    .is_some_and(|source| identity.replaces(source))
        });
        let old = candidates
            .next()
            .filter(|_| candidates.next().is_none())
            .ok_or_else(|| plan_error(format!("No unique enabled replacement for {id}")))?;
        let previous = self.validate_migration_payload(plan, old, plugins, identity)?;
        plan.warnings.push(format!(
            "Switch source: {}@{} → {}@{}; replace {}. Previous Store version retained.",
            old.source.as_deref().unwrap_or("unknown"),
            old.version,
            id,
            plan.version,
            previous.display()
        ));
        plan.managed_previous = Some(previous);
        plan.replacement = Some(old.clone());
        Ok(())
    }

    fn validate_migration_payload(
        &self,
        plan: &PackagePlan,
        old: &ProfileEntry,
        plugins: &Path,
        identity: &crate::catalogs::PackageIdentity,
    ) -> Result<PathBuf, HubError> {
        let previous = profiles::entry_target(old, &self.store, plugins)
            .ok_or_else(|| plan_error("Missing previous deployment".into()))?;
        if !paths::same_target(&previous, &plan.target)
            || !self.thunderstore_entry_deployed(old, plugins)
        {
            return Err(plan_error(format!(
                "Migration requires a verified same-target deployment: {}",
                previous.display()
            )));
        }
        let old_dlls = mods::collect_dlls(&previous);
        let old_dlls = if previous.is_file() {
            vec![previous.clone()]
        } else {
            old_dlls
        };
        let new_dlls: Vec<_> = plan
            .files
            .iter()
            .filter(|file| install::is_dll_file(&file.relative))
            .map(|file| file.staged.clone())
            .collect();
        for dlls in [&old_dlls, &new_dlls] {
            if dlls.len() != 1
                || !mods::read_dll_evidence(&dlls[0]).is_some_and(|evidence| {
                    evidence
                        .plugin_guid
                        .as_deref()
                        .is_some_and(|guid| guid.eq_ignore_ascii_case(&identity.guid))
                        && evidence
                            .plugin_version
                            .as_deref()
                            .is_some_and(|version| identity.provides(&plan.version, version))
                })
            {
                return Err(plan_error(format!(
                    "Migration requires one matching plugin GUID and explicitly equivalent version: {}",
                    identity.guid
                )));
            }
        }
        Ok(previous)
    }

    pub(super) fn check_thunderstore_migration(
        &self,
        plan: &PackagePlan,
        plugins: &Path,
    ) -> Result<(), HubError> {
        self.require_generation_deployment()?;
        let profile = self.profile_for_planning()?;
        let mut expected = plan.clone();
        expected.replacement = None;
        expected.managed_previous = None;
        expected.warnings.clear();
        self.bind_thunderstore_migration(&mut expected, &profile, plugins)?;
        if expected.replacement != plan.replacement
            || expected.managed_previous != plan.managed_previous
            || expected.warnings != plan.warnings
        {
            return Err(profiles::ProfileError::PlanChanged.into());
        }
        Ok(())
    }
}

impl Hub {
    pub(in crate::hub) fn check_identity_conflicts(
        &self,
        plan: &PackagePlan,
        items: &[mods::InstalledMod],
    ) -> Result<(), HubError> {
        let identity = self.catalogs.identities.for_alias(&plan.source);
        let Some(id) = plan
            .source
            .strip_prefix(SOURCE_PREFIX)
            .or_else(|| identity.map(|entry| entry.id.as_str()))
        else {
            return Ok(());
        };
        if let Some(identity) = identity
            && !plan.files.iter().any(|file| {
                install::is_dll_file(&file.relative)
                    && mods::read_identity(&file.staged)
                        .and_then(|(_, guid)| guid)
                        .is_some_and(|guid| guid.eq_ignore_ascii_case(&identity.guid))
            })
        {
            return Err(plan_error(format!(
                "Source {} does not contain the expected plugin {}",
                plan.source, identity.guid
            )));
        }
        for conflict in self.catalogs.identities.conflicting(id) {
            if let Some(item) =
                items
                    .iter()
                    .filter(|item| {
                        !item.disabled
                            && !plan.previous.as_ref().is_some_and(|previous| {
                                paths::same_target(previous, &item.source_path)
                            })
                            && !plan.managed_previous.as_ref().is_some_and(|previous| {
                                paths::same_target(previous, &item.source_path)
                            })
                    })
                    .find(|item| {
                        item.thunderstore_package
                            .as_deref()
                            .is_some_and(|id| id.eq_ignore_ascii_case(&conflict.id))
                            || item.dll_paths.iter().any(|path| {
                                mods::read_identity(path)
                                    .and_then(|(_, guid)| guid)
                                    .is_some_and(|guid| guid.eq_ignore_ascii_case(&conflict.guid))
                            })
                    })
            {
                return Err(plan_error(format!(
                    "{id} conflicts with {} at {}",
                    conflict.id,
                    item.source_path.display()
                )));
            }
        }
        Ok(())
    }
}

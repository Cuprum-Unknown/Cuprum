use super::*;
use crate::profiles::ProfileEntry;
use crate::version::HubVersion;

impl Hub {
    pub(super) fn thunderstore_update_entry<'a>(
        &self,
        package: &Package,
        number: &str,
        profile: &'a Profile,
        plugins: &Path,
    ) -> Result<Option<&'a ProfileEntry>, HubError> {
        let Some(entry) = profile
            .entries
            .iter()
            .find(|entry| entry.mod_id.eq_ignore_ascii_case(&package.mod_id()))
        else {
            return Ok(None);
        };
        self.validate_thunderstore_replacement(
            entry,
            &package.full_name,
            number,
            profile,
            plugins,
        )?;
        Ok(Some(entry))
    }

    fn validate_thunderstore_replacement(
        &self,
        entry: &ProfileEntry,
        id: &str,
        number: &str,
        profile: &Profile,
        plugins: &Path,
    ) -> Result<PathBuf, HubError> {
        if !self.thunderstore_entry_matches(entry, id)
            || !HubVersion::parse(number)
                .zip(HubVersion::parse(&entry.version))
                .is_some_and(|(new, old)| new > old)
        {
            return Err(plan_error(format!(
                "{id}@{number} is not a newer release of the installed package ({})",
                entry.version
            )));
        }
        let target = profiles::entry_target(entry, &self.store, plugins)
            .ok_or_else(|| plan_error(format!("Missing stored deployment for {id}")))?;
        if (entry.enabled && !self.thunderstore_entry_deployed(entry, plugins))
            || (!entry.enabled && (target.symlink_metadata().is_ok()))
        {
            return Err(plan_error(format!(
                "Cannot verify deployment at {}",
                target.display()
            )));
        }
        for dependent in &profile.entries {
            if dependent.mod_id == entry.mod_id {
                continue;
            }
            for dependency in &dependent.dependencies {
                if thunderstore::dependency(dependency).is_some_and(|(package, version)| {
                    package.eq_ignore_ascii_case(id) && version != number
                }) {
                    return Err(plan_error(format!(
                        "{} requires {dependency}; cannot update {id} to {number}",
                        dependent.mod_id
                    )));
                }
            }
        }
        Ok(target)
    }

    pub(super) fn bind_thunderstore_update(
        &self,
        plan: &mut PackagePlan,
        profile: &Profile,
        plugins: &Path,
    ) -> Result<(), HubError> {
        let Some(entry) = profile
            .entries
            .iter()
            .find(|entry| entry.mod_id == plan.mod_id)
        else {
            return Ok(());
        };
        let id = plan
            .source
            .strip_prefix(SOURCE_PREFIX)
            .ok_or_else(|| plan_error("Invalid source".into()))?;
        let previous =
            self.validate_thunderstore_replacement(entry, id, &plan.version, profile, plugins)?;
        plan.warnings.push(format!(
            "Update {}@{} to {} ({}): {}",
            id,
            entry.version,
            plan.version,
            if entry.enabled { "enabled" } else { "disabled" },
            previous.display()
        ));
        plan.managed_previous = Some(previous);
        Ok(())
    }

    pub(super) fn check_thunderstore_update(
        &self,
        plan: &PackagePlan,
        plugins: &Path,
    ) -> Result<(), HubError> {
        self.require_generation_deployment()?;
        let profile = self.profile_for_planning()?;
        let mut expected = plan.clone();
        expected.managed_previous = None;
        expected.warnings.clear();
        self.bind_thunderstore_update(&mut expected, &profile, plugins)?;
        if expected.managed_previous != plan.managed_previous || expected.warnings != plan.warnings
        {
            return Err(profiles::ProfileError::PlanChanged.into());
        }
        if plan.target.parent() != Some(plugins) {
            return Err(profiles::ProfileError::PlanChanged.into());
        }

        if plan.managed_previous.as_ref() != Some(&plan.target) {
            let name = plan
                .target
                .file_name()
                .and_then(|name| name.to_str())
                .ok_or_else(|| plan_error("Invalid target".into()))?;
            if crate::paths::find_child(plugins, name).is_some() {
                return Err(plan_error(format!(
                    "{} already exists",
                    plan.target.display()
                )));
            }
        }
        Ok(())
    }
}

impl Hub {
    pub(in crate::hub) fn annotate_thunderstore_versions(
        &self,
        plugins: &Path,
        items: &mut [crate::mods::InstalledMod],
    ) {
        let Some((_, profile)) = self.active_profile() else {
            return;
        };
        if !profile.entries.iter().any(|e| {
            e.source
                .as_deref()
                .is_some_and(|s| s.starts_with(SOURCE_PREFIX))
        }) {
            return;
        }
        // Each runtime verification hashes the entire deployment. Share it only
        // within this scan, never across mutations or subsequent scans.
        let verified = std::cell::LazyCell::new(|| {
            self.active_runtime(true)
                .is_ok_and(|active| active.is_some_and(|(_, current)| current == profile))
        });
        let catalogue = self.thunderstore_catalogue().cached().unwrap_or_default();
        for entry in &profile.entries {
            let Some(id) = entry
                .source
                .as_deref()
                .and_then(|s| s.strip_prefix(SOURCE_PREFIX))
            else {
                continue;
            };
            let Some(target) = profiles::entry_target(entry, &self.store, plugins) else {
                continue;
            };
            let Some(item) = items
                .iter_mut()
                .find(|item| crate::paths::same_target(&item.source_path, &target))
            else {
                continue;
            };
            item.thunderstore_package = Some(id.to_owned());
            item.installed_version = Some(entry.version.clone());
            let package = catalogue
                .iter()
                .find(|p| p.full_name.eq_ignore_ascii_case(id));
            item.thunderstore_deprecated = package.is_some_and(|p| p.is_deprecated);
            item.expected_version = package
                .and_then(|p| p.versions.first())
                .map(|v| v.version_number.clone());
            item.expected_modified_at = None;
            item.status = if item.disabled {
                crate::mods::ModStatus::Disabled
            } else if !entry.enabled || !*verified {
                crate::mods::ModStatus::Unknown
            } else {
                match HubVersion::parse(&entry.version)
                    .zip(item.expected_version.as_deref().and_then(HubVersion::parse))
                {
                    Some((old, new)) if old < new => crate::mods::ModStatus::OutOfDate,
                    Some(_) => crate::mods::ModStatus::UpToDate,
                    None => crate::mods::ModStatus::Unknown,
                }
            };
        }
    }
}

impl Hub {
    pub(super) fn check_reverse_plugin_dependencies(
        &self,
        previous: &Path,
        before: &[crate::mods::InstalledMod],
        after: &[crate::mods::InstalledMod],
    ) -> Result<(), HubError> {
        for item in before.iter().filter(|item| {
            !item.disabled && !crate::paths::same_target(&item.source_path, previous)
        }) {
            let mut requirements = self.catalogs.dependencies.requirements_for(&[&item.name]);
            requirements.extend(item.declared_dependencies.clone());
            let existing = crate::mods::check_requirements(&requirements, before);
            let new = crate::mods::check_requirements(&requirements, after);
            let regressions: Vec<_> = new
                .into_iter()
                .filter(|issue| !existing.contains(issue))
                .collect();
            if !regressions.is_empty() {
                return Err(HubError::Dependencies(regressions));
            }
        }
        Ok(())
    }
}

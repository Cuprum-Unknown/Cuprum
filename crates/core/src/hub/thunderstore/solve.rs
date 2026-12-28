//! Read-only joint upgrade preview with conservative local-provider evidence.
use super::*;
use crate::transactions::{
    TransactionPlan, solver,
    universe::{CandidateUniverse, ExactRequirement, VerifiedProvider},
};
use std::collections::{BTreeMap, BTreeSet};

impl Hub {
    pub fn preview_thunderstore_transaction(
        &self,
        package: &str,
        version: &str,
    ) -> Result<TransactionPlan, HubError> {
        let catalogue = self
            .thunderstore_catalogue()
            .cached()
            .map_err(HubError::Io)?;
        let plugins = self.plugins_dir()?;
        let profile = self.profile_for_planning()?;
        self.check_transaction_deployment(&profile)?;
        self.solve_thunderstore_snapshot(package, version, &catalogue, &plugins, &profile)
    }

    pub fn preview_compatible_thunderstore(
        &self,
        package: &str,
        version: &str,
    ) -> Result<Option<TransactionPlan>, HubError> {
        use crate::version::HubVersion;

        let catalogue = self
            .thunderstore_catalogue()
            .cached()
            .map_err(HubError::Io)?;
        let plugins = self.plugins_dir()?;
        let profile = self.profile_for_planning()?;
        self.check_transaction_deployment(&profile)?;
        let mut alternatives = catalogue
            .iter()
            .find(|candidate| candidate.full_name.eq_ignore_ascii_case(package))
            .into_iter()
            .flat_map(|candidate| &candidate.versions)
            .filter(|candidate| candidate.version_number != version)
            .filter_map(|candidate| {
                Some((
                    HubVersion::parse(&candidate.version_number)?,
                    candidate.version_number.as_str(),
                ))
            })
            .collect::<Vec<_>>();
        alternatives.sort_unstable_by(|a, b| b.cmp(a));
        for candidate in std::iter::once(version).chain(
            alternatives
                .into_iter()
                .take(12)
                .map(|(_, version)| version),
        ) {
            match self
                .solve_thunderstore_snapshot(package, candidate, &catalogue, &plugins, &profile)
            {
                Ok(plan)
                    if plan.pending_mismatches().next().is_none()
                        && plan.changes.iter().any(|change| {
                            change.action != crate::transactions::PackageAction::Keep
                        }) =>
                {
                    return Ok(Some(plan));
                }
                Ok(_) | Err(HubError::DependencyResolution(solver::SolveError::Conflict(_))) => {}
                Err(error) => return Err(error),
            }
        }
        Ok(None)
    }

    fn check_transaction_deployment(&self, profile: &Profile) -> Result<(), HubError> {
        if profile.entries.iter().any(|entry| {
            entry.enabled
                && entry
                    .source
                    .as_deref()
                    .is_some_and(|source| source.starts_with(SOURCE_PREFIX))
        }) && self
            .active_runtime(true)?
            .as_ref()
            .map(|(_, current)| current)
            != Some(profile)
        {
            return Err(profiles::ProfileError::PlanChanged.into());
        }
        Ok(())
    }

    fn solve_thunderstore_snapshot(
        &self,
        package: &str,
        version: &str,
        catalogue: &[Package],
        plugins: &Path,
        profile: &Profile,
    ) -> Result<TransactionPlan, HubError> {
        let requested =
            ExactRequirement::parse(&format!("{package}-{version}")).map_err(plan_error)?;
        let mut catalogue = catalogue.to_vec();
        let external =
            self.transaction_external_providers(profile, plugins, &mut catalogue, &requested)?;
        let mut universe = CandidateUniverse::build(
            profile,
            &catalogue,
            vec![requested],
            external,
            &self.catalogs.identities,
        )
        .map_err(plan_error)?;
        universe.bepinex_version = self
            .bepinex_status()
            .ok()
            .and_then(|status| crate::cur::bepinex_version_triplet(&status));
        let mut plan = solver::preview(universe).map_err(HubError::DependencyResolution)?;
        plan.request = Some((package.to_owned(), version.to_owned()));
        plan.unmanaged = self.unmanaged_plugins()?;
        plan.deployment_context = Some((plugins.to_owned(), self.store.root().to_owned()));
        plan.generation_active = self.generation_active()?;
        Ok(plan)
    }

    fn transaction_external_providers(
        &self,
        profile: &Profile,
        plugins: &Path,
        catalogue: &mut Vec<Package>,
        requested: &ExactRequirement,
    ) -> Result<Vec<VerifiedProvider>, HubError> {
        let mut requirements = BTreeSet::new();
        requirements.insert(format!("{}-{}", requested.package, requested.version));
        for entry in profile.entries.iter().filter(|entry| entry.enabled) {
            if entry
                .source
                .as_deref()
                .is_some_and(|source| source.starts_with(SOURCE_PREFIX))
            {
                requirements.extend(entry.dependencies.iter().cloned());
            }
        }
        for package in catalogue.iter() {
            for version in &package.versions {
                requirements.extend(version.dependencies.iter().cloned());
            }
        }
        let mut blocked = BTreeSet::new();
        let mut external = BTreeMap::<String, VerifiedProvider>::new();
        let runtime_ready = satisfies_bepinex_pack(&self.bepinex_status()?);
        for raw in requirements {
            let requirement = ExactRequirement::parse(&raw).map_err(plan_error)?;
            if requirement.package.eq_ignore_ascii_case(BEPINEX_PACK) {
                blocked.insert(requirement.package.clone());
                if requirement.version == BEPINEX_PACK_VERSION && runtime_ready {
                    external.insert(
                        requirement.package.clone(),
                        VerifiedProvider {
                            requirement,
                            evidence: "Verified Mono BepInEx 5 runtime".into(),
                        },
                    );
                }
                continue;
            }
            if profile
                .entries
                .iter()
                .any(|entry| self.thunderstore_entry_matches(entry, &requirement.package))
            {
                continue;
            }
            if self.generation_active()?
                && self.verified_profile_provider(
                    profile,
                    &requirement.package,
                    &requirement.version,
                )
            {
                blocked.insert(requirement.package.clone());
                if external
                    .get(&requirement.package)
                    .is_some_and(|other| other.requirement != requirement)
                {
                    return Err(plan_error(format!(
                        "Ambiguous verified provider versions for {}",
                        requirement.package
                    )));
                }
                external.insert(
                    requirement.package.clone(),
                    VerifiedProvider {
                        requirement,
                        evidence: "Verified managed source alias and plugin version".into(),
                    },
                );
                continue;
            }
            match self.local_thunderstore_dependency(
                &requirement.package,
                &requirement.version,
                profile,
                plugins,
            ) {
                Some(DependencyState::VerifiedLocal(local)) => {
                    blocked.insert(requirement.package.clone());
                    if external
                        .get(&requirement.package)
                        .is_some_and(|other| other.requirement != requirement)
                    {
                        return Err(plan_error(format!(
                            "Ambiguous verified provider versions for {}",
                            requirement.package
                        )));
                    }
                    external.insert(
                        requirement.package.clone(),
                        VerifiedProvider {
                            requirement,
                            evidence: local.display().to_string(),
                        },
                    );
                }
                Some(DependencyState::LocalCandidate(_) | DependencyState::LocalConflict(_)) => {
                    blocked.insert(requirement.package.clone());
                }
                _ => {}
            }
        }
        blocked.insert(BEPINEX_PACK.to_ascii_lowercase());
        catalogue.retain(|package| !blocked.contains(&package.full_name.to_ascii_lowercase()));
        Ok(external.into_values().collect())
    }
}

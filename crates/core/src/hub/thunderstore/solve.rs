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
        let requested =
            ExactRequirement::parse(&format!("{package}-{version}")).map_err(plan_error)?;
        let mut catalogue = self
            .thunderstore_catalogue()
            .cached()
            .map_err(HubError::Io)?;
        let plugins = self.plugins_dir()?;
        let profile = packages::active_or_default(&self.profiles, &self.links)?;
        for entry in &profile.entries {
            if entry.enabled
                && entry
                    .source
                    .as_deref()
                    .is_some_and(|source| source.starts_with(SOURCE_PREFIX))
                && !self.thunderstore_entry_deployed(entry, &plugins)
            {
                return Err(plan_error(format!(
                    "Cannot verify existing deployment {}",
                    entry.mod_id
                )));
            }
        }
        let external =
            self.transaction_external_providers(&profile, &plugins, &mut catalogue, &requested)?;
        let universe = CandidateUniverse::build(
            &profile,
            &catalogue,
            vec![requested],
            external,
            &self.catalogs.identities,
        )
        .map_err(plan_error)?;
        let mut plan = solver::solve(&universe).map_err(plan_error)?;
        plan.request = Some((package.to_owned(), version.to_owned()));
        plan.deployment_context = Some((plugins, self.store.root().to_owned()));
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
                            evidence: local.path.display().to_string(),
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

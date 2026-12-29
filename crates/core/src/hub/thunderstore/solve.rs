//! Read-only joint upgrade preview with conservative local-provider evidence.
use super::local_dependency::LocalDepCache;
use super::*;
use crate::transactions::{
    TransactionPlan, solver,
    universe::{CandidateUniverse, ExactRequirement, VerifiedProvider},
};
use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};

impl Hub {
    pub fn preview_thunderstore_transaction(
        &self,
        package: &str,
        version: &str,
    ) -> Result<TransactionPlan, HubError> {
        self.preview_thunderstore_transaction_verified(package, version, None)
            .map(|(plan, _)| plan)
    }

    pub(super) fn preview_thunderstore_transaction_verified(
        &self,
        package: &str,
        version: &str,
        already_verified: Option<&(String, Profile)>,
    ) -> Result<(TransactionPlan, Option<(String, Profile)>), HubError> {
        let catalogue = self.cached_thunderstore_packages().map_err(HubError::Io)?;
        let plugins = self.plugins_dir()?;
        let profile = self.profile_for_planning()?;
        let verified = self.check_transaction_deployment(&profile, already_verified)?;
        let plan = self.solve_thunderstore_snapshot(
            package,
            version,
            &catalogue,
            &plugins,
            &profile,
            verified.as_ref().map(|(_, p)| p),
        )?;
        Ok((plan, verified))
    }

    pub fn preview_compatible_thunderstore(
        &self,
        package: &str,
        version: &str,
    ) -> Result<Option<TransactionPlan>, HubError> {
        use crate::version::HubVersion;

        let catalogue = self.cached_thunderstore_packages().map_err(HubError::Io)?;
        let plugins = self.plugins_dir()?;
        let profile = self.profile_for_planning()?;
        let verified = self.check_transaction_deployment(&profile, None)?;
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
            match self.solve_thunderstore_snapshot(
                package,
                candidate,
                &catalogue,
                &plugins,
                &profile,
                verified.as_ref().map(|(_, p)| p),
            ) {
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

    fn check_transaction_deployment(
        &self,
        profile: &Profile,
        already_verified: Option<&(String, Profile)>,
    ) -> Result<Option<(String, Profile)>, HubError> {
        let needs_check = profile.entries.iter().any(|entry| {
            entry.enabled
                && entry
                    .source
                    .as_deref()
                    .is_some_and(|source| source.starts_with(SOURCE_PREFIX))
        });
        if let Some(verified) = already_verified {
            let current = self.active_runtime(false)?;
            if current.as_ref() != Some(verified)
                || (needs_check && current.as_ref().map(|(_, p)| p) != Some(profile))
            {
                return Err(profiles::ProfileError::PlanChanged.into());
            }
            return Ok(current);
        }
        if needs_check {
            let active = self.active_runtime(true)?;
            if active.as_ref().map(|(_, current)| current) != Some(profile) {
                return Err(profiles::ProfileError::PlanChanged.into());
            }
            return Ok(active);
        }
        Ok(None)
    }

    fn solve_thunderstore_snapshot(
        &self,
        package: &str,
        version: &str,
        catalogue: &[Package],
        plugins: &Path,
        profile: &Profile,
        verified_profile: Option<&Profile>,
    ) -> Result<TransactionPlan, HubError> {
        let requested =
            ExactRequirement::parse(&format!("{package}-{version}")).map_err(plan_error)?;
        let generation_active = self.generation_active()?;
        let bepinex_status = self.bepinex_status()?;
        let mut catalogue = catalogue.to_vec();
        let external = self.transaction_external_providers(
            profile,
            plugins,
            &mut catalogue,
            &requested,
            generation_active,
            &bepinex_status,
            verified_profile,
        )?;
        let mut universe = CandidateUniverse::build(
            profile,
            &catalogue,
            vec![requested],
            external,
            &self.catalogs.identities,
        )
        .map_err(plan_error)?;
        universe.bepinex_version = crate::cur::bepinex_version_triplet(&bepinex_status);
        let mut plan = solver::preview(universe).map_err(HubError::DependencyResolution)?;
        plan.request = Some((package.to_owned(), version.to_owned()));
        plan.unmanaged = self.unmanaged_plugins()?;
        plan.deployment_context = Some((plugins.to_owned(), self.store.root().to_owned()));
        plan.generation_active = generation_active;
        Ok(plan)
    }

    #[allow(clippy::too_many_arguments)]
    fn transaction_external_providers(
        &self,
        profile: &Profile,
        plugins: &Path,
        catalogue: &mut Vec<Package>,
        requested: &ExactRequirement,
        generation_active: bool,
        bepinex_status: &crate::install::Status,
        verified_profile: Option<&Profile>,
    ) -> Result<Vec<VerifiedProvider>, HubError> {
        let mut requirements = BTreeSet::new();
        let mut queue = VecDeque::new();
        let mut visited_packages = BTreeSet::new();

        let by_name: HashMap<String, usize> = catalogue
            .iter()
            .enumerate()
            .map(|(index, pkg)| (pkg.full_name.to_ascii_lowercase(), index))
            .collect();

        requirements.insert(format!("{}-{}", requested.package, requested.version));
        queue.push_back(requested.package.to_ascii_lowercase());

        for entry in profile.entries.iter().filter(|entry| entry.enabled) {
            if let Some(source) = entry
                .source
                .as_deref()
                .and_then(|source| source.strip_prefix(SOURCE_PREFIX))
            {
                queue.push_back(source.to_ascii_lowercase());
                for dep in &entry.dependencies {
                    requirements.insert(dep.clone());
                    if let Some((dep_pkg, _)) = thunderstore::dependency(dep) {
                        queue.push_back(dep_pkg.to_ascii_lowercase());
                    }
                }
            }
        }

        while let Some(pkg_lower) = queue.pop_front() {
            if !visited_packages.insert(pkg_lower.clone()) {
                continue;
            }
            if let Some(&index) = by_name.get(&pkg_lower) {
                for ver in &catalogue[index].versions {
                    for dep in &ver.dependencies {
                        requirements.insert(dep.clone());
                        if let Some((dep_pkg, _)) = thunderstore::dependency(dep) {
                            let dep_lower = dep_pkg.to_ascii_lowercase();
                            if !visited_packages.contains(&dep_lower) {
                                queue.push_back(dep_lower);
                            }
                        }
                    }
                }
            }
        }

        let mut blocked = BTreeSet::new();
        let mut external = BTreeMap::<String, VerifiedProvider>::new();
        let runtime_ready = satisfies_bepinex_pack(bepinex_status);
        let mut dep_cache = LocalDepCache::default();
        dep_cache.seed_verified(verified_profile);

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
            if generation_active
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
            match self.local_thunderstore_dependency_with(
                &requirement.package,
                &requirement.version,
                profile,
                plugins,
                &mut dep_cache,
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

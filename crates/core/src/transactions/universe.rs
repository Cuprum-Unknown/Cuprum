//! Backend-independent finite candidate problem and independent solution validation.
use super::{DependencyState, TransactionPlan, entries};
use crate::{
    catalogs::PackageIdentities,
    profiles::{Profile, ProfileEntry},
    thunderstore::{Package, SOURCE_PREFIX},
    version::HubVersion,
};
use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet};

pub use super::requirement::{DependencyRequirement, ExactRequirement};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VerifiedProvider {
    pub requirement: ExactRequirement,
    pub evidence: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Candidate {
    pub entry: ProfileEntry,
    pub requirements: Vec<DependencyRequirement>,
    pub provides: Option<ExactRequirement>,
    pub installed: bool,
}

#[derive(Debug, Clone)]
pub struct CandidateUniverse {
    pub(crate) before: Profile,
    pub(crate) candidates: Vec<Candidate>,
    pub(crate) required_ids: BTreeSet<String>,
    pub(crate) requested: Vec<ExactRequirement>,
    pub(crate) external: Vec<VerifiedProvider>,
    pub(crate) bepinex_version: Option<[u32; 3]>,
    pub(crate) conflicts: BTreeSet<(usize, usize)>,
}

impl CandidateUniverse {
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn build_cur(
        before: &Profile,
        recipes: &[crate::cur::Recipe],
        thunderstore_catalogue: &[Package],
        request: ExactRequirement,
        external: Vec<VerifiedProvider>,
        bepinex_version: Option<[u32; 3]>,
        identities: &PackageIdentities,
    ) -> Result<Self, String> {
        let mut universe = Self::build(
            before,
            thunderstore_catalogue,
            vec![request.clone()],
            external,
            identities,
        )?;
        universe.bepinex_version = bepinex_version;
        let mut available: Vec<&crate::cur::Recipe> =
            recipes.iter().filter(|recipe| recipe.available()).collect();
        available.sort_by(|a, b| {
            a.package
                .id
                .cmp(&b.package.id)
                .then_with(|| Reverse(a.parsed_version()).cmp(&Reverse(b.parsed_version())))
        });
        for recipe in available {
            let id = recipe.package.id.clone();
            let version = recipe.version_key();
            let mod_id = recipe.store_id();
            let dependencies = recipe.relations.depends.clone();
            let relations = recipe.profile_relations();
            let replaces = &recipe.relations.replaces;
            let metapack = recipe.package.kind == crate::cur::PackageKind::Metapack;
            let has_plugins = recipe
                .install
                .iter()
                .any(|rule| rule.target == crate::cur::InstallTarget::Plugins);
            let no_plugin_unit = !metapack && !has_plugins;
            let requested = id == request.package && version == request.version;
            let old = before
                .entries
                .iter()
                .find(|entry| entry.mod_id.eq_ignore_ascii_case(&mod_id));
            if let Some(old) = old {
                // Only an explicit Bridge request may replace its historical local source.
                let legacy_bridge = requested
                    && id == crate::cur::BRIDGE_ID
                    && old.source.as_deref() == Some("cuprum:bridge");
                if old.source.as_deref() != Some(id.as_str()) && !legacy_bridge {
                    if requested {
                        return Err(format!("Store ID already in use: {mod_id}"));
                    }
                    continue;
                }
                if requested && !old.enabled {
                    return Err(format!("Enable {id} before updating it"));
                }
                if legacy_bridge
                    && crate::cur::compare_versions(&version, &old.version)
                        != Some(std::cmp::Ordering::Greater)
                {
                    return Err(
                        "Choose a newer CUR Bridge version to migrate the local package".into(),
                    );
                }
                if !requested || old.version == version {
                    continue;
                }
                if crate::cur::compare_versions(&version, &old.version)
                    != Some(std::cmp::Ordering::Greater)
                {
                    return Err(format!("Cannot downgrade {id}"));
                }
            }
            let new_idx = universe.candidates.len();
            universe.candidates.push(candidate(
                ProfileEntry {
                    mod_id,
                    version,
                    source: Some(id),
                    automatic: !requested,
                    dependencies,
                    cur: Some(relations),
                    metapack,
                    no_plugin_unit,
                    ..Default::default()
                },
                false,
            )?);
            // Explicitly requested packages may replace installed enabled packages listed in `replaces`.
            if requested && !replaces.is_empty() {
                let mut replaced_indices = Vec::new();
                for (cand_idx, cand) in universe.candidates.iter().enumerate() {
                    if cand.installed
                        && cand.entry.enabled
                        && cand.entry.source.as_deref().is_some_and(|src| {
                            replaces.iter().any(|rep| rep.eq_ignore_ascii_case(src))
                        })
                    {
                        universe
                            .required_ids
                            .remove(&cand.entry.mod_id.to_ascii_lowercase());
                        replaced_indices.push(cand_idx);
                    }
                }
                for cand_idx in replaced_indices {
                    universe
                        .conflicts
                        .insert((cand_idx.min(new_idx), cand_idx.max(new_idx)));
                }
            }
        }
        universe.check_unique()?;
        universe.record_cur_conflicts();
        Ok(universe)
    }

    pub fn build(
        before: &Profile,
        catalogue: &[Package],
        requested: Vec<ExactRequirement>,
        external: Vec<VerifiedProvider>,
        identities: &PackageIdentities,
    ) -> Result<Self, String> {
        entries(before)?;
        let mut external_packages = BTreeSet::new();
        for provider in &external {
            if provider.evidence.trim().is_empty()
                || !external_packages.insert(provider.requirement.package.clone())
            {
                return Err("External providers must be unique and carry verified evidence".into());
            }
            if before.entries.iter().any(|entry| {
                entry
                    .source
                    .as_deref()
                    .and_then(|source| source.strip_prefix(SOURCE_PREFIX))
                    .is_some_and(|id| id.eq_ignore_ascii_case(&provider.requirement.package))
            }) {
                return Err(format!(
                    "External provider overlaps managed package {}",
                    provider.requirement.package
                ));
            }
        }
        let mut universe = Self {
            before: before.clone(),
            candidates: Vec::new(),
            required_ids: BTreeSet::new(),
            requested,
            external,
            bepinex_version: None,
            conflicts: BTreeSet::new(),
        };
        for entry in &before.entries {
            universe
                .required_ids
                .insert(entry.mod_id.to_ascii_lowercase());
            universe.candidates.push(candidate(entry.clone(), true)?);
        }
        for package in catalogue {
            if external_packages.contains(&package.full_name.to_ascii_lowercase()) {
                continue;
            }
            let existing = before.entries.iter().find(|entry| {
                entry
                    .source
                    .as_deref()
                    .is_some_and(|source| source.eq_ignore_ascii_case(&package.source()))
            });
            let id = existing.map_or_else(|| package.mod_id(), |entry| entry.mod_id.clone());
            if existing.is_none() && universe.required_ids.contains(&id.to_ascii_lowercase()) {
                continue;
            }
            for release in &package.versions {
                if let Some(old) = existing
                    && (!old.enabled
                        || !HubVersion::parse(&old.version)
                            .zip(HubVersion::parse(&release.version_number))
                            .is_some_and(|(old, new)| new > old))
                {
                    continue;
                }
                let requirement = ExactRequirement::parse(&format!(
                    "{}-{}",
                    package.full_name, release.version_number
                ))?;
                let entry = ProfileEntry {
                    mod_id: id.clone(),
                    version: requirement.version,
                    source: Some(package.source()),
                    enabled: true,
                    automatic: existing.is_none_or(|entry| entry.automatic),
                    dependencies: release.dependencies.clone(),
                    ..existing.cloned().unwrap_or_default()
                };
                universe.candidates.push(candidate(entry, false)?);
            }
        }
        universe.candidates.sort_by(|a, b| {
            a.entry
                .mod_id
                .to_ascii_lowercase()
                .cmp(&b.entry.mod_id.to_ascii_lowercase())
                .then(b.installed.cmp(&a.installed))
                .then_with(|| {
                    HubVersion::parse(&b.entry.version).cmp(&HubVersion::parse(&a.entry.version))
                })
                .then(a.entry.version.cmp(&b.entry.version))
        });
        universe.check_unique()?;
        universe.record_conflicts(identities);
        universe.record_cur_conflicts();
        Ok(universe)
    }

    fn record_cur_conflicts(&mut self) {
        let len = self.candidates.len();
        for i in 0..len {
            if !self.candidates[i].entry.enabled {
                continue;
            }
            for j in (i + 1)..len {
                if !self.candidates[j].entry.enabled
                    || self.candidates[i]
                        .entry
                        .mod_id
                        .eq_ignore_ascii_case(&self.candidates[j].entry.mod_id)
                {
                    continue;
                }
                if (self.candidates[i].entry.cur.is_some()
                    || self.candidates[j].entry.cur.is_some())
                    && crate::cur::conflicts(&self.candidates[i].entry, &self.candidates[j].entry)
                {
                    self.conflicts.insert((i, j));
                }
            }
        }
    }

    fn check_unique(&self) -> Result<(), String> {
        let mut keys = BTreeSet::new();
        for candidate in &self.candidates {
            if !keys.insert((
                candidate.entry.mod_id.to_ascii_lowercase(),
                candidate.entry.version.clone(),
            )) {
                return Err(format!(
                    "Duplicate candidate: {}@{}",
                    candidate.entry.mod_id, candidate.entry.version
                ));
            }
        }
        Ok(())
    }

    fn record_conflicts(&mut self, identities: &PackageIdentities) {
        let known: Vec<_> = self
            .candidates
            .iter()
            .enumerate()
            .filter_map(|(index, candidate)| {
                if !candidate.entry.enabled {
                    return None;
                }
                let source = candidate.entry.source.as_deref()?;
                let identity = source
                    .strip_prefix(SOURCE_PREFIX)
                    .and_then(|id| identities.get(id))
                    .or_else(|| identities.for_alias(source))?;
                Some((index, candidate, identity))
            })
            .collect();
        for (position, &(i, a, identity_a)) in known.iter().enumerate() {
            for &(j, b, identity_b) in &known[position + 1..] {
                if a.entry.mod_id.eq_ignore_ascii_case(&b.entry.mod_id) {
                    continue;
                }
                if identity_a.guid.eq_ignore_ascii_case(&identity_b.guid)
                    || identities
                        .conflicting(&identity_a.id)
                        .any(|other| other.id.eq_ignore_ascii_case(&identity_b.id))
                {
                    self.conflicts.insert((i, j));
                }
            }
        }
    }

    pub(crate) fn matching(&self, requirement: &DependencyRequirement) -> Vec<usize> {
        self.candidates
            .iter()
            .enumerate()
            .filter_map(|(id, candidate)| {
                (candidate
                    .provides
                    .as_ref()
                    .is_some_and(|provider| requirement.matches_provider(provider))
                    || self
                        .aliases(candidate)
                        .any(|alias| requirement.matches_provider(&alias)))
                .then_some(id)
            })
            .collect()
    }

    pub(crate) fn matching_direct(&self, requirement: &ExactRequirement) -> Vec<usize> {
        self.candidates
            .iter()
            .enumerate()
            .filter_map(|(id, candidate)| {
                (candidate.provides.as_ref() == Some(requirement)).then_some(id)
            })
            .collect()
    }

    fn aliases<'a>(
        &'a self,
        candidate: &'a Candidate,
    ) -> impl Iterator<Item = ExactRequirement> + 'a {
        candidate
            .entry
            .cur
            .as_ref()
            .into_iter()
            .filter(|_| {
                candidate.entry.enabled
                    && (!candidate.entry.automatic
                        || candidate
                            .provides
                            .as_ref()
                            .is_some_and(|package| self.requested.contains(package)))
            })
            .flat_map(|relations| &relations.provides)
            .filter_map(|value| {
                let (id, version) = crate::cur::exact(value)?;
                (Some(id) != candidate.entry.source.as_deref()).then(|| ExactRequirement {
                    package: id.to_owned(),
                    version: version.to_owned(),
                })
            })
    }

    pub(crate) fn external_satisfies(&self, requirement: &DependencyRequirement) -> bool {
        match requirement {
            DependencyRequirement::Exact(requirement) => self.external.iter().any(|provider| {
                provider.requirement == *requirement && !provider.evidence.trim().is_empty()
            }),
            DependencyRequirement::Cur(requirement) => {
                requirement
                    .system_match()
                    .is_some_and(|(matches, _)| matches)
                    || requirement
                        .matches_bepinex(self.bepinex_version)
                        .is_some_and(|(matches, _)| matches)
            }
        }
    }

    pub fn validate(&self, selected: &[usize]) -> Result<TransactionPlan, String> {
        let mut seen = BTreeSet::new();
        let mut selected_ids = BTreeSet::new();
        let mut provided = BTreeMap::<String, Vec<String>>::new();
        let mut direct = BTreeSet::new();
        let mut requirements = Vec::new();
        let mut after = self.before.clone();
        after.entries.clear();
        for &id in selected {
            let candidate = self
                .candidates
                .get(id)
                .ok_or_else(|| format!("Unknown candidate {id}"))?;
            if !seen.insert(id) || !selected_ids.insert(candidate.entry.mod_id.to_ascii_lowercase())
            {
                return Err("Multiple candidates for package".into());
            }
            if let Some(exact) = &candidate.provides {
                provided
                    .entry(exact.package.clone())
                    .or_default()
                    .push(exact.version.clone());
                direct.insert(exact.clone());
            }
            for alias in self.aliases(candidate) {
                provided
                    .entry(alias.package)
                    .or_default()
                    .push(alias.version);
            }
            requirements.extend(candidate.requirements.iter().cloned());
            let mut entry = candidate.entry.clone();
            if (!candidate.installed || candidate.entry.cur.is_some())
                && self
                    .requested
                    .iter()
                    .any(|request| candidate.provides.as_ref() == Some(request))
            {
                entry.automatic = false;
            }
            after.entries.push(entry);
        }
        if !self.required_ids.is_subset(&selected_ids) {
            return Err("Selection removes an installed package".into());
        }
        for (a, b) in &self.conflicts {
            if seen.contains(a) && seen.contains(b) {
                return Err(format!(
                    "Conflicting candidates: {} and {}",
                    self.candidates[*a].entry.mod_id, self.candidates[*b].entry.mod_id
                ));
            }
        }
        for request in &self.requested {
            if !direct.contains(request) {
                return Err(format!(
                    "Requested version not selected: {}@{}",
                    request.package, request.version
                ));
            }
        }
        for requirement in requirements {
            let direct_key = match &requirement {
                DependencyRequirement::Cur(cur_dep) => cur_dep
                    .thunderstore_package()
                    .map(str::to_ascii_lowercase)
                    .unwrap_or_else(|| requirement.package().to_owned()),
                DependencyRequirement::Exact(_) => requirement.package().to_owned(),
            };
            if !provided.get(&direct_key).is_some_and(|versions| {
                versions
                    .iter()
                    .any(|version| requirement.matches(&direct_key, version))
            }) && !self.external_satisfies(&requirement)
            {
                return Err(format!("Unsatisfied dependency: {requirement}"));
            }
        }
        after.entries.sort_by(|a, b| {
            a.mod_id
                .to_ascii_lowercase()
                .cmp(&b.mod_id.to_ascii_lowercase())
        });
        let mut plan = TransactionPlan::between(&self.before, &after)?;
        for edge in &mut plan.dependencies {
            if edge.state != DependencyState::NoManagedProvider {
                continue;
            }
            if let Ok(requirement) = ExactRequirement::parse(&edge.requirement)
                && let Some(provider) = self
                    .external
                    .iter()
                    .find(|provider| provider.requirement == requirement)
            {
                edge.state = DependencyState::ExternalVerified {
                    evidence: provider.evidence.clone(),
                };
            } else if let Some(dep) = crate::cur::Dependency::parse(&edge.requirement)
                && let Some((true, version)) = dep.matches_bepinex(self.bepinex_version)
            {
                edge.state = DependencyState::ExternalVerified {
                    evidence: format!("bepinex@{version}"),
                };
            }
        }
        if plan
            .dependencies
            .iter()
            .any(|edge| matches!(edge.state, DependencyState::Invalid))
        {
            return Err("Invalid dependency graph".into());
        }
        Ok(plan)
    }
}

fn candidate(entry: ProfileEntry, installed: bool) -> Result<Candidate, String> {
    let mut requirements = Vec::new();
    let mut provides = None;
    if entry.enabled
        && let Some(source) = entry.source.as_deref()
    {
        let identity = if let Some(package) = source.strip_prefix(SOURCE_PREFIX) {
            Some(format!("{package}-{}", entry.version))
        } else if source.starts_with(crate::cur::PREFIX) {
            Some(format!("{source}@{}", entry.version))
        } else {
            None
        };
        if let Some(identity) = identity {
            provides = Some(ExactRequirement::parse(&identity)?);
            requirements = entry
                .dependencies
                .iter()
                .map(|dependency| {
                    if crate::cur::valid_id(source) {
                        crate::cur::Dependency::parse(dependency)
                            .map(DependencyRequirement::Cur)
                            .ok_or_else(|| format!("Invalid CUR dependency: {dependency}"))
                    } else {
                        ExactRequirement::parse(dependency).map(DependencyRequirement::Exact)
                    }
                })
                .collect::<Result<_, _>>()?;
        }
    }
    Ok(Candidate {
        entry,
        requirements,
        provides,
        installed,
    })
}

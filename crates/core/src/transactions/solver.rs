//! Resolvo adapter for a finite, already collected problem. No IO.
use super::{
    TransactionPlan,
    universe::{CandidateUniverse, DependencyRequirement},
};
mod report;
pub use report::{ConflictCause, ConflictPackage, ConflictReport, ConflictRequirement, SolveError};

use resolvo::{
    Candidates, Condition, ConditionId, ConditionalRequirement, Dependencies, DependencyProvider,
    HintDependenciesAvailable, Interner, KnownDependencies, NameId, Problem, SolvableId, Solver,
    SolverCache, StringId, UnsolvableOrCancelled, VersionSetId, VersionSetUnionId,
    utils::{Pool, VersionSet},
};
use std::{collections::BTreeMap, fmt::Display};

#[derive(Clone, Eq, PartialEq, Hash)]
enum Set {
    Any,
    Matches(DependencyRequirement, Vec<usize>),
    Except(usize),
}
impl VersionSet for Set {
    type V = usize;
}
impl Set {
    fn matches(&self, record: usize) -> bool {
        match self {
            Self::Any => true,
            Self::Matches(_, ids) => ids.contains(&record),
            Self::Except(id) => record != *id,
        }
    }
}

struct Adapter<'a> {
    universe: &'a CandidateUniverse,
    pool: Pool<Set>,
    groups: BTreeMap<String, Vec<SolvableId>>,
    names: Vec<NameId>,
    cancelled: Option<&'a std::sync::atomic::AtomicBool>,
}

impl<'a> Adapter<'a> {
    fn new(
        universe: &'a CandidateUniverse,
        cancelled: Option<&'a std::sync::atomic::AtomicBool>,
    ) -> Self {
        let pool = Pool::new();
        let mut groups = BTreeMap::<String, Vec<SolvableId>>::new();
        let mut names = Vec::new();
        for (index, candidate) in universe.candidates.iter().enumerate() {
            let key = candidate.entry.mod_id.to_ascii_lowercase();
            let name = pool.intern_package_name(key.clone());
            names.push(name);
            groups
                .entry(key)
                .or_default()
                .push(pool.intern_solvable(name, index));
        }
        Self {
            universe,
            pool,
            groups,
            names,
            cancelled,
        }
    }

    fn version_set(
        &self,
        requirement: DependencyRequirement,
        matches: Vec<usize>,
    ) -> ConditionalRequirement {
        let mut groups = BTreeMap::<String, Vec<usize>>::new();
        for index in matches {
            groups
                .entry(
                    self.universe.candidates[index]
                        .entry
                        .mod_id
                        .to_ascii_lowercase(),
                )
                .or_default()
                .push(index);
        }
        let mut sets = groups.into_iter().map(|(name, ids)| {
            self.pool.intern_version_set(
                self.pool.intern_package_name(name),
                Set::Matches(requirement.clone(), ids),
            )
        });
        let Some(first) = sets.next() else {
            return self
                .pool
                .intern_version_set(
                    self.pool.intern_package_name(match &requirement {
                        DependencyRequirement::Exact(exact)
                            if !exact.package.starts_with(crate::cur::PREFIX) =>
                        {
                            format!("thunderstore.{}", exact.package)
                        }
                        _ => requirement.package().to_owned(),
                    }),
                    Set::Matches(requirement, Vec::new()),
                )
                .into();
        };
        if sets.len() == 0 {
            first.into()
        } else {
            self.pool.intern_version_set_union(first, sets).into()
        }
    }

    fn roots(&self) -> Vec<ConditionalRequirement> {
        self.universe
            .required_ids
            .iter()
            .map(|name| {
                self.pool
                    .intern_version_set(self.pool.intern_package_name(name.clone()), Set::Any)
                    .into()
            })
            .chain(self.universe.requested.iter().map(|request| {
                self.version_set(
                    DependencyRequirement::Exact(request.clone()),
                    self.universe.matching_direct(request),
                )
            }))
            .collect()
    }
}

impl Interner for Adapter<'_> {
    type NameId = NameId;
    type SolvableId = SolvableId;
    fn display_solvable(&self, id: SolvableId) -> impl Display + '_ {
        let entry = &self.universe.candidates[self.pool.resolve_solvable(id).record].entry;
        format!("{}@{}", entry.mod_id, entry.version)
    }
    fn display_name(&self, id: NameId) -> impl Display + '_ {
        self.pool.resolve_package_name(id)
    }
    fn display_version_set(&self, id: VersionSetId) -> impl Display + '_ {
        match self.pool.resolve_version_set(id) {
            Set::Any => "any permitted version".into(),
            Set::Matches(DependencyRequirement::Exact(requirement), _) => {
                format!("={}", requirement.version)
            }
            Set::Matches(DependencyRequirement::Cur(requirement), _) => {
                requirement.version_label().to_owned()
            }
            Set::Except(index) => format!("not {}", self.universe.candidates[*index].entry.version),
        }
    }
    fn display_string(&self, id: StringId) -> impl Display + '_ {
        self.pool.resolve_string(id)
    }
    fn version_set_name(&self, id: VersionSetId) -> NameId {
        self.pool.resolve_version_set_package_name(id)
    }
    fn solvable_name(&self, id: SolvableId) -> NameId {
        self.pool.resolve_solvable(id).name
    }
    fn version_sets_in_union(&self, id: VersionSetUnionId) -> impl Iterator<Item = VersionSetId> {
        self.pool.resolve_version_set_union(id)
    }
    fn resolve_condition(&self, id: ConditionId) -> Condition {
        self.pool.resolve_condition(id).clone()
    }
}

impl DependencyProvider for Adapter<'_> {
    fn should_cancel_with_value(&self) -> Option<Box<dyn std::any::Any>> {
        self.cancelled
            .filter(|flag| flag.load(std::sync::atomic::Ordering::Relaxed))
            .map(|_| Box::new(()) as Box<dyn std::any::Any>)
    }
    async fn filter_candidates(
        &self,
        candidates: &[SolvableId],
        set: VersionSetId,
        inverse: bool,
    ) -> Vec<SolvableId> {
        candidates
            .iter()
            .copied()
            .filter(|id| {
                self.pool
                    .resolve_version_set(set)
                    .matches(self.pool.resolve_solvable(*id).record)
                    != inverse
            })
            .collect()
    }
    async fn get_candidates(&self, name: NameId) -> Option<Candidates> {
        let candidates = self
            .groups
            .get(self.pool.resolve_package_name(name))?
            .clone();
        let favored = candidates
            .iter()
            .copied()
            .find(|id| self.universe.candidates[self.pool.resolve_solvable(*id).record].installed);
        Some(Candidates {
            candidates,
            favored,
            hint_dependencies_available: HintDependenciesAvailable::All,
            ..Default::default()
        })
    }
    async fn sort_candidates(&self, _: &SolverCache<Self>, candidates: &mut [SolvableId]) {
        candidates.sort_by_key(|id| self.pool.resolve_solvable(*id).record);
    }
    async fn get_dependencies(&self, id: SolvableId) -> Dependencies {
        let index = self.pool.resolve_solvable(id).record;
        let candidate = &self.universe.candidates[index];
        let requirements = candidate
            .requirements
            .iter()
            .filter(|requirement| !self.universe.external_satisfies(requirement))
            .map(|req| self.version_set(req.clone(), self.universe.matching(req)))
            .collect();
        let constrains = self
            .universe
            .conflicts
            .iter()
            .filter_map(|&(a, b)| {
                if a == index {
                    Some(b)
                } else if b == index {
                    Some(a)
                } else {
                    None
                }
            })
            .map(|other| {
                self.pool
                    .intern_version_set(self.names[other], Set::Except(other))
            })
            .collect();
        Dependencies::Known(KnownDependencies {
            requirements,
            constrains,
        })
    }
}

/// Only interactive previews may propose new version exceptions.
/// Keep the original entries intact so confirmation, archive checks and the
/// installed profile all see the publisher's actual declarations.
pub(crate) fn preview(mut universe: CandidateUniverse) -> Result<TransactionPlan, SolveError> {
    universe.apply_accepted_mismatches();
    let conflict = match solve(&universe) {
        Err(error @ SolveError::Conflict(_)) => error,
        Ok(mut plan) => {
            plan.after.prune_mismatches();
            return Ok(plan);
        }
        Err(error) => return Err(error),
    };
    let mut installed: BTreeMap<_, _> = universe
        .candidates
        .iter()
        .filter(|c| c.installed)
        .filter_map(|c| c.provides.clone())
        .filter(|p| !p.package.eq_ignore_ascii_case("BepInEx-BepInExPack"))
        .map(|p| (p.package.clone(), p))
        .collect();
    // An explicitly requested upgrade must be previewed at the new version.
    // Never substitute a missing or disabled package here.
    for request in &universe.requested {
        if let Some(pin) = installed.get_mut(&request.package) {
            pin.clone_from(request);
        }
    }
    let mut changed = false;
    for candidate in &mut universe.candidates {
        for requirement in &mut candidate.requirements {
            if let Some(provider) = installed.get(requirement.package())
                && !requirement.matches_provider(provider)
            {
                *requirement = DependencyRequirement::Exact(provider.clone());
                changed = true;
            }
        }
    }
    if !changed {
        return Err(conflict);
    }
    match solve(&universe) {
        Ok(mut plan) if plan.can_force_install() => {
            plan.propose_mismatches();
            Ok(plan)
        }
        Ok(_) | Err(SolveError::Conflict(_)) => Err(conflict),
        Err(error) => Err(error),
    }
}

pub fn solve(universe: &CandidateUniverse) -> Result<TransactionPlan, SolveError> {
    solve_with_cancel(universe, None)
}

pub fn solve_with_cancel(
    universe: &CandidateUniverse,
    cancelled: Option<&std::sync::atomic::AtomicBool>,
) -> Result<TransactionPlan, SolveError> {
    let adapter = Adapter::new(universe, cancelled);
    let roots = adapter.roots();
    let mut solver = Solver::new(adapter);
    let solution =
        solver
            .solve(Problem::new().requirements(roots))
            .map_err(|error| match error {
                UnsolvableOrCancelled::Unsolvable(conflict) => {
                    SolveError::Conflict(Box::new(report::from_conflict(&conflict, &solver)))
                }
                UnsolvableOrCancelled::Cancelled(_) => SolveError::Cancelled,
            })?;
    let selected = solution
        .into_iter()
        .map(|id| solver.provider().pool.resolve_solvable(id).record)
        .collect::<Vec<_>>();
    universe
        .validate(&selected)
        .map_err(SolveError::InvalidPlan)
}

//! Owned conflict evidence from the solver graph, before its IDs go out of scope.

use super::{Adapter, DependencyRequirement, Set};
use resolvo::conflict::{Conflict, ConflictCause as SolverCause, ConflictEdge, ConflictNode};
use resolvo::{Interner, Requirement, SolvableId, Solver, runtime::AsyncRuntime};
use std::collections::BTreeSet;
use std::fmt;

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct ConflictPackage {
    pub id: String,
    pub version: String,
    pub source: Option<String>,
    pub installed: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct ConflictRequirement {
    pub from: Option<ConflictPackage>,
    pub needs: DependencyRequirement,
    pub missing: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub enum ConflictCause {
    SamePackage(ConflictPackage, ConflictPackage),
    Incompatible(ConflictPackage, ConflictPackage),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConflictReport {
    pub requirements: Vec<ConflictRequirement>,
    pub causes: Vec<ConflictCause>,
    pub diagnostic: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SolveError {
    Conflict(Box<ConflictReport>),
    Cancelled,
    InvalidPlan(String),
}

impl fmt::Display for SolveError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Conflict(report) => f.write_str(&report.diagnostic),
            Self::Cancelled => f.write_str("Dependency resolution cancelled"),
            Self::InvalidPlan(error) => f.write_str(error),
        }
    }
}

impl std::error::Error for SolveError {}

pub(super) fn from_conflict<RT: AsyncRuntime>(
    conflict: &Conflict,
    solver: &Solver<Adapter<'_>, RT>,
) -> ConflictReport {
    let graph = conflict.graph(solver).graph;
    let adapter = solver.provider();
    let mut requirements = BTreeSet::new();
    let mut causes = BTreeSet::new();

    for edge in graph.edge_indices() {
        let Some((from, to)) = graph.edge_endpoints(edge) else {
            continue;
        };
        let source = package(adapter, graph[from]);
        match graph[edge] {
            ConflictEdge::Requires(requirement) => {
                let sets = match requirement.requirement {
                    Requirement::Single(id) => vec![id],
                    Requirement::Union(id) => adapter.version_sets_in_union(id).collect(),
                };
                for set in sets {
                    if let Set::Matches(needs, _) = adapter.pool.resolve_version_set(set) {
                        requirements.insert(ConflictRequirement {
                            from: source.clone(),
                            needs: needs.clone(),
                            missing: matches!(graph[to], ConflictNode::UnresolvedDependency),
                        });
                    }
                }
            }
            ConflictEdge::Conflict(cause) => {
                let Some((left, right)) = source.zip(package(adapter, graph[to])) else {
                    continue;
                };
                let (left, right) = if left <= right {
                    (left, right)
                } else {
                    (right, left)
                };
                match cause {
                    SolverCause::ForbidMultipleInstances => {
                        causes.insert(ConflictCause::SamePackage(left, right));
                    }
                    SolverCause::Constrains(_) => {
                        causes.insert(ConflictCause::Incompatible(left, right));
                    }
                    _ => {}
                }
            }
        }
    }
    ConflictReport {
        requirements: requirements.into_iter().collect(),
        causes: causes.into_iter().collect(),
        diagnostic: conflict.display_user_friendly(solver).to_string(),
    }
}

fn package(adapter: &Adapter<'_>, node: ConflictNode<SolvableId>) -> Option<ConflictPackage> {
    let ConflictNode::Solvable(id) = node else {
        return None;
    };
    let candidate = &adapter.universe.candidates[adapter.pool.resolve_solvable(id).record];
    Some(ConflictPackage {
        id: candidate.entry.mod_id.clone(),
        version: candidate.entry.version.clone(),
        source: candidate.entry.source.clone(),
        installed: candidate.installed,
    })
}

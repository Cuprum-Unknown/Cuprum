//! A version exception is local to a direct, same-source dependency.
//! Never infer consent from a mismatched graph or a transitive path.
use super::{
    DependencyEdge, DependencyState, Profile, SOURCE_PREFIX, TransactionPlan, thunderstore,
    universe::{CandidateUniverse, DependencyRequirement, ExactRequirement},
};
use crate::profiles::DependencyException;
use std::collections::BTreeMap;

fn is_direct_same_source(dependent: &str, requirement: &str, provider: &str) -> bool {
    if crate::cur::valid_id(dependent) {
        crate::cur::valid_id(provider)
            && crate::cur::Dependency::parse(requirement)
                .is_some_and(|dep| dep.package() == provider)
    } else {
        dependent.strip_prefix(SOURCE_PREFIX).is_some()
            && provider
                .strip_prefix(SOURCE_PREFIX)
                .zip(thunderstore::dependency(requirement))
                .is_some_and(|(id, (required, _))| {
                    !id.eq_ignore_ascii_case("BepInEx-BepInExPack")
                        && id.eq_ignore_ascii_case(required)
                })
    }
}

impl CandidateUniverse {
    /// Satisfies already-accepted direct version exceptions before the initial strict solve
    /// unless the user explicitly requested a different version of the provider.
    pub(crate) fn apply_accepted_mismatches(&mut self) {
        if self.before.accepted_mismatches.is_empty() {
            return;
        }
        let active: Vec<(String, String, ExactRequirement)> = {
            let installed_providers: BTreeMap<&str, ExactRequirement> = self
                .candidates
                .iter()
                .filter(|c| c.installed && c.entry.enabled)
                .filter_map(|c| Some((c.entry.source.as_deref()?, c.provides.clone()?)))
                .collect();
            self.before
                .accepted_mismatches
                .iter()
                .filter_map(|accepted| {
                    let (dependent, provider) = accepted.endpoints(&self.before.entries)?;
                    if !dependent.enabled || !provider.enabled {
                        return None;
                    }
                    if !is_direct_same_source(
                        &accepted.dependent,
                        &accepted.requirement,
                        &accepted.provider,
                    ) {
                        return None;
                    }
                    let pin = installed_providers.get(accepted.provider.as_str())?.clone();
                    if pin.version != accepted.installed {
                        return None;
                    }
                    if self
                        .requested
                        .iter()
                        .any(|req| req.package == pin.package && req.version != pin.version)
                    {
                        return None;
                    }
                    Some((
                        accepted.dependent.clone(),
                        accepted.requirement.clone(),
                        pin,
                    ))
                })
                .collect()
        };
        if active.is_empty() {
            return;
        }
        for candidate in &mut self.candidates {
            if !candidate.entry.enabled {
                continue;
            }
            let Some(source) = candidate.entry.source.as_deref() else {
                continue;
            };
            for (raw, requirement) in candidate
                .entry
                .dependencies
                .iter()
                .zip(&mut candidate.requirements)
            {
                if let Some((_, _, pin)) = active
                    .iter()
                    .find(|(dep, req, _)| dep == source && req == raw)
                    && !requirement.matches_provider(pin)
                {
                    *requirement = DependencyRequirement::Exact(pin.clone());
                }
            }
        }
    }
}

impl Profile {
    fn exception_for(&self, edge: &DependencyEdge) -> Option<DependencyException> {
        let DependencyState::VersionMismatch {
            provider,
            installed,
        } = &edge.state
        else {
            return None;
        };
        let source = |id: &str| self.entries.iter().find(|e| e.enabled && e.mod_id == id);
        let dependent = source(&edge.dependent)?.source.as_deref()?;
        let entry = source(provider)?;
        let provider = entry.source.as_deref()?;
        if entry.version != *installed {
            return None;
        }
        // A virtual host, an alias or an external DLL cannot authorize an exception.
        if !is_direct_same_source(dependent, &edge.requirement, provider) {
            return None;
        }
        Some(DependencyException {
            dependent: dependent.to_owned(),
            requirement: edge.requirement.clone(),
            provider: provider.to_owned(),
            installed: installed.clone(),
        })
    }

    pub(crate) fn prune_mismatches(&mut self) {
        if self.accepted_mismatches.is_empty() {
            return;
        }
        let edges = super::dependency_edges(self);
        self.retain_mismatches(&edges);
    }

    fn retain_mismatches(&mut self, edges: &[DependencyEdge]) {
        self.accepted_mismatches.retain(|known| {
            let Some((dependent, provider)) = known.endpoints(&self.entries) else {
                return false;
            };
            // Dormant edges are absent from the enabled graph. Keep them only
            // while both packages, the declaration and the supplied version remain.
            if !dependent.enabled || !provider.enabled {
                return true;
            }
            edges.iter().any(|edge| {
                edge.dependent == dependent.mod_id
                    && edge.requirement == known.requirement
                    && matches!(&edge.state, DependencyState::VersionMismatch { provider: id, installed }
                        if *id == provider.mod_id && *installed == known.installed)
            })
        });
    }
}

impl TransactionPlan {
    pub(crate) fn for_toggle(before: &Profile, after: &Profile) -> Result<Self, String> {
        let mut target = Self::between(before, after)?;
        if before
            .entries
            .iter()
            .zip(&after.entries)
            .any(|(old, new)| !old.enabled && new.enabled)
        {
            target.propose_mismatches();
        } else {
            target.after.retain_mismatches(&target.dependencies);
        }
        Ok(target)
    }

    pub(crate) fn accepts_mismatch(&self, edge: &DependencyEdge) -> bool {
        self.after
            .exception_for(edge)
            .is_some_and(|key| self.after.accepted_mismatches.contains(&key))
    }

    /// Only these edges require the user's attention on a confirmation card.
    pub fn pending_mismatches(&self) -> impl Iterator<Item = &DependencyEdge> {
        self.dependencies.iter().filter(|edge| {
            matches!(edge.state, DependencyState::VersionMismatch { .. })
                && !self
                    .after
                    .exception_for(edge)
                    .is_some_and(|key| self.before.accepted_mismatches.contains(&key))
        })
    }

    /// Build the proposed snapshot only. The Hub recomputes the entire preview
    /// before committing it. Other unresolved edges still need Hub validation.
    pub(crate) fn propose_mismatches(&mut self) {
        self.after.retain_mismatches(&self.dependencies);
        for edge in &self.dependencies {
            if let Some(key) = self.after.exception_for(edge) {
                self.after.accepted_mismatches.insert(key);
            }
        }
    }

    pub(crate) fn can_force_install(&self) -> bool {
        let mut mismatch = false;
        for edge in &self.dependencies {
            if matches!(
                edge.state,
                DependencyState::Matched { .. } | DependencyState::ExternalVerified { .. }
            ) {
                continue;
            }
            let Some(key) = self.after.exception_for(edge) else {
                return false;
            };
            if !self
                .before
                .entries
                .iter()
                .any(|entry| entry.enabled && entry.source.as_ref() == Some(&key.provider))
            {
                return false;
            }
            mismatch = true;
        }
        mismatch
    }
}

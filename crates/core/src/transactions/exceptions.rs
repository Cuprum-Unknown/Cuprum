//! A version exception is local to a direct, same-source dependency.
//! Never infer consent from a mismatched graph or a transitive path.
use super::{
    DependencyEdge, DependencyState, Profile, SOURCE_PREFIX, TransactionPlan, thunderstore,
};
use crate::profiles::DependencyException;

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
        if crate::cur::valid_id(dependent) {
            let dep = crate::cur::Dependency::parse(&edge.requirement)?;
            if !crate::cur::valid_id(provider) || dep.package() != provider {
                return None;
            }
        } else {
            dependent.strip_prefix(SOURCE_PREFIX)?;
            let id = provider.strip_prefix(SOURCE_PREFIX)?;
            let (required, _) = thunderstore::dependency(&edge.requirement)?;
            if id.eq_ignore_ascii_case("BepInEx-BepInExPack") || !id.eq_ignore_ascii_case(required)
            {
                return None;
            }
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

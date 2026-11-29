//! Select the matching manifest entry and effective release source for a mod.

use serde::{Deserialize, Serialize};

use super::{LocalMod, MatchKind, SourceEntry};
use crate::version::HubVersion;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SourceKind {
    Github,
    Nexus,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceOption {
    pub kind: SourceKind,
    pub version: Option<HubVersion>,
}

impl SourceOption {
    pub fn new(kind: SourceKind, version: Option<HubVersion>) -> Self {
        Self { kind, version }
    }

    fn outranks(&self, other: &Self) -> bool {
        match (&self.version, &other.version) {
            (Some(left), Some(right)) => {
                left > right
                    || (left == right
                        && self.kind == SourceKind::Github
                        && other.kind == SourceKind::Nexus)
            }
            (Some(_), None) => true,
            (None, Some(_)) | (None, None) => false,
        }
    }
}

pub fn default_source(options: &[SourceOption]) -> Option<&SourceOption> {
    options.iter().reduce(|best, candidate| {
        if candidate.outranks(best) {
            candidate
        } else {
            best
        }
    })
}

pub fn effective_source(
    options: &[SourceOption],
    pinned: Option<SourceKind>,
) -> Option<&SourceOption> {
    pinned
        .and_then(|kind| options.iter().find(|option| option.kind == kind))
        .or_else(|| default_source(options))
}

#[derive(Debug, Clone)]
pub struct MatchedEntry<'a> {
    pub entry: &'a SourceEntry,
    pub kind: MatchKind,
}

pub fn best_match<'a>(
    entries: &'a [SourceEntry],
    local: &LocalMod<'_>,
) -> Option<MatchedEntry<'a>> {
    entries
        .iter()
        .filter_map(|entry| {
            entry
                .matcher
                .matches(local)
                .map(|kind| MatchedEntry { entry, kind })
        })
        .min_by_key(|matched| matched.kind)
}

#[derive(Debug, Clone)]
pub struct ModResolution<'a> {
    pub matched: Option<MatchedEntry<'a>>,
    pub options: Vec<SourceOption>,
    pub pinned: Option<SourceKind>,
    pub effective: Option<SourceOption>,
}

pub fn resolve_mod<'a>(
    entries: &'a [SourceEntry],
    local: &LocalMod<'_>,
    github: Option<HubVersion>,
    nexus: Option<HubVersion>,
    pinned: Option<SourceKind>,
) -> ModResolution<'a> {
    let matched = best_match(entries, local);
    let mut options = Vec::new();
    if matched.is_some() {
        options.push(SourceOption::new(SourceKind::Github, github));
    }
    if nexus.is_some() {
        options.push(SourceOption::new(SourceKind::Nexus, nexus));
    }
    let effective = effective_source(&options, pinned).cloned();
    ModResolution {
        matched,
        options,
        pinned,
        effective,
    }
}

#[cfg(test)]
mod tests;

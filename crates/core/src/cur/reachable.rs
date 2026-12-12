//! Fetch only shards that can supply a candidate reachable from CUR solver roots.

use std::collections::{BTreeMap, BTreeSet, VecDeque, btree_map::Entry};

use crate::profiles::{Profile, ProfileEntry};
use crate::thunderstore::SOURCE_PREFIX;

use super::{Catalog, Dependency, Index, Release, exact, store_id, valid_id};

#[cfg(test)]
#[path = "reachable_tests.rs"]
mod tests;

impl Catalog {
    pub fn resolve_index<E>(
        &self,
        id: &str,
        version: &str,
        fetch: impl FnMut(&str) -> Result<Index, E>,
    ) -> Result<Index, E> {
        self.resolve_index_for_profile(id, version, &Profile::default(), fetch)
    }

    pub(crate) fn resolve_index_for_profile<E>(
        &self,
        id: &str,
        version: &str,
        before: &Profile,
        mut fetch: impl FnMut(&str) -> Result<Index, E>,
    ) -> Result<Index, E> {
        let empty = || Index {
            releases: Vec::new(),
        };
        if self.summary(id).is_none() {
            return Ok(empty());
        }
        let root_shard = fetch(id)?;
        let Some(root) = root_shard
            .available()
            .find(|release| release.package.version == version && release.package.id == id)
        else {
            return Ok(empty());
        };
        let pinned = Pinned::new(before, root);
        let mut pending = pinned.requirements();
        let mut seen = BTreeSet::new();
        let mut shards = BTreeMap::<String, (Index, BTreeSet<usize>)>::new();
        let root = root.clone();

        // Visit the union of ranges from every reachable parent candidate. Only the solver can
        // intersect constraints from the parents it ultimately selects.
        while let Some(requirement) = pending.pop_front() {
            let target = requirement.package();
            if target == id || self.summary(target).is_none() || pinned.resolves(&requirement) {
                continue;
            }
            if !seen.insert(requirement.clone()) {
                continue;
            }
            let (shard, selected) = match shards.entry(target.to_owned()) {
                Entry::Occupied(entry) => entry.into_mut(),
                Entry::Vacant(entry) => entry.insert((fetch(target)?, BTreeSet::new())),
            };
            for (position, release) in shard.available().enumerate() {
                let package = &release.package;
                if package.id == target
                    && requirement.matches(&package.id, &package.version)
                    && selected.insert(position)
                {
                    pending.extend(
                        package
                            .dependencies
                            .iter()
                            .filter_map(|raw| Dependency::parse(raw)),
                    );
                }
            }
        }
        let mut releases = vec![root];
        for (shard, selected) in shards.into_values() {
            releases.extend(
                shard
                    .releases
                    .into_iter()
                    .filter(Release::available)
                    .enumerate()
                    .filter_map(|(position, release)| {
                        selected.contains(&position).then_some(release)
                    }),
            );
        }
        Ok(Index { releases })
    }
}

struct Pinned<'a> {
    retained: Vec<&'a ProfileEntry>,
    root: Option<&'a Release>,
    store_ids: BTreeSet<String>,
    providers: BTreeMap<&'a str, Vec<&'a str>>,
}

impl<'a> Pinned<'a> {
    fn new(before: &'a Profile, root: &'a Release) -> Self {
        let id = root.package.id.as_str();
        let root_store_id = root.package.store_id();
        let mut pinned = Self {
            retained: Vec::new(),
            root: Some(root),
            store_ids: BTreeSet::new(),
            providers: BTreeMap::new(),
        };
        for entry in &before.entries {
            pinned.store_ids.insert(entry.mod_id.to_ascii_lowercase());
            let is_root_store = entry.mod_id.eq_ignore_ascii_case(&root_store_id);
            let is_root_exact =
                entry.source.as_deref() == Some(id) && entry.version == root.package.version;
            if is_root_store && !is_root_exact {
                continue;
            }
            if is_root_store {
                pinned.root = None;
            }
            if !entry.enabled {
                continue;
            }
            pinned.retained.push(entry);
            if let Some(source) = entry.source.as_deref().filter(|source| valid_id(source)) {
                pinned
                    .providers
                    .entry(source)
                    .or_default()
                    .push(&entry.version);
            }
            if !entry.automatic || is_root_exact {
                pinned.add_aliases(
                    entry.source.as_deref(),
                    entry.cur.iter().flat_map(|cur| &cur.provides),
                );
            }
        }
        if let Some(root) = pinned.root
            && !pinned
                .providers
                .get(id)
                .is_some_and(|versions| versions.contains(&root.package.version.as_str()))
        {
            pinned.add_aliases(Some(id), &root.package.relations.provides);
        }
        pinned
    }

    fn add_aliases(&mut self, source: Option<&str>, aliases: impl IntoIterator<Item = &'a String>) {
        for (id, version) in aliases.into_iter().filter_map(|alias| exact(alias)) {
            if Some(id) != source {
                self.providers.entry(id).or_default().push(version);
            }
        }
    }

    fn requirements(&self) -> VecDeque<Dependency> {
        let mut pending = VecDeque::new();
        if let Some(root) = self.root {
            pending.extend(
                root.package
                    .dependencies
                    .iter()
                    .filter_map(|raw| Dependency::parse(raw)),
            );
        }
        for entry in &self.retained {
            let Some(source) = entry.source.as_deref() else {
                continue;
            };
            if valid_id(source) {
                pending.extend(
                    entry
                        .dependencies
                        .iter()
                        .filter_map(|raw| Dependency::parse(raw)),
                );
            } else if source.starts_with(SOURCE_PREFIX) {
                pending.extend(
                    entry
                        .dependencies
                        .iter()
                        .filter(|raw| exact(raw).is_some())
                        .filter_map(|raw| Dependency::parse(raw)),
                );
            }
        }
        pending
    }

    fn resolves(&self, requirement: &Dependency) -> bool {
        let target = requirement.package();
        // build_cur cannot add a non-requested release into an occupied Store ID.
        self.store_ids
            .contains(&store_id(target).to_ascii_lowercase())
            || self.providers.get(target).is_some_and(|versions| {
                versions
                    .iter()
                    .any(|version| requirement.matches(target, version))
            })
    }
}

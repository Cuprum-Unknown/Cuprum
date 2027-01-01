//! Read-only CUR v3 preview and confirmed Profile v2 deployment (official and third-party).

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;

use super::{Hub, HubError, unique_download_dir};
use crate::cur::{self, CurSourceConfig, Dependency, PackageKind, Recipe, RepoCatalog};
use crate::network::DownloadProgress;
use crate::profiles::{Profile, ProfileError};
use crate::transactions::{
    DependencyState, PackageAction, TransactionPlan, solver,
    universe::{CandidateUniverse, ExactRequirement},
};

mod cupkg;
mod local;
mod registry;
pub use registry::CurRegistry;

impl Hub {
    /// Previews installing or upgrading a recipe from the official CUR v3 catalog.
    pub fn preview_cur_snapshot(
        &self,
        catalog: &RepoCatalog,
        id: &str,
        version: &str,
    ) -> Result<TransactionPlan, HubError> {
        self.preview_cur_with(id, version, |before| {
            self.fetch_reachable_official(catalog, id, before, || Ok(()))
        })
    }

    /// Previews installing or upgrading a recipe from a configured third-party CUR v3 repository.
    pub fn preview_cur_repo_recipe(
        &self,
        source: &CurSourceConfig,
        catalog: &RepoCatalog,
        id: &str,
        version: &str,
    ) -> Result<TransactionPlan, HubError> {
        source.validate().map_err(HubError::CurRegistry)?;
        self.preview_cur_with(id, version, |before| {
            self.load_repo_recipes(source, catalog, id, version, before, || Ok(()))
        })
    }

    /// Re-verifies a confirmed official or third-party CUR v3 transaction online under lock,
    /// downloads & assembles sources, stages cross-source Thunderstore deps, and publishes Profile v2.
    pub fn apply_cur_transaction(
        &self,
        confirmed: &TransactionPlan,
        manual_files: &BTreeMap<String, PathBuf>,
        progress: &mut dyn FnMut(DownloadProgress),
        cancel: &AtomicBool,
    ) -> Result<(), HubError> {
        let refresh = |before: &Profile, id: &str, version: &str| {
            let registry = self.cur_registry();
            if let Some(repo_id) = repo_id_from_package(id) {
                let source = self
                    .settings
                    .cur_sources
                    .iter()
                    .find(|s| s.enabled && s.id == repo_id)
                    .cloned()
                    .ok_or(ProfileError::PlanChanged)?;
                let catalog = registry.fetch_repo_catalog(&source)?;
                self.load_repo_recipes(&source, &catalog, id, version, before, || {
                    check_cancel(cancel)
                })
            } else {
                let catalog = registry.fetch_catalog()?;
                self.fetch_reachable_official(&catalog, id, before, || check_cancel(cancel))
            }
        };
        let mut import = self.cur_importer(manual_files, progress, cancel);
        self.apply_cur_with(confirmed, cancel, refresh, &mut import)
    }

    pub(in crate::hub::cur) fn cur_importer<'a>(
        &'a self,
        manual_files: &'a BTreeMap<String, PathBuf>,
        progress: &'a mut dyn FnMut(DownloadProgress),
        cancel: &'a AtomicBool,
    ) -> impl FnMut(CurImport<'_>) -> Result<(), HubError> + 'a {
        let ts_catalogue = self.cached_thunderstore_packages().ok();
        move |item: CurImport<'_>| {
            let ts_slice = ts_catalogue.as_deref().map(Vec::as_slice).unwrap_or(&[]);
            match item {
                CurImport::Thunderstore(entry) => {
                    self.stage_thunderstore_entry(entry, ts_slice, progress, Some(cancel))
                }
                CurImport::Recipe(recipe) => {
                    self.fetch_and_import_recipe(recipe, manual_files, progress, cancel)
                }
            }
        }
    }

    fn load_repo_recipes(
        &self,
        source: &CurSourceConfig,
        catalog: &RepoCatalog,
        id: &str,
        version: &str,
        before: &Profile,
        mut check: impl FnMut() -> Result<(), HubError>,
    ) -> Result<Vec<Recipe>, HubError> {
        let mut recipes = self.fetch_reachable_repo(source, catalog, id, &mut check)?;
        if let Some(selected) = recipes
            .iter()
            .find(|r| r.available() && r.package.id == id && r.version_key() == version)
            .cloned()
        {
            recipes.extend(self.load_remote_deps_for_recipe(&selected, before, &mut check)?);
        }
        Ok(dedup_recipes(recipes))
    }

    pub(in crate::hub::cur) fn fetch_reachable_official(
        &self,
        catalog: &RepoCatalog,
        root_id: &str,
        before: &Profile,
        check: impl FnMut() -> Result<(), HubError>,
    ) -> Result<Vec<Recipe>, HubError> {
        let network = crate::network::Network::same_host(registry::REGISTRY_HOST)?
            .with_github_proxy(self.settings.github_proxy_fallback);
        let all = fetch_reachable(catalog, root_id, Some(before), check, |pkg_id| {
            registry::fetch_package(&network, catalog, pkg_id)
        })?;
        Ok(dedup_recipes(all))
    }

    fn fetch_reachable_repo(
        &self,
        source: &CurSourceConfig,
        catalog: &RepoCatalog,
        root_id: &str,
        check: impl FnMut() -> Result<(), HubError>,
    ) -> Result<Vec<Recipe>, HubError> {
        let registry = self.cur_registry();
        fetch_reachable(catalog, root_id, None, check, |pkg_id| {
            registry.fetch_repo_package(source, catalog, pkg_id)
        })
    }

    pub(in crate::hub::cur) fn preview_cur_with(
        &self,
        id: &str,
        version: &str,
        load: impl FnOnce(&Profile) -> Result<Vec<Recipe>, HubError>,
    ) -> Result<TransactionPlan, HubError> {
        self.preview_cur_with_verified(id, version, load)
            .map(|(plan, _)| plan)
    }

    pub(in crate::hub::cur) fn preview_cur_with_verified(
        &self,
        id: &str,
        version: &str,
        load: impl FnOnce(&Profile) -> Result<Vec<Recipe>, HubError>,
    ) -> Result<(TransactionPlan, (String, Profile)), HubError> {
        self.require_generation_deployment()?;
        let verified_active = self
            .active_runtime(true)?
            .ok_or(ProfileError::PlanChanged)?;
        let before = &verified_active.1;
        let mut current = TransactionPlan::between(before, before).map_err(HubError::Plan)?;
        if let Some(old) = before.entries.iter().find(|entry| {
            entry.enabled
                && entry.source.as_deref() == Some(id)
                && cur::valid_id(id)
                && cur::compare_versions(version, &entry.version)
                    == Some(std::cmp::Ordering::Greater)
        }) {
            // Only the outgoing release's host constraints may be stale. Keep the
            // original profile intact for solving, confirmation and publication.
            current.dependencies.retain(|edge| {
                !(edge.dependent == old.mod_id
                    && matches!(edge.state, DependencyState::VersionMismatch { .. })
                    && Dependency::parse(&edge.requirement)
                        .is_some_and(|dep| dep.system_match().is_some() || dep.is_bepinex()))
            });
        }
        self.validate_generation_plan(&current)?;
        let context = (self.plugins_dir()?, self.store.root().to_owned());
        let recipes = load(before)?;
        let mut plan = self.solve_cur(&recipes, &current, id, version)?;
        self.validate_generation_plan(&plan)?;
        plan.generation_active = true;
        plan.unmanaged = self.unmanaged_plugins()?;
        plan.deployment_context = Some(context);
        Ok((plan, verified_active))
    }

    pub(in crate::hub::cur) fn solve_cur(
        &self,
        recipes: &[Recipe],
        current: &TransactionPlan,
        id: &str,
        version: &str,
    ) -> Result<TransactionPlan, HubError> {
        if !recipes.iter().any(|recipe| {
            recipe.available() && recipe.package.id == id && recipe.version_key() == version
        }) {
            return Err(HubError::Plan(format!(
                "Unavailable CUR release {id}@{version}"
            )));
        }
        let mut ts_catalogue = if local::needs_thunderstore_catalogue(recipes) {
            self.cached_thunderstore_packages()
                .map(|pkgs| pkgs.as_ref().clone())
                .unwrap_or_default()
        } else {
            Vec::new()
        };
        let bepinex_status = self.bepinex_status().ok();
        let bepinex_ver = bepinex_status
            .as_ref()
            .and_then(cur::bepinex_version_triplet);
        let request =
            ExactRequirement::parse(&format!("{id}@{version}")).map_err(HubError::Plan)?;
        let external = local::collect_cur_external_providers(
            current,
            &mut ts_catalogue,
            bepinex_status.as_ref(),
        )?;
        let universe = CandidateUniverse::build_cur(
            &current.after,
            recipes,
            &ts_catalogue,
            request,
            external,
            bepinex_ver,
            &self.catalogs.identities,
        )
        .map_err(HubError::Plan)?;
        let mut plan = solver::preview(universe).map_err(HubError::DependencyResolution)?;
        plan.request = Some((id.to_owned(), version.to_owned()));
        for change in &plan.changes {
            if !matches!(
                change.action,
                PackageAction::Install | PackageAction::Upgrade | PackageAction::Replace
            ) {
                continue;
            }
            let entry = change.after.as_ref().ok_or(ProfileError::PlanChanged)?;
            if entry
                .source
                .as_deref()
                .is_some_and(|src| src.starts_with(crate::thunderstore::SOURCE_PREFIX))
            {
                continue;
            }
            let recipe = recipes
                .iter()
                .find(|recipe| {
                    recipe.available()
                        && Some(&recipe.package.id) == entry.source.as_ref()
                        && recipe.version_key() == entry.version
                })
                .ok_or(ProfileError::PlanChanged)?;
            plan.cur_external_hosts.extend(recipe.external_hosts());
            plan.cur_recipes.push(recipe.clone());
        }
        Ok(plan)
    }

    pub(in crate::hub::cur) fn apply_cur_with(
        &self,
        confirmed: &TransactionPlan,
        cancel: &AtomicBool,
        refresh: impl FnOnce(&Profile, &str, &str) -> Result<Vec<Recipe>, HubError>,
        import: &mut dyn FnMut(CurImport<'_>) -> Result<(), HubError>,
    ) -> Result<(), HubError> {
        self.apply_cur_plan_with(
            confirmed,
            cancel,
            || {
                let (id, version) = confirmed
                    .request
                    .as_ref()
                    .ok_or(ProfileError::PlanChanged)?;
                self.preview_cur_with_verified(id, version, |before| refresh(before, id, version))
            },
            import,
        )
    }

    pub(in crate::hub::cur) fn apply_cur_plan_with(
        &self,
        confirmed: &TransactionPlan,
        cancel: &AtomicBool,
        reverify: impl FnOnce() -> Result<(TransactionPlan, (String, Profile)), HubError>,
        import: &mut dyn FnMut(CurImport<'_>) -> Result<(), HubError>,
    ) -> Result<(), HubError> {
        check_cancel(cancel)?;
        let _lock = self.deployment_lock()?;
        self.ensure_game_closed()?;
        let (current, verified_active) = match reverify() {
            Err(HubError::Plan(_) | HubError::DependencyResolution(_)) => {
                return Err(ProfileError::PlanChanged.into());
            }
            result => result?,
        };
        if current != *confirmed {
            return Err(ProfileError::PlanChanged.into());
        }
        if current
            .changes
            .iter()
            .all(|change| change.action == PackageAction::Keep)
        {
            return Ok(());
        }
        for change in &current.changes {
            if !matches!(
                change.action,
                PackageAction::Install | PackageAction::Upgrade | PackageAction::Replace
            ) {
                continue;
            }
            if let Some(entry) = &change.after
                && entry
                    .source
                    .as_deref()
                    .is_some_and(|src| src.starts_with(crate::thunderstore::SOURCE_PREFIX))
            {
                check_cancel(cancel)?;
                import(CurImport::Thunderstore(entry))?;
            }
        }
        let lang_recipes: Vec<Recipe> = current
            .cur_recipes
            .iter()
            .filter(|recipe| recipe.package.kind == PackageKind::Localization)
            .cloned()
            .collect();
        for recipe in &current.cur_recipes {
            check_cancel(cancel)?;
            import(CurImport::Recipe(recipe))?;
        }
        self.publish_v2_verified(
            Some(&current.before),
            Some(&verified_active),
            &current.after,
            |_| check_cancel(cancel),
        )?;
        drop(_lock);
        for recipe in &lang_recipes {
            check_cancel(cancel)?;
            self.apply_cur_localization_from_store(recipe)?;
        }
        Ok(())
    }
}

fn fetch_reachable(
    catalog: &RepoCatalog,
    root_id: &str,
    before: Option<&Profile>,
    mut check: impl FnMut() -> Result<(), HubError>,
    mut fetch: impl FnMut(&str) -> Result<Vec<Recipe>, HubError>,
) -> Result<Vec<Recipe>, HubError> {
    let mut fetched = BTreeSet::new();
    let mut pending = VecDeque::from([root_id.to_owned()]);
    let mut all = Vec::new();
    while let Some(pkg_id) = pending.pop_front() {
        if !fetched.insert(pkg_id.clone()) || catalog.summary(&pkg_id).is_none() {
            continue;
        }
        check()?;
        let shard = fetch(&pkg_id)?;
        for recipe in &shard {
            if !recipe.available() {
                continue;
            }
            for raw in &recipe.relations.depends {
                if let Some(dep) = Dependency::parse(raw) {
                    let target = dep.package();
                    if !fetched.contains(target)
                        && catalog.summary(target).is_some()
                        && before.is_none_or(|profile| !before_satisfies(profile, &dep))
                    {
                        pending.push_back(target.to_owned());
                    }
                }
            }
        }
        all.extend(shard);
    }
    Ok(all)
}

pub(in crate::hub::cur) enum CurImport<'a> {
    Recipe(&'a Recipe),
    Thunderstore(&'a crate::profiles::ProfileEntry),
}

pub(crate) fn repo_id_from_package(id: &str) -> Option<&str> {
    let rest = id.strip_prefix(cur::PREFIX)?;
    let parts: Vec<&str> = rest.split('/').collect();
    match parts.as_slice() {
        [repo, _, _] if cur::valid_repo_id(repo) => Some(repo),
        _ => None,
    }
}

fn before_satisfies(before: &Profile, dep: &Dependency) -> bool {
    before.entries.iter().any(|entry| {
        entry.enabled
            && entry
                .source
                .as_deref()
                .is_some_and(|src| dep.matches(src, &entry.version))
    })
}

pub(in crate::hub::cur) fn dedup_recipes(recipes: Vec<Recipe>) -> Vec<Recipe> {
    let mut seen = BTreeSet::new();
    let mut unique = Vec::new();
    for recipe in recipes {
        if seen.insert((recipe.package.id.clone(), recipe.version_key())) {
            unique.push(recipe);
        }
    }
    unique
}

fn check_cancel(cancel: &AtomicBool) -> Result<(), HubError> {
    super::check_cancel(Some(cancel))
}

#[cfg(all(test, any(windows, target_os = "linux")))]
mod tests;

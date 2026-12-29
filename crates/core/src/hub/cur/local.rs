//! Local CUR v3 recipe preview, declarative assembly, and confirmed Profile v2 deployment.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::time::Duration;

use super::{Hub, HubError, check_cancel, dedup_recipes, unique_download_dir};
use crate::cur::{
    self, BRIDGE_ID, Dependency, InstallTarget, PREFIX, PackageKind, Recipe, SourceKind,
    SourceOrigin, SourceSpec, assemble,
};
use crate::install;
use crate::network::{DownloadProgress, Network, NetworkError, ReleaseAsset};
use crate::packages::{self, PackagePlan};
use crate::profiles::{Profile, ProfileError};
use crate::store::Store;
use crate::transactions::{
    DependencyState, PackageAction, TransactionPlan, solver,
    universe::{CandidateUniverse, ExactRequirement, VerifiedProvider},
};

#[cfg(all(test, any(windows, target_os = "linux")))]
#[path = "local_tests.rs"]
mod local_tests;

impl Hub {
    /// Parses a local CUR v3 recipe file (`.toml` or `.json`), solves dependencies,
    /// and returns a read-only `TransactionPlan` ready for Task Center review.
    pub fn preview_cur_local_recipe(
        &self,
        recipe_path: &Path,
    ) -> Result<TransactionPlan, HubError> {
        self.preview_cur_local_recipe_with_optdepends(recipe_path, &[])
    }

    /// Parses a local CUR v3 recipe and includes any user-selected `optdepends` requirements.
    pub fn preview_cur_local_recipe_with_optdepends(
        &self,
        recipe_path: &Path,
        selected_optdepends: &[String],
    ) -> Result<TransactionPlan, HubError> {
        self.preview_cur_local_recipe_with(recipe_path, selected_optdepends, |recipe, before| {
            self.load_remote_deps_for_recipe(recipe, before, || Ok(()))
        })
    }

    /// Re-verifies the confirmed local recipe plan under the deployment lock,
    /// downloads HTTPS sources (or checks user-supplied manual files), runs
    /// declarative assembly, imports into the Store, and publishes Profile v2.
    pub fn apply_cur_local_recipe(
        &self,
        confirmed: &TransactionPlan,
        manual_files: &BTreeMap<String, PathBuf>,
        progress: &mut dyn FnMut(DownloadProgress),
        cancel: &AtomicBool,
    ) -> Result<(), HubError> {
        let ts_catalogue = self.cached_thunderstore_packages().ok();
        let ts_slice = ts_catalogue.as_deref().map(Vec::as_slice).unwrap_or(&[]);
        let mut import = |item: LocalImport<'_>| match item {
            LocalImport::Recipe(recipe) => {
                self.fetch_and_import_recipe(recipe, manual_files, progress, cancel)
            }
            LocalImport::Thunderstore(entry) => {
                self.stage_thunderstore_entry(entry, ts_slice, progress, Some(cancel))
            }
        };
        self.apply_cur_local_recipe_with(
            confirmed,
            cancel,
            |recipe, before| {
                self.load_remote_deps_for_recipe(recipe, before, || check_cancel(cancel))
            },
            &mut import,
        )
    }

    fn preview_cur_local_recipe_with(
        &self,
        recipe_path: &Path,
        selected_optdepends: &[String],
        load_remote: impl FnOnce(&Recipe, &Profile) -> Result<Vec<Recipe>, HubError>,
    ) -> Result<TransactionPlan, HubError> {
        self.preview_cur_local_recipe_with_verified(recipe_path, selected_optdepends, load_remote)
            .map(|(plan, _)| plan)
    }

    fn preview_cur_local_recipe_with_verified(
        &self,
        recipe_path: &Path,
        selected_optdepends: &[String],
        load_remote: impl FnOnce(&Recipe, &Profile) -> Result<Vec<Recipe>, HubError>,
    ) -> Result<(TransactionPlan, (String, Profile)), HubError> {
        let mut recipe = Recipe::parse_local_file(recipe_path).map_err(HubError::Plan)?;
        let mut normalized_opt = Vec::new();
        for opt in selected_optdepends {
            if !recipe
                .relations
                .optdepends
                .iter()
                .any(|declared| declared.requirement == *opt)
            {
                return Err(HubError::Plan(format!(
                    "Selected optional dependency is not declared by recipe: {opt}"
                )));
            }
            if !normalized_opt.contains(opt) {
                normalized_opt.push(opt.clone());
                if !recipe.relations.depends.contains(opt) {
                    recipe.relations.depends.push(opt.clone());
                }
            }
        }
        self.require_generation_deployment()?;
        let verified_active = self
            .active_runtime(true)?
            .ok_or(ProfileError::PlanChanged)?;
        let before = &verified_active.1;
        let id = recipe.package.id.clone();
        let version = recipe.version_key();
        let mut current = TransactionPlan::between(before, before).map_err(HubError::Plan)?;
        if let Some(old) = before.entries.iter().find(|entry| {
            entry.enabled
                && entry.source.as_deref() == Some(id.as_str())
                && cur::compare_versions(&version, &entry.version)
                    == Some(std::cmp::Ordering::Greater)
        }) {
            current.dependencies.retain(|edge| {
                !(edge.dependent == old.mod_id
                    && matches!(edge.state, DependencyState::VersionMismatch { .. })
                    && Dependency::parse(&edge.requirement)
                        .is_some_and(|dep| dep.system_match().is_some() || dep.is_bepinex()))
            });
        }
        self.validate_generation_plan(&current)?;
        let context = (self.plugins_dir()?, self.store.root().to_owned());
        let mut all_recipes = vec![recipe.clone()];
        all_recipes.extend(load_remote(&recipe, before)?);
        let all_recipes = dedup_recipes(all_recipes);
        let mut ts_catalogue = if needs_thunderstore_catalogue(&all_recipes) {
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
        let external =
            collect_cur_external_providers(&current, &mut ts_catalogue, bepinex_status.as_ref())?;
        let universe = CandidateUniverse::build_cur(
            &current.after,
            &all_recipes,
            &ts_catalogue,
            request,
            external,
            bepinex_ver,
            &self.catalogs.identities,
        )
        .map_err(HubError::Plan)?;
        let mut plan = solver::preview(universe).map_err(HubError::DependencyResolution)?;
        plan.request = Some((id.clone(), version.clone()));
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
            let matched = all_recipes
                .iter()
                .find(|candidate| {
                    candidate.available()
                        && Some(&candidate.package.id) == entry.source.as_ref()
                        && candidate.version_key() == entry.version
                })
                .ok_or(ProfileError::PlanChanged)?;
            plan.cur_external_hosts.extend(matched.external_hosts());
            plan.cur_recipes.push(matched.clone());
        }
        self.validate_generation_plan(&plan)?;
        plan.generation_active = true;
        plan.unmanaged = self.unmanaged_plugins()?;
        plan.deployment_context = Some(context);
        plan.cur_local_recipe_path = Some(recipe_path.to_path_buf());
        plan.cur_selected_optdepends = normalized_opt;
        Ok((plan, verified_active))
    }

    fn apply_cur_local_recipe_with(
        &self,
        confirmed: &TransactionPlan,
        cancel: &AtomicBool,
        load_remote: impl FnOnce(&Recipe, &Profile) -> Result<Vec<Recipe>, HubError>,
        import: &mut dyn FnMut(LocalImport<'_>) -> Result<(), HubError>,
    ) -> Result<(), HubError> {
        check_cancel(cancel)?;
        let _lock = self.deployment_lock()?;
        self.ensure_game_closed()?;
        let recipe_path = confirmed
            .cur_local_recipe_path
            .as_deref()
            .ok_or(ProfileError::PlanChanged)?;
        let (current, verified_active) = match self.preview_cur_local_recipe_with_verified(
            recipe_path,
            &confirmed.cur_selected_optdepends,
            load_remote,
        ) {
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
                import(LocalImport::Thunderstore(entry))?;
            }
        }
        for recipe in &current.cur_recipes {
            check_cancel(cancel)?;
            import(LocalImport::Recipe(recipe))?;
        }
        let lang_recipes: Vec<Recipe> = current
            .cur_recipes
            .iter()
            .filter(|recipe| recipe.package.kind == PackageKind::Localization)
            .cloned()
            .collect();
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

    pub(super) fn apply_cur_localization_from_store(
        &self,
        recipe: &Recipe,
    ) -> Result<(), HubError> {
        let mod_id = recipe.store_id();
        let version = recipe.version_key();
        let Some(payload) = self.store.resolve(&mod_id, &version) else {
            return Err(HubError::Plan(format!(
                "Missing stored localization payload for {mod_id}@{version}"
            )));
        };
        let Some(manifest) = self.store.read_entry(&mod_id, &version) else {
            return Err(HubError::Plan(format!(
                "Missing stored localization manifest for {mod_id}@{version}"
            )));
        };
        let lang_file = manifest
            .files
            .iter()
            .find(|file| file.path.starts_with("lang/"))
            .ok_or_else(|| HubError::Plan("CUR localization contains no lang/ file".into()))?;
        let staged = payload.join(&lang_file.path);
        let plan = self.plan_localization(&staged, None)?;
        self.apply_localization(&plan)
    }

    pub(super) fn load_remote_deps_for_recipe(
        &self,
        recipe: &Recipe,
        before: &Profile,
        mut check: impl FnMut() -> Result<(), HubError>,
    ) -> Result<Vec<Recipe>, HubError> {
        let needs_remote = recipe.relations.depends.iter().any(|raw| {
            let Some(dep) = Dependency::parse(raw) else {
                return false;
            };
            if dep.system_match().is_some()
                || dep.is_bepinex()
                || !cur::valid_official_id(dep.package())
            {
                return false;
            }
            !before.entries.iter().any(|entry| {
                entry.enabled
                    && entry
                        .source
                        .as_deref()
                        .is_some_and(|src| dep.matches(src, &entry.version))
            })
        });
        if !needs_remote {
            return Ok(Vec::new());
        }
        check()?;
        let registry = self.cur_registry();
        let catalog = registry.fetch_catalog()?;
        let mut recipes = Vec::new();
        let mut fetched = std::collections::BTreeSet::new();
        for raw in &recipe.relations.depends {
            let Some(dep) = Dependency::parse(raw) else {
                continue;
            };
            let target = dep.package();
            if !cur::valid_official_id(target) || !fetched.insert(target.to_owned()) {
                continue;
            }
            check()?;
            if catalog.summary(target).is_some() {
                recipes
                    .extend(self.fetch_reachable_official(&catalog, target, before, &mut check)?);
            }
        }
        Ok(dedup_recipes(recipes))
    }

    pub(super) fn fetch_and_import_recipe(
        &self,
        recipe: &Recipe,
        manual_files: &BTreeMap<String, PathBuf>,
        progress: &mut dyn FnMut(DownloadProgress),
        cancel: &AtomicBool,
    ) -> Result<(), HubError> {
        if recipe.package.kind == PackageKind::Metapack {
            return Ok(());
        }
        let dir = unique_download_dir(&self.download_cache())?;
        let result = (|| {
            let downloads_dir = dir.join("downloads");
            let https_sources: Vec<&SourceSpec> = recipe
                .sources
                .iter()
                .filter(|source| matches!(source.origin, SourceOrigin::Https { .. }))
                .collect();
            let multi_https = https_sources.len() > 1;
            let known_total: Option<u64> = if multi_https {
                https_sources
                    .iter()
                    .try_fold(0u64, |acc, source| acc.checked_add(source.size_bytes?))
            } else {
                None
            };
            let mut completed_bytes = 0u64;
            let mut local_sources = BTreeMap::new();
            for source in &recipe.sources {
                check_cancel(cancel)?;
                match &source.origin {
                    SourceOrigin::Https { url } => {
                        fs::create_dir_all(&downloads_dir).map_err(HubError::Io)?;
                        let max_bytes = source_max_bytes(source)?;
                        let is_github = reqwest::Url::parse(url)
                            .ok()
                            .and_then(|u| u.host_str().map(str::to_ascii_lowercase))
                            .as_deref()
                            == Some("github.com");
                        let network = Network::cur_source(url, false)?
                            .with_github_proxy(is_github && self.settings.github_proxy_fallback);
                        let ext = match source.kind {
                            SourceKind::Archive => {
                                source.format.map_or("bin", |f| f.extension()).to_owned()
                            }
                            SourceKind::File => "bin".to_owned(),
                        };
                        let dest = downloads_dir.join(format!("{}.{ext}", source.id));
                        let mut forward_progress = |chunk: DownloadProgress| {
                            if multi_https {
                                progress(DownloadProgress {
                                    written: completed_bytes.saturating_add(chunk.written),
                                    total: known_total,
                                });
                            } else {
                                progress(chunk);
                            }
                        };
                        let written = network
                            .download_release(
                                ReleaseAsset {
                                    url,
                                    sha256: &source.sha256,
                                },
                                &dest,
                                max_bytes,
                                Duration::from_secs(180),
                                &mut forward_progress,
                                Some(cancel),
                            )
                            .map_err(|error| map_download_error(error, Some(cancel)))?;
                        verify_downloaded_size(source, written)?;
                        completed_bytes = completed_bytes.saturating_add(written);
                        local_sources.insert(source.id.clone(), dest);
                    }
                    SourceOrigin::Manual { filename_hint, .. } => {
                        let Some(supplied) = manual_files.get(&source.id) else {
                            return Err(HubError::Plan(format!(
                                "Missing manual file for source '{}' ({filename_hint})",
                                source.id
                            )));
                        };
                        local_sources.insert(source.id.clone(), supplied.clone());
                    }
                }
            }
            check_cancel(cancel)?;
            self.import_assembled_recipe(recipe, &local_sources, &dir)
        })();
        let _ = fs::remove_dir_all(&dir);
        result
    }

    pub(in crate::hub::cur) fn import_assembled_recipe(
        &self,
        recipe: &Recipe,
        source_files: &BTreeMap<String, PathBuf>,
        scratch: &Path,
    ) -> Result<(), HubError> {
        self.import_assembled_recipe_into(recipe, source_files, scratch, &self.store, || {
            self.plugins_dir()
        })
        .map(|_| ())
    }

    pub(in crate::hub::cur) fn import_assembled_recipe_into(
        &self,
        recipe: &Recipe,
        source_files: &BTreeMap<String, PathBuf>,
        scratch: &Path,
        store: &Store,
        target_root: impl FnOnce() -> Result<PathBuf, HubError>,
    ) -> Result<String, HubError> {
        let mod_id = recipe.store_id();
        if recipe.package.kind == PackageKind::Metapack {
            return Ok(mod_id);
        }
        let assembled =
            assemble::assemble(recipe, source_files, scratch).map_err(HubError::Plan)?;
        if recipe.package.id == BRIDGE_ID {
            validate_bridge_assembled(assembled.plugin_files(), &recipe.package.version)?;
        }
        let multi_target = assembled
            .files_by_target
            .keys()
            .any(|target| *target != InstallTarget::Plugins);
        let (files, layout_version) = if multi_target {
            let mut combined = Vec::new();
            for (target, list) in &assembled.files_by_target {
                let prefix = match target {
                    InstallTarget::Plugins => "plugins",
                    InstallTarget::Patchers => "patchers",
                    InstallTarget::Config => "config",
                    InstallTarget::Sprites => "sprites",
                    InstallTarget::Lang => "lang",
                };
                for file in list {
                    combined.push(install::PackageFile {
                        relative: Path::new(prefix).join(&file.relative),
                        staged: file.staged.clone(),
                        size: file.size,
                    });
                }
            }
            (combined, Some(2))
        } else {
            (assembled.plugin_files().to_vec(), None)
        };
        if files.is_empty() {
            return Err(HubError::Plan(
                "CUR recipe produced no files to install".into(),
            ));
        }
        let version = recipe.version_key();
        let plugins_root = target_root()?;
        let (single, target) = if multi_target {
            (false, plugins_root.join(&mod_id))
        } else if let Some(dir) = &assembled.plugin_directory {
            (false, plugins_root.join(dir))
        } else {
            let deployment = crate::profiles::deployment_from_paths(
                files.iter().filter_map(|file| file.relative.to_str()),
            );
            let single = matches!(deployment, crate::profiles::Deployment::File(_));
            let target = deployment.target(&mod_id, &recipe.package.id, &plugins_root);
            (single, target)
        };
        let plan = PackagePlan {
            target,
            target_existed: false,
            previous: None,
            managed_previous: None,
            replacement: None,
            mod_id: mod_id.clone(),
            version: version.clone(),
            source: recipe.package.id.clone(),
            staging: scratch.join("pkg"),
            files,
            single,
            plugin_directory: assembled.plugin_directory,
            layout_version,
            warnings: Vec::new(),
            dependencies: recipe.relations.depends.clone(),
        };
        let imported = packages::import_package(&plan, store)?;
        if !store
            .read_entry(&mod_id, &version)
            .is_some_and(|entry| entry.source == plan.source)
        {
            return Err(ProfileError::PlanChanged.into());
        }
        Ok(imported.mod_id)
    }
}

fn validate_bridge_assembled(
    plugin_files: &[install::PackageFile],
    version: &str,
) -> Result<(), HubError> {
    use crate::bridge::{BRIDGE_GUID, install as bridge, proto};
    use crate::mods;

    let payload = install::PackagePayload {
        files: plugin_files.to_vec(),
        single: plugin_files.len() == 1,
    };
    let files = bridge::validate_payload(&payload).map_err(HubError::Plan)?;
    let guid = mods::read_identity(&files.plugin).and_then(|(_, guid)| guid);
    let protocol = mods::bridge_protocol(&files.core);
    if guid.as_deref() != Some(BRIDGE_GUID)
        || mods::read_mod_version(&files.plugin).as_deref() != Some(version)
    {
        return Err(HubError::Plan(format!(
            "CuprumBridge payload does not match version {version} or GUID {BRIDGE_GUID}"
        )));
    }
    if !protocol.is_some_and(|(major, _)| major == proto::PROTO_MAJOR) {
        return Err(HubError::Plan(format!(
            "CuprumBridge {version} protocol {protocol:?} is incompatible: host requires {}.{} or newer minor with the same major",
            proto::PROTO_MAJOR,
            proto::PROTO_MINOR
        )));
    }
    Ok(())
}

enum LocalImport<'a> {
    Recipe(&'a Recipe),
    Thunderstore(&'a crate::profiles::ProfileEntry),
}

pub(super) fn source_max_bytes(source: &SourceSpec) -> Result<u64, HubError> {
    let cap = match source.kind {
        SourceKind::Archive => install::MAX_ARCHIVE_BYTES,
        SourceKind::File => assemble::MAX_SINGLE_FILE_BYTES,
    };
    match source.size_bytes {
        Some(expected) if expected == 0 || expected > cap => Err(HubError::Plan(format!(
            "CUR source '{}' declares unsupported size {expected} bytes (limit {cap})",
            source.id
        ))),
        Some(expected) => Ok(expected),
        None => Ok(cap),
    }
}

pub(super) fn verify_downloaded_size(source: &SourceSpec, written: u64) -> Result<(), HubError> {
    if let Some(expected) = source.size_bytes
        && written != expected
    {
        return Err(HubError::Plan(format!(
            "CUR source '{}' downloaded {written} bytes, expected {expected}",
            source.id
        )));
    }
    Ok(())
}

pub(super) fn map_download_error(error: NetworkError, cancel: Option<&AtomicBool>) -> HubError {
    if matches!(
        &error,
        NetworkError::Read { source, .. } if source.kind() == std::io::ErrorKind::Interrupted
    ) && cancel.is_some_and(|flag| flag.load(std::sync::atomic::Ordering::Relaxed))
    {
        HubError::Cancelled
    } else {
        error.without_url_parameters().into()
    }
}

pub(super) fn needs_thunderstore_catalogue(recipes: &[Recipe]) -> bool {
    recipes.iter().any(|recipe| {
        recipe.available()
            && recipe
                .relations
                .depends
                .iter()
                .filter_map(|raw| Dependency::parse(raw))
                .any(|dep| dep.thunderstore_package().is_some())
    })
}

pub(super) fn collect_cur_external_providers(
    current: &TransactionPlan,
    ts_catalogue: &mut Vec<crate::thunderstore::Package>,
    bepinex_status: Option<&install::Status>,
) -> Result<Vec<VerifiedProvider>, HubError> {
    use crate::hub::thunderstore::{BEPINEX_PACK, BEPINEX_PACK_VERSION, satisfies_bepinex_pack};

    let mut external = BTreeMap::new();
    for edge in &current.dependencies {
        if edge.requirement.starts_with(PREFIX)
            || matches!(edge.state, DependencyState::VersionMismatch { .. })
            || matches!(
                edge.state,
                DependencyState::Matched { .. } | DependencyState::ExternalVerified { .. }
            )
        {
            continue;
        }
        if Dependency::parse(&edge.requirement).is_some_and(|d| d.is_bepinex()) {
            continue;
        }
        let requirement = ExactRequirement::parse(&edge.requirement).map_err(HubError::Plan)?;
        external.insert(
            requirement.clone(),
            VerifiedProvider {
                requirement,
                evidence: edge.requirement.clone(),
            },
        );
    }
    if !ts_catalogue.is_empty() {
        ts_catalogue.retain(|package| !package.full_name.eq_ignore_ascii_case(BEPINEX_PACK));
        let managed_pack = current.after.entries.iter().any(|entry| {
            entry
                .source
                .as_deref()
                .and_then(|src| src.strip_prefix(crate::thunderstore::SOURCE_PREFIX))
                .is_some_and(|id| id.eq_ignore_ascii_case(BEPINEX_PACK))
        });
        if !managed_pack
            && bepinex_status.is_some_and(satisfies_bepinex_pack)
            && !external
                .keys()
                .any(|req| req.package.eq_ignore_ascii_case(BEPINEX_PACK))
        {
            let requirement =
                ExactRequirement::parse(&format!("{BEPINEX_PACK}-{BEPINEX_PACK_VERSION}"))
                    .map_err(HubError::Plan)?;
            external.insert(
                requirement.clone(),
                VerifiedProvider {
                    requirement,
                    evidence: "Verified Mono BepInEx 5 runtime".into(),
                },
            );
        }
    }
    Ok(external.into_values().collect())
}

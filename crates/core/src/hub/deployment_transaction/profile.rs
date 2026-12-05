//! Generation-mode profile changes, switch planning and rollback.
use super::*;

impl Hub {
    pub fn generation_active(&self) -> Result<bool, HubError> {
        let Some(game) = self.game_folder() else {
            return Ok(false);
        };
        Ok(GenerationStore::managed_installation(&game)?)
    }

    pub(in crate::hub) fn apply_generation_profile_change(
        &self,
        expected_before: &Profile,
        after: &Profile,
    ) -> Result<(), HubError> {
        let _lock = self.thunderstore_apply_lock()?;
        self.apply_generation_profile_change_locked(expected_before, after)
    }

    fn apply_generation_profile_change_locked(
        &self,
        expected_before: &Profile,
        after: &Profile,
    ) -> Result<(), HubError> {
        self.check_pending_install()?;
        if self.game_running()? {
            return Err(HubError::GameRunning);
        }
        let game = self.game_folder().ok_or(HubError::NoGameFolder)?;
        let deployment = GenerationStore::open(&game)?;
        let active = deployment.active_id()?.ok_or_else(changed)?;
        let old = deployment.verify(&active)?;
        let mut before = old.profile().clone();
        before.active = true;
        if &before != expected_before || before.name != after.name || before.id != after.id {
            return Err(changed());
        }
        self.validate_generation_dependencies(after)?;
        let next = deployment.build(after, &self.store)?;
        self.validate_generation_payload(&deployment, next.id())?;
        self.commit_generation(&deployment, &active, next.id(), &before, after)
    }

    pub(in crate::hub) fn apply_generation_package(
        &self,
        plan: &PackagePlan,
    ) -> Result<packages::PackageReport, HubError> {
        let _lock = self.thunderstore_apply_lock()?;
        self.check_pending_install()?;
        if self.game_running()? {
            return Err(HubError::GameRunning);
        }
        if plan.previous.is_some() {
            return Err(changed());
        }
        let plugins = self.plugins_dir()?;
        if plan.target.parent() != Some(plugins.as_path())
            || plan.target.exists() != plan.target_existed
        {
            return Err(changed());
        }
        let (_, mut after) = self.active_profile().ok_or_else(changed)?;
        let before = after.clone();
        let previous = if let Some(replacement) = &plan.replacement {
            self.check_thunderstore_plan(plan, &plugins, true)?;
            Some(
                after
                    .entries
                    .iter()
                    .position(|e| e == replacement)
                    .ok_or_else(changed)?,
            )
        } else {
            after
                .entries
                .iter()
                .position(|e| e.mod_id.eq_ignore_ascii_case(&plan.mod_id))
        };
        let mut entry = profiles::ProfileEntry {
            mod_id: plan.mod_id.clone(),
            version: plan.version.clone(),
            source: Some(plan.source.clone()),
            dependencies: plan.dependencies.clone(),
            ..Default::default()
        };
        if let Some(index) = previous {
            let old = &after.entries[index];
            let target = profiles::entry_target(old, &self.store, &plugins).ok_or_else(changed)?;
            if plan.managed_previous.as_ref() != Some(&target)
                || (plan.replacement.is_none()
                    && (old.source.as_deref() != Some(plan.source.as_str())
                        || old.mod_id != plan.mod_id
                        || !crate::version::HubVersion::parse_external(&old.version)
                            .zip(crate::version::HubVersion::parse_external(&plan.version))
                            .is_some_and(|(old, new)| new >= old)))
            {
                return Err(changed());
            }
            entry.enabled = old.enabled;
            entry.automatic = old.automatic;
        } else if plan.managed_previous.is_some() || plan.target_existed {
            return Err(changed());
        }
        if plan.source == crate::hub::local_import::SOURCE {
            self.check_local_import(plan, &plugins, false)?;
        }
        if self.catalogs.identities.for_alias(&plan.source).is_some() {
            self.check_identity_conflicts(plan, &self.scan_mods()?)?;
        }
        let stored = packages::import_package(plan, &self.store)?;
        let target = profiles::entry_target(&entry, &self.store, &plugins).ok_or_else(changed)?;
        if target != plan.target {
            return Err(changed());
        }
        if let Some(index) = previous {
            after.entries[index] = entry;
        } else {
            after.entries.push(entry);
        }
        self.apply_generation_profile_change_locked(&before, &after)?;
        let applied = profiles::ApplyReport {
            applied: vec![profiles::ApplyOp::Deploy {
                target,
                mod_id: plan.mod_id.clone(),
                version: plan.version.clone(),
            }],
            remaining: vec![],
        };
        Ok(packages::PackageReport {
            stored,
            files: plan.files.len(),
            backup: None,
            profile: after.name,
            applied,
        })
    }

    pub(in crate::hub) fn plan_generation_profile(
        &self,
        name: &str,
    ) -> Result<Vec<profiles::ApplyOp>, HubError> {
        self.check_pending_install()?;
        let game = self.game_folder().ok_or(HubError::NoGameFolder)?;
        let deployment = GenerationStore::open(&game)?;
        let active = deployment.active_id()?.ok_or_else(changed)?;
        let old = deployment.verify(&active)?;
        let target = self.profiles.load(name).ok_or_else(changed)?;
        self.validate_generation_dependencies(&target)?;
        let plugins = self.plugins_dir()?;
        let targets = |profile: &Profile| -> Result<
            std::collections::BTreeMap<PathBuf, (String, String)>,
            HubError,
        > {
            let mut result = std::collections::BTreeMap::new();
            for entry in profile.entries.iter().filter(|e| e.enabled) {
                let path =
                    profiles::entry_target(entry, &self.store, &plugins).ok_or_else(changed)?;
                if result
                    .insert(path, (entry.mod_id.clone(), entry.version.clone()))
                    .is_some()
                {
                    return Err(changed());
                }
            }
            Ok(result)
        };
        let before = targets(old.profile())?;
        let after = targets(&target)?;
        let mut ops = vec![];
        for path in before.keys() {
            if !after.contains_key(path) {
                ops.push(profiles::ApplyOp::Remove {
                    target: path.clone(),
                });
            }
        }
        for (path, (mod_id, version)) in &after {
            if before.get(path) != after.get(path) {
                ops.push(profiles::ApplyOp::Deploy {
                    target: path.clone(),
                    mod_id: mod_id.clone(),
                    version: version.clone(),
                });
            }
        }
        Ok(ops)
    }

    pub(in crate::hub) fn apply_generation_profile(
        &self,
        name: &str,
        confirmed: &[profiles::ApplyOp],
    ) -> Result<profiles::ApplyReport, HubError> {
        let _lock = self.thunderstore_apply_lock()?;
        self.check_pending_install()?;
        if self.game_running()? {
            return Err(HubError::GameRunning);
        }
        if self.plan_generation_profile(name)? != confirmed {
            return Err(changed());
        }
        let game = self.game_folder().ok_or(HubError::NoGameFolder)?;
        let deployment = GenerationStore::open(&game)?;
        let active = deployment.active_id()?.ok_or_else(changed)?;
        let old = deployment.verify(&active)?;
        let mut before = old.profile().clone();
        before.active = true;
        let mut after = self
            .profiles
            .prepare_generation_profile(name)
            .map_err(HubError::Io)?;
        after.active = true;
        let next = deployment.build(&after, &self.store)?;
        self.validate_generation_payload(&deployment, next.id())?;
        if self.plan_generation_profile(name)? != confirmed {
            return Err(changed());
        }
        self.commit_generation(&deployment, &active, next.id(), &before, &after)?;
        Ok(profiles::ApplyReport {
            applied: confirmed.to_vec(),
            remaining: vec![],
        })
    }

    pub(in crate::hub) fn validate_generation_payload(
        &self,
        deployment: &GenerationStore,
        id: &str,
    ) -> Result<(), HubError> {
        let plugins = deployment.verified_plugins(id)?;
        let mods = crate::mods::scan(
            &plugins,
            &self.metadata,
            &self.catalogs,
            &self.settings.ignored_dependency_names,
        )?;
        let requirements = mods
            .iter()
            .flat_map(|item| {
                let mut requirements = self.catalogs.dependencies.requirements_for(&[&item.name]);
                requirements.extend(
                    item.dll_paths
                        .iter()
                        .flat_map(|path| crate::mods::read_dependencies(path)),
                );
                requirements
            })
            .collect::<Vec<_>>();
        let issues = crate::mods::check_requirements(&requirements, &mods, self.sources.as_ref());
        if !issues.is_empty() {
            return Err(HubError::Dependencies(issues));
        }
        Ok(())
    }

    pub(in crate::hub) fn validate_generation_dependencies(
        &self,
        profile: &Profile,
    ) -> Result<(), HubError> {
        let plan = TransactionPlan::between(profile, profile).map_err(plan_error)?;
        for edge in &plan.dependencies {
            if matches!(edge.state, DependencyState::Matched { .. }) {
                continue;
            }
            if edge
                .requirement
                .eq_ignore_ascii_case(&format!("{BEPINEX_PACK}-{BEPINEX_PACK_VERSION}"))
                && satisfies_bepinex_pack(&self.bepinex_status()?)
            {
                continue;
            }
            if matches!(edge.state, DependencyState::NoManagedProvider)
                && crate::thunderstore::dependency(&edge.requirement).is_some_and(
                    |(package, version)| self.verified_profile_provider(profile, package, version),
                )
            {
                continue;
            }
            return Err(plan_error(format!(
                "{} requires {}",
                edge.dependent, edge.requirement
            )));
        }
        Ok(())
    }

    pub(in crate::hub) fn verified_profile_provider(
        &self,
        profile: &Profile,
        package: &str,
        version: &str,
    ) -> bool {
        let Some(identity) = self.catalogs.identities.get(package) else {
            return false;
        };
        let mut matches = 0;
        for entry in profile.entries.iter().filter(|entry| {
            entry.enabled
                && entry
                    .source
                    .as_deref()
                    .is_some_and(|source| identity.aliases(source))
        }) {
            let Some(manifest) = self.store.read_entry(&entry.mod_id, &entry.version) else {
                return false;
            };
            let Some(payload) = self.store.resolve(&entry.mod_id, &entry.version) else {
                return false;
            };
            if entry.source.as_ref() != Some(&manifest.source)
                || crate::store::verify_payload(&payload, &manifest).is_err()
            {
                return false;
            }
            for file in &manifest.files {
                if crate::install::is_dll_file(std::path::Path::new(&file.path))
                    && crate::mods::read_dll_evidence(&payload.join(&file.path)).is_some_and(
                        |evidence| {
                            evidence
                                .plugin_guid
                                .as_deref()
                                .is_some_and(|guid| guid.eq_ignore_ascii_case(&identity.guid))
                                && evidence
                                    .plugin_version
                                    .as_deref()
                                    .is_some_and(|plugin| identity.provides(version, plugin))
                        },
                    )
                {
                    matches += 1;
                }
            }
        }
        matches == 1
    }

    pub fn joint_rollback_candidates(
        &self,
    ) -> Result<Vec<profiles::generations::Generation>, HubError> {
        let game = self.game_folder().ok_or(HubError::NoGameFolder)?;
        let deployment = GenerationStore::open(&game)?;
        let Some(id) = deployment.active_id()? else {
            return Ok(vec![]);
        };
        let active = deployment.verify(&id)?;
        Ok(deployment
            .history(active.profile())?
            .into_iter()
            .filter(|g| {
                g.id() != id
                    && g.profile().name == active.profile().name
                    && g.profile() != active.profile()
            })
            .collect())
    }

    /// The caller must show the complete target profile before confirming rollback.
    pub fn rollback_joint_generation(
        &self,
        generation: &str,
        confirmed: &Profile,
    ) -> Result<(), HubError> {
        let _lock = self.thunderstore_apply_lock()?;
        self.check_pending_install()?;
        if self.game_running()? {
            return Err(HubError::GameRunning);
        }
        let game = self.game_folder().ok_or(HubError::NoGameFolder)?;
        let deployment = GenerationStore::open(&game)?;
        let active = deployment.active_id()?.ok_or_else(changed)?;
        let old = deployment.verify(&active)?;
        let next = deployment.verify(generation)?;
        if old.profile().id != next.profile().id
            || old.profile().name != next.profile().name
            || next.profile() != confirmed
        {
            return Err(changed());
        }
        self.validate_generation_dependencies(next.profile())?;
        let mut before = old.profile().clone();
        before.active = true;
        let mut after = next.profile().clone();
        after.active = true;
        let rebuilt = deployment.build(&after, &self.store)?;
        self.validate_generation_payload(&deployment, rebuilt.id())?;
        self.commit_generation(&deployment, &active, rebuilt.id(), &before, &after)
    }
}

//! Generation-mode profile changes, switch planning and rollback.
use super::*;

impl Hub {
    pub fn generation_active(&self) -> Result<bool, HubError> {
        Ok(self.active_runtime(false)?.is_some())
    }

    #[cfg(test)]
    pub(in crate::hub) fn apply_generation_profile_change(
        &self,
        expected_before: &Profile,
        after: &Profile,
    ) -> Result<(), HubError> {
        let _lock = self.deployment_lock()?;
        self.apply_generation_profile_change_locked(expected_before, after)
    }

    fn apply_generation_profile_change_locked(
        &self,
        expected_before: &Profile,
        after: &Profile,
    ) -> Result<(), HubError> {
        if expected_before.name != after.name || expected_before.id != after.id {
            return Err(changed());
        }
        self.publish_v2(Some(expected_before), after, || Ok(()))
    }

    pub(in crate::hub) fn apply_generation_package(
        &self,
        plan: &PackagePlan,
    ) -> Result<packages::PackageReport, HubError> {
        let _lock = self.deployment_lock()?;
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
            self.check_thunderstore_plan(plan, &plugins)?;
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
            self.check_local_import(plan, &plugins)?;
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
        after.prune_mismatches();
        self.apply_generation_profile_change_locked(&before, &after)?;
        let plugins = self.plugins_dir()?;
        let target = profiles::entry_target(
            after
                .entries
                .iter()
                .find(|entry| entry.mod_id == plan.mod_id)
                .ok_or_else(changed)?,
            &self.store,
            &plugins,
        )
        .ok_or_else(changed)?;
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
        let verified = self.active_runtime(true)?;
        self.plan_generation_profile_with(name, verified.as_ref().map(|(_, profile)| profile))
            .map(|(ops, _)| ops)
    }

    fn plan_generation_profile_with(
        &self,
        name: &str,
        active: Option<&Profile>,
    ) -> Result<(Vec<profiles::ApplyOp>, Profile), HubError> {
        let old = active.cloned().unwrap_or_default();
        let target = self.desktop_profile(name)?;
        self.validate_generation_dependencies(&target)?;
        let plugins = if old.active {
            self.plugins_dir()?
        } else {
            let game = self.game_folder().ok_or(HubError::NoGameFolder)?;
            let loader = crate::paths::resolve_child(&game, "BepInEx");
            crate::paths::resolve_child(&loader, "plugins")
        };
        let targets = |profile: &Profile| -> Result<
            std::collections::BTreeMap<PathBuf, (String, String)>,
            HubError,
        > {
            let mut result = std::collections::BTreeMap::new();
            for entry in profile
                .entries
                .iter()
                .filter(|e| e.enabled && e.has_plugin_unit())
            {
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
        let before = targets(&old)?;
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
        Ok((ops, target))
    }

    pub(in crate::hub) fn apply_generation_profile(
        &self,
        name: &str,
        confirmed: &[profiles::ApplyOp],
    ) -> Result<profiles::ApplyReport, HubError> {
        let _lock = self.deployment_lock()?;
        if self.game_running()? {
            return Err(HubError::GameRunning);
        }
        let verified_active = self.active_runtime(true)?;
        let before = verified_active.as_ref().map(|(_, profile)| profile);
        let (ops, after) = self.plan_generation_profile_with(name, before)?;
        if ops != confirmed {
            return Err(changed());
        }
        if !self.try_reuse_profile_runtime_verified(before, verified_active.as_ref(), &after)? {
            self.publish_v2_verified(before, verified_active.as_ref(), &after, |_| Ok(()))?;
        }
        Ok(profiles::ApplyReport {
            applied: confirmed.to_vec(),
            remaining: vec![],
        })
    }

    pub(in crate::hub) fn validate_runtime_payload(
        &self,
        plugins: &std::path::Path,
    ) -> Result<(), HubError> {
        let dev_targets: Vec<String> = plugins
            .ancestors()
            .nth(3)
            .and_then(|root| {
                crate::profiles::generations::runtime_image::snapshot(root, false).ok()
            })
            .map(|generation| generation.dev_targets().to_vec())
            .unwrap_or_default();
        let mods = crate::mods::scan(
            plugins,
            &self.metadata,
            &self.catalogs,
            &self.settings.ignored_dependency_names,
        )?;
        let is_dev = |item: &crate::mods::InstalledMod| {
            item.source_path
                .file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| {
                    dev_targets
                        .iter()
                        .any(|target| target.eq_ignore_ascii_case(name))
                })
        };
        let requirements = mods
            .iter()
            .filter(|item| !is_dev(item))
            .flat_map(|item| {
                let mut requirements = self.catalogs.dependencies.requirements_for(&[&item.name]);
                requirements.extend(item.declared_dependencies.iter().cloned());
                requirements
            })
            .collect::<Vec<_>>();
        let issues = crate::mods::check_requirements(&requirements, &mods);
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
        self.validate_generation_plan(&plan)
    }

    pub(in crate::hub) fn validate_generation_plan(
        &self,
        plan: &TransactionPlan,
    ) -> Result<(), HubError> {
        let profile = &plan.after;
        for (index, first) in profile.entries.iter().enumerate() {
            for second in &profile.entries[index + 1..] {
                if (first.cur.is_some() || second.cur.is_some())
                    && crate::cur::conflicts(first, second)
                {
                    return Err(plan_error(format!(
                        "{} conflicts with {}",
                        first.source.as_deref().unwrap_or(&first.mod_id),
                        second.source.as_deref().unwrap_or(&second.mod_id),
                    )));
                }
            }
        }
        let mut bepinex_cache: Option<crate::install::Status> = None;
        for edge in &plan.dependencies {
            if plan.accepts_mismatch(edge) {
                continue;
            }
            if matches!(
                edge.state,
                DependencyState::Matched { .. } | DependencyState::ExternalVerified { .. }
            ) {
                continue;
            }
            if let Some(dep) = crate::cur::Dependency::parse(&edge.requirement)
                && dep.is_bepinex()
            {
                let status = match &bepinex_cache {
                    Some(status) => status,
                    None => bepinex_cache.insert(self.bepinex_status()?),
                };
                let triplet = crate::cur::bepinex_version_triplet(status);
                if dep
                    .matches_bepinex(triplet)
                    .is_some_and(|(matched, _)| matched)
                {
                    continue;
                }
            }
            if edge
                .requirement
                .eq_ignore_ascii_case(&format!("{BEPINEX_PACK}-{BEPINEX_PACK_VERSION}"))
            {
                let status = match &bepinex_cache {
                    Some(status) => status,
                    None => bepinex_cache.insert(self.bepinex_status()?),
                };
                if satisfies_bepinex_pack(status) {
                    continue;
                }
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
        let Some(installation) = self.v2_installation()? else {
            return Ok(Vec::new());
        };
        let Some((_, profile)) = self.active_runtime(true)? else {
            return Ok(Vec::new());
        };
        Ok(self
            .rollback_history(&installation, &profile)?
            .into_iter()
            .map(|(_, generation)| generation)
            .collect())
    }

    fn rollback_history(
        &self,
        installation: &str,
        active: &Profile,
    ) -> Result<Vec<(String, profiles::generations::Generation)>, HubError> {
        let profile_id = active.id.as_deref().ok_or_else(changed)?;
        let packages = |profile: &Profile| {
            let mut entries: Vec<_> = profile
                .entries
                .iter()
                .map(|entry| {
                    (
                        entry.mod_id.to_ascii_lowercase(),
                        entry.version.clone(),
                        entry.source.clone(),
                    )
                })
                .collect();
            entries.sort_unstable();
            entries
        };
        let mut seen = std::collections::BTreeSet::from([packages(active)]);
        Ok(self
            .profile_catalog()
            .runtime_history(installation, profile_id)?
            .into_iter()
            .filter(|(_, generation)| seen.insert(packages(generation.profile())))
            .collect())
    }

    pub fn rollback_joint_generation(
        &self,
        generation: &str,
        confirmed: &Profile,
    ) -> Result<(), HubError> {
        let _lock = self.deployment_lock()?;
        let installation = self.v2_installation()?.ok_or_else(changed)?;
        let verified_active = self.active_runtime(true)?.ok_or_else(changed)?;
        let active = &verified_active.1;
        let catalog = self.profile_catalog();
        let (runtime_id, snapshot) = self
            .rollback_history(&installation, active)?
            .into_iter()
            .find(|(_, candidate)| candidate.id() == generation && candidate.profile() == confirmed)
            .ok_or_else(changed)?;
        let root = catalog.runtime_root(&installation, &runtime_id);
        let uncompacted = !profiles::generations::history::compacted(&root)?;
        if uncompacted {
            catalog.verify_runtime(&installation, &runtime_id)?;
            snapshot.verify_store_for_runtime(&self.store, &root)?;
        } else {
            snapshot.verify_store(&self.store)?;
        }
        let mut restored = snapshot.profile().clone();
        restored.name.clone_from(&active.name);
        restored.active = true;
        self.publish_v2_verified(Some(active), Some(&verified_active), &restored, |_| Ok(()))
    }
}

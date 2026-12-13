//! Modpack preview and confirmed publication through the v2 profile workflow.
use super::{Hub, HubError};
use crate::{
    cur::metapack,
    profiles::{
        Profile, ProfileError,
        cupkg::{Locked, Manifest, digest, payload_digest, valid_name},
        cupkg_archive as archive,
        generations::GenerationStore,
    },
    store::{Store, StoreEntry},
};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::{self, Read},
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
};

#[path = "cupkg_downloads.rs"]
mod downloads;
use downloads::download_hosts;

type Payloads = archive::Payloads;
type Inventory = BTreeMap<(String, String, String), Vec<String>>;
type Result<T> = std::result::Result<T, HubError>;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CupkgItem {
    pub source: String,
    pub version: String,
    pub enabled: bool,
    pub automatic: bool,
    pub embedded: bool,
    pub label: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Request {
    Export { profile: String, embed: Vec<usize> },
    Import { name: String, meta: Option<String> },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CupkgPlan {
    pub name: String,
    pub items: Vec<CupkgItem>,
    pub blockers: Vec<String>,
    pub hosts: Vec<String>,
    request: Request,
    path: PathBuf,
    game: PathBuf,
    store: PathBuf,
    active: Option<(String, Profile)>,
    target: Profile,
    manifest_digest: String,
    pending: BTreeSet<String>,
    downloads: BTreeSet<usize>,
}

#[derive(Clone, Copy)]
struct Confirmation<'a> {
    plan: &'a CupkgPlan,
    cancel: Option<&'a AtomicBool>,
}

fn check_cancel(cancel: Option<&AtomicBool>) -> Result<()> {
    if cancel.is_some_and(|flag| flag.load(Ordering::Relaxed)) {
        return Err(HubError::Cancelled);
    }
    Ok(())
}

impl CupkgPlan {
    pub fn requires_download(&self, index: usize) -> bool {
        self.downloads.contains(&index)
    }

    fn item(&mut self, entry: &Locked) {
        self.items.push(CupkgItem {
            source: entry.source.clone(),
            version: entry.version.clone(),
            enabled: entry.enabled,
            automatic: entry.automatic,
            embedded: entry.embedded,
            label: format!("{} · {}", entry.plugin, &entry.sha256[..12]),
        });
    }

    fn add_download(&mut self, index: usize, hosts: &[&str]) {
        self.downloads.insert(index);
        self.hosts
            .extend(hosts.iter().map(|host| (*host).to_owned()));
        self.hosts.sort_unstable();
        self.hosts.dedup();
    }

    fn check(&self, confirmed: &Self) -> Result<()> {
        if self != confirmed || !self.blockers.is_empty() {
            return Err(ProfileError::PlanChanged.into());
        }
        Ok(())
    }
}

impl Hub {
    pub fn plan_cupkg_export(&self, name: &str, path: &Path, embed: &[usize]) -> Result<CupkgPlan> {
        self.cupkg_plan(
            path,
            Request::Export {
                profile: name.into(),
                embed: embed.to_vec(),
            },
            None,
        )
    }

    pub fn plan_cupkg_import(&self, path: &Path, name: &str) -> Result<CupkgPlan> {
        self.cupkg_plan(
            path,
            Request::Import {
                name: name.into(),
                meta: None,
            },
            None,
        )
    }

    pub fn cupkg_meta_versions(&self, index: &Path) -> Result<Vec<String>> {
        metapack::versions(index).map_err(HubError::Io)
    }

    pub fn plan_cupkg_meta(&self, index: &Path, key: &str, name: &str) -> Result<CupkgPlan> {
        self.cupkg_plan(
            index,
            Request::Import {
                name: name.into(),
                meta: Some(key.into()),
            },
            None,
        )
    }

    pub fn apply_cupkg(&self, plan: &CupkgPlan) -> Result<()> {
        self.apply_cupkg_controlled(plan, None)
    }

    pub fn apply_cupkg_controlled(
        &self,
        plan: &CupkgPlan,
        cancel: Option<&AtomicBool>,
    ) -> Result<()> {
        check_cancel(cancel)?;
        let _lock = if plan.downloads.is_empty() {
            Some(self.thunderstore_apply_lock()?)
        } else {
            None
        };
        self.cupkg_plan(
            &plan.path,
            plan.request.clone(),
            Some(Confirmation { plan, cancel }),
        )?;
        Ok(())
    }

    fn cupkg_plan(
        &self,
        path: &Path,
        request: Request,
        confirmed: Option<Confirmation<'_>>,
    ) -> Result<CupkgPlan> {
        self.require_generation_deployment()?;
        let status = self.bepinex_status()?;
        let major = status
            .major
            .filter(|_| status.complete && !status.il2cpp)
            .ok_or_else(|| {
                HubError::Plan("A complete Mono BepInEx installation is required".into())
            })?;
        let mut plan = CupkgPlan {
            name: String::new(),
            items: vec![],
            blockers: vec![],
            hosts: vec![],
            request: request.clone(),
            path: std::path::absolute(path).map_err(HubError::Io)?,
            game: status.root,
            store: self.store.root().to_owned(),
            active: self.active_runtime(true)?,
            target: Profile::default(),
            manifest_digest: String::new(),
            pending: BTreeSet::new(),
            downloads: BTreeSet::new(),
        };
        match request {
            Request::Export { profile, embed } => {
                plan.name = profile.clone();
                plan.target = self.desktop_profile(&profile)?;
                self.cupkg_export(&mut plan, major, &embed, confirmed.map(|c| c.plan))?;
            }
            Request::Import { name, meta } => {
                let (bytes, payloads) = match meta {
                    Some(key) => (
                        metapack::read(&plan.path, &key).map_err(HubError::Io)?,
                        Payloads::new(),
                    ),
                    None => archive::read(&plan.path).map_err(HubError::Io)?,
                };
                if !bytes.trim_ascii_start().starts_with(b"{") {
                    return Err(HubError::Plan("Expected a .cupkg JSON object".into()));
                }
                let manifest: Manifest = serde_json::from_slice(&bytes)?;
                manifest.validate().map_err(HubError::Plan)?;
                plan.manifest_digest = digest(&bytes);
                plan.name = if name.is_empty() {
                    manifest.name.clone()
                } else {
                    name
                };
                plan.target = Profile::new(&plan.name);
                if !valid_name(&plan.name)
                    || self
                        .desktop_profiles()?
                        .iter()
                        .any(|p| p.name.eq_ignore_ascii_case(&plan.name))
                {
                    plan.blockers
                        .push("Choose a valid, unused profile name".into());
                }
                if major != manifest.bepinex {
                    plan.blockers
                        .push(format!("Requires BepInEx {}", manifest.bepinex));
                }
                if self.game_running()? {
                    plan.blockers.push(HubError::GameRunning.to_string());
                }
                self.cupkg_import(&mut plan, &manifest, payloads, confirmed)?;
            }
        }
        Ok(plan)
    }

    fn cupkg_export(
        &self,
        plan: &mut CupkgPlan,
        major: u8,
        embed: &[usize],
        confirmed: Option<&CupkgPlan>,
    ) -> Result<()> {
        if !plan
            .path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("cupkg"))
            || plan.path.try_exists().map_err(HubError::Io)?
        {
            return Err(HubError::Plan("Choose a new .cupkg file".into()));
        }
        if embed.iter().any(|&i| i >= plan.target.entries.len()) {
            return Err(ProfileError::PlanChanged.into());
        }
        let mut manifest = Manifest::new(plan.name.clone(), major);
        let mut payloads = Payloads::new();
        let mut remaining = archive::MAX_PAYLOAD;
        for (i, entry) in plan.target.entries.iter().enumerate() {
            let result = (|| {
                let (root, stored) = verified(&self.store, &entry.mod_id, &entry.version)?;
                let locked = Locked::from_entry(entry, &stored, embed.contains(&i))?;
                if locked.embedded {
                    payloads.insert(i, collect_payload(&root, &stored, &mut remaining)?);
                }
                Ok::<_, String>(locked)
            })();
            match result {
                Ok(locked) => manifest.entries.push(locked),
                Err(why) => plan
                    .blockers
                    .push(format!("{} @ {}: {why}", entry.mod_id, entry.version)),
            }
        }
        // Never shift authorization indices when a preceding entry failed validation.
        if plan.blockers.is_empty() {
            for lock in &manifest.entries {
                plan.item(lock);
            }
        }
        if plan.blockers.is_empty()
            && let Err(e) = manifest.validate()
        {
            plan.blockers.push(e);
        }
        let bytes = serde_json::to_vec_pretty(&manifest)?;
        if bytes.len() as u64 > archive::MAX_MANIFEST
            || payloads.values().map(Vec::len).sum::<usize>() > archive::MAX_FILES
        {
            plan.blockers.push("Package exceeds archive limits".into());
        }
        plan.manifest_digest = digest(&bytes);
        if let Some(confirmed) = confirmed {
            plan.check(confirmed)?;
            archive::write(&plan.path, &bytes, &payloads).map_err(HubError::Io)?;
        }
        Ok(())
    }

    fn cupkg_import(
        &self,
        plan: &mut CupkgPlan,
        manifest: &Manifest,
        mut payloads: Payloads,
        confirmed: Option<Confirmation<'_>>,
    ) -> Result<()> {
        let scratch = self.staging_root();
        let parent = scratch.parent().ok_or(ProfileError::PlanChanged)?;
        fs::create_dir_all(parent).map_err(HubError::Io)?;
        if crate::paths::is_link(&parent.symlink_metadata().map_err(HubError::Io)?)
            || !crate::paths::is_inside(parent, &self.app_data)
        {
            return Err(ProfileError::PlanChanged.into());
        }
        fs::create_dir(&scratch).map_err(HubError::Io)?;
        let result = (|| {
            let temporary = Store::new(scratch.join("store"));
            let inventory = inventory(&self.store)?;
            let mut ids = BTreeSet::new();
            for (i, lock) in manifest.entries.iter().enumerate() {
                plan.item(lock);
                let files = payloads.remove(&i);
                if lock.embedded != files.is_some() {
                    return Err(HubError::Plan("Mismatched embedded file set".into()));
                }
                let staged = if let Some(files) = files {
                    Some(stage_local(&scratch, &temporary, lock, files)?)
                } else {
                    None
                };
                match (resolve(&self.store, &inventory, lock), staged) {
                    (Ok(Some(id)), _) => plan.target.entries.push(lock.resolve(id)),
                    (Ok(None), Some(id)) => {
                        plan.pending.insert(id.clone());
                        plan.target.entries.push(lock.resolve(id));
                    }
                    (Ok(None), None) if let Some(hosts) = download_hosts(&lock.source) => {
                        plan.add_download(i, hosts);
                        continue;
                    }
                    (other, _) => {
                        plan.blockers.push(format!(
                            "{} @ {} ({}): {}",
                            lock.plugin,
                            lock.version,
                            lock.source,
                            other
                                .err()
                                .unwrap_or_else(|| "Missing exact Store payload".into())
                        ));
                        continue;
                    }
                }
                if let Some(entry) = plan.target.entries.last()
                    && !ids.insert(entry.mod_id.to_lowercase())
                {
                    plan.blockers
                        .push(format!("Duplicate mod: {}", entry.mod_id));
                }
            }
            if !payloads.is_empty() {
                return Err(HubError::Plan("Undeclared embedded payload".into()));
            }
            if plan.blockers.is_empty()
                && plan.downloads.is_empty()
                && let Err(e) = self.preflight_cupkg(plan, &scratch, &temporary)
            {
                plan.blockers.push(e.to_string());
            }
            if let Some(confirmed) = confirmed {
                plan.check(confirmed.plan)?;
                check_cancel(confirmed.cancel)?;
                if plan.downloads.is_empty() {
                    self.publish_cupkg(plan, manifest, &temporary, confirmed.cancel)?;
                } else {
                    self.apply_cupkg_downloads(
                        plan,
                        manifest,
                        &scratch,
                        &temporary,
                        confirmed.cancel,
                    )?;
                }
            }
            Ok(())
        })();
        self.discard_staging(&scratch);
        result
    }

    fn preflight_cupkg(&self, plan: &CupkgPlan, scratch: &Path, temporary: &Store) -> Result<()> {
        self.validate_generation_dependencies(&plan.target)?;
        let plugins = scratch.join("plugins");
        GenerationStore::open(&plan.game)?.preview_plugins(
            &plan.target,
            |e| {
                if plan.pending.contains(&e.mod_id) {
                    temporary
                } else {
                    &self.store
                }
            },
            &plugins,
        )?;
        self.validate_runtime_payload(&plugins)
    }

    fn publish_cupkg(
        &self,
        plan: &CupkgPlan,
        manifest: &Manifest,
        temporary: &Store,
        cancel: Option<&AtomicBool>,
    ) -> Result<()> {
        for (entry, locked) in plan.target.entries.iter().zip(&manifest.entries) {
            check_cancel(cancel)?;
            if plan.pending.contains(&entry.mod_id) {
                let src = temporary
                    .resolve(&entry.mod_id, &entry.version)
                    .ok_or(ProfileError::PlanChanged)?;
                self.store
                    .import_dir(&src, &entry.mod_id, &entry.version, &locked.source)
                    .map_err(|e| HubError::Install(e.to_string()))?;
            }
            let (_, stored) =
                verified(&self.store, &entry.mod_id, &entry.version).map_err(HubError::Plan)?;
            if !locked.matches(&stored) {
                return Err(ProfileError::PlanChanged.into());
            }
        }
        check_cancel(cancel)?;
        let catalog = self.profile_catalog();
        let mut target = plan.target.clone();
        let id = catalog.create_imported_profile(&target)?;
        target.id = Some(id.clone());
        let before = plan.active.as_ref().map(|(_, p)| p);
        if let Err(error) = self.publish_v2(before, &target, || check_cancel(cancel)) {
            catalog.remove_profile(&id)?;
            return Err(error);
        }
        Ok(())
    }
}

fn verified(
    store: &Store,
    id: &str,
    version: &str,
) -> std::result::Result<(PathBuf, StoreEntry), String> {
    let root = store.resolve(id, version).ok_or("Missing payload")?;
    let stored = store
        .read_entry(id, version)
        .ok_or("Missing Store manifest")?;
    if !crate::paths::is_inside(&root, store.root()) {
        return Err("Payload outside Store".into());
    }
    crate::store::verify_payload(&root, &stored).map_err(|_| "Store content changed")?;
    Ok((root, stored))
}

fn inventory(store: &Store) -> Result<Inventory> {
    let mut result = Inventory::new();
    for item in store.list().map_err(|e| HubError::Plan(e.to_string()))? {
        if let Some(entry) = store.read_entry(&item.mod_id, &item.version) {
            let hash = payload_digest(&entry).map_err(HubError::Plan)?;
            result
                .entry((entry.source, item.version, hash))
                .or_default()
                .push(item.mod_id);
        }
    }
    Ok(result)
}

fn resolve(
    store: &Store,
    inventory: &Inventory,
    locked: &Locked,
) -> std::result::Result<Option<String>, String> {
    let key = (
        locked.source.clone(),
        locked.version.clone(),
        locked.sha256.clone(),
    );
    let Some(ids) = inventory.get(&key) else {
        return Ok(None);
    };
    let [id] = ids.as_slice() else {
        return Err("Ambiguous Store identity".into());
    };
    let (_, entry) = verified(store, id, &locked.version)?;
    if !locked.matches(&entry) {
        return Err("Store identity changed".into());
    }
    Ok(Some(id.clone()))
}

fn collect_payload(
    root: &Path,
    stored: &StoreEntry,
    remaining: &mut u64,
) -> std::result::Result<Vec<(String, Vec<u8>)>, String> {
    stored
        .files
        .iter()
        .map(|file| {
            archive::validate_path(&file.path).map_err(|e| e.to_string())?;
            *remaining = remaining
                .checked_sub(file.len)
                .ok_or("Embedded content exceeds 256 MiB")?;
            let path = root.join(&file.path);
            if !crate::paths::is_inside(&path, root) {
                return Err("Unsafe embedded path".into());
            }
            let mut bytes = vec![];
            fs::File::open(path)
                .and_then(|f| f.take(file.len + 1).read_to_end(&mut bytes))
                .map_err(|e| e.to_string())?;
            if bytes.len() as u64 != file.len || digest(&bytes) != file.sha256 {
                return Err("File changed during export".into());
            }
            Ok((file.path.clone(), bytes))
        })
        .collect()
}

fn stage_local(
    scratch: &Path,
    store: &Store,
    locked: &Locked,
    files: Vec<(String, Vec<u8>)>,
) -> Result<String> {
    let id = format!("local.{}", &locked.sha256[..32]);
    let root = scratch.join(&id);
    fs::create_dir(&root).map_err(HubError::Io)?;
    for dir in &locked.directories {
        fs::create_dir_all(root.join(dir)).map_err(HubError::Io)?;
    }
    for (name, bytes) in files {
        archive::validate_path(&name).map_err(HubError::Io)?;
        let path = root.join(name);
        let parent = path.parent().ok_or(ProfileError::PlanChanged)?;
        fs::create_dir_all(parent).map_err(HubError::Io)?;
        let mut file = fs::File::create_new(&path).map_err(HubError::Io)?;
        io::Write::write_all(&mut file, &bytes).map_err(HubError::Io)?;
    }
    store
        .import_dir(&root, &id, &locked.version, "local")
        .map_err(|e| HubError::Plan(e.to_string()))?;
    let entry = store
        .read_entry(&id, &locked.version)
        .ok_or(ProfileError::PlanChanged)?;
    if !locked.matches(&entry) {
        return Err(HubError::Plan(format!(
            "{}: embedded SHA-256 mismatch",
            locked.plugin
        )));
    }
    Ok(id)
}

//! Resolve only approved network deficits, without holding the deployment lock.
use super::{
    CupkgPlan, Hub, HubError, Manifest, ProfileError, Result, Store, check_cancel, verified,
};
use crate::profiles::cupkg::Locked;
use std::{collections::BTreeSet, fs, path::Path, sync::atomic::AtomicBool};

impl Hub {
    pub(super) fn apply_cupkg_downloads(
        &self,
        plan: &CupkgPlan,
        manifest: &Manifest,
        scratch: &Path,
        temporary: &Store,
        cancel: Option<&AtomicBool>,
    ) -> Result<()> {
        let mut thunderstore = None;
        self.finish_cupkg_downloads(
            plan,
            manifest,
            scratch,
            temporary,
            cancel,
            |locked, destination| {
                if crate::cur::valid_id(&locked.source) {
                    self.cupkg_fetch_cur(locked, destination, temporary, cancel)
                } else {
                    self.cupkg_fetch_thunderstore(
                        locked,
                        destination,
                        temporary,
                        cancel,
                        &mut thunderstore,
                    )
                }
            },
        )
    }

    pub(in crate::hub) fn finish_cupkg_downloads(
        &self,
        plan: &CupkgPlan,
        manifest: &Manifest,
        scratch: &Path,
        temporary: &Store,
        cancel: Option<&AtomicBool>,
        mut fetch: impl FnMut(&Locked, &Path) -> Result<String>,
    ) -> Result<()> {
        let mut ready = plan.clone();
        ready.target.entries.clear();
        let mut resolved = plan.target.entries.iter();
        let mut ids = BTreeSet::new();
        for (index, locked) in manifest.entries.iter().enumerate() {
            check_cancel(cancel)?;
            let entry = if plan.downloads.contains(&index) {
                let destination = scratch.join(format!("download-{index}"));
                fs::create_dir(&destination).map_err(HubError::Io)?;
                let id = fetch(locked, &destination);
                check_cancel(cancel)?;
                let id = id?;
                let (_, stored) =
                    verified(temporary, &id, &locked.version).map_err(HubError::Plan)?;
                if !locked.matches(&stored) {
                    return Err(HubError::Plan(format!(
                        "{} @ {}: downloaded payload SHA-256 mismatch",
                        locked.source, locked.version
                    )));
                }
                ready.pending.insert(id.clone());
                locked.resolve(id).map_err(HubError::Plan)?
            } else {
                resolved.next().ok_or(ProfileError::PlanChanged)?.clone()
            };
            if !ids.insert(entry.mod_id.to_lowercase()) {
                return Err(ProfileError::DuplicateMod(entry.mod_id).into());
            }
            ready.target.entries.push(entry);
        }
        check_cancel(cancel)?;
        self.preflight_cupkg(&ready, scratch, temporary)?;
        let _lock = self.deployment_lock()?;
        self.cupkg_plan(&plan.path, plan.request.clone(), None)?
            .check(plan)?;
        self.publish_cupkg(&ready, manifest, temporary, cancel)?;
        drop(_lock);
        self.apply_profile_cur_localizations(&ready.target, cancel)
    }
}

pub(super) fn download_hosts(source: &str, github_proxy: bool) -> Option<Vec<&'static str>> {
    if crate::cur::valid_id(source) {
        let mut hosts = vec![
            "raw.githubusercontent.com",
            "github.com",
            "release-assets.githubusercontent.com",
        ];
        if github_proxy {
            hosts.push(crate::network::GH_PROXY);
        }
        Some(hosts)
    } else if source.starts_with(crate::thunderstore::SOURCE_PREFIX) {
        Some(vec![
            "thunderstore.io",
            "old.thunderstore.io",
            "gcdn.thunderstore.io",
            "cdn.thunderstore.io",
            "ccdn.thunderstore.io",
        ])
    } else {
        None
    }
}

//! One installation-wide translation per transaction. The ownership ledger is the commit point.
use crate::{
    atomic,
    hub::{
        Hub, HubError, LocalizationPlan,
        localization::{self, Owned, Result, invalid, read},
    },
    paths,
    profiles::{ProfileError, cupkg::digest},
};
use serde::{Deserialize, Serialize};
use std::{
    fs, io,
    path::{Path, PathBuf},
};

const PENDING: &str = "Localization-pending.json";

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Change {
    attempt: u64,
    installation: String,
    name: String,
    before: Option<Owned>,
    after: Option<Owned>,
}

fn contents(path: &Path) -> Result<Option<String>> {
    match path.symlink_metadata() {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(HubError::Io(e)),
        Ok(_) => Ok(Some(digest(&read(path)?))),
    }
}

fn matches(path: &Path, record: Option<&Owned>) -> Result<bool> {
    Ok(contents(path)?.as_deref() == record.map(|r| r.content.as_str()))
}

fn require(path: &Path, record: Option<&Owned>) -> Result<()> {
    if !matches(path, record)? {
        return Err(invalid(format!(
            "Unexpected localization content: {}",
            path.display()
        )));
    }
    Ok(())
}

fn link(source: &Path, dest: &Path) -> Result<()> {
    // Never replace an occupied path. Only the transaction's independent copy is linked.
    fs::hard_link(source, dest)
        .map_err(|e| invalid(format!("{} → {}: {e}", source.display(), dest.display())))
}

impl Change {
    fn dir(&self, lang: &Path) -> PathBuf {
        lang.join(format!(".{}.cuprum-{:016x}", self.name, self.attempt))
    }

    fn switch(&self, lang: &Path) -> Result<()> {
        let target = lang.join(&self.name);
        let work = self.dir(lang);
        localization::directory(&work)?;
        require(&target, self.before.as_ref())?;
        if let Some(old) = &self.before {
            let backup = work.join("old");
            link(&target, &backup)?;
            require(&backup, Some(old))?;
            if !crate::links::same_file(&target, &backup).map_err(HubError::Io)? {
                return Err(ProfileError::PlanChanged.into());
            }
            fs::remove_file(&target).map_err(HubError::Io)?;
        }
        if let Some(new) = &self.after {
            let staged = work.join("new");
            require(&staged, Some(new))?;
            link(&staged, &target)?;
        }
        require(&target, self.after.as_ref())
    }

    fn restore(&self, lang: &Path) -> Result<()> {
        let target = lang.join(&self.name);
        if matches(&target, self.before.as_ref())? {
            return Ok(());
        }
        let work = self.dir(lang);
        localization::directory(&work)?;
        let old = work.join("old");
        require(&old, self.before.as_ref())?;
        if contents(&target)?.is_some() {
            require(&target, self.after.as_ref())?;
            if !crate::links::same_file(&target, &work.join("new")).map_err(HubError::Io)? {
                return Err(invalid("Localization was replaced externally"));
            }
            fs::remove_file(&target).map_err(HubError::Io)?;
        }
        if self.before.is_some() {
            link(&old, &target)?;
        }
        require(&target, self.before.as_ref())
    }

    fn clean(&self, lang: &Path) -> Result<()> {
        let work = self.dir(lang);
        if work
            .symlink_metadata()
            .is_err_and(|e| e.kind() == io::ErrorKind::NotFound)
        {
            return Ok(());
        }
        localization::directory(&work)?;
        for (name, record) in [("old", &self.before), ("new", &self.after)] {
            let path = work.join(name);
            if contents(&path)?.is_some() {
                require(&path, record.as_ref())?;
                fs::remove_file(path).map_err(HubError::Io)?;
            }
        }
        fs::remove_dir(work).map_err(HubError::Io)
    }
}

impl Hub {
    pub(in crate::hub) fn localization_pending(&self) -> bool {
        !self
            .app_data
            .join(PENDING)
            .symlink_metadata()
            .is_err_and(|e| e.kind() == io::ErrorKind::NotFound)
    }

    pub(super) fn recover_localization(&self) -> Result<()> {
        let path = self.app_data.join(PENDING);
        let tx: Change = serde_json::from_slice(&read(&path)?)?;
        if !localization::valid_target(&tx.name)
            || tx.before == tx.after
            || self.v2_installation()?.as_ref() != Some(&tx.installation)
        {
            return Err(invalid("Invalid localization recovery target"));
        }
        for record in tx.before.iter().chain(&tx.after) {
            record.validate()?;
        }
        let (_, lang) = self.retail()?;
        if self.game_running()? {
            return Err(HubError::GameRunning);
        }
        let ledger = self.localization_ledger()?;
        let actual = ledger
            .get(&tx.installation)
            .and_then(|set| set.get(&tx.name));
        if actual == tx.after.as_ref() {
            require(&lang.join(&tx.name), actual)?;
        } else if actual == tx.before.as_ref() {
            tx.restore(&lang)?;
        } else {
            return Err(invalid("Localization ownership changed during recovery"));
        }
        tx.clean(&lang)?;
        fs::remove_file(path).map_err(HubError::Io)
    }

    pub fn apply_localization(&self, plan: &LocalizationPlan) -> Result<()> {
        let _lock = self.deployment_lock()?;
        self.check_language_plan(plan)?;
        if let Some(record) = &plan.after {
            let bytes = match (&plan.source, &plan.embedded) {
                (Some(path), None) => read(path)?,
                (None, Some(bytes)) => bytes.as_ref().clone(),
                _ => return Err(ProfileError::PlanChanged.into()),
            };
            if digest(&bytes) != record.content {
                return Err(ProfileError::PlanChanged.into());
            }
            self.publish_language(record, bytes)?;
        }
        self.check_language_plan(plan)?;
        let installation = self.profile_catalog().register_installation(&plan.game)?;
        let tx = Change {
            // A crash before the receipt is durable may leave a private staging directory.
            attempt: chrono::Utc::now()
                .timestamp_nanos_opt()
                .unwrap_or_default()
                .unsigned_abs(),
            installation,
            name: plan.target.clone(),
            before: plan.before.clone(),
            after: plan.after.clone(),
        };
        self.commit_language(&tx)
    }

    fn commit_language(&self, tx: &Change) -> Result<()> {
        let (_, lang) = self.retail()?;
        let mut ledger = self.localization_ledger()?;
        let entries = ledger.entry(tx.installation.clone()).or_default();
        if entries.get(&tx.name) != tx.before.as_ref() {
            return Err(ProfileError::PlanChanged.into());
        }
        if let Some(new) = &tx.after {
            entries.insert(tx.name.clone(), new.clone());
        } else {
            entries.remove(&tx.name);
        }
        let bytes = serde_json::to_vec(&ledger)?;
        if bytes.len() > 8 * 1024 * 1024 {
            return Err(invalid("Localization ledger is full"));
        }
        let work = tx.dir(&lang);
        fs::create_dir(&work).map_err(|e| invalid(format!("{}: {e}", work.display())))?;
        let prepare = (|| {
            if let Some(new) = &tx.after {
                let root = self
                    .store
                    .resolve(&new.id(), localization::REVISION)
                    .ok_or(ProfileError::PlanChanged)?;
                let src = root.join(&new.file);
                if !paths::is_inside(&src, self.store.root()) {
                    return Err(ProfileError::PlanChanged.into());
                }
                require(&src, Some(new))?;
                crate::links::copy_file_synced(&src, &work.join("new"))
                    .map_err(|e| invalid(e.to_string()))?;
            }
            if self.game_running()? {
                return Err(HubError::GameRunning);
            }
            atomic::replace(&self.app_data.join(PENDING), &serde_json::to_vec(tx)?)
                .map_err(HubError::Io)
        })();
        if let Err(e) = prepare {
            tx.clean(&lang)?;
            return Err(e);
        }
        let result = tx.switch(&lang).and_then(|()| {
            atomic::replace(&self.app_data.join("Localizations.json"), &bytes).map_err(HubError::Io)
        });
        if let Err(error) = self.recover_localization() {
            if result.is_err() {
                return Err(error);
            }
            self.logs
                .error("Translation committed; cleanup pending", &error);
        }
        result
    }
}

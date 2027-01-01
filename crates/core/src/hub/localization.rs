//! Installation-wide retail translations. Profile selection never owns a Lang file.
use super::{
    Hub, HubError,
    cupkg::payload::{publish_payload, stage_local},
};
use crate::{
    paths,
    profiles::{
        ProfileError,
        cupkg::{Locked, PackageKind, digest},
    },
    store::Store,
};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    fs,
    io::{self, Read},
    path::{Path, PathBuf},
};

mod language;
pub use language::LanguageInfo;
#[cfg(test)]
pub(super) mod tests;

pub(super) type Result<T> = std::result::Result<T, HubError>;
const LIMIT: u64 = 8 * 1024 * 1024;
const RETAIL: &str = "4576490";
pub(super) const REVISION: &str = "1";

pub(super) fn invalid(message: impl Into<String>) -> HubError {
    HubError::Plan(message.into())
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Owned {
    pub file: String,
    pub sha256: String,
    pub content: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cur_source: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cur_version: Option<String>,
}

impl Owned {
    pub fn id(&self) -> String {
        format!("local.{}", &self.sha256[..32])
    }

    pub fn validate(&self) -> Result<()> {
        PackageKind::Localization {
            file: self.file.clone(),
        }
        .validate()
        .map_err(invalid)?;
        for hash in [&self.sha256, &self.content] {
            if hash.len() != 64
                || !hash
                    .bytes()
                    .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
            {
                return Err(invalid("Invalid localization digest"));
            }
        }
        if let Some(source) = &self.cur_source
            && !crate::cur::valid_id(source)
        {
            return Err(invalid("Invalid localization CUR source"));
        }
        if let Some(version) = &self.cur_version
            && !crate::cur::valid_version(version)
        {
            return Err(invalid("Invalid localization CUR version"));
        }
        Ok(())
    }
}

pub(super) type Ledger = BTreeMap<String, BTreeMap<String, Owned>>;

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum LocalizationStatus {
    Managed,
    External,
    Changed,
    Missing,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Localization {
    pub file: String,
    pub status: LocalizationStatus,
    pub language: std::result::Result<LanguageInfo, String>,
    pub cur_source: Option<String>,
    pub cur_version: Option<String>,
    pub(super) owned: Option<Owned>,
    installation: Option<String>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LocalizationPlan {
    pub(super) game: PathBuf,
    pub(super) store: PathBuf,
    pub(super) installation: Option<String>,
    pub(super) target: String,
    pub(super) before: Option<Owned>,
    pub(super) after: Option<Owned>,
    pub(super) source: Option<PathBuf>,
    pub(super) embedded: Option<std::sync::Arc<Vec<u8>>>,
    language: Option<LanguageInfo>,
    baseline: Option<String>,
}

impl LocalizationPlan {
    pub fn path(&self) -> PathBuf {
        self.game
            .join("CasualtiesUnknown_Data/Lang")
            .join(&self.target)
    }
    pub fn language(&self) -> Option<&LanguageInfo> {
        self.language.as_ref()
    }
    pub fn replacing(&self) -> bool {
        self.before.is_some()
    }
}

pub(super) fn read(path: &Path) -> Result<Vec<u8>> {
    let at = |e: io::Error| invalid(format!("{}: {e}", path.display()));
    let meta = path.symlink_metadata().map_err(at)?;
    if !meta.is_file() || paths::is_link(&meta) || meta.len() > LIMIT {
        return Err(invalid(format!(
            "Expected a regular file up to 8 MiB: {}",
            path.display()
        )));
    }
    let mut bytes = Vec::new();
    fs::File::open(path)
        .and_then(|f| f.take(LIMIT + 1).read_to_end(&mut bytes))
        .map_err(at)?;
    if bytes.len() as u64 > LIMIT {
        return Err(invalid("Language file grew during read"));
    }
    Ok(bytes)
}

pub(super) fn directory(path: &Path) -> Result<()> {
    let meta = path
        .symlink_metadata()
        .map_err(|e| invalid(format!("{}: {e}", path.display())))?;
    if !meta.is_dir() || paths::is_link(&meta) {
        return Err(invalid(format!(
            "Unsafe language directory: {}",
            path.display()
        )));
    }
    Ok(())
}

pub(super) fn valid_target(name: &str) -> bool {
    name.strip_prefix("cu-")
        .and_then(|s| s.strip_suffix(".json"))
        .is_some_and(|s| {
            s.len() == 16
                && s.bytes()
                    .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
        })
}

pub(super) fn local(file: &str, bytes: &[u8]) -> Result<Locked> {
    if bytes.len() as u64 > LIMIT {
        return Err(invalid("Language file exceeds 8 MiB"));
    }
    PackageKind::Localization { file: file.into() }
        .validate()
        .map_err(invalid)?;
    Locked::local_localization(REVISION, vec![], &[(file.into(), bytes.to_vec())]).map_err(invalid)
}

pub(super) fn validate_attachment(file: &str, bytes: &[u8], expected: &str) -> Result<()> {
    if local(file, bytes)?.sha256 != expected {
        return Err(invalid("Localization payload mismatch"));
    }
    language::parse(bytes)?;
    Ok(())
}

impl Hub {
    pub(super) fn retail(&self) -> Result<(PathBuf, PathBuf)> {
        let game = self
            .game_folder()
            .ok_or(HubError::NoGameFolder)?
            .canonicalize()
            .map_err(HubError::Io)?;
        let id = crate::steam::app_id_for_game(&game).or_else(|| {
            let bytes = read(&game.join("steam_appid.txt")).ok()?;
            Some(std::str::from_utf8(&bytes).ok()?.trim().to_owned())
        });
        let exe = game.join("CasualtiesUnknown.exe");
        if id.as_deref() != Some(RETAIL)
            || !exe
                .symlink_metadata()
                .is_ok_and(|m| m.is_file() && !paths::is_link(&m))
        {
            return Err(invalid(
                "Select the retail Casualties Unknown installation (4576490)",
            ));
        }
        let data = game.join("CasualtiesUnknown_Data");
        directory(&data)?;
        let lang = data.join("Lang");
        directory(&lang)?;
        if paths::is_inside(&lang, self.store.root()) || paths::is_inside(self.store.root(), &lang)
        {
            return Err(invalid("Store and Lang overlap"));
        }
        Ok((game, lang))
    }

    pub(super) fn localization_ledger(&self) -> Result<Ledger> {
        let path = self.app_data.join("Localizations.json");
        match path.symlink_metadata() {
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Ledger::new()),
            Err(e) => return Err(HubError::Io(e)),
            Ok(_) => (),
        }
        let bytes = read(&path)?;
        language::check_unique(&bytes)?;
        let ledger: Ledger = serde_json::from_slice(&bytes)?;
        let catalog = self.profile_catalog().load()?;
        for (id, entries) in &ledger {
            if !catalog.installations.contains_key(id) {
                return Err(invalid("Unknown localization installation"));
            }
            for (name, entry) in entries {
                if !valid_target(name) {
                    return Err(invalid("Invalid localization target"));
                }
                entry.validate()?;
            }
        }
        Ok(ledger)
    }

    pub fn localizations(&self) -> Result<Vec<Localization>> {
        let (_, lang) = self.retail()?;
        let mut ledger = self.localization_ledger()?;
        let installation = self.v2_installation()?;
        let mut owned = installation
            .as_ref()
            .and_then(|id| ledger.remove(id))
            .unwrap_or_default();
        let en = read(&lang.join("EN.json"))
            .and_then(|bytes| language::parse(&bytes))
            .ok();
        let active_cur_lang = self.active_cur_localization_files();
        let mut rows = vec![];
        for item in fs::read_dir(&lang).map_err(HubError::Io)? {
            let path = item.map_err(HubError::Io)?.path();
            if !path
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("json"))
            {
                continue;
            }
            let file = path
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned();
            let record = owned.remove(&file);
            let bytes = read(&path);
            let status = match &record {
                None => LocalizationStatus::External,
                Some(r) if bytes.as_ref().is_ok_and(|b| digest(b) == r.content) => {
                    LocalizationStatus::Managed
                }
                Some(_) => LocalizationStatus::Changed,
            };
            let language = bytes
                .and_then(|b| language::inspect(&b, en.as_ref()))
                .map_err(|e| e.to_string());
            let (cur_source, cur_version) = match &record {
                Some(r) if r.cur_source.is_some() => (r.cur_source.clone(), r.cur_version.clone()),
                Some(r) if status == LocalizationStatus::Managed => active_cur_lang
                    .get(&r.file)
                    .map(|(src, ver)| (Some(src.clone()), Some(ver.clone())))
                    .unwrap_or((None, None)),
                _ => (None, None),
            };
            rows.push(Localization {
                file,
                status,
                language,
                cur_source,
                cur_version,
                owned: record,
                installation: installation.clone(),
            });
        }
        for (file, record) in owned {
            let cur_source = record.cur_source.clone();
            let cur_version = record.cur_version.clone();
            rows.push(Localization {
                file,
                status: LocalizationStatus::Missing,
                language: Err("Missing file".into()),
                cur_source,
                cur_version,
                owned: Some(record),
                installation: installation.clone(),
            });
        }
        rows.sort_by(|a, b| a.file.cmp(&b.file));
        Ok(rows)
    }

    fn active_cur_localization_files(&self) -> BTreeMap<String, (String, String)> {
        let mut map = BTreeMap::new();
        let Ok(profiles) = self.desktop_profiles() else {
            return map;
        };
        let Some(active) = profiles.into_iter().find(|p| p.active) else {
            return map;
        };
        for entry in active.entries.iter().filter(|e| e.enabled) {
            let Some(source) = entry.source.as_deref().filter(|s| crate::cur::valid_id(s)) else {
                continue;
            };
            let Some(stored) = self.store.read_entry(&entry.mod_id, &entry.version) else {
                continue;
            };
            if !stored.is_localization_only() {
                continue;
            }
            for file in &stored.files {
                if let Some(name) = file.path.strip_prefix("lang/") {
                    map.insert(
                        name.to_owned(),
                        (source.to_owned(), entry.version.clone()),
                    );
                }
            }
        }
        map
    }

    pub(super) fn apply_cur_localization(
        &self,
        mod_id: &str,
        source: &str,
        version: &str,
    ) -> Result<()> {
        let Some(payload) = self.store.resolve(mod_id, version) else {
            return Err(HubError::Plan(format!(
                "Missing stored localization payload for {mod_id}@{version}"
            )));
        };
        let Some(manifest) = self.store.read_entry(mod_id, version) else {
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
        let file_name = staged
            .file_name()
            .and_then(|s| s.to_str())
            .ok_or_else(|| invalid("Invalid file name"))?;
        let bytes = read(&staged)?;
        let content = digest(&bytes);

        let rows = self.localizations()?;
        let existing = rows
            .iter()
            .find(|row| {
                row.status == LocalizationStatus::Managed
                    && row
                        .owned
                        .as_ref()
                        .and_then(|o| o.cur_source.as_deref())
                        .is_some_and(|s| s.eq_ignore_ascii_case(source))
            })
            .or_else(|| {
                rows.iter().find(|row| {
                    row.status == LocalizationStatus::Managed
                        && row
                            .owned
                            .as_ref()
                            .is_some_and(|o| o.cur_source.is_none() && o.file == file_name)
                })
            })
            .or_else(|| {
                rows.iter().find(|row| {
                    row.status == LocalizationStatus::Managed
                        && row.owned.as_ref().is_some_and(|o| o.content == content)
                })
            });

        if let Some(row) = existing
            && let Some(owned) = &row.owned
            && owned.content == content
        {
            if owned.cur_source.as_deref() == Some(source)
                && owned.cur_version.as_deref() == Some(version)
            {
                return Ok(());
            }
            return self.update_localization_cur_origin(&row.file, owned, source, version);
        }

        let mut plan = self.language_plan_with_cur(
            Some((file_name, &bytes)),
            existing,
            Some((source, version)),
        )?;
        plan.source = Some(staged);
        self.apply_localization(&plan)
    }

    fn update_localization_cur_origin(
        &self,
        target: &str,
        expected: &Owned,
        source: &str,
        version: &str,
    ) -> Result<()> {
        let _lock = self.deployment_lock()?;
        self.check_pending_install()?;
        let Some(installation) = self.v2_installation()? else {
            return Err(ProfileError::PlanChanged.into());
        };
        let mut ledger = self.localization_ledger()?;
        let entries = ledger.entry(installation).or_default();
        if entries.get(target) != Some(expected) {
            return Err(ProfileError::PlanChanged.into());
        }
        let mut updated = expected.clone();
        updated.cur_source = Some(source.to_owned());
        updated.cur_version = Some(version.to_owned());
        updated.validate()?;
        entries.insert(target.to_owned(), updated);
        let bytes = serde_json::to_vec(&ledger)?;
        if bytes.len() > 8 * 1024 * 1024 {
            return Err(invalid("Localization ledger is full"));
        }
        crate::atomic::replace(&self.app_data.join("Localizations.json"), &bytes)
            .map_err(HubError::Io)
    }

    pub fn plan_localization(
        &self,
        path: &Path,
        replace: Option<&Localization>,
    ) -> Result<LocalizationPlan> {
        let file = path
            .file_name()
            .and_then(|s| s.to_str())
            .ok_or_else(|| invalid("Invalid file name"))?;
        let bytes = read(path)?;
        let mut plan = self.language_plan(Some((file, &bytes)), replace)?;
        plan.source = Some(path.to_owned());
        Ok(plan)
    }

    pub fn plan_remove_localization(&self, row: &Localization) -> Result<LocalizationPlan> {
        self.language_plan(None, Some(row))
    }

    pub(super) fn language_plan(
        &self,
        input: Option<(&str, &[u8])>,
        replace: Option<&Localization>,
    ) -> Result<LocalizationPlan> {
        self.language_plan_with_cur(input, replace, None)
    }

    fn language_plan_with_cur(
        &self,
        input: Option<(&str, &[u8])>,
        replace: Option<&Localization>,
        cur_origin: Option<(&str, &str)>,
    ) -> Result<LocalizationPlan> {
        self.check_pending_install()?;
        let (game, lang) = self.retail()?;
        let installation = self.v2_installation()?;
        let ledger = self.localization_ledger()?;
        let entries = installation.as_ref().and_then(|id| ledger.get(id));
        let en = read(&lang.join("EN.json")).ok();
        let baseline = en.as_deref().map(digest);
        let mut before = None;
        let mut language = None;
        let after = if let Some((file, bytes)) = input {
            let locked = local(file, bytes)?;
            let reference = en.as_deref().and_then(|b| language::parse(b).ok());
            language = Some(language::inspect(bytes, reference.as_ref())?);
            let content = digest(bytes);
            if entries.is_some_and(|map| map.values().any(|r| r.content == content)) {
                return Err(invalid("This translation is already registered"));
            }
            let record = Owned {
                file: file.into(),
                sha256: locked.sha256,
                content,
                cur_source: cur_origin.map(|(src, _)| src.to_owned()),
                cur_version: cur_origin.map(|(_, ver)| ver.to_owned()),
            };
            record.validate()?;
            Some(record)
        } else {
            None
        };
        let target = if let Some(row) = replace {
            before = entries.and_then(|map| map.get(&row.file)).cloned();
            if row.status != LocalizationStatus::Managed
                || installation != row.installation
                || before.is_none()
                || before != row.owned
            {
                return Err(ProfileError::PlanChanged.into());
            }
            row.file.clone()
        } else {
            let new = after.as_ref().ok_or(ProfileError::PlanChanged)?;
            // Updates retain their menu reference, so the original digest may still own a slot.
            let mut name = format!("cu-{}.json", &new.content[..16]);
            let mut serial = 0;
            while entries.is_some_and(|set| set.contains_key(&name)) {
                serial += 1;
                name = format!(
                    "cu-{}.json",
                    &digest(format!("{}-{serial}", new.content).as_bytes())[..16]
                );
            }
            name
        };
        let plan = LocalizationPlan {
            game,
            store: self.store.root().to_owned(),
            installation,
            target,
            before,
            after,
            source: None,
            embedded: None,
            language,
            baseline,
        };
        self.check_language_plan(&plan)?;
        Ok(plan)
    }

    pub(super) fn check_language_plan(&self, plan: &LocalizationPlan) -> Result<()> {
        self.check_pending_install()?;
        let (game, lang) = self.retail()?;
        let id = self.v2_installation()?;
        let ledger = self.localization_ledger()?;
        let entries = id.as_ref().and_then(|i| ledger.get(i));
        let existing = entries.and_then(|set| set.get(&plan.target));
        if let Some(new) = &plan.after
            && entries.is_some_and(|set| set.values().any(|o| o.content == new.content))
        {
            return Err(ProfileError::PlanChanged.into());
        }
        if game != plan.game
            || self.store.root() != plan.store
            || id != plan.installation
            || existing != plan.before.as_ref()
            || read(&lang.join("EN.json")).ok().as_deref().map(digest) != plan.baseline
        {
            return Err(ProfileError::PlanChanged.into());
        }
        let mut found = false;
        for item in fs::read_dir(&lang).map_err(HubError::Io)? {
            let item = item.map_err(HubError::Io)?;
            if item.file_name().eq_ignore_ascii_case(&plan.target) {
                if item.file_name() != plan.target.as_str()
                    || !plan.before.as_ref().is_some_and(|old| {
                        read(&item.path()).is_ok_and(|bytes| digest(&bytes) == old.content)
                    })
                {
                    return Err(invalid(format!(
                        "Target occupied or changed: {}",
                        item.path().display()
                    )));
                }
                found = true;
            }
        }
        if found != plan.before.is_some() {
            return Err(ProfileError::PlanChanged.into());
        }
        if self.game_running()? {
            return Err(HubError::GameRunning);
        }
        Ok(())
    }

    pub(super) fn publish_language(&self, record: &Owned, bytes: Vec<u8>) -> Result<()> {
        validate_attachment(&record.file, &bytes, &record.sha256)?;
        let scratch = self.staging_root();
        let parent = scratch.parent().ok_or(ProfileError::PlanChanged)?;
        fs::create_dir_all(parent).map_err(HubError::Io)?;
        directory(parent)?;
        fs::create_dir(&scratch).map_err(HubError::Io)?;
        let result = (|| {
            let temporary = Store::new(scratch.join("store"));
            let (id, lock) = stage_local(
                &scratch,
                &temporary,
                REVISION,
                vec![],
                vec![(record.file.clone(), bytes)],
            )?;
            publish_payload(&self.store, Some(&temporary), &id, &lock)
        })();
        self.discard_staging(&scratch);
        result
    }
}

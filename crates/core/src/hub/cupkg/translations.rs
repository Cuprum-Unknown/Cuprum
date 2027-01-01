//! Optional local attachments share the archive budget, never the profile entry list.
use super::{
    CupkgPlan, Hub, Manifest, Payloads, ProfileError, Request, Result, archive, digest, verified,
};
use crate::hub::{
    LocalizationPlan, LocalizationStatus,
    localization::{REVISION, invalid, read, validate_attachment},
};
use crate::profiles::cupkg::Translation;
use std::{collections::BTreeSet, sync::Arc};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CupkgTranslation {
    pub file: String,
    pub sha256: String,
    pub included: bool,
}

fn extract(manifest: &Manifest, payloads: &mut Payloads, index: usize) -> Result<Vec<u8>> {
    let item = manifest
        .localizations
        .as_ref()
        .and_then(|list| list.get(index))
        .ok_or(ProfileError::PlanChanged)?;
    let mut files = payloads
        .remove(&(manifest.entries.len() + index))
        .ok_or_else(|| invalid("Missing localization payload"))?;
    if files.len() != 1 {
        return Err(invalid("Expected exactly one translation file"));
    }
    let (file, bytes) = files.pop().ok_or(ProfileError::PlanChanged)?;
    if file != item.file {
        return Err(invalid("Translation file name mismatch"));
    }
    validate_attachment(&file, &bytes, &item.sha256)?;
    Ok(bytes)
}

impl CupkgPlan {
    pub fn translations(&self) -> &[CupkgTranslation] {
        &self.translations
    }

    pub(super) fn read_translations(
        &mut self,
        manifest: &Manifest,
        payloads: &mut Payloads,
    ) -> Result<()> {
        for (index, item) in manifest.localizations.iter().flatten().enumerate() {
            extract(manifest, payloads, index)?;
            self.translations.push(CupkgTranslation {
                file: item.file.clone(),
                sha256: item.sha256.clone(),
                included: true,
            });
        }
        Ok(())
    }
}

impl Hub {
    pub(super) fn export_translations(
        &self,
        plan: &mut CupkgPlan,
        manifest: &mut Manifest,
        payloads: &mut Payloads,
        remaining: &mut u64,
    ) -> Result<()> {
        let Request::Export { translations, .. } = &plan.request else {
            return Err(ProfileError::PlanChanged.into());
        };
        let mut selected: BTreeSet<_> = translations.iter().collect();
        let ledger = self.localization_ledger()?;
        let has_records = self
            .v2_installation()?
            .is_some_and(|id| ledger.get(&id).is_some_and(|s| !s.is_empty()));
        if has_records {
            let mut cur_sources = BTreeSet::new();
            let mut cur_lang_files = BTreeSet::new();
            for entry in &plan.target.entries {
                if let Some(source) = entry
                    .source
                    .as_deref()
                    .filter(|s| crate::cur::valid_id(s))
                    && let Some(stored) = self.store.read_entry(&entry.mod_id, &entry.version)
                    && stored.is_localization_only()
                {
                    cur_sources.insert(source.to_ascii_lowercase());
                    for file in &stored.files {
                        if let Some(name) = file.path.strip_prefix("lang/") {
                            cur_lang_files.insert(name.to_owned());
                        }
                    }
                }
            }
            for row in self.localizations()? {
                if row.status != LocalizationStatus::Managed || row.language.is_err() {
                    continue;
                }
                let owned = row.owned.ok_or(ProfileError::PlanChanged)?;
                if owned
                    .cur_source
                    .as_deref()
                    .is_some_and(|src| cur_sources.contains(&src.to_ascii_lowercase()))
                    || (owned.cur_source.is_none() && cur_lang_files.contains(&owned.file))
                {
                    continue;
                }
                let included = selected.remove(&owned.sha256);
                plan.translations.push(CupkgTranslation {
                    file: owned.file.clone(),
                    sha256: owned.sha256.clone(),
                    included,
                });
                if included {
                    let (root, stored) =
                        verified(&self.store, &owned.id(), REVISION).map_err(invalid)?;
                    let bytes = read(&root.join(&owned.file))?;
                    if stored.source != "local"
                        || stored.files.len() != 1
                        || stored.files[0].path != owned.file
                        || digest(&bytes) != owned.content
                    {
                        return Err(ProfileError::PlanChanged.into());
                    }
                    validate_attachment(&owned.file, &bytes, &owned.sha256)?;
                    *remaining = remaining
                        .checked_sub(bytes.len() as u64)
                        .ok_or_else(|| invalid("Embedded content exceeds 256 MiB"))?;
                    let index = manifest.entries.len()
                        + manifest.localizations.as_ref().map_or(0, Vec::len);
                    payloads.insert(index, vec![(owned.file.clone(), bytes)]);
                    manifest.attach(Translation {
                        file: owned.file,
                        sha256: owned.sha256,
                    });
                }
            }
        }
        if !selected.is_empty() {
            return Err(ProfileError::PlanChanged.into());
        }
        Ok(())
    }

    pub fn plan_cupkg_localization(
        &self,
        pack: &CupkgPlan,
        index: usize,
    ) -> Result<LocalizationPlan> {
        if !matches!(pack.request, Request::Import { meta: None, .. })
            || !pack.blockers.is_empty()
            || self.game_folder().as_ref() != Some(&pack.game)
            || self.store.root() != pack.store
            || !self.desktop_profile(&pack.name)?.active
        {
            return Err(ProfileError::PlanChanged.into());
        }
        let (raw, mut files) = archive::read(&pack.path).map_err(super::HubError::Io)?;
        if digest(&raw) != pack.manifest_digest {
            return Err(ProfileError::PlanChanged.into());
        }
        let manifest: Manifest = serde_json::from_slice(&raw)?;
        manifest.validate().map_err(invalid)?;
        let bytes = extract(&manifest, &mut files, index)?;
        let item = pack
            .translations
            .get(index)
            .ok_or(ProfileError::PlanChanged)?;
        let mut plan = self.language_plan(Some((&item.file, &bytes)), None)?;
        plan.embedded = Some(Arc::new(bytes));
        Ok(plan)
    }
}

//! Static validation rules for CUR v3 recipes.

use std::collections::BTreeSet;

use super::{
    InstallTarget, MAX_INSTALL_RULES, MAX_SOURCES, MAX_TAGS, PackageKind, Recipe, SourceKind,
    SourceOrigin,
};
use crate::cur::{
    BRIDGE_ID, Dependency, MAX_DESCRIPTION_BYTES,
    dependency::numeric_version,
    exact, glob,
    hosts::{HostTrust, classify_https_source, valid_public_page_url},
    valid_id, valid_lower_hex, valid_official_id, valid_text,
};
use crate::install::is_safe_component;

impl Recipe {
    pub fn validate(&self) -> Result<(), String> {
        if self.schema_version != 3 {
            return Err(format!(
                "Unsupported CUR recipe schema_version {}",
                self.schema_version
            ));
        }
        self.validate_package()?;
        self.validate_relations()?;
        let source_ids = self.validate_sources()?;
        self.validate_install_rules(&source_ids)?;
        self.validate_publication()?;
        Ok(())
    }

    fn validate_package(&self) -> Result<(), String> {
        let pkg = &self.package;
        if !valid_id(&pkg.id) {
            return Err(format!("Invalid CUR package ID: {}", pkg.id));
        }
        if numeric_version(&pkg.version).is_none() {
            return Err(format!("Invalid CUR version: {}", pkg.version));
        }
        if pkg.revision < 1 {
            return Err("CUR package revision must be >= 1".into());
        }
        if !valid_text(&pkg.name, 128) || !valid_text(&pkg.license, 128) {
            return Err("Invalid CUR package name or license".into());
        }
        if !valid_public_page_url(&pkg.upstream) {
            return Err(format!("Invalid CUR upstream URL: {}", pkg.upstream));
        }
        if let Some(summary) = &pkg.summary
            && !valid_text(summary, 200)
        {
            return Err("Invalid CUR package summary".into());
        }
        if let Some(description) = &pkg.description
            && (description.len() > MAX_DESCRIPTION_BYTES
                || description
                    .chars()
                    .any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t')))
        {
            return Err("Invalid CUR package description".into());
        }
        if pkg.tags.len() > MAX_TAGS {
            return Err("Too many CUR package tags".into());
        }
        let mut seen_tags = BTreeSet::new();
        for tag in &pkg.tags {
            if !valid_tag(tag) || !seen_tags.insert(tag.as_str()) {
                return Err(format!("Invalid or duplicate CUR tag: {tag}"));
            }
        }
        if let Some(fork_of) = &pkg.fork_of {
            let ok = (valid_id(fork_of) && fork_of != &pkg.id) || valid_public_page_url(fork_of);
            if !ok {
                return Err(format!("Invalid CUR fork_of: {fork_of}"));
            }
        }
        if pkg.kind == PackageKind::Fork && pkg.fork_of.is_none() {
            return Err("CUR fork package must specify fork_of".into());
        }
        Ok(())
    }

    fn validate_relations(&self) -> Result<(), String> {
        let rel = &self.relations;
        let id = &self.package.id;
        let non_official = !valid_official_id(id);
        validate_unique_list(&rel.depends, "depends", |value| {
            Dependency::parse(value).is_some()
        })?;
        if rel.optdepends.len() > 64 {
            return Err("Too many optdepends entries".into());
        }
        let mut seen_opt = BTreeSet::new();
        for opt in &rel.optdepends {
            if Dependency::parse(&opt.requirement).is_none()
                || !valid_text(&opt.reason, 200)
                || !seen_opt.insert(opt.requirement.as_str())
            {
                return Err(format!(
                    "Invalid or duplicate optdepend: {}",
                    opt.requirement
                ));
            }
        }
        validate_unique_list(&rel.provides, "provides", |value| {
            exact(value).is_some_and(|(provided_id, _)| {
                provided_id != id && !(non_official && provided_id == BRIDGE_ID)
            })
        })?;
        validate_unique_list(&rel.conflicts, "conflicts", |value| {
            Dependency::parse(value).is_some_and(|dep| {
                dep.system_match().is_none() && !dep.is_bepinex() && dep.package() != id
            })
        })?;
        validate_unique_list(&rel.replaces, "replaces", |value| {
            let is_ts = value
                .strip_prefix(crate::thunderstore::SOURCE_PREFIX)
                .is_some_and(|pkg| {
                    crate::thunderstore::dependency(&format!("{pkg}-1.0.0")).is_some()
                });
            (valid_id(value) || is_ts) && value != id
        })?;
        if self.package.kind == PackageKind::Metapack && rel.depends.is_empty() {
            return Err("CUR metapack must declare at least one dependency".into());
        }
        Ok(())
    }

    fn validate_sources(&self) -> Result<BTreeSet<&str>, String> {
        if self.package.kind == PackageKind::Metapack {
            if !self.sources.is_empty() {
                return Err("CUR metapack must not declare sources".into());
            }
            return Ok(BTreeSet::new());
        }
        if self.sources.is_empty() || self.sources.len() > MAX_SOURCES {
            return Err(format!(
                "CUR recipe must declare between 1 and {MAX_SOURCES} sources"
            ));
        }
        let mut ids = BTreeSet::new();
        for source in &self.sources {
            if !valid_source_id(&source.id) || !ids.insert(source.id.as_str()) {
                return Err(format!("Invalid or duplicate source id: {}", source.id));
            }
            if !valid_lower_hex(&source.sha256, 64) {
                return Err(format!(
                    "Source {} must carry a 64-char lowercase hex sha256",
                    source.id
                ));
            }
            if source
                .size_bytes
                .is_some_and(|size| size == 0 || size > crate::install::MAX_ARCHIVE_BYTES)
            {
                return Err(format!("Source {} size_bytes out of range", source.id));
            }
            match source.kind {
                SourceKind::Archive => {
                    if source.format.is_none() || source.filename.is_some() {
                        return Err(format!(
                            "Archive source {} must specify format and omit filename",
                            source.id
                        ));
                    }
                }
                SourceKind::File => {
                    if source.format.is_some() {
                        return Err(format!(
                            "File source {} must omit archive format",
                            source.id
                        ));
                    }
                    let Some(name) = source.filename.as_deref() else {
                        return Err(format!("File source {} must specify filename", source.id));
                    };
                    if !is_safe_component(name) {
                        return Err(format!(
                            "File source {} has unsafe filename: {name}",
                            source.id
                        ));
                    }
                }
            }
            match &source.origin {
                SourceOrigin::Https { url } => match classify_https_source(url) {
                    Some((_, HostTrust::Tier1 | HostTrust::Tier2External)) => {}
                    Some((_, HostTrust::Blocked)) => {
                        return Err(format!(
                            "Source {} uses a prohibited download host: {url}",
                            source.id
                        ));
                    }
                    None => {
                        return Err(format!(
                            "Source {} has an invalid HTTPS URL: {url}",
                            source.id
                        ));
                    }
                },
                SourceOrigin::Manual {
                    page_url,
                    filename_hint,
                    note,
                } => {
                    if !valid_public_page_url(page_url) {
                        return Err(format!(
                            "Manual source {} has an invalid page_url",
                            source.id
                        ));
                    }
                    if !is_safe_component(filename_hint) {
                        return Err(format!(
                            "Manual source {} has an unsafe filename_hint",
                            source.id
                        ));
                    }
                    if let Some(note) = note
                        && !valid_text(note, 256)
                    {
                        return Err(format!("Manual source {} has an invalid note", source.id));
                    }
                }
            }
        }
        Ok(ids)
    }

    fn validate_install_rules(&self, source_ids: &BTreeSet<&str>) -> Result<(), String> {
        if self.package.kind == PackageKind::Metapack {
            if !self.install.is_empty() {
                return Err("CUR metapack must not declare install rules".into());
            }
            return Ok(());
        }
        if self.install.is_empty() || self.install.len() > MAX_INSTALL_RULES {
            return Err(format!(
                "CUR recipe must declare between 1 and {MAX_INSTALL_RULES} install rules"
            ));
        }
        let mut plugin_dir: Option<&str> = None;
        for (index, rule) in self.install.iter().enumerate() {
            if !source_ids.contains(rule.from.as_str()) {
                return Err(format!(
                    "Install rule #{} references unknown source {}",
                    index + 1,
                    rule.from
                ));
            }
            if !target_allowed_for_kind(self.package.kind, rule.target) {
                return Err(format!(
                    "Install target {:?} is not permitted for package kind {:?}",
                    rule.target, self.package.kind
                ));
            }
            if let Some(prefix) = &rule.strip_prefix
                && !valid_rel_dir(prefix)
            {
                return Err(format!("Unsafe strip_prefix: {prefix}"));
            }
            if rule.include.len() > glob::MAX_PATTERNS_PER_RULE
                || rule.exclude.len() > glob::MAX_PATTERNS_PER_RULE
                || !rule.include.iter().all(|p| glob::valid_pattern(p))
                || !rule.exclude.iter().all(|p| glob::valid_pattern(p))
            {
                return Err(format!(
                    "Install rule #{} has invalid include/exclude glob pattern",
                    index + 1
                ));
            }
            if let Some(into) = &rule.into
                && !valid_rel_dir(into)
            {
                return Err(format!("Unsafe install into path: {into}"));
            }
            if let Some(rename) = &rule.rename
                && !is_safe_component(rename)
            {
                return Err(format!("Unsafe rename filename: {rename}"));
            }
            if let Some(dir) = &rule.directory {
                if rule.target != InstallTarget::Plugins {
                    return Err("directory override is only supported on plugins target".into());
                }
                if !is_safe_component(dir) {
                    return Err(format!("Unsafe plugins directory override: {dir}"));
                }
                if let Some(existing) = plugin_dir {
                    if existing != dir {
                        return Err(
                            "Conflicting plugins directory overrides across install rules".into(),
                        );
                    }
                } else {
                    plugin_dir = Some(dir);
                }
            }
            if rule.policy.is_some() && rule.target != InstallTarget::Config {
                return Err("policy is only valid on config install rules".into());
            }
            if rule.target == InstallTarget::Lang && rule.into.is_some() {
                return Err("lang target does not permit nested subdirectories".into());
            }
        }
        Ok(())
    }

    fn validate_publication(&self) -> Result<(), String> {
        let Some(publication) = &self.publication else {
            return Ok(());
        };
        let published = chrono::DateTime::parse_from_rfc3339(&publication.published_at)
            .map_err(|_| "Invalid publication.published_at timestamp".to_owned())?;
        if let Some(revoked) = &publication.revoked_at {
            let revoked = chrono::DateTime::parse_from_rfc3339(revoked)
                .map_err(|_| "Invalid publication.revoked_at timestamp".to_owned())?;
            if revoked < published {
                return Err("publication.revoked_at precedes published_at".into());
            }
        }
        Ok(())
    }
}

fn target_allowed_for_kind(kind: PackageKind, target: InstallTarget) -> bool {
    match kind {
        PackageKind::Mod | PackageKind::Patch | PackageKind::Fork => matches!(
            target,
            InstallTarget::Plugins | InstallTarget::Patchers | InstallTarget::Config
        ),
        PackageKind::Assets => matches!(
            target,
            InstallTarget::Plugins | InstallTarget::Sprites | InstallTarget::Config
        ),
        PackageKind::Localization => target == InstallTarget::Lang,
        PackageKind::Metapack => false,
    }
}

fn validate_unique_list(
    values: &[String],
    field: &str,
    valid: impl Fn(&str) -> bool,
) -> Result<(), String> {
    if values.len() > 64 {
        return Err(format!("Too many entries in {field}"));
    }
    let mut seen = BTreeSet::new();
    for value in values {
        if !valid(value) || !seen.insert(value.as_str()) {
            return Err(format!("Invalid or duplicate entry in {field}: {value}"));
        }
    }
    Ok(())
}

fn valid_source_id(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 32
        && value
            .bytes()
            .next()
            .is_some_and(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
        && value
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'_' | b'-'))
}

fn valid_tag(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 32
        && value
            .bytes()
            .next()
            .is_some_and(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
        && value
            .bytes()
            .last()
            .is_some_and(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
        && value
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

pub(crate) fn valid_rel_dir(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 256
        && !value.starts_with('/')
        && !value.ends_with('/')
        && !value.contains('\\')
        && value.split('/').all(is_safe_component)
}

use super::*;
use crate::sources::{Matcher, Repo};

fn local<'a>(name: &'a str, guid: Option<&'a str>, dll_stems: &[&'a str]) -> LocalMod<'a> {
    LocalMod {
        guid,
        dll_stems: dll_stems.to_vec(),
        name,
    }
}

fn entry(name: &str, repo: &str, matcher: Matcher) -> SourceEntry {
    SourceEntry {
        nexus_id: None,
        name: name.to_owned(),
        repo: Repo::parse(repo).expect("repo"),
        matcher,
        asset: None,
        notes: None,
        depends: Vec::new(),
    }
}

fn version(value: &str) -> HubVersion {
    HubVersion::parse(value).expect("version")
}

fn guid_matcher(value: &str) -> Matcher {
    Matcher {
        guid: Some(value.to_owned()),
        ..Matcher::default()
    }
}

fn name_matcher(value: &str) -> Matcher {
    Matcher {
        name: vec![value.to_owned()],
        ..Matcher::default()
    }
}

#[test]
fn guid_match_outranks_dll_and_name() {
    let entries = vec![
        entry("by-name", "owner/a", name_matcher("ScavLib")),
        entry(
            "by-dll",
            "owner/b",
            Matcher {
                dll: vec!["scavlib".to_owned()],
                ..Matcher::default()
            },
        ),
        entry("by-guid", "owner/c", guid_matcher("starfi5h.scavlib")),
    ];
    let local = local("ScavLib", Some("{starfi5h.scavlib}"), &["ScavLib.dll"]);
    let matched = best_match(&entries, &local).expect("match");
    assert_eq!(matched.entry.name, "by-guid");
    assert_eq!(matched.kind, MatchKind::Guid);
}

#[test]
fn equal_matches_keep_manifest_order() {
    let entries = vec![
        entry("first", "owner/a", name_matcher("ScavLib")),
        entry("second", "owner/b", name_matcher("ScavLib")),
    ];
    let matched = best_match(&entries, &local("ScavLib", None, &[])).expect("match");
    assert_eq!(matched.entry.name, "first");
}

#[test]
fn unknown_github_version_loses_to_a_known_nexus_one() {
    let entries = vec![entry("lib", "owner/a", guid_matcher("mod.guid"))];
    let local = local("ScavLib", Some("mod.guid"), &[]);
    let resolved = resolve_mod(&entries, &local, None, Some(version("1.0.0")), None);
    assert_eq!(resolved.options.len(), 2);
    assert_eq!(
        resolved.effective.expect("effective").kind,
        SourceKind::Nexus
    );
}

#[test]
fn unmatched_mods_get_no_github_option() {
    let entries: Vec<SourceEntry> = Vec::new();
    let local = local("ScavLib", Some("mod.guid"), &[]);
    let resolved = resolve_mod(&entries, &local, None, Some(version("1.0.0")), None);
    assert!(resolved.matched.is_none());
    assert_eq!(resolved.options.len(), 1);
    assert_eq!(
        resolved.effective.expect("effective").kind,
        SourceKind::Nexus
    );
}

fn option(kind: SourceKind, version: &str) -> SourceOption {
    SourceOption::new(kind, HubVersion::parse(version))
}

#[test]
fn latest_version_wins() {
    let options = [
        option(SourceKind::Nexus, "1.2.0"),
        option(SourceKind::Github, "1.3.0"),
    ];
    assert_eq!(
        default_source(&options).expect("source").kind,
        SourceKind::Github
    );
}

#[test]
fn unversioned_sources_lose() {
    let options = [
        option(SourceKind::Github, "0.0.0"),
        SourceOption::new(SourceKind::Nexus, None),
    ];
    assert_eq!(
        default_source(&options).expect("source").kind,
        SourceKind::Github
    );
}

#[test]
fn ties_prefer_github() {
    let options = [
        option(SourceKind::Nexus, "1.2.0"),
        option(SourceKind::Github, "1.2.0"),
    ];
    assert_eq!(
        default_source(&options).expect("source").kind,
        SourceKind::Github
    );
}

#[test]
fn pinned_source_overrides_the_newest() {
    let options = [
        option(SourceKind::Github, "1.3.0"),
        option(SourceKind::Nexus, "1.2.0"),
    ];
    assert_eq!(
        effective_source(&options, Some(SourceKind::Nexus))
            .expect("source")
            .kind,
        SourceKind::Nexus
    );
    assert_eq!(
        effective_source(&options, Some(SourceKind::Github))
            .expect("source")
            .kind,
        SourceKind::Github
    );
}

#[test]
fn missing_pin_falls_back_to_the_newest() {
    let options = [option(SourceKind::Nexus, "1.2.0")];
    assert_eq!(
        effective_source(&options, Some(SourceKind::Github))
            .expect("source")
            .kind,
        SourceKind::Nexus
    );
}

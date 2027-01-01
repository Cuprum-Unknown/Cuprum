//! Offline exchange fixtures use two separate installations and disposable stores.
#![allow(
    clippy::unwrap_used,
    reason = "fixture setup is part of each assertion"
)]
use super::{Hub, profile_catalog::activate_profile_fixture};
use crate::{
    profiles::{Profile, ProfileEntry, ProfileError, cupkg::digest, cupkg_archive},
    test_support::temp_dir,
};
use serde_json::{Value, json};
use std::{
    fs,
    path::{Path, PathBuf},
};

mod export;
mod thunderstore;

struct Pair {
    root: PathBuf,
    package: PathBuf,
    sender: Hub,
    receiver: Hub,
}

fn hub(root: &Path, profile: &Profile) -> Hub {
    let game = root.join("game");
    fs::create_dir_all(game.join("BepInEx/core")).unwrap();
    fs::write(game.join("BepInEx/core/BepInEx.dll"), b"loader").unwrap();
    fs::write(game.join("winhttp.dll"), b"doorstop").unwrap();
    let mut hub = Hub::open_at(root.join("app"));
    hub.settings.game_path = game.to_string_lossy().into_owned();
    for entry in &profile.entries {
        let dll = root.join("example.dll");
        fs::write(&dll, b"plugin").unwrap();
        hub.store
            .import_file(
                &dll,
                &entry.mod_id,
                &entry.version,
                entry.source.as_ref().unwrap(),
            )
            .unwrap();
    }
    activate_profile_fixture(&hub, profile);
    hub
}

impl Pair {
    fn new(source: &str) -> Self {
        let root = temp_dir("cupkg-hub");
        let mut profile = Profile::new("Example");
        profile.entries.push(ProfileEntry {
            mod_id: "sender.private.id".into(),
            version: "1.2.3".into(),
            source: Some(source.into()),
            enabled: true,
            ..Default::default()
        });
        let sender = hub(&root.join("sender"), &profile);
        let receiver = hub(&root.join("receiver"), &Profile::new("Old"));
        Self {
            package: root.join("example.cupkg"),
            root,
            sender,
            receiver,
        }
    }
    fn export(&self, indices: &[usize]) {
        let plan = self
            .sender
            .plan_cupkg_with_translations("Example", &self.package, indices, &[])
            .unwrap();
        assert!(plan.blockers.is_empty(), "{:?}", plan.blockers);
        assert!(!self.package.exists());
        self.sender.apply_cupkg_controlled(&plan, None).unwrap();
        assert!(self.sender.apply_cupkg_controlled(&plan, None).is_err());
    }
    fn provide(&self, source: &str) {
        let dll = self.root.join("sender/example.dll");
        self.receiver
            .store
            .import_file(&dll, "receiver.id", "1.2.3", source)
            .unwrap();
    }
    fn unchanged(&self) {
        assert_eq!(self.receiver.desktop_profiles().unwrap().len(), 1);
        assert!(self.receiver.desktop_profile("Old").unwrap().active);
    }
}
impl Drop for Pair {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.root).unwrap();
    }
}

#[test]
fn local_reference_needs_verified_content_not_sender_id() {
    let p = Pair::new("local");
    p.export(&[]);
    let (raw, payloads) = cupkg_archive::read(&p.package).unwrap();
    assert!(payloads.is_empty());
    let raw = String::from_utf8(raw).unwrap();
    assert!(
        !raw.contains("sender.private.id")
            && !raw.contains("installed_at")
            && !raw.contains("Staging")
    );
    let raw: Value = serde_json::from_str(&raw).unwrap();
    assert_eq!(raw["entries"][0]["embedded"], false);
    let plan = p.receiver.plan_cupkg_import(&p.package, "").unwrap();
    assert!(!plan.blockers.is_empty());
    assert!(p.receiver.apply_cupkg_controlled(&plan, None).is_err());
    p.provide("local");
    let plan = p.receiver.plan_cupkg_import(&p.package, "").unwrap();
    assert!(plan.blockers.is_empty(), "{:?}", plan.blockers);
    p.unchanged();
    p.receiver.apply_cupkg_controlled(&plan, None).unwrap();
    let profile = p.receiver.desktop_profile("Example").unwrap();
    assert!(profile.active);
    assert_eq!(profile.entries[0].mod_id, "receiver.id");
    assert!(p.receiver.apply_cupkg_controlled(&plan, None).is_err());
}

#[test]
fn import_rolls_back_only_the_new_profile_when_switching_is_blocked() {
    let p = Pair::new("local");
    p.export(&[0]);
    let plan = p.receiver.plan_cupkg_import(&p.package, "").unwrap();
    assert!(plan.blockers.is_empty(), "{:?}", plan.blockers);
    let plugins = p.receiver.plugins_dir().unwrap();
    let marker = plugins.ancestors().nth(3).unwrap().join("unselected");
    fs::create_dir(&marker).unwrap();
    assert!(matches!(
        p.receiver.apply_cupkg_controlled(&plan, None),
        Err(super::HubError::Profile(ProfileError::Io { path, .. })) if path == marker
    ));
    p.unchanged();
    assert_eq!(p.receiver.plugins_dir().unwrap(), plugins);
    fs::remove_dir(&marker).unwrap();
    let retry = p.receiver.plan_cupkg_import(&p.package, "").unwrap();
    p.receiver.apply_cupkg_controlled(&retry, None).unwrap();
    assert!(p.receiver.desktop_profile("Example").unwrap().active);
}

#[test]
fn import_respects_the_existing_deployment_lock_before_writing() {
    let p = Pair::new("local");
    p.export(&[0]);
    let plan = p.receiver.plan_cupkg_import(&p.package, "").unwrap();
    assert!(plan.blockers.is_empty(), "{:?}", plan.blockers);
    let lock = fs::File::create(
        p.receiver
            .app_data
            .join(super::deployment_transaction::DEPLOYMENT_LOCK_FILE),
    )
    .unwrap();
    lock.try_lock().unwrap();
    assert!(matches!(
        p.receiver.apply_cupkg_controlled(&plan, None),
        Err(super::HubError::Io(_))
    ));
    p.unchanged();
    assert!(p.receiver.store.list().unwrap().is_empty());
    drop(lock);
    p.receiver.apply_cupkg_controlled(&plan, None).unwrap();
    assert!(p.receiver.desktop_profile("Example").unwrap().active);
}

#[test]
fn authorized_local_zip_is_private_until_confirmation() {
    let p = Pair::new("local");
    p.export(&[0]);
    let plan = p.receiver.plan_cupkg_import(&p.package, "New").unwrap();
    assert!(plan.blockers.is_empty(), "{:?}", plan.blockers);
    assert!(plan.items[0].embedded && plan.hosts.is_empty());
    assert!(p.receiver.store.list().unwrap().is_empty());
    p.unchanged();
    p.receiver.apply_cupkg_controlled(&plan, None).unwrap();
    assert!(p.receiver.desktop_profile("New").unwrap().active);
    assert_eq!(
        fs::read(p.receiver.plugins_dir().unwrap().join("example.dll")).unwrap(),
        b"plugin"
    );
    assert!(
        p.receiver
            .desktop_profile("Old")
            .unwrap()
            .entries
            .is_empty()
    );
}

#[test]
fn embedded_digest_and_index_are_checked_even_when_cached() {
    let p = Pair::new("local");
    p.export(&[0]);
    p.provide("local");
    let (manifest, mut files) = cupkg_archive::read(&p.package).unwrap();
    files.get_mut(&0).unwrap()[0].1[0] ^= 1;
    let bad = p.root.join("bad.cupkg");
    cupkg_archive::write(&bad, &manifest, &files).unwrap();
    assert!(p.receiver.plan_cupkg_import(&bad, "").is_err());
    let mut manifest: Value = serde_json::from_slice(&manifest).unwrap();
    manifest["entries"][0]["embedded"] = false.into();
    let extra = p.root.join("extra.cupkg");
    cupkg_archive::write(&extra, &serde_json::to_vec(&manifest).unwrap(), &files).unwrap();
    assert!(p.receiver.plan_cupkg_import(&extra, "").is_err());
    p.unchanged();
}

#[test]
fn remote_payload_cannot_be_embedded_and_tampering_invalidates_the_plan() {
    let p = Pair::new("nexus:123");
    let unauthorized = p
        .sender
        .plan_cupkg_with_translations("Example", &p.package, &[0], &[])
        .unwrap();
    assert!(!unauthorized.blockers.is_empty());
    assert!(
        p.sender
            .apply_cupkg_controlled(&unauthorized, None)
            .is_err()
    );
    p.export(&[]);
    p.provide("nexus:123");
    let plan = p.receiver.plan_cupkg_import(&p.package, "").unwrap();
    assert!(plan.blockers.is_empty());
    let root = p.receiver.store.resolve("receiver.id", "1.2.3").unwrap();
    let stored = root.join("example.dll");
    let _ = crate::links::remove_file(&stored);
    fs::write(&stored, b"modified").unwrap();
    assert!(p.receiver.apply_cupkg_controlled(&plan, None).is_err());
    p.unchanged();
}

#[test]
fn github_proxy_requires_a_fresh_preview_for_missing_cur_only() {
    let source = "cur:demo/example";
    let mut p = Pair::new(source);
    let mut profile = p.sender.desktop_profile("Example").unwrap();
    profile.entries[0].cur = Some(Default::default());
    activate_profile_fixture(&p.sender, &profile);
    p.export(&[]);
    let direct = p.receiver.plan_cupkg_import(&p.package, "").unwrap();
    assert!(direct.requires_download(0));
    assert!(!direct.hosts.iter().any(|host| host == "gh-proxy.org"));
    p.receiver.settings.github_proxy_fallback = true;
    assert!(matches!(
        p.receiver.apply_cupkg_controlled(&direct, None),
        Err(super::HubError::Profile(ProfileError::PlanChanged))
    ));
    let enabled = p.receiver.plan_cupkg_import(&p.package, "").unwrap();
    assert!(enabled.hosts.iter().any(|host| host == "gh-proxy.org"));
    p.provide(source);
    assert!(
        p.receiver
            .plan_cupkg_import(&p.package, "")
            .unwrap()
            .hosts
            .is_empty()
    );
    p.unchanged();
}

#[test]
fn online_preview_lists_hosts_but_stale_or_cancelled_confirmation_does_not_fetch() {
    let mut p = Pair::new("thunderstore:Example-TestMod");
    p.receiver.settings.github_proxy_fallback = true;
    thunderstore::cache(&p, "1.2.3", &[]);
    p.export(&[]);
    let plan = p.receiver.plan_cupkg_import(&p.package, "").unwrap();
    assert!(plan.blockers.is_empty(), "{:?}", plan.blockers);
    assert!(plan.requires_download(0));
    assert!(plan.hosts.iter().any(|host| host == "thunderstore.io"));
    assert!(!plan.hosts.iter().any(|host| host == "gh-proxy.org"));
    assert!(p.receiver.store.list().unwrap().is_empty());
    let cancel = std::sync::atomic::AtomicBool::new(true);
    assert!(matches!(
        p.receiver.apply_cupkg_controlled(&plan, Some(&cancel)),
        Err(super::HubError::Cancelled)
    ));
    let (mut bytes, payloads) = cupkg_archive::read(&p.package).unwrap();
    bytes.push(b' ');
    let changed = p.root.join("changed.cupkg");
    cupkg_archive::write(&changed, &bytes, &payloads).unwrap();
    fs::copy(&changed, &p.package).unwrap();
    assert!(matches!(
        p.receiver.apply_cupkg_controlled(&plan, None),
        Err(super::HubError::Profile(ProfileError::PlanChanged))
    ));
    p.unchanged();
}

#[test]
fn downloaded_content_must_match_before_it_can_publish() {
    let source = "thunderstore:Example-TestMod";
    let p = Pair::new(source);
    thunderstore::cache(&p, "1.2.3", &[]);
    p.export(&[]);
    let plan = p.receiver.plan_cupkg_import(&p.package, "").unwrap();
    assert!(plan.blockers.is_empty());
    let (raw, _) = cupkg_archive::read(&p.package).unwrap();
    let manifest = serde_json::from_slice(&raw).unwrap();
    for (name, bytes) in [
        ("wrong", b"changed".as_slice()),
        ("exact", b"plugin".as_slice()),
    ] {
        let scratch = p.root.join(name);
        fs::create_dir(&scratch).unwrap();
        let temporary = crate::store::Store::new(scratch.join("store"));
        let result = p.receiver.finish_cupkg_downloads(
            &plan,
            &manifest,
            &scratch,
            &temporary,
            None,
            |locked, destination| {
                assert_eq!(
                    (locked.source.as_str(), locked.version.as_str()),
                    (source, "1.2.3")
                );
                let file = destination.join("example.dll");
                fs::write(&file, bytes).unwrap();
                let id = "thunderstore.example-testmod";
                temporary
                    .import_file(&file, id, &locked.version, source)
                    .unwrap();
                Ok(id.into())
            },
        );
        if name == "wrong" {
            assert!(
                matches!(result, Err(super::HubError::Plan(message)) if message.contains("SHA-256 mismatch"))
            );
            assert!(p.receiver.store.list().unwrap().is_empty());
            p.unchanged();
        } else {
            result.unwrap();
            assert!(p.receiver.desktop_profile("Example").unwrap().active);
        }
    }
}

#[test]
fn nexus_and_legacy_github_are_store_only() {
    for source in ["nexus:123", "github:owner/project"] {
        let p = Pair::new(source);
        p.export(&[]);
        let plan = p.receiver.plan_cupkg_import(&p.package, "").unwrap();
        assert!(!plan.blockers.is_empty());
        assert!(plan.hosts.is_empty());
        assert!(!plan.requires_download(0));
        p.unchanged();
    }
}

#[test]
fn metapack_rechecks_revocation_and_the_original_manifest() {
    let p = Pair::new("github:owner/project");
    p.export(&[]);
    p.provide("github:owner/project");
    let index = p.root.join("index.json");
    let key = "cur:demo/starter@1.0.0";
    let write_index = |revoked: Option<&str>| {
        let json = json!({"schema_version":1,"releases":[{"id":"cur:demo/starter","version":"1.0.0","file":"example.cupkg","sha256":digest(&fs::read(&p.package).unwrap()),"revoked_at":revoked}]});
        fs::write(&index, json.to_string()).unwrap();
    };
    write_index(None);
    assert!(p.receiver.plan_cupkg_meta(&index, key, "").is_err());
    let (manifest, _) = cupkg_archive::read(&p.package).unwrap();
    fs::write(&p.package, manifest).unwrap();
    write_index(None);
    assert_eq!(p.receiver.cupkg_meta_versions(&index).unwrap(), [key]);
    let plan = p.receiver.plan_cupkg_meta(&index, key, "").unwrap();
    assert!(plan.blockers.is_empty());
    write_index(Some("2026-01-01T00:00:00Z"));
    assert!(p.receiver.apply_cupkg_controlled(&plan, None).is_err());
    let mut raw = fs::read(&p.package).unwrap();
    raw.push(b' ');
    fs::write(&p.package, raw).unwrap();
    write_index(None);
    assert!(p.receiver.apply_cupkg_controlled(&plan, None).is_err());
    p.unchanged();
    let fresh = p.receiver.plan_cupkg_meta(&index, key, "").unwrap();
    p.receiver.apply_cupkg_controlled(&fresh, None).unwrap();
    assert_eq!(p.receiver.store.list().unwrap().len(), 1);
}

#[test]
fn local_json_is_verified_and_reusable_without_profile_or_game_changes() {
    use super::cupkg::payload::{publish_payload, stage_local};
    use crate::profiles::cupkg::PackageKind;
    let p = Pair::new("local");
    let scratch = p.root.join("stage");
    fs::create_dir(&scratch).unwrap();
    let temporary = crate::store::Store::new(scratch.join("store"));
    let before = p.receiver.plugins_dir().unwrap();
    let bytes = "{\n  \"greeting\": \"你好\"\n}\n".as_bytes();
    let (id, lock) = stage_local(
        &scratch,
        &temporary,
        "1.0",
        vec![],
        vec![("zh-CN.json".into(), bytes.to_vec())],
    )
    .unwrap();
    assert!(matches!(&lock.kind, PackageKind::Localization { file } if file == "zh-CN.json"));
    assert!(lock.resolve(id.clone()).is_err());
    assert!(serde_json::to_vec(&lock).is_err());
    assert!(p.receiver.store.list().unwrap().is_empty());
    for _ in 0..2 {
        publish_payload(&p.receiver.store, Some(&temporary), &id, &lock).unwrap();
    }
    assert_eq!(p.receiver.store.list().unwrap().len(), 1);
    let root = p.receiver.store.resolve(&id, "1.0").unwrap();
    assert_eq!(fs::read(root.join("zh-CN.json")).unwrap(), bytes);
    assert_eq!(p.receiver.plugins_dir().unwrap(), before);
    assert!(!before.join("zh-CN.json").exists());
    p.unchanged();
}

#[test]
fn invalid_local_payloads_never_enter_the_temporary_store() {
    use super::cupkg::payload::stage_local;
    let p = Pair::new("local");
    let temporary = crate::store::Store::new(p.root.join("stage"));
    for (name, bytes) in [
        ("../outside.json", "{}"),
        ("nested/fr.json", "{}"),
        ("NUL.json", "{}"),
        ("de.txt", "{}"),
        ("bad.json", "{"),
        ("bad.json", "{}{}"),
        ("bad.json", r#"{"key":"\q"}"#),
        ("empty.json", ""),
    ] {
        let files = vec![(name.into(), bytes.as_bytes().to_vec())];
        assert!(
            stage_local(&p.root, &temporary, "1", vec![], files).is_err(),
            "{name} {bytes}"
        );
    }
    let json = || ("en.json".to_owned(), b"{}".to_vec());
    for files in [
        vec![],
        vec![json(), json()],
        vec![json(), ("other.json".into(), b"{}".to_vec())],
        vec![("bad.json".into(), vec![b'"', 0xff, b'"'])],
    ] {
        assert!(stage_local(&p.root, &temporary, "1", vec![], files).is_err());
    }
    assert!(stage_local(&p.root, &temporary, "1", vec!["extra".into()], vec![json()]).is_err());
    assert!(stage_local(&p.root, &temporary, "..", vec![], vec![json()]).is_err());
    assert!(temporary.list().unwrap().is_empty());
    p.unchanged();
}

#[test]
fn local_json_rejects_staging_drift_and_conflicting_store_contents() {
    use super::cupkg::payload::{publish_payload, stage_local};
    let p = Pair::new("local");
    let temporary = crate::store::Store::new(p.root.join("stage"));
    let files = vec![("fr.json".into(), b"{}".to_vec())];
    let (id, lock) = stage_local(&p.root, &temporary, "1", vec![], files).unwrap();
    let file = temporary.resolve(&id, "1").unwrap().join("fr.json");
    fs::write(&file, b"[]").unwrap();
    assert!(publish_payload(&p.receiver.store, Some(&temporary), &id, &lock).is_err());
    assert!(p.receiver.store.list().unwrap().is_empty());
    p.receiver
        .store
        .import_file(&file, &id, "1", "local")
        .unwrap();
    fs::write(&file, b"{}").unwrap();
    assert!(publish_payload(&p.receiver.store, Some(&temporary), &id, &lock).is_err());
    let existing = p.receiver.store.resolve(&id, "1").unwrap();
    assert_eq!(fs::read(existing.join("fr.json")).unwrap(), b"[]");
    p.unchanged();
}

#[test]
fn v3_wire_format_rejects_legacy_versions_and_unrecognized_kinds() {
    use crate::profiles::cupkg::{Locked, Manifest, PackageKind};
    let p = Pair::new("local");
    p.export(&[]);
    let (raw, _) = cupkg_archive::read(&p.package).unwrap();
    let manifest: Manifest = serde_json::from_slice(&raw).unwrap();
    let mut value: Value = serde_json::from_slice(&raw).unwrap();
    assert_eq!(value["format"], 3);
    assert_eq!(value["entries"][0]["payload"]["kind"], "mod");
    assert_eq!(value["entries"][0]["payload"]["plugin"], "example.dll");
    assert_eq!(serde_json::to_vec_pretty(&manifest).unwrap(), raw);

    for old_format in [1u32, 2u32, 4u32] {
        let mut legacy = value.clone();
        legacy["format"] = old_format.into();
        let parsed: Manifest = serde_json::from_value(legacy).unwrap();
        assert!(parsed.validate().is_err(), "format={old_format}");
    }

    let item = &mut value["entries"][0];
    for kind in ["localization", "skin", "unknown"] {
        item["payload"]["kind"] = kind.into();
        assert!(serde_json::from_value::<Locked>(item.clone()).is_err());
    }
    let files = vec![
        ("Config.json".into(), b"{}".to_vec()),
        ("sub/a.DLL".into(), b"dll".to_vec()),
    ];
    let package =
        Locked::local_package("1", vec!["sub".into()], &files, false, None, None).unwrap();
    assert!(matches!(package.kind, PackageKind::Mod { plugin } if plugin == "a.DLL"));

    let script_files = vec![
        ("README.md".into(), b"hi".to_vec()),
        ("scripts/main.lua".into(), b"return 1".to_vec()),
    ];
    let script_pkg = Locked::local_package(
        "1",
        vec!["scripts".into()],
        &script_files,
        false,
        None,
        None,
    )
    .unwrap();
    assert!(
        matches!(script_pkg.kind, PackageKind::Payload { entry } if entry == "scripts/main.lua")
    );
}

#[test]
fn translations_require_separate_grants_and_separate_installation() {
    use super::localization::tests::{retail, sample};
    let p = Pair::new("local");
    retail(&p.sender.game_folder().unwrap());
    let lang = retail(&p.receiver.game_folder().unwrap());
    let src = p.root.join("zh-CN.json");
    fs::write(&src, sample("Variant")).unwrap();
    let add = p.sender.plan_localization(&src, None).unwrap();
    p.sender.apply_localization(&add).unwrap();
    assert!(p.sender.preview_store_gc().unwrap().candidates.is_empty());
    let preview = p
        .sender
        .plan_cupkg_with_translations("Example", &p.package, &[0], &[])
        .unwrap();
    assert!(!preview.translations()[0].included);
    let grants = vec![preview.translations()[0].sha256.clone()];
    let export = p
        .sender
        .plan_cupkg_with_translations("Example", &p.package, &[0], &grants)
        .unwrap();
    p.sender.apply_cupkg_controlled(&export, None).unwrap();
    let (raw, mut files) = cupkg_archive::read(&p.package).unwrap();
    let manifest: Value = serde_json::from_slice(&raw).unwrap();
    assert_eq!(manifest["format"], 3);
    assert_eq!(files[&1][0].0, "zh-CN.json");
    let import = p.receiver.plan_cupkg_import(&p.package, "").unwrap();
    assert_eq!(import.items.len(), 1);
    assert_eq!(import.translations().len(), 1);
    p.receiver.apply_cupkg_controlled(&import, None).unwrap();
    assert_eq!(fs::read_dir(&lang).unwrap().count(), 1);
    let translation = p.receiver.plan_cupkg_localization(&import, 0).unwrap();
    p.receiver.apply_localization(&translation).unwrap();
    assert_eq!(fs::read(translation.path()).unwrap(), sample("Variant"));
    assert_eq!(
        p.receiver.desktop_profile("Example").unwrap().entries.len(),
        1
    );
    files.get_mut(&1).unwrap()[0].1 = sample("tampered");
    let bad = p.root.join("bad.cupkg");
    cupkg_archive::write(&bad, &raw, &files).unwrap();
    assert!(p.receiver.plan_cupkg_import(&bad, "Other").is_err());
    assert!(p.receiver.desktop_profile("Example").unwrap().active);
}

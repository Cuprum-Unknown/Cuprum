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
            .plan_cupkg_export("Example", &self.package, indices)
            .unwrap();
        assert!(plan.blockers.is_empty(), "{:?}", plan.blockers);
        assert!(!self.package.exists());
        self.sender.apply_cupkg(&plan).unwrap();
        assert!(self.sender.apply_cupkg(&plan).is_err());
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
    assert!(p.receiver.apply_cupkg(&plan).is_err());
    p.provide("local");
    let plan = p.receiver.plan_cupkg_import(&p.package, "").unwrap();
    assert!(plan.blockers.is_empty(), "{:?}", plan.blockers);
    p.unchanged();
    p.receiver.apply_cupkg(&plan).unwrap();
    let profile = p.receiver.desktop_profile("Example").unwrap();
    assert!(profile.active);
    assert_eq!(profile.entries[0].mod_id, "receiver.id");
    assert!(p.receiver.apply_cupkg(&plan).is_err());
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
    p.receiver.apply_cupkg(&plan).unwrap();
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
        .plan_cupkg_export("Example", &p.package, &[0])
        .unwrap();
    assert!(!unauthorized.blockers.is_empty());
    assert!(p.sender.apply_cupkg(&unauthorized).is_err());
    p.export(&[]);
    p.provide("nexus:123");
    let plan = p.receiver.plan_cupkg_import(&p.package, "").unwrap();
    assert!(plan.blockers.is_empty());
    let root = p.receiver.store.resolve("receiver.id", "1.2.3").unwrap();
    fs::write(root.join("example.dll"), b"modified").unwrap();
    assert!(p.receiver.apply_cupkg(&plan).is_err());
    p.unchanged();
}

#[test]
fn online_preview_lists_hosts_but_stale_or_cancelled_confirmation_does_not_fetch() {
    let p = Pair::new("thunderstore:Example-TestMod");
    p.export(&[]);
    let plan = p.receiver.plan_cupkg_import(&p.package, "").unwrap();
    assert!(plan.blockers.is_empty(), "{:?}", plan.blockers);
    assert!(plan.requires_download(0));
    assert!(plan.hosts.iter().any(|host| host == "thunderstore.io"));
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
        p.receiver.apply_cupkg(&plan),
        Err(super::HubError::Profile(ProfileError::PlanChanged))
    ));
    p.unchanged();
}

#[test]
fn downloaded_content_must_match_before_it_can_publish() {
    let source = "thunderstore:Example-TestMod";
    let p = Pair::new(source);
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
    assert!(p.receiver.apply_cupkg(&plan).is_err());
    let mut raw = fs::read(&p.package).unwrap();
    raw.push(b' ');
    fs::write(&p.package, raw).unwrap();
    write_index(None);
    assert!(p.receiver.apply_cupkg(&plan).is_err());
    p.unchanged();
    let fresh = p.receiver.plan_cupkg_meta(&index, key, "").unwrap();
    p.receiver.apply_cupkg(&fresh).unwrap();
    assert_eq!(p.receiver.store.list().unwrap().len(), 1);
}

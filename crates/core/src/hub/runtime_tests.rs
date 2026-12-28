//! End-to-end v2 storage checks in disposable game roots.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "fixture setup is part of the test"
)]
use super::*;
use crate::mods;
use crate::profiles::{self, Profile, ProfileEntry, generations::toggle};
use crate::test_support::temp_dir;

struct Fixture {
    root: PathBuf,
    hub: Hub,
}

impl Fixture {
    fn new(label: &str) -> Self {
        let root = temp_dir(label);
        let game = root.join("game");
        fs::create_dir_all(&game).unwrap();
        let mut hub = Hub::open_at(root.join("app"));
        hub.settings.game_path = game.to_string_lossy().into_owned();
        let mut profile = Profile::new("A");
        for id in ["one", "two"] {
            let src = root.join(id);
            fs::create_dir_all(src.join("defaults")).unwrap();
            fs::write(src.join(format!("{id}.dll")), b"payload").unwrap();
            fs::write(src.join("defaults/base.txt"), b"base").unwrap();
            hub.store.import_dir(&src, id, "1", "local").unwrap();
            profile.entries.push(ProfileEntry {
                mod_id: id.into(),
                source: Some("local".into()),
                version: "1".into(),
                ..Default::default()
            });
        }
        profile_catalog::activate_profile_fixture(&hub, &profile);
        Self { root, hub }
    }
    fn plugins(&self) -> PathBuf {
        self.hub.plugins_dir().unwrap()
    }
    fn runtime(&self) -> PathBuf {
        self.plugins().ancestors().nth(3).unwrap().to_owned()
    }
    fn profile(&self) -> Profile {
        self.hub.active_runtime(false).unwrap().unwrap().1
    }
    fn switch(&mut self, name: &str) {
        let ops = self.hub.plan_profile(name).unwrap();
        self.hub.apply_confirmed_profile(name, &ops).unwrap();
    }
    fn update(&self, version: &str) -> Result<(), HubError> {
        let before = self.profile();
        let mut after = before.clone();
        after.entries[0].version = version.into();
        self.hub.apply_generation_profile_change(&before, &after)
    }
    fn publish_uncompacted(&self, profile: &Profile) {
        let catalog = self.hub.profile_catalog();
        let install = self.hub.v2_installation().unwrap().unwrap();
        let id = profile.id.as_deref().unwrap();
        let prev = self
            .runtime()
            .file_name()
            .unwrap()
            .to_string_lossy()
            .into_owned();
        catalog.save_snapshot(id, profile).unwrap();
        let runtime_id = catalog
            .build_runtime(&install, id, &self.hub.store, Some(&prev))
            .unwrap();
        let sel = profiles::catalog::RuntimeSelection {
            profile_id: id.to_owned(),
            runtime_id,
        };
        catalog.select_runtime(&install, sel).unwrap();
    }
    fn journal(&self) -> toggle::Toggle {
        let catalog = self.hub.profile_catalog();
        let install = self.hub.v2_installation().unwrap().unwrap();
        let launch = catalog.selected_launch(&install).unwrap().unwrap();
        let (id, before, mut profile) = catalog.snapshot_for_launch(&launch, true).unwrap();
        for entry in &mut profile.entries {
            entry.enabled = false;
        }
        let tx = toggle::Toggle::prepare(
            install,
            id,
            &self.runtime(),
            before,
            &profile,
            &self.hub.store,
        )
        .unwrap();
        tx.start(&self.hub.app_data, &self.runtime()).unwrap();
        tx
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = crate::links::remove_dir_all(&self.root);
    }
}

fn replace_file(path: &Path, bytes: &[u8]) {
    let _ = crate::links::remove_file(path);
    fs::write(path, bytes).unwrap();
}

#[test]
fn marker_failure_after_doorstop_commit_keeps_the_new_runtime_and_retries() {
    let f = Fixture::new("runtime-commit");
    let before = f.profile();
    let first = f.runtime();
    f.hub
        .publish_v2_checked(Some(&before), &before, |plugins| {
            let marker = plugins.ancestors().nth(3).unwrap().join("unselected");
            fs::remove_file(&marker).unwrap();
            fs::create_dir(marker).unwrap();
            Ok(())
        })
        .unwrap();
    let committed = f.runtime();
    assert_ne!(committed, first);
    assert!(
        f.hub
            .logs()
            .entries()
            .iter()
            .any(|entry| { entry.contains("Runtime selected") && entry.contains("unselected") })
    );

    let catalog = profiles::catalog::ProfileCatalog::new(f.root.join("app"));
    let install = f.hub.v2_installation().unwrap().unwrap();
    let (id, current) = catalog.active_snapshot(&install, true).unwrap().unwrap();
    assert_eq!(catalog.runtime_root(&install, &id), committed);
    let in_history = || {
        catalog
            .all_runtimes(&install)
            .unwrap()
            .iter()
            .any(|(runtime, _)| runtime == &id)
    };
    assert!(in_history());
    assert!(
        f.hub
            .publish_v2(Some(&current), &current, || Ok(()))
            .is_err()
    );
    assert_eq!(f.runtime(), committed);

    let marker = committed.join("unselected");
    fs::remove_dir(&marker).unwrap();
    fs::write(&marker, b"").unwrap();
    f.hub
        .publish_v2(Some(&current), &current, || Ok(()))
        .unwrap();
    assert_ne!(f.runtime(), committed);
    assert!(!marker.exists());
    assert!(in_history());
}

#[test]
fn toggle_defers_unrelated_hash_but_still_checks_structure() {
    let mut f = Fixture::new("toggle-scope");
    let plugins = f.plugins();
    let item = mods::build_mod(&plugins.join("one"), &[]).unwrap();
    let extra = plugins.join("two/extra.dll");
    fs::write(&extra, b"extra").unwrap();
    assert!(f.hub.set_mod_enabled(&item, false).is_err());
    fs::remove_file(extra).unwrap();
    fs::write(plugins.join("two/defaults/base.txt"), b"edit").unwrap();
    assert_eq!(f.hub.set_mod_enabled(&item, false).unwrap(), 1);
    assert!(f.hub.active_runtime(true).is_err());
}

#[test]
fn toggles_reuse_files_and_carry_data_through_update_uninstall_and_rollback() {
    let mut f = Fixture::new("runtime-data");
    let first = f.plugins();
    fs::create_dir_all(first.join("Together/empty")).unwrap();
    fs::write(first.join("Together/config.json"), b"top").unwrap();
    fs::write(first.join("one/defaults/user.txt"), b"edit").unwrap();
    fs::create_dir_all(first.join("one/新建/empty")).unwrap();
    assert_eq!(f.hub.unmanaged_plugins().unwrap(), [first.join("Together")]);
    let item = mods::build_mod(&first.join("one"), &[]).unwrap();
    #[cfg(unix)]
    let inode = std::os::unix::fs::MetadataExt::ino(&first.join("two/two.dll").metadata().unwrap());
    f.hub.set_mod_enabled(&item, false).unwrap();
    assert_eq!(f.plugins(), first);
    assert!(!first.join("one").exists());
    #[cfg(unix)]
    assert_eq!(
        inode,
        std::os::unix::fs::MetadataExt::ino(&first.join("two/two.dll").metadata().unwrap())
    );
    f.hub
        .store
        .import_dir(&f.root.join("one"), "one", "2", "local")
        .unwrap();
    let mut updated = f.profile();
    updated.entries[0].version = "2".into();
    f.publish_uncompacted(&updated);
    let current = f.plugins();
    assert_ne!(first, current);
    assert!(!current.join("one").exists());
    f.hub.set_all_mods_enabled(true).unwrap();
    assert_eq!(
        fs::read(current.join("one/defaults/user.txt")).unwrap(),
        b"edit"
    );
    assert!(current.join("one/新建/empty").is_dir());
    assert!(current.join("Together/empty").is_dir());
    assert_eq!(
        fs::read(current.join("Together/config.json")).unwrap(),
        b"top"
    );
    fs::write(current.join("one/defaults/user.txt"), b"new").unwrap();
    let item = mods::build_mod(&current.join("one"), &[]).unwrap();
    f.hub.delete_mod(&item).unwrap();
    assert!(!f.plugins().join("one").exists());
    let old = f.hub.joint_rollback_candidates().unwrap().remove(0);
    f.hub
        .rollback_joint_generation(old.id(), old.profile())
        .unwrap();
    assert_eq!(
        fs::read(f.plugins().join("one/defaults/user.txt")).unwrap(),
        b"new"
    );
    assert!(
        !f.hub
            .store
            .resolve("one", "2")
            .unwrap()
            .join("defaults/user.txt")
            .exists()
    );
}

#[test]
fn failed_build_is_not_a_data_source_and_other_profiles_stay_separate() {
    let mut f = Fixture::new("snapshot-source");
    let first = f.plugins();
    fs::write(first.join("top.json"), b"before").unwrap();
    let profile = f.profile();
    assert!(
        f.hub
            .publish_v2(Some(&profile), &profile, || Err(HubError::Cancelled))
            .is_err()
    );
    assert_eq!(
        fs::read_dir(f.runtime().parent().unwrap()).unwrap().count(),
        1
    );
    fs::write(first.join("top.json"), b"after").unwrap();
    f.hub.save_desktop_profile("B", false, false).unwrap();
    f.switch("B");
    assert!(!f.plugins().join("top.json").exists());
    fs::write(f.plugins().join("top.json"), b"B").unwrap();
    f.switch("A");
    assert_eq!(fs::read(f.plugins().join("top.json")).unwrap(), b"after");
    f.switch("B");
    assert_eq!(fs::read(f.plugins().join("top.json")).unwrap(), b"B");
}

#[test]
fn collisions_and_extra_dlls_fail_closed_without_overwriting_data() {
    let f = Fixture::new("extra-collision");
    let current = f.plugins();
    fs::write(current.join("one/defaults/local.json"), b"user").unwrap();
    fs::write(f.root.join("one/defaults/LOCAL.json"), b"package").unwrap();
    f.hub
        .store
        .import_dir(&f.root.join("one"), "one", "2", "local")
        .unwrap();
    assert!(matches!(
        f.update("2"),
        Err(HubError::Profile(profiles::ProfileError::OccupiedTarget(_)))
    ));
    assert_eq!(f.plugins(), current);
    assert_eq!(
        fs::read(current.join("one/defaults/local.json")).unwrap(),
        b"user"
    );
    fs::write(current.join("two/extra.DLL"), b"not in the package").unwrap();
    assert!(f.hub.active_runtime(true).is_err());
    fs::remove_file(current.join("two/extra.DLL")).unwrap();
    fs::write(current.join("one/defaults/base.txt"), b"drift").unwrap();
    assert!(f.hub.active_runtime(true).is_err());
}

#[test]
fn recovery_reverses_partial_moves_and_completes_committed_toggles() {
    let f = Fixture::new("toggle-recover");
    let live = f.plugins();
    let root = f.runtime();
    let app = &f.hub.app_data;
    let tx = f.journal();
    tx.apply(&root).unwrap();
    let slot = fs::read_dir(root.join("disabled"))
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    let name = if slot.join("one.dll").exists() {
        "one"
    } else {
        "two"
    };
    fs::rename(slot, live.join(name)).unwrap();
    assert!(f.hub.launch_game().is_err());
    f.hub.recover_joint_transaction().unwrap();
    assert!(live.join("one/one.dll").exists() && live.join("two/two.dll").exists());
    assert!(!f.hub.joint_recovery_pending());
    let tx = f.journal();
    let backup = fs::read(app.join("Toggle-v2.json")).unwrap();
    tx.apply(&root).unwrap();
    tx.commit(app, &root).unwrap();
    fs::write(app.join("Toggle-v2.json"), backup).unwrap();
    f.hub.recover_joint_transaction().unwrap();
    f.hub.recover_joint_transaction().unwrap();
    assert!(f.profile().entries.iter().all(|e| !e.enabled));
    assert!(f.hub.joint_rollback_candidates().unwrap().is_empty());
    assert!(!root.join("history").exists());
}

#[test]
fn recovery_keeps_both_copies_if_the_target_has_been_reoccupied() {
    let f = Fixture::new("toggle-ambiguous");
    let live = f.plugins();
    let root = f.runtime();
    let tx = f.journal();
    tx.apply(&root).unwrap();
    fs::write(live.join("one"), b"foreign").unwrap();
    assert!(f.hub.recover_joint_transaction().is_err());
    assert!(f.hub.joint_recovery_pending());
    assert_eq!(fs::read(live.join("one")).unwrap(), b"foreign");
    assert!(
        fs::read_dir(root.join("disabled"))
            .unwrap()
            .flatten()
            .any(|e| e.path().join("one.dll").is_file())
    );
}

#[test]
fn compaction_is_confirmation_bound_and_rollback_checks_the_original_digest() {
    let f = Fixture::new("compact-rollback");
    let old = f.plugins();
    let old_root = f.runtime();
    fs::write(old.join("one/user.dat"), b"personal").unwrap();
    fs::write(old.join("config.json"), b"top").unwrap();
    fs::write(f.root.join("one/one.dll"), b"update").unwrap();
    f.hub
        .store
        .import_dir(&f.root.join("one"), "one", "2", "local")
        .unwrap();
    let mut updated = f.profile();
    updated.entries[0].version = "2".into();
    f.publish_uncompacted(&updated);
    let current = f.plugins();
    fs::write(current.join("one/user.dat"), b"latest").unwrap();
    let plan = f.hub.preview_store_gc().unwrap();
    assert_eq!(plan.history.len(), 1);
    assert_eq!(plan.history[0].root, old_root);
    assert_eq!(plan.history[0].files.len(), 5);
    replace_file(&old.join("two/two.dll"), b"modified");
    assert!(f.hub.apply_store_gc(&plan).is_err());
    assert!(old.join("one/one.dll").exists());
    let plan = f.hub.preview_store_gc().unwrap();
    assert_eq!(plan.history[0].files.len(), 4);
    f.hub.apply_store_gc(&plan).unwrap();
    assert!(f.hub.preview_store_gc().unwrap().history.is_empty());
    assert!(!old.join("one/one.dll").exists());
    assert!(!old_root.join("game/BepInEx/core").exists());
    assert_eq!(fs::read(old.join("two/two.dll")).unwrap(), b"modified");
    assert_eq!(fs::read(old.join("one/user.dat")).unwrap(), b"personal");
    assert!(old.join("config.json").exists());
    assert!(old_root.join("deployment.json").exists());
    let previous = f.hub.joint_rollback_candidates().unwrap().remove(0);
    let stored = f.hub.store.resolve("one", "1").unwrap().join("one.dll");
    replace_file(&stored, b"bad");
    assert!(
        f.hub
            .rollback_joint_generation(previous.id(), previous.profile())
            .is_err()
    );
    assert_eq!(f.plugins(), current);
    replace_file(&stored, b"payload");
    f.hub
        .rollback_joint_generation(previous.id(), previous.profile())
        .unwrap();
    assert_eq!(
        fs::read(f.plugins().join("one/one.dll")).unwrap(),
        b"payload"
    );
    assert_eq!(
        fs::read(f.plugins().join("one/user.dat")).unwrap(),
        b"latest"
    );
}

#[cfg(unix)]
#[test]
fn runtime_links_never_get_followed_on_rebuild_or_cleanup() {
    let f = Fixture::new("runtime-links");
    let live = f.plugins();
    let data = f.root.join("one/defaults");
    std::os::unix::fs::symlink(&data, live.join("outside")).unwrap();
    let before = f.profile();
    assert!(f.hub.publish_v2(Some(&before), &before, || Ok(())).is_err());
    fs::remove_file(live.join("outside")).unwrap();
    f.hub.publish_v2(Some(&before), &before, || Ok(())).unwrap();
    fs::remove_dir_all(live.join("one/defaults")).unwrap();
    std::os::unix::fs::symlink(&data, live.join("one/defaults")).unwrap();
    assert!(f.hub.preview_store_gc().is_err());
    assert_eq!(fs::read(data.join("base.txt")).unwrap(), b"base");
}

#[test]
fn legacy_resources_keep_additions_edits_and_deletions_after_rebuild() {
    let f = Fixture::new("mutable-resources");
    let assets = f.root.join("assets");
    fs::create_dir_all(&assets).unwrap();
    fs::write(assets.join("old.png"), b"old").unwrap();
    fs::write(assets.join("removed.png"), b"remove").unwrap();
    let source = "legacy:preserved-directory";
    f.hub
        .store
        .import_dir(&assets, "Sprites", "1", source)
        .unwrap();
    let before = f.profile();
    let mut after = before.clone();
    after.entries.push(ProfileEntry {
        mod_id: "Sprites".into(),
        version: "1".into(),
        source: Some(source.into()),
        ..Default::default()
    });
    f.hub
        .apply_generation_profile_change(&before, &after)
        .unwrap();
    let active = f.plugins().join("Sprites");
    fs::write(active.join("old.png"), b"edit").unwrap();
    fs::write(active.join("new.png"), b"custom").unwrap();
    fs::remove_file(active.join("removed.png")).unwrap();
    let current = f.profile();
    f.hub
        .publish_v2(Some(&current), &current, || Ok(()))
        .unwrap();
    let now = f.plugins().join("Sprites");
    assert_eq!(fs::read(now.join("old.png")).unwrap(), b"edit");
    assert_eq!(fs::read(now.join("new.png")).unwrap(), b"custom");
    assert!(!now.join("removed.png").exists());
    assert_eq!(
        fs::read(f.hub.store.resolve("Sprites", "1").unwrap().join("old.png")).unwrap(),
        b"old"
    );
}

#[test]
fn compaction_resumes_and_protects_latest_inactive_profile() {
    let mut f = Fixture::new("compact-interrupted");
    let old = f.plugins();
    let root = f.runtime();
    let before = f.profile();
    f.publish_uncompacted(&before);
    let latest = f.plugins();
    f.hub.save_desktop_profile("B", false, false).unwrap();
    f.switch("B");
    let initial = f.hub.preview_store_gc().unwrap();
    assert_eq!(initial.history.len(), 1);
    let snapshot = profiles::generations::runtime_image::snapshot(&root, false).unwrap();
    fs::write(root.join("compacted"), snapshot.id()).unwrap();
    fs::remove_file(old.join("one/one.dll")).unwrap();
    assert!(f.hub.apply_store_gc(&initial).is_err());
    let next = f.hub.preview_store_gc().unwrap();
    assert_eq!(next.history.len(), 1);
    assert_eq!(next.history[0].files.len(), 4);
    f.hub.apply_store_gc(&next).unwrap();
    assert!(!root.join("game/BepInEx/core").exists());
    assert!(latest.join("one/one.dll").is_file());
    f.switch("A");
    assert!(f.plugins().join("one/one.dll").is_file());
}

#[test]
fn rollback_ignores_legacy_toggle_snapshots_and_keeps_distinct_packages() {
    let mut f = Fixture::new("rollback-filter");
    let old = profiles::generations::runtime_image::snapshot(&f.runtime(), false).unwrap();
    let before = f.profile();
    let mut toggled = before.clone();
    toggled.entries.reverse();
    toggled.entries[0].enabled = false;
    f.hub
        .publish_v2(Some(&before), &toggled, || Ok(()))
        .unwrap();
    assert!(f.hub.joint_rollback_candidates().unwrap().is_empty());
    assert!(
        f.hub
            .rollback_joint_generation(old.id(), old.profile())
            .is_err()
    );
    f.hub.set_all_mods_enabled(true).unwrap();
    let current = f.profile();
    for version in ["2", "3"] {
        let id = &current.entries[0].mod_id;
        f.hub
            .store
            .import_dir(&f.root.join(id), id, version, "local")
            .unwrap();
        f.update(version).unwrap();
    }
    f.hub.set_all_mods_enabled(false).unwrap();
    let snapshots = f.hub.joint_rollback_candidates().unwrap();
    assert_eq!(snapshots.len(), 2);
    assert_eq!(snapshots[0].profile().entries[0].version, "2");
    assert_eq!(snapshots[1].profile().entries[0].version, "1");
    f.hub.rename_desktop_profile("A", "Renamed").unwrap();
    let chosen = &snapshots[1];
    f.hub
        .rollback_joint_generation(chosen.id(), chosen.profile())
        .unwrap();
    assert_eq!(f.profile().name, "Renamed");
    assert_eq!(f.profile().entries[0].version, "1");
}

#[test]
fn selected_mods_toggle_without_switching_and_reject_stale_targets() {
    let mut f = Fixture::new("local-selection");
    let initial = f.runtime();
    let all: Vec<_> = f.hub.local_targets().into_values().collect();
    assert_eq!(all.len(), 2);
    let mut bridge = all[0].clone();
    bridge.entry.source = Some(crate::cur::BRIDGE_ID.into());
    assert!(!bridge.selectable());
    assert!(f.hub.set_selected_mods_enabled(&[bridge], false).is_err());
    assert!(f.hub.set_selected_mods_enabled(&[], false).is_err());
    assert!(
        f.hub
            .set_selected_mods_enabled(&[all[0].clone(), all[0].clone()], false)
            .is_err()
    );
    assert_eq!(
        f.hub.set_selected_mods_enabled(&all[..1], false).unwrap(),
        1
    );
    assert!(!f.profile().entries[0].enabled);
    assert!(f.profile().entries[1].enabled);
    assert!(f.hub.set_selected_mods_enabled(&all, false).is_err());
    assert!(f.hub.delete_selected_mods(&all, None).is_err());
    let updated: Vec<_> = f.hub.local_targets().into_values().collect();
    assert_eq!(
        f.hub
            .set_selected_mods_enabled(&updated[..1], false)
            .unwrap(),
        0
    );
    assert_eq!(f.hub.set_selected_mods_enabled(&updated, false).unwrap(), 1);
    let disabled: Vec<_> = f.hub.local_targets().into_values().collect();
    assert_eq!(f.hub.set_selected_mods_enabled(&disabled, true).unwrap(), 2);
    assert_eq!(f.runtime(), initial);
}

#[test]
fn selected_mods_removal_is_bound_to_all_changed_files() {
    let mut f = Fixture::new("selected-drift");
    let all: Vec<_> = f.hub.local_targets().into_values().collect();
    for id in ["one", "two"] {
        replace_file(&f.plugins().join(id).join(format!("{id}.dll")), b"changed");
    }
    let Err(HubError::DeleteDrift(confirmation)) = f.hub.delete_selected_mods(&all, None) else {
        panic!("expected a second confirmation")
    };
    assert_eq!(confirmation.files().len(), 2);
    assert!(
        f.hub
            .delete_selected_mods(&all[..1], Some(&confirmation))
            .is_err()
    );
    replace_file(&f.plugins().join("one/one.dll"), b"different");
    assert!(
        f.hub
            .delete_selected_mods(&all, Some(&confirmation))
            .is_err()
    );
    assert_eq!(f.profile().entries.len(), 2);
    let Err(HubError::DeleteDrift(current)) = f.hub.delete_selected_mods(&all, None) else {
        panic!("expected updated confirmation")
    };
    assert_eq!(f.hub.delete_selected_mods(&all, Some(&current)).unwrap(), 2);
    assert!(f.profile().entries.is_empty());
    assert!(f.hub.store.resolve("one", "1").is_some());
    assert!(f.hub.store.resolve("two", "1").is_some());
}

#[test]
fn selected_mods_remove_disabled_without_touching_other_entries() {
    let mut f = Fixture::new("selected-disabled");
    let all: Vec<_> = f.hub.local_targets().into_values().collect();
    f.hub.set_selected_mods_enabled(&all[..1], false).unwrap();
    let selected: Vec<_> = f
        .hub
        .local_targets()
        .into_values()
        .filter(|t| !t.enabled())
        .collect();
    assert_eq!(f.hub.delete_selected_mods(&selected, None).unwrap(), 1);
    assert_eq!(f.profile().entries.len(), 1);
    assert_eq!(f.profile().entries[0].mod_id, "two");
    assert!(f.plugins().join("two/two.dll").is_file());
}

#[test]
fn profile_switch_reuses_latest_runtime_and_rebuilds_when_bepinex_core_changes() {
    let mut f = Fixture::new("runtime-reuse");
    let a_root = f.runtime();
    let runtimes_dir = a_root.parent().unwrap().to_owned();
    f.hub.save_desktop_profile("B", false, false).unwrap();
    f.switch("B");
    let b_root = f.runtime();
    assert_ne!(a_root, b_root);
    assert_eq!(fs::read_dir(&runtimes_dir).unwrap().count(), 2);

    f.switch("A");
    assert_eq!(f.runtime(), a_root);
    assert_eq!(fs::read_dir(&runtimes_dir).unwrap().count(), 2);

    f.switch("B");
    assert_eq!(f.runtime(), b_root);
    assert_eq!(fs::read_dir(&runtimes_dir).unwrap().count(), 2);

    f.hub.rename_desktop_profile("A", "A Renamed").unwrap();
    f.switch("A Renamed");
    assert_eq!(f.runtime(), a_root);
    assert_eq!(f.profile().name, "A Renamed");
    assert_eq!(fs::read_dir(&runtimes_dir).unwrap().count(), 2);

    let game_preloader = f
        .hub
        .game_folder()
        .unwrap()
        .join("BepInEx/core/BepInEx.Preloader.dll");
    fs::write(&game_preloader, b"loader-v2").unwrap();
    f.switch("B");
    let b_rebuilt = f.runtime();
    assert_ne!(b_rebuilt, b_root);
    assert_eq!(
        fs::read(b_rebuilt.join("game/BepInEx/core/BepInEx.Preloader.dll")).unwrap(),
        b"loader-v2"
    );
}

#[test]
fn store_gc_removes_deleted_profile_and_unselected_runtimes_and_frees_store_versions() {
    let mut f = Fixture::new("gc-orphans");
    let a_root = f.runtime();
    let extra_src = f.root.join("extra_b");
    fs::create_dir_all(&extra_src).unwrap();
    fs::write(extra_src.join("extra_b.dll"), b"only-in-b").unwrap();
    f.hub
        .store
        .import_dir(&extra_src, "extra_b", "1", "local")
        .unwrap();

    f.hub.save_desktop_profile("B", false, false).unwrap();
    let catalog = f.hub.profile_catalog();
    let install = f.hub.v2_installation().unwrap().unwrap();
    let b_id = f.hub.desktop_profile("B").unwrap().id.unwrap();
    let mut b_profile = f.hub.desktop_profile("B").unwrap();
    b_profile.entries.push(ProfileEntry {
        mod_id: "extra_b".into(),
        source: Some("local".into()),
        version: "1".into(),
        ..Default::default()
    });
    catalog.save_snapshot(&b_id, &b_profile).unwrap();

    f.switch("B");
    let b_root = f.runtime();
    f.switch("A");
    assert_eq!(f.runtime(), a_root);

    let a_id = f.profile().id.unwrap();
    let abandoned_id = catalog
        .build_runtime(&install, &a_id, &f.hub.store, None)
        .unwrap();
    let abandoned_root = catalog.runtime_root(&install, &abandoned_id);
    assert!(abandoned_root.join("unselected").is_file());

    f.hub.remove_desktop_profile("B").unwrap();

    let plan = f.hub.preview_store_gc().unwrap();
    let roots: Vec<_> = plan.history.iter().map(|item| item.root.clone()).collect();
    assert!(roots.contains(&b_root));
    assert!(roots.contains(&abandoned_root));
    assert_eq!(plan.candidates.len(), 1);
    assert_eq!(plan.candidates[0].item.mod_id, "extra_b");

    let removed = f.hub.apply_store_gc(&plan).unwrap();
    assert_eq!(removed, 1);
    assert!(!b_root.exists());
    assert!(!abandoned_root.exists());
    assert!(a_root.exists());
    assert!(f.hub.store.resolve("extra_b", "1").is_none());
    let after = f.hub.preview_store_gc().unwrap();
    assert!(after.history.is_empty());
    assert!(after.candidates.is_empty());
}

#[test]
fn runtime_hardlinks_immutable_mod_files_readonly_and_copies_text_and_resources() {
    let f = Fixture::new("runtime-hardlink");
    let plugins = f.plugins();
    let store_one = f.hub.store.resolve("one", "1").unwrap();

    // Immutable mod binary is hardlinked directly from Store and marked read-only.
    let live_dll = plugins.join("one/one.dll");
    let stored_dll = store_one.join("one.dll");
    assert!(crate::links::same_file(&live_dll, &stored_dll).unwrap());
    assert!(
        fs::symlink_metadata(&live_dll)
            .unwrap()
            .permissions()
            .readonly()
    );
    assert!(fs::write(&live_dll, b"in-place").is_err());
    assert_eq!(fs::read(&stored_dll).unwrap(), b"payload");

    // Writable text config inside the same mod is copied independently, never hardlinked.
    let live_txt = plugins.join("one/defaults/base.txt");
    let stored_txt = store_one.join("defaults/base.txt");
    assert!(!crate::links::same_file(&live_txt, &stored_txt).unwrap());
    assert!(
        !fs::symlink_metadata(&live_txt)
            .unwrap()
            .permissions()
            .readonly()
    );
    fs::write(&live_txt, b"edited").unwrap();
    assert_eq!(fs::read(&stored_txt).unwrap(), b"base");
}

#[test]
fn update_and_delete_auto_compact_superseded_runtime_and_preserve_rollback() {
    let mut f = Fixture::new("runtime-auto-compact");
    let (first_root, first_plugins) = (f.runtime(), f.plugins());
    fs::write(first_plugins.join("one/user.dat"), b"keep-me").unwrap();
    fs::write(f.root.join("one/one.dll"), b"update").unwrap();
    f.hub
        .store
        .import_dir(&f.root.join("one"), "one", "2", "local")
        .unwrap();

    f.update("2").unwrap();
    let (second_root, second_plugins) = (f.runtime(), f.plugins());
    assert_ne!(second_root, first_root);
    assert!(first_root.join("compacted").is_file());
    assert!(first_root.join("deployment.json").is_file());
    assert!(!first_root.join("game/BepInEx/core").exists());
    assert!(!first_plugins.join("one/one.dll").exists());
    assert_eq!(
        fs::read(first_plugins.join("one/user.dat")).unwrap(),
        b"keep-me"
    );
    assert!(f.hub.preview_store_gc().unwrap().history.is_empty());

    fs::write(second_plugins.join("one/user.dat"), b"latest").unwrap();
    let item = mods::build_mod(&second_plugins.join("two"), &[]).unwrap();
    f.hub.delete_mod(&item).unwrap();
    assert!(second_root.join("compacted").is_file());
    assert!(!second_root.join("game/BepInEx/core").exists());
    assert!(!second_plugins.join("one/one.dll").exists());
    assert!(f.hub.preview_store_gc().unwrap().history.is_empty());

    let candidates = f.hub.joint_rollback_candidates().unwrap();
    let initial = candidates
        .iter()
        .find(|s| {
            s.profile()
                .entries
                .iter()
                .any(|e| e.mod_id == "one" && e.version == "1")
        })
        .unwrap();
    f.hub
        .rollback_joint_generation(initial.id(), initial.profile())
        .unwrap();
    assert_eq!(
        fs::read(f.plugins().join("one/one.dll")).unwrap(),
        b"payload"
    );
    assert_eq!(
        fs::read(f.plugins().join("one/user.dat")).unwrap(),
        b"latest"
    );
}

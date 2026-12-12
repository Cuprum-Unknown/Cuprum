use std::fs;
use std::path::PathBuf;

use super::*;
use crate::profiles::Profile;
use crate::test_support::temp_dir;

struct Fixture {
    root: PathBuf,
    plugins: PathBuf,
    hub: Hub,
}

impl Fixture {
    fn new() -> Self {
        let root = temp_dir("profile-toggle");
        let game = root.join("game");
        let plugins = game.join("BepInEx").join("Plugins");
        fs::create_dir_all(&plugins).unwrap();
        let mut hub = Hub::open_at(root.join("app"));
        hub.settings.game_path = game.to_string_lossy().into_owned();
        hub.network = None;
        let mut profile = Profile::new("Test");
        profile.active = true;
        for name in ["target", "unrelated"] {
            let dll = root.join(format!("{name}.dll"));
            fs::write(&dll, b"MZfixture").unwrap();
            fs::copy(&dll, plugins.join(format!("{name}.dll"))).unwrap();
            hub.store.import_file(&dll, name, "1.0.0", "local").unwrap();
            profile.entries.push(ProfileEntry {
                mod_id: name.to_owned(),
                version: String::from("1.0.0"),
                enabled: true,
                ..ProfileEntry::default()
            });
        }
        crate::hub::profile_catalog::activate_profile_fixture(&hub, &profile);
        let plugins = hub.plugins_dir().unwrap();
        Self { root, plugins, hub }
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

#[test]
fn single_toggle_updates_the_generation_and_returns_the_updated_row() {
    let mut fixture = Fixture::new();
    let target = fixture.plugins.join("target.dll");
    let unrelated = fixture.plugins.join("unrelated.dll");
    let item = mods::build_mod(&target, &[]).unwrap();

    let (count, row) = fixture.hub.set_managed_mod_enabled(&item, false).unwrap();
    let row = row.unwrap();
    assert_eq!(count, 1);
    assert!(row.disabled);
    assert_eq!(
        row.source_path,
        fixture.hub.plugins_dir().unwrap().join("target.dll")
    );
    assert!(!row.source_path.exists());
    assert!(!target.exists());
    assert_eq!(fixture.hub.plugins_dir().unwrap(), fixture.plugins);
    assert!(!fixture.hub.desktop_profile("Test").unwrap().entries[0].enabled);

    let (count, row) = fixture.hub.set_managed_mod_enabled(&row, true).unwrap();
    assert_eq!(count, 1);
    assert!(!row.unwrap().disabled);
    assert!(fixture.hub.desktop_profile("Test").unwrap().entries[0].enabled);
    assert_eq!(fs::read(target).unwrap(), b"MZfixture");
    assert_eq!(fs::read(unrelated).unwrap(), b"MZfixture");
}

#[test]
fn single_toggle_rejects_a_modified_target_and_preserves_the_profile() {
    let mut fixture = Fixture::new();
    let target = fixture.plugins.join("target.dll");
    let item = mods::build_mod(&target, &[]).unwrap();
    fs::write(&target, b"local edit").unwrap();

    let error = fixture
        .hub
        .set_managed_mod_enabled(&item, false)
        .unwrap_err();
    assert!(error.to_string().contains("target.dll"));
    assert!(fixture.hub.desktop_profile("Test").unwrap().entries[0].enabled);
    assert_eq!(fs::read(target).unwrap(), b"local edit");
}

#[test]
fn unmanaged_entries_do_not_block_uninstalling_a_profile_mod() {
    let mut fixture = Fixture::new();
    fs::create_dir_all(fixture.plugins.join("Together")).unwrap();
    fs::write(
        fixture.plugins.join("Together").join("settings.json"),
        b"{}",
    )
    .unwrap();
    let item = mods::build_mod(&fixture.plugins.join("target.dll"), &[]).unwrap();

    assert_eq!(fixture.hub.delete_mod(&item).unwrap(), 1);
    let profile = fixture.hub.desktop_profile("Test").unwrap();
    assert!(profile.entries.iter().all(|entry| entry.mod_id != "target"));
    assert!(
        fixture
            .hub
            .plugins_dir()
            .unwrap()
            .join("unrelated.dll")
            .exists()
    );
}

#[test]
fn unmanaged_entries_do_not_block_a_toggle() {
    let mut fixture = Fixture::new();
    let target = fixture.plugins.join("target.dll");
    let item = mods::build_mod(&target, &[]).unwrap();
    let (_, row) = fixture.hub.set_managed_mod_enabled(&item, false).unwrap();
    let disabled = fixture.hub.plugins_dir().unwrap();
    fs::create_dir_all(disabled.join("Together")).unwrap();
    fs::write(disabled.join("Together").join("settings.json"), b"{}").unwrap();

    let (count, row) = fixture
        .hub
        .set_managed_mod_enabled(&row.unwrap(), true)
        .unwrap();
    assert_eq!(count, 1);
    assert!(!row.unwrap().disabled);
    assert_eq!(
        fs::read(fixture.hub.plugins_dir().unwrap().join("target.dll")).unwrap(),
        b"MZfixture"
    );
}

#[test]
fn a_new_unmanaged_file_blocks_reenabling_a_profile_mod() {
    let mut fixture = Fixture::new();
    let target = fixture.plugins.join("target.dll");
    let item = mods::build_mod(&target, &[]).unwrap();
    let (_, row) = fixture.hub.set_managed_mod_enabled(&item, false).unwrap();
    let target = row.as_ref().unwrap().source_path.clone();
    fs::write(&target, b"unmanaged").unwrap();

    assert!(
        fixture
            .hub
            .set_managed_mod_enabled(&row.unwrap(), true)
            .is_err()
    );
    assert!(!fixture.hub.desktop_profile("Test").unwrap().entries[0].enabled);
    assert_eq!(fs::read(target).unwrap(), b"unmanaged");
}

#[test]
fn unchanged_toggles_keep_the_runtime_and_its_data() {
    let mut fixture = Fixture::new();
    let plugins = fixture.plugins.clone();
    let item = mods::build_mod(&plugins.join("target.dll"), &[]).unwrap();
    fs::write(plugins.join("runtime.json"), b"data").unwrap();

    assert_eq!(fixture.hub.set_mod_enabled(&item, true).unwrap(), 0);
    assert_eq!(fixture.hub.set_all_mods_enabled(true).unwrap(), 0);
    assert_eq!(fixture.hub.plugins_dir().unwrap(), plugins);
    assert_eq!(fs::read(plugins.join("runtime.json")).unwrap(), b"data");

    assert_eq!(fixture.hub.set_all_mods_enabled(false).unwrap(), 2);
    let disabled = fixture.hub.plugins_dir().unwrap();
    assert_eq!(fixture.hub.set_all_mods_enabled(false).unwrap(), 0);
    assert_eq!(fixture.hub.plugins_dir().unwrap(), disabled);
}

#[test]
fn toggling_checks_retained_payload_and_keeps_the_selected_runtime_on_failure() {
    let mut fixture = Fixture::new();
    let target = fixture.plugins.join("target.dll");
    let item = mods::build_mod(&target, &[]).unwrap();
    let payload = fixture.hub.store().resolve("unrelated", "1.0.0").unwrap();
    fs::write(payload.join("unrelated.dll"), b"corrupt").unwrap();

    assert!(fixture.hub.set_mod_enabled(&item, false).is_err());
    assert_eq!(fixture.hub.plugins_dir().unwrap(), fixture.plugins);
    assert_eq!(fs::read(&target).unwrap(), b"MZfixture");
    assert_eq!(
        fs::read(fixture.plugins.join("unrelated.dll")).unwrap(),
        b"MZfixture"
    );
    let parent = fixture.plugins.ancestors().nth(4).unwrap();
    assert_eq!(fs::read_dir(parent).unwrap().count(), 1);
}

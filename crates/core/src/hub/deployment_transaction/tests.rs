use super::*;
use crate::profiles::ProfileEntry;

#[test]
fn v2_keeps_configuration_when_updating_switching_and_rolling_back() {
    let root = crate::test_support::temp_dir("v2-runtime-config");
    let game = root.join("game");
    fs::create_dir(&game).unwrap();
    let mut hub = Hub::open_at(root.join("app"));
    hub.settings.game_path = game.to_string_lossy().into_owned();
    let source = root.join("Sample.dll");
    fs::write(&source, b"sample").unwrap();
    hub.store
        .import_file(&source, "sample", "1", "local")
        .unwrap();
    let mut profile = Profile::new("Test");
    profile.entries.push(ProfileEntry {
        mod_id: "sample".into(),
        version: "1".into(),
        ..Default::default()
    });
    crate::hub::profile_catalog::activate_profile_fixture(&hub, &profile);
    let first_plugins = hub.plugins_dir().unwrap();
    let first_config = first_plugins.with_file_name("config").join("sample.cfg");
    fs::write(&first_config, b"first").unwrap();

    hub.set_all_mods_enabled(false).unwrap();
    let second_plugins = hub.plugins_dir().unwrap();
    let second_config = second_plugins.with_file_name("config").join("sample.cfg");
    assert_eq!(first_plugins, second_plugins);
    assert_eq!(fs::read(&second_config).unwrap(), b"first");
    assert!(!second_plugins.join("Sample.dll").exists());
    fs::write(&second_config, b"updated").unwrap();

    assert!(hub.joint_rollback_candidates().unwrap().is_empty());
    hub.set_all_mods_enabled(true).unwrap();
    let item = crate::mods::build_mod(&second_plugins.join("Sample.dll"), &[]).unwrap();
    hub.delete_mod(&item).unwrap();
    assert!(!hub.plugins_dir().unwrap().join("Sample.dll").exists());
    let previous = hub.joint_rollback_candidates().unwrap().remove(0);
    hub.rollback_joint_generation(previous.id(), previous.profile())
        .unwrap();
    let plugins = hub.plugins_dir().unwrap();
    assert!(plugins.join("Sample.dll").exists());
    assert_eq!(
        fs::read(plugins.with_file_name("config").join("sample.cfg")).unwrap(),
        b"updated"
    );

    hub.save_desktop_profile("Other", false, false).unwrap();
    let ops = hub.plan_profile("Other").unwrap();
    hub.apply_confirmed_profile("Other", &ops).unwrap();
    assert!(
        !hub.plugins_dir()
            .unwrap()
            .with_file_name("config")
            .join("sample.cfg")
            .exists()
    );
    let ops = hub.plan_profile("Test").unwrap();
    hub.apply_confirmed_profile("Test", &ops).unwrap();
    assert!(hub.plugins_dir().unwrap().join("Sample.dll").exists());
    assert_eq!(
        fs::read(
            hub.plugins_dir()
                .unwrap()
                .with_file_name("config")
                .join("sample.cfg")
        )
        .unwrap(),
        b"updated"
    );
    fs::remove_dir_all(root).unwrap();
}

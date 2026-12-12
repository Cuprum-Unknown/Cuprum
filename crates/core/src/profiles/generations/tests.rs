//! Real-filesystem tests for deployment verification.

use super::*;
use crate::profiles::ProfileEntry;

fn deployed(prefix: &str) -> (PathBuf, GenerationStore, Generation, PathBuf) {
    let root = crate::test_support::temp_dir(prefix);
    let base = root.join("game");
    fs::create_dir_all(base.join("BepInEx/plugins")).unwrap();
    let input = root.join("Example.dll");
    fs::write(&input, b"plugin").unwrap();
    let store = Store::new(root.join("store"));
    store.import_file(&input, "example", "1", "local").unwrap();
    let mut profile = Profile::new("Example");
    profile.id = Some(new_id("profile"));
    profile.entries.push(ProfileEntry {
        mod_id: "example".into(),
        version: "1".into(),
        ..Default::default()
    });
    let generations = GenerationStore::open(&base).unwrap();
    let generation = generations.build(&profile, &store).unwrap();
    let plugins = generations
        .generation_path(generation.id())
        .unwrap()
        .join(PLUGINS);
    (root, generations, generation, plugins)
}

#[test]
fn reports_entries_the_profile_does_not_deploy() {
    let (root, generations, generation, plugins) = deployed("generation-unmanaged");
    assert!(plugins.join("Example.dll").is_file());
    // Mods write their own folders at runtime, so an extra top-level entry is not ours.
    fs::create_dir(plugins.join("Together")).unwrap();
    fs::write(plugins.join("Together/settings.json"), b"{}").unwrap();
    let unmanaged = verify_plugins(&plugins, &generation.units, &generation.profile).unwrap();
    assert_eq!(unmanaged, vec![plugins.join("Together")]);
    assert_eq!(
        generations.verify(generation.id()).unwrap().id(),
        generation.id()
    );
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn keeps_rejecting_a_changed_deployment_of_our_own_target() {
    let (root, _generations, generation, plugins) = deployed("generation-changed");
    fs::write(plugins.join("Example.dll"), b"changed").unwrap();
    let error = verify_plugins(&plugins, &generation.units, &generation.profile).unwrap_err();
    assert!(
        matches!(
            &error,
            ProfileError::Io { source, .. }
                if source.kind() == io::ErrorKind::InvalidData
                    && source.to_string().contains("deployment has changed")
        ),
        "{error:?}"
    );
    fs::remove_dir_all(root).unwrap();
}

use super::*;
use crate::catalogs::Catalogs;
use crate::mods::{ModStatus, scan};
use crate::test_support::temp_dir;

#[test]
fn toggles_every_dll_of_a_mod() {
    let dir = temp_dir("mods-toggle");
    let plugins = dir.join("Plugins");
    fs::create_dir_all(plugins.join("Pack")).unwrap();
    fs::write(plugins.join("Pack").join("PackCore.dll"), b"x").unwrap();
    fs::write(plugins.join("Pack").join("PackExtra.dll"), b"x").unwrap();

    let before = scan(&plugins, &[], &Catalogs::default(), &[]).unwrap();
    assert_eq!(before.len(), 1);
    assert!(!before[0].disabled);

    set_enabled(&plugins, &before[0], false).unwrap();
    assert!(plugins.join("Pack").join("PackCore.dll.disabled").exists());
    assert!(plugins.join("Pack").join("PackExtra.dll.disabled").exists());
    let disabled = scan(&plugins, &[], &Catalogs::default(), &[]).unwrap();
    assert!(disabled[0].disabled);
    assert_eq!(disabled[0].status, ModStatus::Disabled);

    set_enabled(&plugins, &disabled[0], true).unwrap();
    assert!(plugins.join("Pack").join("PackCore.dll").exists());
    assert!(!plugins.join("Pack").join("PackCore.dll.disabled").exists());
    let enabled = scan(&plugins, &[], &Catalogs::default(), &[]).unwrap();
    assert!(!enabled[0].disabled);
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn enabling_a_partly_disabled_mod_enables_the_remaining_dlls() {
    let dir = temp_dir("mods-toggle-mixed");
    let plugins = dir.join("Plugins");
    fs::create_dir_all(plugins.join("Pack")).unwrap();
    fs::write(plugins.join("Pack").join("One.dll"), b"x").unwrap();
    fs::write(plugins.join("Pack").join("Two.dll.disabled"), b"x").unwrap();

    let mods = scan(&plugins, &[], &Catalogs::default(), &[]).unwrap();
    assert!(!mods[0].disabled);

    set_enabled(&plugins, &mods[0], true).unwrap();
    assert!(plugins.join("Pack").join("Two.dll").exists());
    let enabled = scan(&plugins, &[], &Catalogs::default(), &[]).unwrap();
    assert!(!enabled[0].disabled);
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn refuses_to_overwrite_a_disabled_target() {
    let dir = temp_dir("mods-toggle-conflict");
    let plugins = dir.join("Plugins");
    fs::create_dir_all(plugins.join("Pack")).unwrap();
    fs::write(plugins.join("Pack").join("One.dll"), b"x").unwrap();
    fs::write(plugins.join("Pack").join("One.dll.disabled"), b"x").unwrap();

    let mods = scan(&plugins, &[], &Catalogs::default(), &[]).unwrap();
    let error = set_enabled(&plugins, &mods[0], false).unwrap_err();
    assert_eq!(
        error.to_string(),
        "Cannot rename 'One.dll' because 'One.dll.disabled' already exists."
    );
    assert!(plugins.join("Pack").join("One.dll").exists());
    assert!(plugins.join("Pack").join("One.dll.disabled").exists());
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn delete_scope_counts_files_before_removing_a_mod() {
    let dir = temp_dir("mods-delete");
    let plugins = dir.join("Plugins");
    fs::create_dir_all(plugins.join("Pack").join("Lib")).unwrap();
    fs::write(plugins.join("Pack").join("Core.dll"), b"x").unwrap();
    fs::write(plugins.join("Pack").join("Lib").join("Extra.dll"), b"x").unwrap();
    fs::write(plugins.join("Keep.dll"), b"x").unwrap();

    let mods = scan(&plugins, &[], &Catalogs::default(), &[]).unwrap();
    let pack = mods
        .iter()
        .find(|item| item.source_path == plugins.join("Pack"))
        .unwrap();
    let scope = delete_scope(&plugins, pack).unwrap();
    assert_eq!(scope.roots, vec![plugins.join("Pack")]);
    assert_eq!(scope.files, 2);

    assert_eq!(delete_mod(&plugins, pack).unwrap(), 2);
    assert!(!plugins.join("Pack").exists());
    assert!(plugins.join("Keep.dll").exists());
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn delete_all_removes_every_mod_entry_only() {
    let dir = temp_dir("mods-delete-all");
    let plugins = dir.join("Plugins");
    fs::create_dir_all(plugins.join("Pack")).unwrap();
    fs::write(plugins.join("Pack").join("Core.dll"), b"x").unwrap();
    fs::write(plugins.join("Loose.dll"), b"x").unwrap();
    fs::write(plugins.join("Off.dll.disabled"), b"x").unwrap();
    fs::write(plugins.join("notes.txt"), b"x").unwrap();

    let scope = delete_all_scope(&plugins).unwrap();
    assert_eq!(scope.roots.len(), 4);
    assert_eq!(scope.files, 4);

    assert_eq!(delete_all(&plugins).unwrap(), 4);
    assert!(plugins.is_dir());
    assert!(!plugins.join("notes.txt").exists());
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn refuses_to_delete_outside_the_plugins_folder() {
    let dir = temp_dir("mods-delete-outside");
    let plugins = dir.join("Plugins");
    fs::create_dir_all(plugins.join("Pack")).unwrap();
    fs::write(dir.join("Outside.dll"), b"x").unwrap();

    let outside = dir.join("Outside.dll");
    let error = delete_roots(&plugins, vec![outside.clone()]).unwrap_err();
    assert_eq!(
        error.to_string(),
        format!("{} is outside the Plugins folder.", outside.display())
    );
    assert!(delete_roots(&plugins, vec![plugins.join("Pack").join("Core.dll")]).is_err());
    assert!(delete_roots(&plugins, vec![plugins.clone()]).is_err());
    assert!(outside.exists());
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn skips_managed_entries_when_changing_every_mod() {
    let dir = temp_dir("mods-skip-managed");
    let plugins = dir.join("Plugins");
    fs::create_dir_all(plugins.join("Pack")).unwrap();
    fs::write(plugins.join("Pack").join("Pack.dll"), b"x").unwrap();
    fs::write(plugins.join("Linked.dll"), b"x").unwrap();
    fs::write(plugins.join("Loose.dll"), b"x").unwrap();

    let managed = vec![plugins.join("Pack"), plugins.join("Linked.dll")];
    assert_eq!(
        set_all_enabled_except(&plugins, false, &managed).unwrap(),
        1
    );
    assert!(plugins.join("Loose.dll.disabled").exists());
    assert!(plugins.join("Pack").join("Pack.dll").exists());
    assert!(plugins.join("Linked.dll").exists());

    let scope = delete_all_scope_except(&plugins, &managed).unwrap();
    assert_eq!(scope.roots, vec![plugins.join("Loose.dll.disabled")]);
    assert_eq!(delete_all_except(&plugins, &managed).unwrap(), 1);
    assert!(plugins.join("Pack").join("Pack.dll").exists());
    assert!(plugins.join("Linked.dll").exists());
    let _ = fs::remove_dir_all(dir);
}

#[cfg(unix)]
#[test]
fn refuses_to_toggle_a_symlinked_dll() {
    use std::os::unix::fs::symlink;

    let dir = temp_dir("mods-toggle-symlink");
    let plugins = dir.join("Plugins");
    fs::create_dir_all(&plugins).unwrap();
    let outside = dir.join("Real.dll");
    fs::write(&outside, b"x").unwrap();
    symlink(&outside, plugins.join("Linked.dll")).unwrap();

    let mods = scan(&plugins, &[], &Catalogs::default(), &[]).unwrap();
    assert_eq!(mods.len(), 1);
    let error = set_enabled(&plugins, &mods[0], false).unwrap_err();
    assert!(matches!(error, ModsError::NotAFile(_)));
    assert!(outside.exists());
    assert!(!plugins.join("Linked.dll.disabled").exists());
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn toggles_every_dll_in_the_plugins_folder() {
    let dir = temp_dir("mods-toggle-all");
    let plugins = dir.join("Plugins");
    fs::create_dir_all(plugins.join("Nested")).unwrap();
    fs::write(plugins.join("One.dll"), b"x").unwrap();
    fs::write(plugins.join("Two.dll.disabled"), b"x").unwrap();
    fs::write(plugins.join("Nested").join("Three.dll"), b"x").unwrap();

    assert_eq!(set_all_enabled(&plugins, false).unwrap(), 2);
    assert!(plugins.join("One.dll.disabled").exists());
    assert!(plugins.join("Nested").join("Three.dll.disabled").exists());
    assert!(plugins.join("Two.dll.disabled").exists());

    assert_eq!(set_all_enabled(&plugins, true).unwrap(), 3);
    assert!(plugins.join("One.dll").exists());
    assert!(plugins.join("Nested").join("Three.dll").exists());
    assert!(plugins.join("Two.dll").exists());
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn a_batch_toggle_stops_before_renaming_anything() {
    let dir = temp_dir("mods-toggle-all-conflict");
    let plugins = dir.join("Plugins");
    fs::create_dir_all(&plugins).unwrap();
    fs::write(plugins.join("A.dll"), b"x").unwrap();
    fs::write(plugins.join("A.dll.disabled"), b"x").unwrap();
    fs::write(plugins.join("B.dll"), b"x").unwrap();

    let error = set_all_enabled(&plugins, false).unwrap_err();
    assert!(matches!(error, ModsError::ToggleTargetExists { .. }));
    assert!(plugins.join("B.dll").exists());
    assert!(!plugins.join("B.dll.disabled").exists());
    let _ = fs::remove_dir_all(dir);
}

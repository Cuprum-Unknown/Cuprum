use std::fs;
use std::path::PathBuf;

use crate::test_support::temp_dir;

use super::*;
use crate::install::archive::StagedArchive;

fn staged(root: &Path, names: &[&str]) -> StagedArchive {
    let files = names
        .iter()
        .map(|name| {
            let path = root.join(name);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(&path, b"x").unwrap();
            StagedFile {
                relative: PathBuf::from(name),
                path,
                size: 1,
            }
        })
        .collect();
    StagedArchive {
        staging_root: root.to_path_buf(),
        files,
    }
}

fn target<'a>(root: &'a Path, plugins: &'a Path, owned: &'a Path) -> PlanTarget<'a> {
    PlanTarget {
        root,
        plugins,
        owned_root: owned,
        owned_files: &[],
    }
}

#[test]
fn install_names_replace_unsafe_characters() {
    assert_eq!(normalize_install_name("Better QoL 2"), "Better-QoL-2");
    assert_eq!(normalize_install_name("  Mod_2.1  "), "Mod_2.1");
    assert_eq!(normalize_install_name(".hidden-mod."), "hidden-mod");
    assert_eq!(
        normalize_install_name("Mod: Remastered!"),
        "Mod--Remastered"
    );
}

#[test]
fn install_names_fall_back_when_nothing_is_usable() {
    assert_eq!(normalize_install_name("中文模组"), "mod");
    assert_eq!(normalize_install_name("..."), "mod");
    assert_eq!(normalize_install_name(""), "mod");
    assert_eq!(normalize_install_name("../evil"), "evil");
}

#[test]
fn install_names_escape_reserved_devices() {
    assert_eq!(normalize_install_name("CON"), "CON-");
    assert_eq!(normalize_install_name("con.dll"), "con.dll-");
    assert_eq!(normalize_install_name("LPT9"), "LPT9-");
    assert_eq!(normalize_install_name("Console"), "Console");
}

#[test]
fn upgrade_rejects_paths_outside_plugins() {
    let dir = temp_dir("first-install-outside");
    let staging = staged(
        &dir.join("staging"),
        &["plugins/Mod.dll", "plugins/../../evil.dll"],
    );
    let plugins = dir.join("BepInEx/plugins");
    fs::create_dir_all(&plugins).unwrap();
    let error = plan_upgrade(&staging, target(&plugins, &plugins, &plugins)).unwrap_err();
    assert!(matches!(error, PlanError::Outside(path) if path == plugins.join("../../evil.dll")));
}

#[test]
fn bepinex_layout_strips_wrapper_and_keeps_plugins() {
    let dir = temp_dir("plan-bepinex");
    let staging = staged(&dir, &["Pack/BepInEx/plugins/Mod/Mod.dll"]);
    let game = dir.join("game");
    let plugins = game.join("BepInEx/plugins");
    fs::create_dir_all(&plugins).unwrap();
    let plan = plan_upgrade(&staging, target(&plugins, &plugins, &plugins)).unwrap();
    assert_eq!(plan.layout, Layout::BepInEx);
    assert_eq!(plan.files[0].target, plugins.join("Mod/Mod.dll"));
    assert!(plan.can_apply());
}

#[test]
fn a_new_file_is_allowed_but_another_mods_file_is_not_overwritten() {
    let dir = temp_dir("plan-ownership");
    let staging = staged(&dir, &["Mod.dll", "Extra.dll"]);
    let plugins = dir.join("plugins");
    let root = plugins.join("Mod");
    fs::create_dir_all(&root).unwrap();
    fs::write(root.join("Mod.dll"), b"old").unwrap();
    let plan = plan_upgrade(&staging, target(&root, &plugins, &root)).unwrap();
    assert_eq!(plan.files[0].target, root.join("Mod.dll"));
    assert_eq!(plan.files[0].action, FileAction::Replace);
    assert_eq!(plan.files[1].target, root.join("Extra.dll"));
    assert_eq!(plan.files[1].action, FileAction::Create);
    assert!(plan.can_apply());
}

#[test]
fn overwriting_an_unowned_file_is_a_conflict() {
    let dir = temp_dir("plan-conflict");
    let staging = staged(&dir, &["Other.dll"]);
    let plugins = dir.join("plugins");
    let root = plugins.join("Mod");
    fs::create_dir_all(&root).unwrap();
    fs::write(plugins.join("Other.dll"), b"other").unwrap();
    let plan = plan_upgrade(&staging, target(&plugins, &plugins, &root)).unwrap();
    assert_eq!(plan.conflicts, vec![plugins.join("Other.dll")]);
    assert!(!plan.can_apply());
}

#[test]
fn text_files_are_skipped() {
    let dir = temp_dir("plan-text");
    let staging = staged(&dir, &["README.txt", "Mod.dll"]);
    let root = dir.join("plugins/Mod");
    fs::create_dir_all(&root).unwrap();
    let plan = plan_upgrade(&staging, target(&root, &root, &root)).unwrap();
    assert_eq!(plan.files.len(), 1);
    assert_eq!(plan.files[0].target, root.join("Mod.dll"));
}

#[test]
fn bare_dll_replaces_the_matching_owned_file() {
    let dir = temp_dir("plan-dll");
    let staging = staged(&dir, &["Mod.dll"]);
    let plugins = dir.join("plugins");
    let root = plugins.join("Mod");
    fs::create_dir_all(&root).unwrap();
    fs::write(root.join("Mod.dll"), b"old").unwrap();
    let owned = vec![root.join("Mod.dll")];
    let plan = plan_payload(
        &staging,
        PlanTarget {
            root: &root,
            plugins: &plugins,
            owned_root: &root,
            owned_files: &owned,
        },
    )
    .unwrap();
    assert_eq!(plan.layout, Layout::Dll);
    assert_eq!(plan.files[0].target, root.join("Mod.dll"));
    assert_eq!(plan.files[0].action, FileAction::Replace);
    assert!(plan.can_apply());
}

#[test]
fn bare_dll_replaces_the_only_owned_file_when_the_name_differs() {
    let dir = temp_dir("plan-dll-renamed");
    let staging = staged(&dir, &["QoL.Unknown.dll"]);
    let plugins = dir.join("plugins");
    let root = plugins.join("Mod");
    fs::create_dir_all(&root).unwrap();
    fs::write(root.join("QoL Unknown.dll"), b"old").unwrap();
    let owned = vec![root.join("QoL Unknown.dll")];
    let plan = plan_payload(
        &staging,
        PlanTarget {
            root: &root,
            plugins: &plugins,
            owned_root: &root,
            owned_files: &owned,
        },
    )
    .unwrap();
    assert_eq!(plan.files[0].target, root.join("QoL Unknown.dll"));
    assert_eq!(plan.files[0].action, FileAction::Replace);
    assert_eq!(plan.warnings.len(), 1);
    assert!(plan.warnings[0].contains("single DLL"));
    assert!(plan.can_apply());
}

#[test]
fn bare_dll_with_a_new_name_still_fails_when_several_dlls_are_owned() {
    let dir = temp_dir("plan-dll-mismatch");
    let staging = staged(&dir, &["Other.dll"]);
    let plugins = dir.join("plugins");
    let root = plugins.join("Mod");
    fs::create_dir_all(&root).unwrap();
    fs::write(root.join("Mod.dll"), b"old").unwrap();
    fs::write(root.join("Extra.dll"), b"old").unwrap();
    let owned = vec![root.join("Mod.dll"), root.join("Extra.dll")];
    let error = plan_payload(
        &staging,
        PlanTarget {
            root: &root,
            plugins: &plugins,
            owned_root: &root,
            owned_files: &owned,
        },
    )
    .unwrap_err();
    assert!(matches!(error, PlanError::NoMatchingDll(_)));
}

#[test]
fn bare_dll_prefers_a_matching_name_among_several_owned_files() {
    let dir = temp_dir("plan-dll-pick");
    let staging = staged(&dir, &["Extra.dll"]);
    let plugins = dir.join("plugins");
    let root = plugins.join("Mod");
    fs::create_dir_all(&root).unwrap();
    fs::write(root.join("Mod.dll"), b"old").unwrap();
    fs::write(root.join("Extra.dll"), b"old").unwrap();
    let owned = vec![root.join("Mod.dll"), root.join("Extra.dll")];
    let plan = plan_payload(
        &staging,
        PlanTarget {
            root: &root,
            plugins: &plugins,
            owned_root: &root,
            owned_files: &owned,
        },
    )
    .unwrap();
    assert_eq!(plan.files[0].target, root.join("Extra.dll"));
    assert!(plan.warnings.is_empty());
}

#[test]
fn a_single_dll_archive_targets_the_owned_path() {
    let dir = temp_dir("plan-dll-archive");
    let staging = staged(&dir, &["Pack/BepInEx/plugins/Mod/Mod.dll"]);
    let game = dir.join("game");
    let plugins = game.join("BepInEx/plugins");
    let root = plugins.join("Mod");
    fs::create_dir_all(&root).unwrap();
    fs::write(root.join("Mod.dll"), b"old").unwrap();
    let owned = vec![root.join("Mod.dll")];
    let plan = plan_payload(
        &staging,
        PlanTarget {
            root: &root,
            plugins: &plugins,
            owned_root: &root,
            owned_files: &owned,
        },
    )
    .unwrap();
    assert_eq!(plan.files[0].target, root.join("Mod.dll"));
    assert_eq!(plan.files[0].action, FileAction::Replace);
}

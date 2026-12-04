use super::*;
use crate::links::LinkIndex;
use crate::mods::ModStatus;
use crate::store::Store;
use crate::test_support::temp_dir;
use std::fs;

fn installed(name: &str, source: PathBuf, version: Option<&str>, disabled: bool) -> InstalledMod {
    InstalledMod {
        thunderstore_package: None,
        name: name.to_owned(),
        installed_version: version.map(str::to_owned),
        assembly_version: None,
        bepinex_version: None,
        expected_version: None,
        author: None,
        description: None,
        guid: None,
        nexus_url: None,
        metadata_id: None,
        source_path: source,
        dll_paths: Vec::new(),
        modified_at: None,
        expected_modified_at: None,
        disabled,
        status: ModStatus::UpToDate,
        declared_dependencies: Vec::new(),
        missing_dependencies: Vec::new(),
        incompatible_with: Vec::new(),
    }
}

fn game(directory: &Path) -> (PathBuf, PathBuf) {
    let game_root = directory.join("game");
    let plugins = game_root.join("Plugins");
    fs::create_dir_all(&plugins).unwrap();
    (game_root, plugins)
}

#[test]
fn classifies_directories_and_single_files_by_deployment_shape() {
    let directory = temp_dir("adopt-shapes");
    let (_, plugins) = game(&directory);
    let bare = plugins.join("Bare.dll");
    let single = plugins.join("One DLL");
    let folder = plugins.join("Multi File");
    fs::create_dir_all(&single).unwrap();
    fs::create_dir_all(&folder).unwrap();
    fs::write(&bare, b"MZ").unwrap();
    fs::write(single.join("Single.dll"), b"MZ").unwrap();
    fs::write(folder.join("Plugin.dll"), b"MZ").unwrap();
    fs::write(folder.join("data.txt"), b"asset").unwrap();
    let mods = [
        installed("Bare", bare.clone(), Some("1.0"), false),
        installed("Single", single, Some("2.0"), false),
        installed("Multi", folder, Some("3.0"), false),
    ];
    let store = Store::new(directory.join("Store"));
    let links = LinkIndex::load(&directory);
    let candidates = classify_mods(&mods, &plugins, &store, &links)
        .map(|(_, candidate)| candidate.unwrap())
        .collect::<Vec<_>>();
    assert_eq!(candidates[0].target, bare);
    assert_eq!(candidates[1].target, plugins.join("Single.dll"));
    assert_eq!(candidates[1].file.as_deref(), Some("Single.dll"));
    assert_eq!(candidates[2].target, plugins.join("multi-file"));
    assert!(candidates[2].file.is_none());
    let _ = fs::remove_dir_all(directory);
}

#[test]
fn skips_a_second_mod_that_targets_the_same_file() {
    let directory = temp_dir("adopt-target-conflict");
    let (_game_root, plugins) = game(&directory);
    let first = plugins.join("First");
    let second = plugins.join("Second");
    fs::create_dir_all(&first).unwrap();
    fs::create_dir_all(&second).unwrap();
    fs::write(first.join("Shared.dll"), b"MZ first").unwrap();
    fs::write(second.join("Shared.dll"), b"MZ second").unwrap();
    let mods = [
        installed("First", first, Some("1.0"), false),
        installed("Second", second, Some("1.0"), false),
    ];
    let store = Store::new(directory.join("Store"));
    let links = LinkIndex::load(&directory);
    let candidates = classify_mods(&mods, &plugins, &store, &links)
        .map(|(_, candidate)| candidate)
        .collect::<Vec<_>>();
    assert_eq!(candidates.len(), 2);
    assert_eq!(
        candidates[0].as_ref().unwrap().target,
        plugins.join("Shared.dll")
    );
    assert_eq!(candidates[1], Err(AdoptSkip::DuplicateTarget));
    let _ = fs::remove_dir_all(directory);
}

#[test]
fn a_skipped_mod_does_not_reserve_its_target() {
    let directory = temp_dir("adopt-target-skipped");
    let (_game_root, plugins) = game(&directory);
    let first = plugins.join("First");
    let second = plugins.join("Second");
    fs::create_dir_all(&first).unwrap();
    fs::create_dir_all(&second).unwrap();
    fs::write(first.join("Shared.dll"), b"MZ first").unwrap();
    fs::write(second.join("Shared.dll"), b"MZ second").unwrap();
    let mods = [
        installed("First", first, None, false),
        installed("Second", second, Some("1.0"), false),
    ];
    let store = Store::new(directory.join("Store"));
    let links = LinkIndex::load(&directory);
    let candidates = classify_mods(&mods, &plugins, &store, &links)
        .map(|(_, candidate)| candidate)
        .collect::<Vec<_>>();
    assert_eq!(candidates.len(), 2);
    assert_eq!(candidates[0], Err(AdoptSkip::MissingVersion));
    assert_eq!(candidates[1].as_ref().unwrap().mod_id, "second");
    let _ = fs::remove_dir_all(directory);
}

#[test]
fn skips_disabled_and_unversioned_mods() {
    let directory = temp_dir("adopt-skip");
    let (_game_root, plugins) = game(&directory);
    let off = plugins.join("Off.dll");
    fs::write(&off, b"MZ").unwrap();
    let unknown = plugins.join("Unknown.dll");
    fs::write(&unknown, b"MZ").unwrap();
    let mods = [
        installed("Off", off, Some("1.0"), true),
        installed("Unknown", unknown, None, false),
    ];
    let store = Store::new(directory.join("Store"));
    let links = LinkIndex::load(&directory);
    let candidates = classify_mods(&mods, &plugins, &store, &links)
        .map(|(_, candidate)| candidate)
        .collect::<Vec<_>>();
    assert_eq!(
        candidates,
        [Err(AdoptSkip::Disabled), Err(AdoptSkip::MissingVersion)]
    );
    let _ = fs::remove_dir_all(directory);
}

#[test]
fn skips_the_bundled_bridge_directory() {
    let directory = temp_dir("adopt-bridge");
    let (_game_root, plugins) = game(&directory);
    let source = plugins.join(crate::bridge::install::BRIDGE_DIR);
    fs::create_dir_all(&source).unwrap();
    fs::write(source.join("CuprumBridge.Plugin.dll"), b"MZ").unwrap();
    fs::write(source.join("CuprumBridge.Core.dll"), b"MZ").unwrap();
    let mods = [installed("CuprumBridge", source, Some("0.1.0"), false)];
    let store = Store::new(directory.join("Store"));
    let links = LinkIndex::load(&directory);
    let candidates = classify_mods(&mods, &plugins, &store, &links)
        .map(|(_, candidate)| candidate)
        .collect::<Vec<_>>();
    assert_eq!(candidates, [Err(AdoptSkip::BuiltIn)]);
    let _ = fs::remove_dir_all(directory);
}

#[test]
fn skips_mods_that_already_have_a_link() {
    let directory = temp_dir("adopt-managed");
    let (game_root, plugins) = game(&directory);
    let staging = directory.join("staging");
    fs::create_dir_all(&staging).unwrap();
    fs::write(staging.join("Mine.dll"), b"MZ").unwrap();
    let store = Store::new(directory.join("Store"));
    let stored = store.import_dir(&staging, "mine", "1.0", "test").unwrap();
    let mut links = LinkIndex::load(&directory);
    let source = plugins.join("Mine");
    links
        .deploy(&game_root, &source, &stored.path, "mine", "1.0")
        .unwrap();
    let mods = [installed("Mine", source, Some("1.0"), false)];
    let candidates = classify_mods(&mods, &plugins, &store, &links)
        .map(|(_, candidate)| candidate)
        .collect::<Vec<_>>();
    assert_eq!(candidates, [Err(AdoptSkip::AlreadyManaged)]);
    let _ = fs::remove_dir_all(directory);
}

#[test]
fn skips_a_linked_mod_whose_store_id_keeps_mixed_case() {
    let directory = temp_dir("adopt-managed-case");
    let (game_root, plugins) = game(&directory);
    let staging = directory.join("staging");
    fs::create_dir_all(&staging).unwrap();
    fs::write(staging.join("Bark.dll"), b"MZ bark").unwrap();
    let store = Store::new(directory.join("Store"));
    let stored = store.import_dir(&staging, "Bark", "2.4.3", "test").unwrap();
    let mut links = LinkIndex::load(&directory);
    let source = plugins.join("Bark");
    links
        .deploy(&game_root, &source, &stored.path, "Bark", "2.4.3")
        .unwrap();
    let mods = [installed("Bark", source, Some("2.4.3"), false)];
    let candidates = classify_mods(&mods, &plugins, &store, &links)
        .map(|(_, candidate)| candidate)
        .collect::<Vec<_>>();
    assert_eq!(candidates, [Err(AdoptSkip::AlreadyManaged)]);
    let _ = fs::remove_dir_all(directory);
}

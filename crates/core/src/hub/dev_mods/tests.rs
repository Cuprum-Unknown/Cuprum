#![allow(clippy::unwrap_used)]

use std::io::Write;

use super::*;
use crate::hub::profile_catalog::activate_profile_fixture;
use crate::profiles::{Profile, ProfileEntry};
use crate::store;
use crate::test_support::temp_dir;

fn create_zip(path: &Path, entries: &[(&str, &[u8])]) {
    let file = fs::File::create(path).unwrap();
    let mut writer = zip::ZipWriter::new(file);
    let options = zip::write::SimpleFileOptions::default();
    for (name, bytes) in entries {
        writer.start_file(*name, options).unwrap();
        writer.write_all(bytes).unwrap();
    }
    writer.finish().unwrap();
}

fn fixture(label: &str) -> (PathBuf, Hub) {
    let root = temp_dir(label);
    let game = root.join("game");
    fs::create_dir_all(game.join("BepInEx/core")).unwrap();
    fs::write(game.join("BepInEx/core/BepInEx.dll"), b"mono").unwrap();
    fs::write(game.join("winhttp.dll"), b"doorstop").unwrap();
    let mut hub = Hub::open_at(root.join("app"));
    hub.settings.game_path = game.to_string_lossy().into_owned();
    (root, hub)
}

fn plugin_dll_with_missing_dep() -> Vec<u8> {
    use dotnetdll::prelude::*;
    let mut assembly = Resolution::new(Module::new("BrokenDev.dll"));
    assembly.assembly = Some(Assembly::new("BrokenDev"));
    let bepinex = assembly.push_assembly_reference(ExternalAssemblyReference::new("BepInEx"));
    let plugin_attr: MethodType = BaseType::class(
        assembly.push_type_reference(type_ref! { BepInEx.BepInPlugin in #bepinex }),
    )
    .into();
    let plugin_ctor = assembly
        .push_method_reference(method_ref! { void #plugin_attr::.ctor(string, string, string) });
    let dep_attr: MethodType = BaseType::class(
        assembly.push_type_reference(type_ref! { BepInEx.BepInDependency in #bepinex }),
    )
    .into();
    let dep_ctor = assembly.push_method_reference(method_ref! { void #dep_attr::.ctor(string) });
    let plugin = assembly.push_type_definition(TypeDefinition::new(None, "BrokenDevPlugin"));
    assembly[plugin].attributes.push(Attribute::new(
        plugin_ctor.into(),
        CustomAttributeData {
            constructor_args: ["com.dev.broken", "BrokenDev", "0.1.0"]
                .into_iter()
                .map(|value| FixedArg::String(Some(value.into())))
                .collect(),
            named_args: Vec::new(),
        },
    ));
    assembly[plugin].attributes.push(Attribute::new(
        dep_ctor.into(),
        CustomAttributeData {
            constructor_args: vec![FixedArg::String(Some("com.nonexistent.missing.dep".into()))],
            named_args: Vec::new(),
        },
    ));
    assembly.write(WriteOptions::default()).unwrap()
}

#[test]
fn import_overwrites_same_name_dll_and_dir_without_touching_store() {
    let (root, mut hub) = fixture("dev-mods-overwrite");
    let managed_src = root.join("Shared.dll");
    fs::write(&managed_src, b"managed-v1").unwrap();
    hub.store
        .import_file(&managed_src, "shared", "1.0.0", "local")
        .unwrap();
    let stored_file = hub
        .store
        .resolve("shared", "1.0.0")
        .unwrap()
        .join("Shared.dll");
    let original_hash = store::hash_file(&stored_file).unwrap();

    let mut profile = Profile::new("Dev");
    profile.entries.push(ProfileEntry {
        mod_id: "shared".into(),
        version: "1.0.0".into(),
        source: Some("local".into()),
        ..Default::default()
    });
    activate_profile_fixture(&hub, &profile);

    // Import first dev DLL shadowing managed Shared.dll
    let dev_v1 = root.join("incoming-v1/Shared.dll");
    fs::create_dir_all(dev_v1.parent().unwrap()).unwrap();
    fs::write(&dev_v1, b"MZdev-build-1").unwrap();
    let item1 = hub.import_dev_mod(&dev_v1).unwrap();
    assert_eq!(item1.name, "Shared.dll");
    assert!(item1.enabled);
    assert!(!item1.directory);
    assert!(item1.synced);
    assert!(item1.shadows_managed);

    let plugins = hub.plugins_dir().unwrap();
    let deployed = plugins.join("Shared.dll");
    assert_eq!(fs::read(&deployed).unwrap(), b"MZdev-build-1");
    assert!(!links::same_file(&deployed, &stored_file).unwrap());
    assert!(
        !fs::symlink_metadata(&deployed)
            .unwrap()
            .permissions()
            .readonly()
    );
    assert_eq!(store::hash_file(&stored_file).unwrap(), original_hash);

    // Overwrite with v2 dev DLL
    let dev_v2 = root.join("incoming-v2/Shared.dll");
    fs::create_dir_all(dev_v2.parent().unwrap()).unwrap();
    fs::write(&dev_v2, b"MZdev-build-2").unwrap();
    let item2 = hub.import_dev_mod(&dev_v2).unwrap();
    assert_eq!(item2.name, "Shared.dll");
    let plugins = hub.plugins_dir().unwrap();
    assert_eq!(
        fs::read(plugins.join("Shared.dll")).unwrap(),
        b"MZdev-build-2"
    );
    assert_eq!(store::hash_file(&stored_file).unwrap(), original_hash);

    // Import archive (directory dev mod) and overwrite it
    let zip1 = root.join("PackMod.zip");
    create_zip(
        &zip1,
        &[
            ("PackMod/PackMod.dll", b"MZpack-v1".as_slice()),
            ("PackMod/assets/data.json", b"{\"v\":1}".as_slice()),
        ],
    );
    let dir_item = hub.import_dev_mod(&zip1).unwrap();
    assert_eq!(dir_item.name, "PackMod");
    assert!(dir_item.directory);
    let plugins = hub.plugins_dir().unwrap();
    assert_eq!(
        fs::read(plugins.join("PackMod/PackMod.dll")).unwrap(),
        b"MZpack-v1"
    );

    let zip2 = root.join("PackMod.zip");
    create_zip(
        &zip2,
        &[
            ("PackMod/PackMod.dll", b"MZpack-v2".as_slice()),
            ("PackMod/assets/data.json", b"{\"v\":2}".as_slice()),
        ],
    );
    hub.import_dev_mod(&zip2).unwrap();
    let plugins = hub.plugins_dir().unwrap();
    assert_eq!(
        fs::read(plugins.join("PackMod/PackMod.dll")).unwrap(),
        b"MZpack-v2"
    );

    links::remove_dir_all(&root).unwrap();
}

#[test]
fn dev_overlay_on_managed_mod_allows_toggle_rebuild_and_delete_without_drift() {
    let (root, mut hub) = fixture("dev-mods-drift");
    let a_src = root.join("Alpha.dll");
    let b_src = root.join("Beta.dll");
    fs::write(&a_src, b"alpha-managed").unwrap();
    fs::write(&b_src, b"beta-managed").unwrap();
    hub.store
        .import_file(&a_src, "alpha", "1.0.0", "local")
        .unwrap();
    hub.store
        .import_file(&b_src, "beta", "1.0.0", "local")
        .unwrap();
    let alpha_store = hub
        .store
        .resolve("alpha", "1.0.0")
        .unwrap()
        .join("Alpha.dll");
    let alpha_hash = store::hash_file(&alpha_store).unwrap();

    let mut profile = Profile::new("Main");
    profile.entries.push(ProfileEntry {
        mod_id: "alpha".into(),
        version: "1.0.0".into(),
        source: Some("local".into()),
        ..Default::default()
    });
    profile.entries.push(ProfileEntry {
        mod_id: "beta".into(),
        version: "1.0.0".into(),
        source: Some("local".into()),
        ..Default::default()
    });
    activate_profile_fixture(&hub, &profile);

    // Overlay Alpha.dll with a dev build
    let dev_alpha = root.join("dev/Alpha.dll");
    fs::create_dir_all(dev_alpha.parent().unwrap()).unwrap();
    fs::write(&dev_alpha, b"MZalpha-dev-override").unwrap();
    hub.import_dev_mod(&dev_alpha).unwrap();

    // Toggle non-shadowed managed mod Beta.dll -> must succeed without drift error
    let targets = hub.local_targets();
    let beta = targets
        .values()
        .find(|t| t.name() == "beta")
        .cloned()
        .unwrap();
    assert_eq!(hub.set_selected_mods_enabled(&[beta], false).unwrap(), 1);

    // Toggle shadowed managed mod Alpha.dll -> must succeed without drift error
    let targets = hub.local_targets();
    let alpha = targets
        .values()
        .find(|t| t.name() == "alpha")
        .cloned()
        .unwrap();
    assert_eq!(hub.set_selected_mods_enabled(&[alpha], false).unwrap(), 1);

    // Re-enable Alpha.dll -> must succeed without drift error
    let targets = hub.local_targets();
    let alpha = targets
        .values()
        .find(|t| t.name() == "alpha")
        .cloned()
        .unwrap();
    assert_eq!(hub.set_selected_mods_enabled(&[alpha], true).unwrap(), 1);

    // Delete shadowed managed mod Alpha.dll -> must succeed with zero drift
    let targets = hub.local_targets();
    let alpha = targets
        .values()
        .find(|t| t.name() == "alpha")
        .cloned()
        .unwrap();
    assert_eq!(hub.delete_selected_mods(&[alpha], None).unwrap(), 1);

    // Store file untouched, dev mod still present in runtime
    assert_eq!(store::hash_file(&alpha_store).unwrap(), alpha_hash);
    assert_eq!(
        fs::read(hub.plugins_dir().unwrap().join("Alpha.dll")).unwrap(),
        b"MZalpha-dev-override"
    );

    // Disable and remove dev mod
    hub.toggle_dev_mod("Alpha.dll", false).unwrap();
    assert!(!hub.plugins_dir().unwrap().join("Alpha.dll").exists());
    hub.remove_dev_mod("Alpha.dll").unwrap();
    assert!(hub.list_dev_mods().unwrap().is_empty());

    links::remove_dir_all(&root).unwrap();
}

#[test]
fn dev_mods_bypass_resolvo_and_dependency_checks_and_cupkg_ignores_them() {
    let (root, mut hub) = fixture("dev-mods-deps");
    let managed = root.join("Good.dll");
    fs::write(&managed, b"good").unwrap();
    hub.store
        .import_file(&managed, "good", "1.0.0", "local")
        .unwrap();
    let mut profile = Profile::new("DevDeps");
    profile.entries.push(ProfileEntry {
        mod_id: "good".into(),
        version: "1.0.0".into(),
        source: Some("local".into()),
        ..Default::default()
    });
    activate_profile_fixture(&hub, &profile);

    // Hand-drop a real PE DLL with a missing BepInDependency directly into DevMods/<profileId>/
    let dev_dir = hub.dev_mods_dir().unwrap();
    fs::write(dev_dir.join("BrokenDev.dll"), plugin_dll_with_missing_dep()).unwrap();

    let listed = hub.list_dev_mods().unwrap();
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].name, "BrokenDev.dll");
    assert!(!listed[0].synced);

    // Syncing must succeed and deploy BrokenDev.dll to runtime
    hub.sync_dev_mods().unwrap();
    let listed = hub.list_dev_mods().unwrap();
    assert!(listed[0].synced);
    assert!(hub.plugins_dir().unwrap().join("BrokenDev.dll").is_file());

    // Resolvo / TransactionPlan only inspects profile.entries, never dev_mods
    let (_, active) = hub.active_profile().unwrap();
    assert_eq!(active.entries.len(), 1);
    assert_eq!(active.dev_mods.len(), 1);
    assert!(hub.validate_generation_dependencies(&active).is_ok());

    // scan_mods excludes pure dev mod so conflict/dependency checks ignore it
    let scanned = hub.scan_mods().unwrap();
    assert!(
        scanned
            .iter()
            .all(|m| !m.name.eq_ignore_ascii_case("BrokenDev"))
    );

    // .cupkg export ignores dev_mods and reports dev_mod_count
    let cupkg_path = root.join("export.cupkg");
    let plan = hub
        .plan_cupkg_with_translations("DevDeps", &cupkg_path, &[], &[])
        .unwrap();
    assert_eq!(plan.dev_mod_count(), 1);
    assert_eq!(plan.items.len(), 1);
    assert!(plan.blockers.is_empty());

    links::remove_dir_all(&root).unwrap();
}

#[test]
fn removing_profile_cleans_up_its_dev_mods_directory() {
    let (root, hub) = fixture("dev-mods-profile-delete");
    activate_profile_fixture(&hub, &Profile::new("First"));
    let first_dir = hub.dev_mods_dir().unwrap();
    fs::write(first_dir.join("Scratch.dll"), b"scratch").unwrap();
    assert!(first_dir.is_dir());

    // Create and switch to Second so First can be deleted
    activate_profile_fixture(&hub, &Profile::new("Second"));
    hub.remove_desktop_profile("First").unwrap();
    assert!(!first_dir.exists());

    links::remove_dir_all(&root).unwrap();
}

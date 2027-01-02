#![allow(clippy::unwrap_used)]

use std::fs;
use std::path::PathBuf;

use dotnetdll::prelude::*;

use super::*;
use crate::test_support::temp_dir;

fn make_plugin_dll(module_name: &str, guid: &str, name: &str, version: &str) -> Vec<u8> {
    let mut assembly = Resolution::new(Module::new(module_name));
    assembly.assembly = Some(Assembly::new(name));
    let bepinex = assembly.push_assembly_reference(ExternalAssemblyReference::new("BepInEx"));
    let attr: MethodType = BaseType::class(
        assembly.push_type_reference(type_ref! { BepInEx.BepInPlugin in #bepinex }),
    )
    .into();
    let ctor =
        assembly.push_method_reference(method_ref! { void #attr::.ctor(string, string, string) });
    let plugin = assembly.push_type_definition(TypeDefinition::new(None, "TestPlugin"));
    assembly[plugin].attributes.push(Attribute::new(
        ctor.into(),
        CustomAttributeData {
            constructor_args: [guid, name, version]
                .into_iter()
                .map(|v| FixedArg::String(Some(v.into())))
                .collect(),
            named_args: Vec::new(),
        },
    ));
    assembly.write(WriteOptions::default()).unwrap()
}

fn fixture(label: &str) -> (PathBuf, Hub, PathBuf) {
    let root = temp_dir(label);
    let game = root.join("game");
    fs::create_dir_all(game.join("BepInEx/core")).unwrap();
    fs::write(game.join("CasualtiesUnknown.exe"), b"game").unwrap();
    fs::write(game.join("BepInEx/core/BepInEx.Preloader.dll"), b"loader").unwrap();
    fs::write(game.join("BepInEx/core/BepInEx.dll"), b"mono").unwrap();
    fs::write(game.join("winhttp.dll"), b"doorstop").unwrap();
    fs::write(
        game.join("doorstop_config.ini"),
        "[General]\nenabled=true\ntarget_assembly=BepInEx/core/BepInEx.Preloader.dll\n",
    )
    .unwrap();
    let mut hub = Hub::open_at(root.join("app"));
    hub.settings.game_path = game.to_string_lossy().into_owned();
    (root, hub, game)
}

#[test]
fn layered_matching_classifies_strong_candidate_and_none_and_skips_symlinks() {
    let (root, hub, game) = fixture("native-mig-match");
    let plugins = game.join("BepInEx/plugins");
    let config = game.join("BepInEx/config");
    fs::create_dir_all(&plugins).unwrap();
    fs::create_dir_all(&config).unwrap();

    // 1. Strong via package_identities.json (net.cucorelib + CUCoreLib.dll)
    let corelib = make_plugin_dll("CUCoreLib.dll", "net.cucorelib", "CUCoreLib", "1.1.0");
    fs::write(plugins.join("CUCoreLib.dll"), &corelib).unwrap();

    // 2. Strong via local Store CUR entry (SHA-256 match)
    let store_dll = make_plugin_dll("StoreHit.dll", "com.test.storehit", "StoreHit", "2.0.0");
    let store_src = root.join("StoreHit.dll");
    fs::write(&store_src, &store_dll).unwrap();
    hub.store
        .import_file(&store_src, "storehit", "2.0.0", "cur:author/storehit")
        .unwrap();
    fs::write(plugins.join("StoreHit.dll"), &store_dll).unwrap();

    // 3. Candidate via cached CUR catalog (preferred over TS)
    let cache_dir = hub.app_data.join("Cache");
    fs::create_dir_all(&cache_dir).unwrap();
    let cur_catalog = serde_json::json!({
        "schema_version": 3,
        "revision": "0123456789abcdef0123456789abcdef01234567",
        "packages": [
            {
                "id": "cur:demo/coolmod",
                "name": "Cool Mod",
                "kind": "mod",
                "latest_version": "1.5.0",
                "sha256": "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef"
            }
        ]
    });
    fs::write(
        cache_dir.join("CurCatalog-v3.json"),
        serde_json::to_vec(&cur_catalog).unwrap(),
    )
    .unwrap();
    let cand_dll = make_plugin_dll("CoolMod.dll", "com.demo.cool", "Cool Mod", "1.4.0");
    fs::write(plugins.join("CoolMod.dll"), &cand_dll).unwrap();

    // 4. Unmatched disabled DLL + unmatched directory
    let plain_dll = make_plugin_dll("LocalOnly.dll", "com.local.only", "LocalOnly", "0.9.0");
    fs::write(plugins.join("LocalOnly.dll.disabled"), &plain_dll).unwrap();
    fs::create_dir_all(plugins.join("MySubMod")).unwrap();
    fs::write(plugins.join("MySubMod/Sub.dll"), b"MZsub").unwrap();

    // 5. Symlink must be skipped
    #[cfg(unix)]
    {
        let outside = root.join("outside.dll");
        fs::write(&outside, b"MZoutside").unwrap();
        std::os::unix::fs::symlink(&outside, plugins.join("SymlinkMod.dll")).unwrap();
    }

    // Config files including BepInEx.cfg
    fs::write(
        config.join("BepInEx.cfg"),
        b"[Chainloader]\nHideManagerGameObject = false\n",
    )
    .unwrap();
    fs::write(config.join("mod.cfg"), b"key=1\n").unwrap();

    let plan = hub.preview_native_migration().unwrap();
    assert_eq!(plan.items.len(), 5);
    assert!(plan.items.iter().all(|i| i.name != "SymlinkMod.dll"));

    let by_name = |name: &str| plan.items.iter().find(|i| i.name == name).unwrap();

    let cu = by_name("CUCoreLib.dll");
    assert_eq!(cu.default_action, MigrationAction::MigrateRemote);
    assert!(matches!(
        &cu.identity_match,
        MigrationIdentityMatch::Strong {
            target: MigrationRemoteTarget::Thunderstore { full_name, .. },
            ..
        } if full_name == "Jimmyking-CUCoreLib"
    ));

    let sh = by_name("StoreHit.dll");
    assert_eq!(sh.default_action, MigrationAction::MigrateRemote);
    assert!(matches!(
        &sh.identity_match,
        MigrationIdentityMatch::Strong {
            target: MigrationRemoteTarget::Cur { id, .. },
            ..
        } if id == "cur:author/storehit"
    ));

    let cm = by_name("CoolMod.dll");
    assert_eq!(cm.default_action, MigrationAction::ImportLocal);
    assert!(matches!(
        &cm.identity_match,
        MigrationIdentityMatch::Candidate {
            target: MigrationRemoteTarget::Cur { id, .. },
            ..
        } if id == "cur:demo/coolmod"
    ));

    let lo = by_name("LocalOnly.dll.disabled");
    assert!(lo.disabled);
    assert_eq!(lo.default_action, MigrationAction::ImportLocal);
    assert_eq!(lo.identity_match, MigrationIdentityMatch::None);

    let sub = by_name("MySubMod");
    assert!(sub.directory);
    assert_eq!(sub.identity_match, MigrationIdentityMatch::None);

    assert!(plan.config.has_bepinex_cfg);
    assert_eq!(plan.config.files, vec!["mod.cfg".to_owned()]);

    links::remove_dir_all(&root).unwrap();
}

#[test]
fn apply_migration_is_readonly_preserves_disabled_and_respects_config_non_overwrite() {
    let (root, mut hub, game) = fixture("native-mig-apply");
    let plugins = game.join("BepInEx/plugins");
    let config = game.join("BepInEx/config");
    fs::create_dir_all(&plugins).unwrap();
    fs::create_dir_all(&config).unwrap();

    let corelib = make_plugin_dll("CUCoreLib.dll", "net.cucorelib", "CUCoreLib", "1.1.0");
    let active_dll = make_plugin_dll("ActiveMod.dll", "com.test.active", "ActiveMod", "1.0.0");
    let disabled_dll = make_plugin_dll(
        "DisabledMod.dll",
        "com.test.disabled",
        "DisabledMod",
        "1.0.0",
    );
    fs::write(plugins.join("CUCoreLib.dll"), &corelib).unwrap();
    fs::write(plugins.join("ActiveMod.dll"), &active_dll).unwrap();
    fs::write(plugins.join("DisabledMod.dll.disabled"), &disabled_dll).unwrap();
    fs::create_dir_all(plugins.join("DirMod")).unwrap();
    fs::write(plugins.join("DirMod/Part.dll"), b"MZpart").unwrap();

    fs::write(
        config.join("BepInEx.cfg"),
        b"[Chainloader]\nHideManagerGameObject = false\n",
    )
    .unwrap();
    fs::write(config.join("existing.cfg"), b"native-value").unwrap();
    fs::write(config.join("extra.cfg"), b"extra-value").unwrap();

    // First migration creates new profile "Migrated"
    let result = hub
        .apply_native_migration(NativeMigrationRequest {
            new_profile_name: Some("Migrated".to_owned()),
            choices: Vec::new(), // use defaults: CUCoreLib -> MigrateRemote, rest -> ImportLocal
            copy_config: true,
            overwrite_existing_config: false,
        })
        .unwrap();

    assert!(result.created_profile);
    assert_eq!(result.profile_name, "Migrated");
    assert_eq!(result.imported_local.len(), 3);
    assert_eq!(result.remote_requests.len(), 1);
    assert_eq!(result.copied_configs, 2);
    assert_eq!(result.skipped_configs, 0);

    // Original native plugins and config are 100% untouched!
    assert_eq!(fs::read(plugins.join("CUCoreLib.dll")).unwrap(), corelib);
    assert_eq!(fs::read(plugins.join("ActiveMod.dll")).unwrap(), active_dll);
    assert_eq!(
        fs::read(plugins.join("DisabledMod.dll.disabled")).unwrap(),
        disabled_dll
    );
    assert_eq!(
        fs::read(config.join("existing.cfg")).unwrap(),
        b"native-value"
    );

    // Profile has 3 local entries (CUCoreLib was NOT spoofed into local/TS!), disabled state preserved
    let (_, profile) = hub.active_profile().unwrap();
    assert_eq!(profile.name, "Migrated");
    assert_eq!(profile.entries.len(), 3);
    assert!(
        profile
            .entries
            .iter()
            .all(|e| e.source.as_deref() == Some("local"))
    );
    let disabled_entry = profile
        .entries
        .iter()
        .find(|e| e.mod_id.eq_ignore_ascii_case("DisabledMod"))
        .unwrap();
    assert!(!disabled_entry.enabled);

    // Runtime BepInEx.cfg preserved HideManagerGameObject = true, and configs copied
    let runtime_config = hub.plugins_dir().unwrap().parent().unwrap().join("config");
    assert_eq!(
        fs::read_to_string(runtime_config.join("BepInEx.cfg")).unwrap(),
        "[Chainloader]\nHideManagerGameObject = true\n"
    );
    assert_eq!(
        fs::read(runtime_config.join("existing.cfg")).unwrap(),
        b"native-value"
    );

    // Modify runtime existing.cfg, then re-run config import into existing profile with overwrite=false
    fs::write(runtime_config.join("existing.cfg"), b"profile-custom").unwrap();
    let plan2 = hub.preview_native_migration().unwrap();
    assert!(
        plan2
            .config
            .existing_conflicts
            .contains(&"existing.cfg".to_owned())
    );

    let res2 = hub
        .apply_native_migration(NativeMigrationRequest {
            new_profile_name: None,
            choices: plan2
                .items
                .iter()
                .map(|i| NativeMigrationChoice {
                    name: i.name.clone(),
                    action: MigrationAction::Skip,
                })
                .collect(),
            copy_config: true,
            overwrite_existing_config: false,
        })
        .unwrap();
    assert!(!res2.created_profile);
    assert_eq!(res2.copied_configs, 0);
    assert_eq!(res2.skipped_configs, 2);
    assert_eq!(
        fs::read(runtime_config.join("existing.cfg")).unwrap(),
        b"profile-custom"
    );

    links::remove_dir_all(&root).unwrap();
}

#![allow(
    clippy::unwrap_used,
    reason = "local recipe integration tests use fixtures"
)]

use super::*;
use crate::test_support::temp_dir;
use sha2::{Digest, Sha256};
use std::io::Write;

fn sha256_hex(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

fn write_zip(path: &Path, entries: &[(&str, &[u8])]) -> String {
    let file = fs::File::create(path).unwrap();
    let mut writer = zip::ZipWriter::new(file);
    let options = zip::write::SimpleFileOptions::default();
    for (name, body) in entries {
        writer.start_file(*name, options).unwrap();
        writer.write_all(body).unwrap();
    }
    writer.finish().unwrap();
    sha256_hex(&fs::read(path).unwrap())
}

fn setup_hub(name: &str) -> (PathBuf, Hub) {
    let root = temp_dir(name);
    let mut hub = Hub::open_at(root.join("appdata"));
    hub.settings.game_path = root.join("game").to_string_lossy().into_owned();
    crate::hub::profile_catalog::activate_profile_fixture(&hub, &Profile::new("Default"));
    (root, hub)
}

fn active_plugins_dir(hub: &Hub) -> PathBuf {
    hub.plugins_dir().unwrap()
}

#[test]
fn installs_local_recipe_with_custom_directory_and_pkgrel_upgrade_and_metapack() {
    let (root, hub) = setup_hub("cur-local-e2e");
    let zip_path = root.join("mod.zip");
    let zip_sha = write_zip(
        &zip_path,
        &[
            ("Wrapped-1.0/CoolMod.dll", b"MZ\x90\x00cool"),
            ("Wrapped-1.0/Assets/data.txt", b"v1"),
        ],
    );
    let recipe_path = root.join("coolmod.toml");
    let recipe_v1 = format!(
        r#"
[package]
id = "cur:local/alice/cool-mod"
version = "1.0.0"
revision = 1
kind = "mod"
name = "Cool Mod"
upstream = "https://github.com/alice/cool"
license = "MIT"

[[sources]]
id = "up"
kind = "archive"
format = "zip"
sha256 = "{zip_sha}"
[sources.origin]
type = "manual"
page_url = "https://mods.example.org/cool"
filename_hint = "mod.zip"

[[install]]
from = "up"
strip_prefix = "Wrapped-1.0"
target = "plugins"
directory = "CoolModFixedDir"
"#
    );
    fs::write(&recipe_path, &recipe_v1).unwrap();

    let plan = hub.preview_cur_local_recipe(&recipe_path).unwrap();
    assert_eq!(plan.cur_recipes.len(), 1);
    assert_eq!(
        plan.request,
        Some(("cur:local/alice/cool-mod".into(), "1.0.0".into()))
    );
    let manual = BTreeMap::from([("up".to_owned(), zip_path.clone())]);
    let cancel = AtomicBool::new(false);
    hub.apply_cur_local_recipe(&plan, &manual, &mut |_| {}, &cancel)
        .unwrap();

    let (_, profile) = hub.active_runtime(true).unwrap().unwrap();
    assert!(
        active_plugins_dir(&hub)
            .join("CoolModFixedDir/CoolMod.dll")
            .is_file()
    );
    assert_eq!(profile.entries.len(), 1);
    assert_eq!(profile.entries[0].version, "1.0.0");

    // Upgrade via pkgrel revision = 2 without changing upstream version
    let overlay_path = root.join("extra.json");
    fs::write(&overlay_path, b"{\"ok\":true}").unwrap();
    let overlay_sha = sha256_hex(b"{\"ok\":true}");
    let recipe_v2 = format!(
        r#"
[package]
id = "cur:local/alice/cool-mod"
version = "1.0.0"
revision = 2
kind = "mod"
name = "Cool Mod"
upstream = "https://github.com/alice/cool"
license = "MIT"

[[sources]]
id = "up"
kind = "archive"
format = "zip"
sha256 = "{zip_sha}"
[sources.origin]
type = "manual"
page_url = "https://mods.example.org/cool"
filename_hint = "mod.zip"

[[sources]]
id = "extra"
kind = "file"
filename = "extra.json"
sha256 = "{overlay_sha}"
[sources.origin]
type = "manual"
page_url = "https://mods.example.org/extra"
filename_hint = "extra.json"

[[install]]
from = "up"
strip_prefix = "Wrapped-1.0"
target = "plugins"
directory = "CoolModFixedDir"

[[install]]
from = "extra"
target = "plugins"
directory = "CoolModFixedDir"
into = "Locale"
"#
    );
    fs::write(&recipe_path, &recipe_v2).unwrap();
    let upgrade_plan = hub.preview_cur_local_recipe(&recipe_path).unwrap();
    assert!(
        upgrade_plan
            .changes
            .iter()
            .any(|c| c.action == PackageAction::Upgrade)
    );
    let manual2 = BTreeMap::from([
        ("up".to_owned(), zip_path),
        ("extra".to_owned(), overlay_path),
    ]);
    hub.apply_cur_local_recipe(&upgrade_plan, &manual2, &mut |_| {}, &cancel)
        .unwrap();
    let (_, profile2) = hub.active_runtime(true).unwrap().unwrap();
    assert_eq!(profile2.entries[0].version, "1.0.0-2");
    assert!(
        active_plugins_dir(&hub)
            .join("CoolModFixedDir/Locale/extra.json")
            .is_file()
    );

    // Install a metapack depending on cur:local/alice/cool-mod>=1.0.0
    let meta_path = root.join("pack.toml");
    fs::write(
        &meta_path,
        r#"
[package]
id = "cur:local/alice/starter"
version = "1.0.0"
kind = "metapack"
name = "Starter Pack"
upstream = "https://github.com/alice/starter"
license = "MIT"

[relations]
depends = ["cur:local/alice/cool-mod>=1.0.0"]
"#,
    )
    .unwrap();
    let meta_plan = hub.preview_cur_local_recipe(&meta_path).unwrap();
    hub.apply_cur_local_recipe(&meta_plan, &BTreeMap::new(), &mut |_| {}, &cancel)
        .unwrap();
    let (_, profile3) = hub.active_runtime(true).unwrap().unwrap();
    assert_eq!(profile3.entries.len(), 2);
    assert!(profile3.entries.iter().any(|e| e.metapack));

    fs::remove_dir_all(root).unwrap();
}

#[test]
fn tracks_tier2_hosts_and_rejects_modified_recipe_on_confirm() {
    let (root, hub) = setup_hub("cur-local-tier2-guard");
    let sha = "a".repeat(64);
    let recipe_path = root.join("ext.toml");
    let first = format!(
        r#"
[package]
id = "cur:local/alice/ext-assets"
version = "1.0.0"
kind = "assets"
name = "External Assets"
upstream = "https://mods.example.org/ext"
license = "CC0-1.0"

[[sources]]
id = "img"
kind = "file"
filename = "icon.png"
sha256 = "{sha}"
[sources.origin]
type = "https"
url = "https://mods.example.org/files/icon.png"

[[install]]
from = "img"
target = "plugins"
directory = "ExtAssets"
"#
    );
    fs::write(&recipe_path, &first).unwrap();
    let plan = hub.preview_cur_local_recipe(&recipe_path).unwrap();
    assert_eq!(
        plan.cur_external_hosts,
        std::collections::BTreeSet::from(["mods.example.org".to_owned()])
    );

    let tampered = first.replace("mods.example.org/files", "other.example.org/files");
    fs::write(&recipe_path, &tampered).unwrap();
    let err = hub
        .apply_cur_local_recipe(
            &plan,
            &BTreeMap::new(),
            &mut |_| {},
            &AtomicBool::new(false),
        )
        .unwrap_err();
    assert!(matches!(err, HubError::Profile(ProfileError::PlanChanged)));
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn phase2_supports_thunderstore_deps_ranged_conflicts_replaces_and_optdepends() {
    let (root, hub) = setup_hub("cur-phase2-relations");
    // Seed an installed Thunderstore package and an old CUR package in the active profile.
    let ts_src = root.join("ts_lib");
    fs::create_dir_all(&ts_src).unwrap();
    fs::write(ts_src.join("CoreLib.dll"), b"MZ\x90\x00lib").unwrap();
    hub.store
        .import_dir(
            &ts_src,
            "thunderstore.author-corelib",
            "2.1.0",
            "thunderstore:Author-CoreLib",
        )
        .unwrap();

    let old_src = root.join("old_mod");
    fs::create_dir_all(&old_src).unwrap();
    fs::write(old_src.join("OldMod.dll"), b"MZ\x90\x00old").unwrap();
    hub.store
        .import_dir(
            &old_src,
            "cur.local.alice.old-hud",
            "1.0.0",
            "cur:local/alice/old-hud",
        )
        .unwrap();

    let mut initial = Profile::new("Default");
    initial.entries.push(crate::profiles::ProfileEntry {
        mod_id: "thunderstore.author-corelib".into(),
        version: "2.1.0".into(),
        source: Some("thunderstore:Author-CoreLib".into()),
        enabled: true,
        ..Default::default()
    });
    initial.entries.push(crate::profiles::ProfileEntry {
        mod_id: "cur.local.alice.old-hud".into(),
        version: "1.0.0".into(),
        source: Some("cur:local/alice/old-hud".into()),
        enabled: true,
        cur: Some(Default::default()),
        ..Default::default()
    });
    crate::hub::profile_catalog::activate_profile_fixture(&hub, &initial);

    // 1. Ranged conflict with installed thunderstore:Author-CoreLib<3.0.0 must block
    let conflict_path = root.join("conflict.toml");
    let dll_path = root.join("New.dll");
    fs::write(&dll_path, b"MZ\x90\x00new").unwrap();
    let dll_sha = sha256_hex(b"MZ\x90\x00new");
    fs::write(
        &conflict_path,
        format!(
            r#"
[package]
id = "cur:local/alice/conflict-mod"
version = "1.0.0"
kind = "mod"
name = "Conflict Mod"
upstream = "https://github.com/alice/conflict"
license = "MIT"

[relations]
conflicts = ["thunderstore:Author-CoreLib<3.0.0"]

[[sources]]
id = "bin"
kind = "file"
filename = "New.dll"
sha256 = "{dll_sha}"
[sources.origin]
type = "manual"
page_url = "https://github.com/alice/conflict"
filename_hint = "New.dll"

[[install]]
from = "bin"
target = "plugins"
"#
        ),
    )
    .unwrap();
    assert!(hub.preview_cur_local_recipe(&conflict_path).is_err());

    // 2. Cross-source thunderstore dependency + replaces cur:local/alice/old-hud + optdepend
    let new_path = root.join("new_hud.toml");
    fs::write(
        &new_path,
        format!(
            r#"
[package]
id = "cur:local/alice/new-hud"
version = "2.0.0"
kind = "mod"
name = "New HUD"
upstream = "https://github.com/alice/new-hud"
license = "MIT"

[relations]
depends = ["thunderstore:Author-CoreLib>=2.0.0,<3.0.0"]
replaces = ["cur:local/alice/old-hud"]
[[relations.optdepends]]
requirement = "cur:local/alice/missing-extra>=1.0.0"
reason = "Optional icons"

[[sources]]
id = "bin"
kind = "file"
filename = "New.dll"
sha256 = "{dll_sha}"
[sources.origin]
type = "manual"
page_url = "https://github.com/alice/new-hud"
filename_hint = "New.dll"

[[install]]
from = "bin"
target = "plugins"
"#
        ),
    )
    .unwrap();

    // Without selecting the missing optdepend, preview succeeds and removes old-hud.
    let plan = hub.preview_cur_local_recipe(&new_path).unwrap();
    assert!(plan.changes.iter().any(|c| {
        c.action == PackageAction::Remove
            && c.before
                .as_ref()
                .is_some_and(|e| e.source.as_deref() == Some("cur:local/alice/old-hud"))
    }));
    assert!(plan.changes.iter().any(|c| {
        c.action == PackageAction::Install
            && c.after
                .as_ref()
                .is_some_and(|e| e.source.as_deref() == Some("cur:local/alice/new-hud"))
    }));

    // Selecting the missing optdepend must fail resolution cleanly.
    assert!(
        hub.preview_cur_local_recipe_with_optdepends(
            &new_path,
            &["cur:local/alice/missing-extra>=1.0.0".into()],
        )
        .is_err()
    );

    // Apply the replacement plan and verify old-hud is gone and new-hud is active.
    let manual = BTreeMap::from([("bin".to_owned(), dll_path)]);
    hub.apply_cur_local_recipe(&plan, &manual, &mut |_| {}, &AtomicBool::new(false))
        .unwrap();
    let (_, after) = hub.active_runtime(true).unwrap().unwrap();
    assert!(
        !after
            .entries
            .iter()
            .any(|e| e.source.as_deref() == Some("cur:local/alice/old-hud"))
    );
    assert!(
        after
            .entries
            .iter()
            .any(|e| e.source.as_deref() == Some("cur:local/alice/new-hud"))
    );

    fs::remove_dir_all(root).unwrap();
}

#[test]
fn phase3_deploys_patchers_sprites_and_preserves_modified_config_with_cur_new() {
    let (root, hub) = setup_hub("cur-phase3-targets");
    let zip_v1 = root.join("v1.zip");
    let sha_v1 = write_zip(
        &zip_v1,
        &[
            ("Plugin.dll", b"MZ\x90\x00plug-v1"),
            ("Preload.dll", b"MZ\x90\x00patch-v1"),
            ("default.cfg", b"setting = 1\n"),
            ("untouched.cfg", b"auto = 1\n"),
        ],
    );
    let recipe_path = root.join("multi.toml");
    fs::write(
        &recipe_path,
        format!(
            r#"
[package]
id = "cur:local/alice/multi"
version = "1.0.0"
kind = "mod"
name = "Multi Target Mod"
upstream = "https://github.com/alice/multi"
license = "MIT"

[[sources]]
id = "pkg"
kind = "archive"
format = "zip"
sha256 = "{sha_v1}"
[sources.origin]
type = "manual"
page_url = "https://github.com/alice/multi"
filename_hint = "v1.zip"

[[install]]
from = "pkg"
include = ["Plugin.dll"]
target = "plugins"
directory = "MultiMod"

[[install]]
from = "pkg"
include = ["Preload.dll"]
target = "patchers"

[[install]]
from = "pkg"
include = ["*.cfg"]
target = "config"
policy = "preserve"
"#
        ),
    )
    .unwrap();
    let plan1 = hub.preview_cur_local_recipe(&recipe_path).unwrap();
    hub.apply_cur_local_recipe(
        &plan1,
        &BTreeMap::from([("pkg".into(), zip_v1)]),
        &mut |_| {},
        &AtomicBool::new(false),
    )
    .unwrap();

    let plugins = active_plugins_dir(&hub);
    let bepinex = plugins.parent().unwrap();
    assert!(plugins.join("MultiMod/Plugin.dll").is_file());
    assert!(
        bepinex
            .join("patchers/cur.local.alice.multi/Preload.dll")
            .is_file()
    );
    assert_eq!(
        fs::read_to_string(bepinex.join("config/default.cfg")).unwrap(),
        "setting = 1\n"
    );
    assert_eq!(
        fs::read_to_string(bepinex.join("config/untouched.cfg")).unwrap(),
        "auto = 1\n"
    );

    // User edits default.cfg; untouched.cfg stays at baseline.
    fs::write(bepinex.join("config/default.cfg"), "setting = 999\n").unwrap();

    // Upgrade to 1.1.0 with updated configs and updated patcher.
    let zip_v2 = root.join("v2.zip");
    let sha_v2 = write_zip(
        &zip_v2,
        &[
            ("Plugin.dll", b"MZ\x90\x00plug-v2"),
            ("Preload.dll", b"MZ\x90\x00patch-v2"),
            ("default.cfg", b"setting = 2\n"),
            ("untouched.cfg", b"auto = 2\n"),
        ],
    );
    fs::write(
        &recipe_path,
        format!(
            r#"
[package]
id = "cur:local/alice/multi"
version = "1.1.0"
kind = "mod"
name = "Multi Target Mod"
upstream = "https://github.com/alice/multi"
license = "MIT"

[[sources]]
id = "pkg"
kind = "archive"
format = "zip"
sha256 = "{sha_v2}"
[sources.origin]
type = "manual"
page_url = "https://github.com/alice/multi"
filename_hint = "v2.zip"

[[install]]
from = "pkg"
include = ["Plugin.dll"]
target = "plugins"
directory = "MultiMod"

[[install]]
from = "pkg"
include = ["Preload.dll"]
target = "patchers"

[[install]]
from = "pkg"
include = ["*.cfg"]
target = "config"
policy = "preserve"
"#
        ),
    )
    .unwrap();
    let plan2 = hub.preview_cur_local_recipe(&recipe_path).unwrap();
    hub.apply_cur_local_recipe(
        &plan2,
        &BTreeMap::from([("pkg".into(), zip_v2)]),
        &mut |_| {},
        &AtomicBool::new(false),
    )
    .unwrap();

    let bepinex2 = active_plugins_dir(&hub).parent().unwrap().to_path_buf();
    // User-modified config is preserved, and new default is written to .cur-new!
    assert_eq!(
        fs::read_to_string(bepinex2.join("config/default.cfg")).unwrap(),
        "setting = 999\n"
    );
    assert_eq!(
        fs::read_to_string(bepinex2.join("config/default.cfg.cur-new")).unwrap(),
        "setting = 2\n"
    );
    // Untouched config automatically updated to new default!
    assert_eq!(
        fs::read_to_string(bepinex2.join("config/untouched.cfg")).unwrap(),
        "auto = 2\n"
    );
    assert!(!bepinex2.join("config/untouched.cfg.cur-new").exists());
    // Patcher updated cleanly.
    assert_eq!(
        fs::read(bepinex2.join("patchers/cur.local.alice.multi/Preload.dll")).unwrap(),
        b"MZ\x90\x00patch-v2"
    );

    // Pure sprites assets pack (no plugin unit!) deploys cleanly to CustomSprites/st1/.
    let sprite_path = root.join("experimentCrus.png");
    fs::write(&sprite_path, b"\x89PNG\r\n\x1a\nskin").unwrap();
    let sprite_sha = sha256_hex(b"\x89PNG\r\n\x1a\nskin");
    let sprite_recipe = root.join("skin.toml");
    fs::write(
        &sprite_recipe,
        format!(
            r#"
[package]
id = "cur:local/alice/skin-st1"
version = "1.0.0"
kind = "assets"
name = "Custom Skin"
upstream = "https://github.com/alice/skin"
license = "CC0-1.0"

[[sources]]
id = "img"
kind = "file"
filename = "experimentCrus.png"
sha256 = "{sprite_sha}"
[sources.origin]
type = "manual"
page_url = "https://github.com/alice/skin"
filename_hint = "experimentCrus.png"

[[install]]
from = "img"
target = "sprites"
into = "st1"
"#
        ),
    )
    .unwrap();
    let sprite_plan = hub.preview_cur_local_recipe(&sprite_recipe).unwrap();
    hub.apply_cur_local_recipe(
        &sprite_plan,
        &BTreeMap::from([("img".into(), sprite_path)]),
        &mut |_| {},
        &AtomicBool::new(false),
    )
    .unwrap();
    assert!(
        active_plugins_dir(&hub)
            .join("CustomSprites/st1/experimentCrus.png")
            .is_file()
    );

    fs::remove_dir_all(root).unwrap();
}

#[test]
fn cur_download_helpers_enforce_size_cancel_sanitization_and_tier1_client() {
    let file_source = SourceSpec {
        id: "dll".into(),
        kind: SourceKind::File,
        format: None,
        filename: Some("Mod.dll".into()),
        origin: SourceOrigin::Https {
            url: "https://github.com/zxq2001/GrayplanetsDelight/releases/download/v2.2.0/GrayplanetsDelight.dll".into(),
        },
        sha256: "a".repeat(64),
        size_bytes: Some(885_760),
    };
    assert_eq!(source_max_bytes(&file_source).unwrap(), 885_760);
    assert!(verify_downloaded_size(&file_source, 885_760).is_ok());
    assert!(verify_downloaded_size(&file_source, 100).is_err());

    let mut oversized_file = file_source.clone();
    oversized_file.size_bytes = Some(assemble::MAX_SINGLE_FILE_BYTES + 1);
    assert!(source_max_bytes(&oversized_file).is_err());

    let mut unsized_file = file_source;
    unsized_file.size_bytes = None;
    assert_eq!(
        source_max_bytes(&unsized_file).unwrap(),
        assemble::MAX_SINGLE_FILE_BYTES
    );

    let cancelled = AtomicBool::new(true);
    let interrupted = NetworkError::Read {
        url: "https://release-assets.githubusercontent.com/obj?sig=secret".into(),
        source: std::io::Error::new(std::io::ErrorKind::Interrupted, "Download cancelled"),
    };
    assert!(matches!(
        map_download_error(interrupted, Some(&cancelled)),
        HubError::Cancelled
    ));

    let failed = NetworkError::HttpStatus {
        url: "https://release-assets.githubusercontent.com/obj?sig=secret".into(),
        status: 502,
    };
    let sanitized = map_download_error(failed, Some(&AtomicBool::new(false)));
    assert!(!sanitized.to_string().contains("sig=secret"));
    assert!(
        sanitized
            .to_string()
            .contains("https://release-assets.githubusercontent.com/obj")
    );

    // Tier 1 host builds a scoped client without requiring local public DNS resolution
    // (preserving system proxy / Fake-IP and GH-Proxy fallback compatibility).
    assert!(
        Network::cur_source(
            "https://github.com/zxq2001/GrayplanetsDelight/releases/download/v2.2.0/GrayplanetsDelight.dll",
            false,
        )
        .is_ok()
    );
}

#[test]
fn updates_deletes_and_switches_profile_with_no_plugin_unit_and_metapack_active() {
    let (root, hub) = setup_hub("cur-no-plugin-unit-rebuild");
    let cancel = AtomicBool::new(false);

    let dll_v1 = root.join("Delight_230.dll");
    fs::write(&dll_v1, b"MZ\x90\x00delight-2.3.0").unwrap();
    let sha_v1 = sha256_hex(b"MZ\x90\x00delight-2.3.0");
    let dll_recipe = root.join("delight.toml");
    let write_dll_recipe = |version: &str, sha: &str| {
        fs::write(
            &dll_recipe,
            format!(
                r#"[package]
id = "cur:local/alice/delight"
version = "{version}"
kind = "mod"
name = "Grayplanet's Delight"
upstream = "https://github.com/alice/delight"
license = "MIT"
[[sources]]
id = "dll"
kind = "file"
filename = "GrayplanetsDelight.dll"
sha256 = "{sha}"
[sources.origin]
type = "manual"
page_url = "https://example.invalid/delight"
filename_hint = "GrayplanetsDelight.dll"
[[install]]
from = "dll"
target = "plugins"
"#
            ),
        )
        .unwrap();
    };
    write_dll_recipe("2.3.0", &sha_v1);
    let plan = hub.preview_cur_local_recipe(&dll_recipe).unwrap();
    hub.apply_cur_local_recipe(
        &plan,
        &BTreeMap::from([("dll".into(), dll_v1)]),
        &mut |_| {},
        &cancel,
    )
    .unwrap();

    // Install a no_plugin_unit package (config-only) and a metapack.
    let cfg_file = root.join("locale.cfg");
    fs::write(&cfg_file, b"lang=zh-CN\n").unwrap();
    let cfg_recipe = root.join("cfg.toml");
    fs::write(
        &cfg_recipe,
        format!(
            r#"[package]
id = "cur:local/alice/zh-cfg"
version = "1.0.0"
kind = "assets"
name = "ZH Config"
upstream = "https://github.com/alice/zh-cfg"
license = "MIT"
[[sources]]
id = "cfg"
kind = "file"
filename = "locale.cfg"
sha256 = "{}"
[sources.origin]
type = "manual"
page_url = "https://example.invalid/cfg"
filename_hint = "locale.cfg"
[[install]]
from = "cfg"
target = "config"
"#,
            sha256_hex(b"lang=zh-CN\n")
        ),
    )
    .unwrap();
    let cfg_plan = hub.preview_cur_local_recipe(&cfg_recipe).unwrap();
    hub.apply_cur_local_recipe(
        &cfg_plan,
        &BTreeMap::from([("cfg".into(), cfg_file)]),
        &mut |_| {},
        &cancel,
    )
    .unwrap();

    let meta_recipe = root.join("meta.toml");
    fs::write(
        &meta_recipe,
        r#"[package]
id = "cur:local/alice/pack"
version = "1.0.0"
kind = "metapack"
name = "Pack"
upstream = "https://github.com/alice/pack"
license = "MIT"
[relations]
depends = ["cur:local/alice/zh-cfg>=1.0.0"]
"#,
    )
    .unwrap();
    let meta_plan = hub.preview_cur_local_recipe(&meta_recipe).unwrap();
    hub.apply_cur_local_recipe(&meta_plan, &BTreeMap::new(), &mut |_| {}, &cancel)
        .unwrap();

    // Update the plugin mod while both no_plugin_unit and metapack are active.
    let before_plugins = active_plugins_dir(&hub);
    let dll_v2 = root.join("Delight_240.dll");
    fs::write(&dll_v2, b"MZ\x90\x00delight-2.4.0").unwrap();
    write_dll_recipe("2.4.0", &sha256_hex(b"MZ\x90\x00delight-2.4.0"));
    let up_plan = hub.preview_cur_local_recipe(&dll_recipe).unwrap();
    hub.apply_cur_local_recipe(
        &up_plan,
        &BTreeMap::from([("dll".into(), dll_v2)]),
        &mut |_| {},
        &cancel,
    )
    .unwrap();
    let after_plugins = active_plugins_dir(&hub);
    assert_ne!(before_plugins, after_plugins);
    let (_, profile) = hub.active_runtime(true).unwrap().unwrap();
    assert_eq!(
        profile
            .entries
            .iter()
            .find(|e| e.source.as_deref() == Some("cur:local/alice/delight"))
            .unwrap()
            .version,
        "2.4.0"
    );

    // Switching away from and back to a profile with no_plugin_unit + metapack must not fail.
    hub.save_desktop_profile("Empty", false, false).unwrap();
    let ops = hub.plan_profile("Empty").unwrap();
    hub.apply_confirmed_profile("Empty", &ops).unwrap();
    let ops_back = hub.plan_profile("Default").unwrap();
    hub.apply_confirmed_profile("Default", &ops_back).unwrap();

    // Deleting the plugin mod while no_plugin_unit + metapack are active must succeed.
    let installed = hub
        .scan_mods()
        .unwrap()
        .into_iter()
        .find(|m| {
            m.source_path.file_name().and_then(|n| n.to_str()) == Some("GrayplanetsDelight.dll")
        })
        .unwrap();
    assert_eq!(hub.delete_mod(&installed).unwrap(), 1);
    assert!(
        !active_plugins_dir(&hub)
            .join("GrayplanetsDelight.dll")
            .exists()
    );

    fs::remove_dir_all(root).unwrap();
}

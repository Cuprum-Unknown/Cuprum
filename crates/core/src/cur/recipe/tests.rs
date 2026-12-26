#![allow(clippy::unwrap_used, reason = "recipe unit tests use fixtures")]

use std::collections::BTreeSet;

use super::Recipe;

fn sample_toml() -> String {
    format!(
        r#"
schema_version = 3

[package]
id = "cur:local/alice/better-hud"
version = "1.4.0"
revision = 2
kind = "mod"
name = "Better HUD"
upstream = "https://github.com/author/BetterHUD"
license = "MIT"
summary = "Clean HUD tweaks"
tags = ["hud", "qol"]

[relations]
depends = ["cuprum>=0.2.0"]

[[sources]]
id = "upstream"
kind = "archive"
format = "7z"
sha256 = "{sha}"
[sources.origin]
type = "https"
url = "https://github.com/author/BetterHUD/releases/download/v1.4.0/BetterHUD.7z"

[[sources]]
id = "extra"
kind = "file"
filename = "zh-CN.json"
sha256 = "{sha}"
[sources.origin]
type = "https"
url = "https://mods.example.org/files/zh-CN.json"

[[install]]
from = "upstream"
strip_prefix = "BetterHUD_v1.4.0"
include = ["BetterHUD.dll", "Assets/**"]
exclude = ["**/*.pdb"]
target = "plugins"
directory = "BetterHUD"

[[install]]
from = "extra"
target = "plugins"
directory = "BetterHUD"
into = "Locale"
rename = "zh-CN.json"
on_conflict = "replace"
"#,
        sha = "a".repeat(64)
    )
}

#[test]
fn parses_toml_recipe_and_extracts_external_hosts_and_version_key() {
    let recipe = Recipe::parse_toml(&sample_toml()).unwrap();
    assert_eq!(recipe.version_key(), "1.4.0-2");
    assert_eq!(recipe.store_id(), "cur.local.alice.better-hud");
    assert_eq!(recipe.plugin_directory(), Some("BetterHUD"));
    assert_eq!(
        recipe.external_hosts(),
        BTreeSet::from(["mods.example.org".to_owned()])
    );
    assert!(recipe.manual_sources().is_empty());
}

#[test]
fn validates_metapack_rules() {
    let toml = r#"
[package]
id = "cur:local/alice/starter-pack"
version = "1.0.0"
kind = "metapack"
name = "Starter Pack"
upstream = "https://github.com/alice/starter"
license = "MIT"

[relations]
depends = ["cur:cuprum/cuprumbridge>=0.1.3"]
"#;
    let recipe = Recipe::parse_toml(toml).unwrap();
    assert_eq!(recipe.version_key(), "1.0.0");
    assert!(recipe.sources.is_empty());
    assert!(recipe.install.is_empty());
}

#[test]
fn rejects_nexus_cdn_and_invalid_targets() {
    let bad_cdn = sample_toml().replace(
        "https://mods.example.org/files/zh-CN.json",
        "https://cf-files.nexusmods.com/1/2/zh-CN.json",
    );
    assert!(Recipe::parse_toml(&bad_cdn).is_err());

    let bad_target = sample_toml()
        .replace("kind = \"mod\"", "kind = \"assets\"")
        .replace("target = \"plugins\"", "target = \"patchers\"");
    assert!(Recipe::parse_toml(&bad_target).is_err());
}

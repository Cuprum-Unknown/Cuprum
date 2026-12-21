//! Built-in directory overrides for packages that look up data from the Plugins root.
use crate::profiles::is_valid_name;
use crate::thunderstore::SOURCE_PREFIX;
use serde::Deserialize;
use std::collections::BTreeMap;
use std::sync::LazyLock;

const TABLE: &str = include_str!("thunderstore_directories.json");

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Rule {
    package: String,
    directory: String,
}

fn parse(json: &str) -> Option<BTreeMap<String, String>> {
    let mut names = BTreeMap::new();
    for rule in serde_json::from_str::<Vec<Rule>>(json).ok()? {
        let (owner, name) = rule.package.split_once('-')?;
        if !is_valid_name(owner)
            || !is_valid_name(name)
            || !is_valid_name(&rule.directory)
            || !crate::install::is_safe_component(&rule.directory)
        {
            return None;
        }
        let id = format!("thunderstore.{}", rule.package.to_ascii_lowercase());
        if names.insert(id, rule.directory).is_some() {
            return None;
        }
    }
    Some(names)
}

pub(in crate::profiles) fn directory_name<'a>(id: &'a str, source: Option<&str>) -> &'a str {
    static NAMES: LazyLock<BTreeMap<String, String>> =
        LazyLock::new(|| parse(TABLE).unwrap_or_default());
    let Some(package) = source.and_then(|s| s.strip_prefix(SOURCE_PREFIX)) else {
        return id;
    };
    if !id
        .strip_prefix("thunderstore.")
        .is_some_and(|p| p.eq_ignore_ascii_case(package))
    {
        return id;
    }
    NAMES.get(id).map_or(id, String::as_str)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn built_in_directories_are_safe_and_unambiguous() {
        assert!(parse(TABLE).is_some());
        for bad in ["..", "../other", "nested/dir", "nested\\dir", "CON", "dir."] {
            let json = serde_json::json!([{"package":"Team-Mod","directory":bad}]);
            assert!(parse(&json.to_string()).is_none());
        }
        assert!(
            parse(
                r#"[
            {"package":"Team-Mod","directory":"First"},
            {"package":"team-mod","directory":"Second"}
        ]"#
            )
            .is_none()
        );
    }
}

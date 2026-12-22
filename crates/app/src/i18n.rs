//! Language codes and the copy keys that do not sit next to a widget.

use cuprum_core::mods::ModStatus;
use nsh_core::i18n::Translations;
use nsh_core::platform::Locale;
use nsh_core::prelude::*;

pub const FOLLOW_SYSTEM: &str = "system";

pub const LANGUAGES: [(&str, &str); 4] = [
    (FOLLOW_SYSTEM, "System"),
    ("en", "English"),
    ("ja", "日本語"),
    ("zh-CN", "简体中文"),
];

pub fn is_known_language(code: &str) -> bool {
    LANGUAGES.iter().any(|(id, _)| *id == code)
}

pub fn language_name(code: &str) -> &'static str {
    LANGUAGES
        .iter()
        .find(|(id, _)| *id == code)
        .map(|(_, name)| *name)
        .unwrap_or("System")
}

pub fn language_label(code: &str) -> String {
    if code == FOLLOW_SYSTEM {
        t!("settings.system")
    } else {
        language_name(code).to_owned()
    }
}

// NSH applies set_locale after this turn. Strings stored during startup
// need the requested locale immediately, before reactive labels update.
pub fn initial_locale(code: &str) -> Locale {
    requested_locale(code).unwrap_or_else(current_locale)
}

pub fn current_locale() -> Locale {
    global::<Translations>()
        .with(|translations| translations.pick(locale_settings().languages.iter()))
        .unwrap_or_else(locale)
}

fn requested_locale(code: &str) -> Option<Locale> {
    Locale::parse(code).filter(|_| is_known_language(code))
}

pub fn set_language(code: &str) {
    set_locale(requested_locale(code));
}

pub fn status_key(status: ModStatus) -> &'static str {
    match status {
        ModStatus::Disabled => "status.disabled",
        ModStatus::Unlisted => "status.unlisted",
        ModStatus::UpToDate => "status.up_to_date",
        ModStatus::OutOfDate => "status.update_available",
        ModStatus::Unknown => "status.update_unknown",
    }
}

pub fn status_detail_key(status: ModStatus) -> &'static str {
    match status {
        ModStatus::Disabled => "status_detail.disabled",
        ModStatus::Unlisted => "status_detail.unlisted",
        ModStatus::UpToDate => "status_detail.up_to_date",
        ModStatus::OutOfDate => "status_detail.out_of_date",
        ModStatus::Unknown => "status_detail.unknown",
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    // Check the flat source files before NSH can fall back to English or merge duplicate keys.
    fn messages(locale: &str, source: &'static str) -> BTreeMap<&'static str, Vec<&'static str>> {
        let mut messages = BTreeMap::new();
        for line in source.lines().map(str::trim) {
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let (key, value) = line
                .split_once(": ")
                .unwrap_or_else(|| panic!("{locale}: {line}"));
            assert!(
                !value.trim_matches('"').trim().is_empty(),
                "{locale}: {key}"
            );
            let mut names = Vec::new();
            for token in value.split("%{").skip(1) {
                let (name, _) = token
                    .split_once('}')
                    .unwrap_or_else(|| panic!("{locale}: {key}"));
                assert!(
                    !name.is_empty()
                        && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_'),
                    "{locale}: {key}"
                );
                names.push(name);
            }
            names.sort_unstable();
            assert!(
                messages.insert(key, names).is_none(),
                "{locale}: duplicate {key}"
            );
        }
        messages
    }

    #[test]
    fn credential_warning_tracks_both_stores() {
        use cuprum_core::nexus_auth::{GithubTokenStore, NexusKeyStore};

        let warning = include_str!("../../../locales/en.yml")
            .lines()
            .find_map(|line| line.strip_prefix("settings.credential_protection: "))
            .unwrap()
            .trim_matches('"');
        assert_eq!(warning, NexusKeyStore::protection_note());
        assert_eq!(warning, GithubTokenStore::protection_note());
    }

    #[test]
    fn languages_share_keys_and_named_placeholders() {
        let english = messages("en", include_str!("../../../locales/en.yml"));
        for (locale, source) in [
            ("ja", include_str!("../../../locales/ja.yml")),
            ("zh-CN", include_str!("../../../locales/zh-CN.yml")),
        ] {
            let translated = messages(locale, source);
            for key in english.keys().chain(translated.keys()) {
                assert_eq!(english.get(key), translated.get(key), "{locale}: {key}");
            }
        }
    }
}

use super::*;

fn local<'a>(name: &'a str, guid: Option<&'a str>, dll_stems: &[&'a str]) -> LocalMod<'a> {
    LocalMod {
        guid,
        dll_stems: dll_stems.to_vec(),
        name,
    }
}

#[test]
fn guid_match_ignores_case_and_braces() {
    let matcher = Matcher {
        guid: Some("{Starfi5h.ScavLib}".to_owned()),
        ..Matcher::default()
    };
    assert_eq!(
        matcher.matches(&local("ScavLib", Some("starfi5h.scavlib"), &[])),
        Some(MatchKind::Guid)
    );
    assert_eq!(matcher.matches(&local("ScavLib", None, &[])), None);
}

#[test]
fn dll_match_uses_stem_and_ignores_case() {
    let matcher = Matcher {
        dll: vec!["ScavLib".to_owned()],
        ..Matcher::default()
    };
    assert_eq!(
        matcher.matches(&local("Other", None, &["scavlib"])),
        Some(MatchKind::Dll)
    );
    assert_eq!(matcher.matches(&local("Other", None, &["Console"])), None);
}

#[test]
fn dll_match_strips_disabled_and_dll_suffixes() {
    let matcher = Matcher {
        dll: vec!["Foo".to_owned()],
        ..Matcher::default()
    };
    assert_eq!(
        matcher.matches(&local("Other", None, &["Foo.dll"])),
        Some(MatchKind::Dll)
    );
    assert_eq!(
        matcher.matches(&local("Other", None, &["FOO.DLL.DISABLED"])),
        Some(MatchKind::Dll)
    );

    let matcher = Matcher {
        dll: vec!["Foo.dll".to_owned()],
        ..Matcher::default()
    };
    assert_eq!(
        matcher.matches(&local("Other", None, &["Foo"])),
        Some(MatchKind::Dll)
    );
}

#[test]
fn dll_match_does_not_over_strip_suffixes() {
    let matcher = Matcher {
        dll: vec!["Foo".to_owned()],
        ..Matcher::default()
    };
    for stem in ["Foo.dll.dll", "Foo.dll.disabled.dll", "Foodll"] {
        assert_eq!(
            matcher.matches(&local("Other", None, &[stem])),
            None,
            "{stem} should not match Foo"
        );
    }
}

#[test]
fn name_key_does_not_strip_dll_suffix() {
    let matcher = Matcher {
        name: vec!["Foo.dll".to_owned()],
        ..Matcher::default()
    };
    assert_eq!(matcher.matches(&local("Foo", None, &[])), None);
}

#[test]
fn name_match_is_the_fallback() {
    let matcher = Matcher {
        guid: Some("Starfi5h.ScavLib".to_owned()),
        dll: vec!["ScavLib".to_owned()],
        name: vec!["Scav Lib".to_owned()],
    };
    assert_eq!(
        matcher.matches(&local("Scav Lib", None, &[])),
        Some(MatchKind::Name)
    );
    assert_eq!(
        matcher.matches(&local("Scav Lib", None, &["ScavLib"])),
        Some(MatchKind::Dll)
    );
    assert_eq!(
        matcher.matches(&local("Unrelated", None, &["Console"])),
        None
    );
}

#[test]
fn match_kinds_rank_from_guid_to_name() {
    assert!(MatchKind::Guid < MatchKind::Dll);
    assert!(MatchKind::Dll < MatchKind::Name);
}

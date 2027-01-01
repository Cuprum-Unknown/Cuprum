#![allow(
    clippy::unwrap_used,
    reason = "disposable retail installation fixtures"
)]
use super::*;
use crate::test_support::temp_dir;
use serde_json::json;

pub(in crate::hub) fn retail(game: &Path) -> PathBuf {
    let lang = game.join("CasualtiesUnknown_Data/Lang");
    fs::create_dir_all(&lang).unwrap();
    fs::write(game.join("CasualtiesUnknown.exe"), b"fixture").unwrap();
    fs::write(game.join("steam_appid.txt"), RETAIL).unwrap();
    fs::write(lang.join("EN.json"), sample("EN")).unwrap();
    lang
}

pub(in crate::hub) fn sample(name: &str) -> Vec<u8> {
    serde_json::to_vec(&json!({"name":name,"version":"1.0","main":{"a":"<>"},"other":{},
        "buildings":{},"moodles":{},"character":[{},{},{}],"notes":[[{"Item1":"a","Item2":"","Item3":""}]],
        "pdaNotes":[],"pauseQuotes":{},"extra":{"x":1}})).unwrap()
}

struct Fixture {
    hub: Hub,
    root: PathBuf,
    lang: PathBuf,
    input: PathBuf,
}
impl Fixture {
    fn new() -> Self {
        let root = temp_dir("retail-locale");
        let game = root.join("game");
        let lang = retail(&game);
        let mut hub = Hub::open_at(root.join("app"));
        hub.set_game_folder(&game).unwrap();
        let input = root.join("EN.json");
        fs::write(&input, sample("A")).unwrap();
        Self {
            hub,
            root,
            lang,
            input,
        }
    }
    fn install(&self) -> Localization {
        let plan = self.hub.plan_localization(&self.input, None).unwrap();
        assert!(!plan.path().exists());
        self.hub.apply_localization(&plan).unwrap();
        assert!(self.hub.apply_localization(&plan).is_err());
        self.hub
            .localizations()
            .unwrap()
            .into_iter()
            .find(|r| r.status == LocalizationStatus::Managed)
            .unwrap()
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.root).unwrap();
    }
}

#[test]
fn retail_only_no_profile_no_overwrite() {
    let f = Fixture::new();
    let a = f.install();
    let en = f.lang.join("EN.json");
    assert_eq!(fs::read(&en).unwrap(), sample("EN"));
    assert!(f.hub.desktop_profiles().unwrap().is_empty());
    let external = f
        .hub
        .localizations()
        .unwrap()
        .into_iter()
        .find(|r| r.file == "EN.json")
        .unwrap();
    assert!(f.hub.plan_remove_localization(&external).is_err());
    let mut bytes = b"\xef\xbb\xbf".to_vec();
    bytes.extend(sample("B"));
    fs::write(&f.input, &bytes).unwrap();
    let change = f.hub.plan_localization(&f.input, Some(&a)).unwrap();
    assert_eq!(change.path(), f.lang.join(&a.file));
    f.hub.apply_localization(&change).unwrap();
    assert_eq!(fs::read(change.path()).unwrap(), bytes);
    assert!(f.hub.plan_remove_localization(&a).is_err());
    let new = f
        .hub
        .localizations()
        .unwrap()
        .into_iter()
        .find(|r| r.file == a.file)
        .unwrap();
    let remove = f.hub.plan_remove_localization(&new).unwrap();
    f.hub.apply_localization(&remove).unwrap();
    assert!(!change.path().exists());
    assert_eq!(fs::read(en).unwrap(), sample("EN"));
    fs::write(f.root.join("game/steam_appid.txt"), "4576510").unwrap();
    assert!(f.hub.plan_localization(&f.input, None).is_err());
}

#[test]
fn changed_files_and_collision_are_preserved() {
    let f = Fixture::new();
    let plan = f.hub.plan_localization(&f.input, None).unwrap();
    fs::write(&f.input, sample("B")).unwrap();
    assert!(f.hub.apply_localization(&plan).is_err());
    fs::write(&f.input, sample("A")).unwrap();
    fs::write(plan.path(), b"external").unwrap();
    assert!(f.hub.apply_localization(&plan).is_err());
    assert_eq!(fs::read(plan.path()).unwrap(), b"external");
    fs::remove_file(plan.path()).unwrap();
    let row = f.install();
    let remove = f.hub.plan_remove_localization(&row).unwrap();
    fs::write(remove.path(), b"changed").unwrap();
    assert!(f.hub.apply_localization(&remove).is_err());
    assert!(
        f.hub
            .localizations()
            .unwrap()
            .iter()
            .any(|r| r.status == LocalizationStatus::Changed)
    );
    assert_eq!(fs::read(remove.path()).unwrap(), b"changed");
}

#[test]
fn invalid_shape_duplicate_and_baseline() {
    let en = language::parse(&sample("English")).unwrap();
    let mut v = en.clone();
    v["main"]["a"] = json!("missing token");
    v["version"] = json!("0.1");
    let info = language::inspect(&serde_json::to_vec(&v).unwrap(), Some(&en)).unwrap();
    assert_eq!(
        (info.translated, info.total, info.placeholder_changes),
        (2, 2, 1)
    );
    assert_ne!(info.version, info.baseline);
    let raw = v
        .to_string()
        .replace("missing token\"", "one\",\"a\":\"two\"");
    assert!(language::parse(raw.as_bytes()).is_err());
    for (key, value) in [
        ("character", json!([{}])),
        ("notes", json!([[]])),
        ("other", json!(null)),
        ("pauseQuotes", json!([])),
        ("forceUnifont", json!("true")),
    ] {
        let mut bad = en.clone();
        bad[key] = value;
        assert!(language::parse(&serde_json::to_vec(&bad).unwrap()).is_err());
    }
}

#[test]
fn intentional_blank_entries_require_presence_not_text() {
    let en = json!({
        "name": "English",
        "version": "1.1.0",
        "main": {"title": "Title"},
        "buildings": {"corpsedsc": ""},
        "moodles": {"hollowdsc": ""},
        "other": {},
        "character": [{"bark": ["hi", ""]}, {}, {}],
        "notes": [[{"Item1": "note", "Item2": "", "Item3": "experiment"}]],
        "pdaNotes": [{"Item1": "memo <>", "Item2": ""}],
        "pauseQuotes": {"normal": ["q1"]}
    });
    // Baseline itself and faithful official translation preserve intentional blanks -> 100%.
    let en_info = language::inspect(&serde_json::to_vec(&en).unwrap(), Some(&en)).unwrap();
    assert_eq!(
        (
            en_info.translated,
            en_info.total,
            en_info.placeholder_changes
        ),
        (8, 8, 0)
    );

    // Filling text into an intentionally blank EN key also counts as covered; adding an extra
    // placeholder token still reports a placeholder difference.
    let mut filled = en.clone();
    filled["buildings"]["corpsedsc"] = json!("补充描述");
    filled["moodles"]["hollowdsc"] = json!("异常 <>");
    let filled_info = language::inspect(&serde_json::to_vec(&filled).unwrap(), Some(&en)).unwrap();
    assert_eq!(
        (
            filled_info.translated,
            filled_info.total,
            filled_info.placeholder_changes
        ),
        (8, 8, 1)
    );

    // Dropping an intentionally blank key OR blanking a non-empty key must reduce coverage.
    let mut incomplete = en.clone();
    incomplete["buildings"]
        .as_object_mut()
        .unwrap()
        .remove("corpsedsc");
    incomplete["main"]["title"] = json!("   ");
    let inc_info = language::inspect(&serde_json::to_vec(&incomplete).unwrap(), Some(&en)).unwrap();
    assert_eq!(
        (
            inc_info.translated,
            inc_info.total,
            inc_info.placeholder_changes
        ),
        (6, 8, 0)
    );
}

#[test]
fn inspect_covers_character_notes_pda_and_pause_quotes() {
    let en = json!({
        "name": "English",
        "version": "1.1.0",
        "main": {"a": "hello <1>"},
        "buildings": {},
        "moodles": {},
        "other": {},
        "character": [
            {"greet": ["hi <1>", "yo"], "empty": []},
            {"hurt": ["ow"]},
            {"idle": [""]}
        ],
        "notes": [[
            {"Item1": "note1 <>", "Item2": "Sprites/x", "Item3": "experiment"},
            {"Item1": "note2", "Item2": "", "Item3": "milky"}
        ]],
        "pdaNotes": [
            {"Item1": "memo1 <>", "Item2": ""},
            {"Item1": "memo2", "Item2": ""}
        ],
        "pauseQuotes": {
            "normal": ["q1 <2>", "q2"],
            "empty_cat": []
        }
    });
    // Total: 1 (main) + 5 (character: 2+1+1+1) + 2 (notes) + 2 (pdaNotes) + 3 (pauseQuotes: 2+1) = 13.
    let full = language::inspect(&serde_json::to_vec(&en).unwrap(), Some(&en)).unwrap();
    assert_eq!(
        (full.translated, full.total, full.placeholder_changes),
        (13, 13, 0)
    );

    let mut partial = en.clone();
    // character[0]: drop second line of "greet" and omit "empty" key (-2 covered); alter placeholder in first line (+1 ph).
    partial["character"][0] = json!({"greet": ["你好"]});
    // character[1]: blank out non-empty line (-1 covered).
    partial["character"][1] = json!({"hurt": [" "]});
    // notes[0]: wipe non-empty Item2 on note1 (-1 covered); omit note2 (-1 covered).
    partial["notes"][0] = json!([{"Item1": "笔记1 <>", "Item2": "", "Item3": "experiment"}]);
    // pdaNotes: drop <> from memo1 (+1 ph); omit memo2 (-1 covered).
    partial["pdaNotes"] = json!([{"Item1": "备忘1", "Item2": ""}]);
    // pauseQuotes: drop <2> from q1 (+1 ph); drop q2 (-1 covered); omit empty_cat (-1 covered).
    partial["pauseQuotes"] = json!({"normal": ["暂停1"]});

    let info = language::inspect(&serde_json::to_vec(&partial).unwrap(), Some(&en)).unwrap();
    // Uncovered: greet[1], empty, hurt[0], note1, note2, memo2, q2, empty_cat = 8 -> 5/13 covered.
    // Placeholder diffs on covered entries: greet[0], memo1, q1 = 3.
    assert_eq!(
        (info.translated, info.total, info.placeholder_changes),
        (5, 13, 3)
    );
}

#[test]
fn interrupted_uninstall_restores_only_before_commit() {
    let f = Fixture::new();
    let row = f.install();
    let plan = f.hub.plan_remove_localization(&row).unwrap();
    let work = f
        .lang
        .join(format!(".{}.cuprum-0000000000000001", row.file));
    let receipt = f.hub.app_data.join("Localization-pending.json");
    let tx = json!({"attempt":1,"installation":plan.installation,"name":row.file,"before":plan.before,"after":null});
    for committed in [false, true] {
        fs::create_dir(&work).unwrap();
        fs::write(&receipt, tx.to_string()).unwrap();
        fs::rename(plan.path(), work.join("old")).unwrap();
        if committed {
            fs::write(f.hub.app_data.join("Localizations.json"), "{}").unwrap();
        }
        assert!(f.hub.launch_game().is_err());
        assert!(f.hub.preview_store_gc().is_err());
        f.hub.recover_joint_transaction().unwrap();
        assert_eq!(plan.path().exists(), !committed);
        assert!(!work.exists() && !receipt.exists());
    }
}

#[cfg(unix)]
#[test]
fn linked_lang_is_never_followed() {
    let f = Fixture::new();
    let moved = f.root.join("other");
    fs::rename(&f.lang, &moved).unwrap();
    std::os::unix::fs::symlink(&moved, &f.lang).unwrap();
    assert!(f.hub.plan_localization(&f.input, None).is_err());
}

#[test]
fn lock_and_language_variants_do_not_replace_each_other() {
    let f = Fixture::new();
    let row = f.install();
    let mut variant = language::parse(&sample("A")).unwrap();
    variant["main"]["a"] = json!("B");
    let bytes = serde_json::to_vec(&variant).unwrap();
    fs::write(&f.input, &bytes).unwrap();
    let update = f.hub.plan_localization(&f.input, Some(&row)).unwrap();
    let guard = f.hub.deployment_lock().unwrap();
    assert!(f.hub.apply_localization(&update).is_err());
    assert_eq!(fs::read(update.path()).unwrap(), sample("A"));
    drop(guard);
    f.hub.apply_localization(&update).unwrap();
    fs::write(&f.input, sample("A")).unwrap();
    let old = f.hub.plan_localization(&f.input, None).unwrap();
    f.hub.apply_localization(&old).unwrap();
    assert_ne!(update.path(), old.path());
    assert_eq!(fs::read(update.path()).unwrap(), bytes);
    assert_eq!(fs::read(old.path()).unwrap(), sample("A"));
    assert_eq!(f.hub.localizations().unwrap().len(), 3);
}

#[test]
fn interrupted_update_rejects_external_replacement_even_with_matching_bytes() {
    let f = Fixture::new();
    let row = f.install();
    fs::write(&f.input, sample("B")).unwrap();
    let plan = f.hub.plan_localization(&f.input, Some(&row)).unwrap();
    let work = f
        .lang
        .join(format!(".{}.cuprum-0000000000000001", row.file));
    let receipt = f.hub.app_data.join("Localization-pending.json");
    let tx = json!({"attempt":1,"installation":plan.installation,"name":row.file,"before":plan.before,"after":plan.after});
    fs::create_dir(&work).unwrap();
    fs::write(work.join("new"), sample("B")).unwrap();
    fs::write(&receipt, tx.to_string()).unwrap();
    fs::rename(plan.path(), work.join("old")).unwrap();
    fs::write(plan.path(), sample("B")).unwrap();
    assert!(f.hub.recover_joint_transaction().is_err());
    assert!(receipt.exists() && work.join("old").exists());
    fs::remove_file(plan.path()).unwrap();
    fs::hard_link(work.join("new"), plan.path()).unwrap();
    f.hub.recover_joint_transaction().unwrap();
    assert_eq!(fs::read(plan.path()).unwrap(), sample("A"));
    assert!(!receipt.exists() && !work.exists());
}

#[test]
#[ignore = "set CUPRUM_RETAIL_DIR to a local retail game, read only"]
fn scan_retail_installation() {
    let f = Fixture::new();
    let mut hub = Hub::open_at(f.root.join("scan"));
    hub.settings.game_path = std::env::var("CUPRUM_RETAIL_DIR").unwrap();
    let rows = hub.localizations().unwrap();
    let en = rows
        .iter()
        .find(|row| row.file == "EN.json")
        .unwrap()
        .language
        .as_ref()
        .unwrap();
    assert!(en.total > 0);
    println!(
        "EN {}, {} entries, {} readable files",
        en.version,
        en.total,
        rows.iter().filter(|row| row.language.is_ok()).count()
    );
    assert!(
        rows.iter()
            .all(|row| row.status == LocalizationStatus::External)
    );
}

#[test]
fn unjournaled_staging_does_not_block_or_become_owned() {
    let f = Fixture::new();
    let plan = f.hub.plan_localization(&f.input, None).unwrap();
    let previous = f
        .lang
        .join(format!(".{}.cuprum-0000000000000001", plan.target));
    fs::create_dir(&previous).unwrap();
    fs::write(previous.join("new"), b"partial").unwrap();
    f.hub.apply_localization(&plan).unwrap();
    assert_eq!(fs::read(previous.join("new")).unwrap(), b"partial");
    assert_eq!(fs::read(plan.path()).unwrap(), sample("A"));
}

#[test]
fn cur_localization_tracks_origin_updates_in_place_and_migrates_legacy_ledger() {
    let f = Fixture::new();
    let source = "cur:dodo23333/cu-chinese-wiki-translations";
    let mod_id = "cur.dodo23333.cu-chinese-wiki-translations";

    // 1. Legacy pre-provenance install (cur_source: None) with matching filename
    let legacy_file = f.root.join("wiki_translations_official.json");
    fs::write(&legacy_file, sample("V1")).unwrap();
    let manual = f.hub.plan_localization(&legacy_file, None).unwrap();
    f.hub.apply_localization(&manual).unwrap();
    let initial_slot = f
        .hub
        .localizations()
        .unwrap()
        .into_iter()
        .find(|r| r.status == LocalizationStatus::Managed)
        .unwrap();
    assert!(initial_slot.cur_source.is_none());

    // 2. Store v1 with identical bytes -> backfills cur_source/cur_version idempotently
    let v1_dir = f.root.join("cur-v1");
    fs::create_dir_all(v1_dir.join("lang")).unwrap();
    fs::write(v1_dir.join("lang/wiki_translations_official.json"), sample("V1")).unwrap();
    f.hub
        .store
        .import_dir_with_layout(&v1_dir, mod_id, "2.2.8", source, None, Some(2))
        .unwrap();
    f.hub
        .apply_cur_localization(mod_id, source, "2.2.8")
        .unwrap();
    // Re-applying identical version is idempotent
    f.hub
        .apply_cur_localization(mod_id, source, "2.2.8")
        .unwrap();

    let after_v1: Vec<_> = f
        .hub
        .localizations()
        .unwrap()
        .into_iter()
        .filter(|r| r.status == LocalizationStatus::Managed)
        .collect();
    assert_eq!(after_v1.len(), 1);
    assert_eq!(after_v1[0].file, initial_slot.file);
    assert_eq!(after_v1[0].cur_source.as_deref(), Some(source));
    assert_eq!(after_v1[0].cur_version.as_deref(), Some("2.2.8"));

    // 3. Upgrade to v2 -> replaces the exact same target slot in-place
    let v2_dir = f.root.join("cur-v2");
    fs::create_dir_all(v2_dir.join("lang")).unwrap();
    fs::write(v2_dir.join("lang/wiki_translations_official.json"), sample("V2")).unwrap();
    f.hub
        .store
        .import_dir_with_layout(&v2_dir, mod_id, "2.2.9", source, None, Some(2))
        .unwrap();
    f.hub
        .apply_cur_localization(mod_id, source, "2.2.9")
        .unwrap();

    let after_v2: Vec<_> = f
        .hub
        .localizations()
        .unwrap()
        .into_iter()
        .filter(|r| r.status == LocalizationStatus::Managed)
        .collect();
    assert_eq!(after_v2.len(), 1);
    assert_eq!(after_v2[0].file, initial_slot.file);
    assert_eq!(after_v2[0].cur_source.as_deref(), Some(source));
    assert_eq!(after_v2[0].cur_version.as_deref(), Some("2.2.9"));
    assert_eq!(fs::read(f.lang.join(&after_v2[0].file)).unwrap(), sample("V2"));
}

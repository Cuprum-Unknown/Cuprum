//! Static checks for the retail Language object. The original bytes stay untouched.
use super::{Result, invalid};
use serde::de::{Deserialize, Deserializer, Error, MapAccess, SeqAccess, Visitor};
use serde_json::Value;
use std::{collections::BTreeSet, fmt};

const DICTS: [&str; 4] = ["main", "buildings", "moodles", "other"];
const TUPLE_FIELDS: [&str; 3] = ["Item1", "Item2", "Item3"];

#[derive(Debug, Clone, Eq, PartialEq)]
pub struct LanguageInfo {
    pub name: String,
    pub version: String,
    pub baseline: String,
    pub translated: usize,
    pub total: usize,
    pub placeholder_changes: usize,
}

// Json.NET would silently overwrite a previous key. Check before building a Value.
struct Unique;

impl<'de> Deserialize<'de> for Unique {
    fn deserialize<D: Deserializer<'de>>(d: D) -> std::result::Result<Self, D::Error> {
        d.deserialize_any(Unique)
    }
}

impl<'de> Visitor<'de> for Unique {
    type Value = Unique;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("a JSON value")
    }
    fn visit_bool<E>(self, _: bool) -> std::result::Result<Unique, E> {
        Ok(self)
    }
    fn visit_i64<E>(self, _: i64) -> std::result::Result<Unique, E> {
        Ok(self)
    }
    fn visit_u64<E>(self, _: u64) -> std::result::Result<Unique, E> {
        Ok(self)
    }
    fn visit_f64<E>(self, _: f64) -> std::result::Result<Unique, E> {
        Ok(self)
    }
    fn visit_str<E>(self, _: &str) -> std::result::Result<Unique, E> {
        Ok(self)
    }
    fn visit_unit<E>(self) -> std::result::Result<Unique, E> {
        Ok(self)
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> std::result::Result<Unique, A::Error> {
        while seq.next_element::<Unique>()?.is_some() {}
        Ok(self)
    }
    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> std::result::Result<Unique, A::Error> {
        let mut seen = BTreeSet::new();
        while let Some(key) = map.next_key::<String>()? {
            if !seen.insert(key) {
                return Err(A::Error::custom("duplicate JSON key"));
            }
            map.next_value::<Unique>()?;
        }
        Ok(self)
    }
}

pub(super) fn check_unique(bytes: &[u8]) -> Result<()> {
    serde_json::from_slice::<Unique>(bytes)?;
    Ok(())
}

fn strings(value: &Value) -> bool {
    value
        .as_array()
        .is_some_and(|a| a.iter().all(Value::is_string))
}

fn tuple(value: &Value, count: usize) -> bool {
    TUPLE_FIELDS[..count]
        .iter()
        .all(|field| value[field].is_string())
}

fn check_arrays(value: &Value) -> Result<()> {
    let characters = value["character"]
        .as_array()
        .ok_or_else(|| invalid("Expected character array"))?;
    if characters.len() < 3
        || !characters
            .iter()
            .all(|c| c.as_object().is_some_and(|d| d.values().all(strings)))
    {
        return Err(invalid(
            "Expected three character dictionaries of string lists",
        ));
    }
    if !value["notes"].as_array().is_some_and(|groups| {
        groups.iter().all(|group| {
            group
                .as_array()
                .is_some_and(|a| !a.is_empty() && a.iter().all(|v| tuple(v, 3)))
        })
    }) || !value["pdaNotes"]
        .as_array()
        .is_some_and(|a| a.iter().all(|v| tuple(v, 2)))
    {
        return Err(invalid("Invalid notes or pdaNotes tuples"));
    }
    if !value["pauseQuotes"]
        .as_object()
        .is_some_and(|d| d.values().all(strings))
    {
        return Err(invalid("Expected pauseQuotes dictionary of string lists"));
    }
    Ok(())
}

pub(super) fn parse(bytes: &[u8]) -> Result<Value> {
    let bytes = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes);
    check_unique(bytes)?;
    let v: Value = serde_json::from_slice(bytes)?;
    let obj = v
        .as_object()
        .ok_or_else(|| invalid("Expected a language object"))?;
    for key in DICTS.into_iter().chain([
        "name",
        "version",
        "description",
        "forceUnifont",
        "character",
        "notes",
        "pdaNotes",
        "pauseQuotes",
    ]) {
        if obj.keys().any(|k| k != key && k.eq_ignore_ascii_case(key)) {
            return Err(invalid(format!("Ambiguous language field: {key}")));
        }
    }
    if !v["name"]
        .as_str()
        .is_some_and(crate::profiles::cupkg::valid_name)
        || ["description", "version"]
            .iter()
            .any(|k| obj.get(*k).is_some_and(|v| !v.is_string()))
        || obj.get("forceUnifont").is_some_and(|v| !v.is_boolean())
    {
        return Err(invalid("Invalid language metadata"));
    }
    for section in DICTS {
        if !v[section]
            .as_object()
            .is_some_and(|map| map.values().all(Value::is_string))
        {
            return Err(invalid(format!("Expected text dictionary: {section}")));
        }
    }
    check_arrays(&v)?;
    Ok(v)
}

fn tokens(text: &str) -> [usize; 3] {
    ["<>", "<1>", "<2>"].map(|token| text.matches(token).count())
}

fn check_string(target: Option<&Value>, baseline: &str, result: &mut LanguageInfo) {
    result.total += 1;
    // GetString returns the raw key name when absent, so intentionally blank EN entries remain in
    // total and count as covered whenever the target slot exists.
    if let Some(s) = target
        .and_then(Value::as_str)
        .filter(|s| baseline.trim().is_empty() || !s.trim().is_empty())
    {
        result.translated += 1;
        if tokens(s) != tokens(baseline) {
            result.placeholder_changes += 1;
        }
    }
}

fn check_list_map(
    target: Option<&serde_json::Map<String, Value>>,
    baseline: &serde_json::Map<String, Value>,
    result: &mut LanguageInfo,
) {
    for (key, en_list) in baseline {
        let Some(en_items) = en_list.as_array() else {
            continue;
        };
        let target_items = target.and_then(|m| m.get(key)).and_then(Value::as_array);
        if en_items.is_empty() {
            result.total += 1;
            if target_items.is_some() {
                result.translated += 1;
            }
            continue;
        }
        for (idx, en_text) in en_items.iter().enumerate() {
            check_string(
                target_items.and_then(|items| items.get(idx)),
                en_text.as_str().unwrap_or_default(),
                result,
            );
        }
    }
}

fn check_tuple(target: Option<&Value>, baseline: &Value, count: usize, result: &mut LanguageInfo) {
    result.total += 1;
    let Some(target) = target else {
        return;
    };
    let mut placeholder_diff = false;
    for field in &TUPLE_FIELDS[..count] {
        let en_text = baseline[field].as_str().unwrap_or_default();
        let Some(s) = target
            .get(*field)
            .and_then(Value::as_str)
            .filter(|s| en_text.trim().is_empty() || !s.trim().is_empty())
        else {
            return;
        };
        if tokens(s) != tokens(en_text) {
            placeholder_diff = true;
        }
    }
    result.translated += 1;
    if placeholder_diff {
        result.placeholder_changes += 1;
    }
}

pub(super) fn inspect(bytes: &[u8], en: Option<&Value>) -> Result<LanguageInfo> {
    let v = parse(bytes)?;
    let mut result = LanguageInfo {
        name: v["name"].as_str().unwrap_or_default().into(),
        version: v["version"].as_str().unwrap_or_default().into(),
        baseline: en
            .and_then(|b| b["version"].as_str())
            .unwrap_or_default()
            .into(),
        translated: 0,
        total: 0,
        placeholder_changes: 0,
    };
    let Some(en) = en else {
        return Ok(result);
    };
    for section in DICTS {
        if let Some(map) = en[section].as_object() {
            let target = v[section].as_object();
            for (key, text) in map {
                check_string(
                    target.and_then(|m| m.get(key)),
                    text.as_str().unwrap_or_default(),
                    &mut result,
                );
            }
        }
    }
    if let Some(en_chars) = en["character"].as_array() {
        let target_chars = v["character"].as_array();
        for (idx, en_char) in en_chars.iter().enumerate() {
            if let Some(en_map) = en_char.as_object() {
                check_list_map(
                    target_chars
                        .and_then(|a| a.get(idx))
                        .and_then(Value::as_object),
                    en_map,
                    &mut result,
                );
            }
        }
    }
    if let Some(en_groups) = en["notes"].as_array() {
        let target_groups = v["notes"].as_array();
        for (g_idx, en_group) in en_groups.iter().enumerate() {
            let Some(en_notes) = en_group.as_array() else {
                continue;
            };
            let target_notes = target_groups
                .and_then(|g| g.get(g_idx))
                .and_then(Value::as_array);
            for (n_idx, en_note) in en_notes.iter().enumerate() {
                check_tuple(
                    target_notes.and_then(|n| n.get(n_idx)),
                    en_note,
                    3,
                    &mut result,
                );
            }
        }
    }
    if let Some(en_pda) = en["pdaNotes"].as_array() {
        let target_pda = v["pdaNotes"].as_array();
        for (idx, en_note) in en_pda.iter().enumerate() {
            check_tuple(target_pda.and_then(|n| n.get(idx)), en_note, 2, &mut result);
        }
    }
    if let Some(en_quotes) = en["pauseQuotes"].as_object() {
        check_list_map(v["pauseQuotes"].as_object(), en_quotes, &mut result);
    }
    Ok(result)
}

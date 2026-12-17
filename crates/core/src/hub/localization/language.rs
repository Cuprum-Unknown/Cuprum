//! Static checks for the retail Language object. The original bytes stay untouched.
use super::{Result, invalid};
use serde::de::{Deserialize, Deserializer, Error, MapAccess, SeqAccess, Visitor};
use serde_json::Value;
use std::{collections::BTreeSet, fmt};

const DICTS: [&str; 4] = ["main", "buildings", "moodles", "other"];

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
    (1..=count).all(|i| value[format!("Item{i}")].is_string())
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
    for section in DICTS {
        if let Some(map) = en.and_then(|b| b[section].as_object()) {
            result.total += map.len();
            for (key, text) in map {
                if let Some(s) = v[section][key].as_str().filter(|s| !s.trim().is_empty()) {
                    result.translated += 1;
                    if tokens(s) != tokens(text.as_str().unwrap_or_default()) {
                        result.placeholder_changes += 1;
                    }
                }
            }
        }
    }
    Ok(result)
}

//! Match installed mod identity using GUID, DLL name, or display name.

use crate::catalogs::normalize_key;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum MatchKind {
    Guid,
    Dll,
    Name,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Matcher {
    pub guid: Option<String>,
    pub dll: Vec<String>,
    pub name: Vec<String>,
}

impl Matcher {
    pub fn is_empty(&self) -> bool {
        self.guid.is_none() && self.dll.is_empty() && self.name.is_empty()
    }

    pub fn matches(&self, local: &LocalMod<'_>) -> Option<MatchKind> {
        if let (Some(expected), Some(actual)) = (&self.guid, local.guid)
            && same_guid(expected, actual)
        {
            return Some(MatchKind::Guid);
        }
        let dll_hit = local
            .dll_stems
            .iter()
            .any(|stem| self.dll.iter().any(|name| same_dll(name, stem)));
        if dll_hit {
            return Some(MatchKind::Dll);
        }
        if self.name.iter().any(|name| same_key(name, local.name)) {
            return Some(MatchKind::Name);
        }
        None
    }
}

pub struct LocalMod<'a> {
    pub guid: Option<&'a str>,
    pub dll_stems: Vec<&'a str>,
    pub name: &'a str,
}

fn same_guid(left: &str, right: &str) -> bool {
    let left = normalize_guid(left);
    !left.is_empty() && left == normalize_guid(right)
}

pub(crate) fn normalize_guid(value: &str) -> String {
    value
        .trim()
        .trim_matches(|character| character == '{' || character == '}')
        .to_lowercase()
}

fn same_key(left: &str, right: &str) -> bool {
    let left = normalize_key(left);
    !left.is_empty() && left == normalize_key(right)
}

fn same_dll(left: &str, right: &str) -> bool {
    let left = dll_key(left);
    !left.is_empty() && left == dll_key(right)
}

fn dll_key(value: &str) -> String {
    let value = strip_suffix_ignore_ascii_case(value, ".disabled").unwrap_or(value);
    let value = strip_suffix_ignore_ascii_case(value, ".dll").unwrap_or(value);
    normalize_key(value)
}

fn strip_suffix_ignore_ascii_case<'a>(value: &'a str, suffix: &str) -> Option<&'a str> {
    let index = value.len().checked_sub(suffix.len())?;
    let tail = value.get(index..)?;
    if tail.eq_ignore_ascii_case(suffix) {
        Some(&value[..index])
    } else {
        None
    }
}

#[cfg(test)]
mod tests;

//! CUR dependency syntax and host capability versions.

use super::valid_id;
use crate::bridge::proto::{PROTO_MAJOR, PROTO_MINOR};

type Version = [u32; 3];

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
enum Operator {
    Eq,
    Lt,
    Le,
    Gt,
    Ge,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Dependency {
    raw: String,
    name_end: usize,
    clauses: Vec<(Operator, Version)>,
}

impl Dependency {
    pub(crate) fn parse(raw: &str) -> Option<Self> {
        let name_end = raw.find(['@', '=', '<', '>']).unwrap_or(raw.len());
        let (name, suffix) = raw.split_at(name_end);
        if !valid_id(name) && system_version(name).is_none() {
            return None;
        }
        let clauses = if suffix.is_empty() {
            Vec::new()
        } else if let Some(version) = suffix.strip_prefix('@') {
            vec![(Operator::Eq, numeric_version(version)?)]
        } else {
            suffix.split(',').map(comparison).collect::<Option<_>>()?
        };
        Some(Self {
            raw: raw.to_owned(),
            name_end,
            clauses,
        })
    }

    pub fn package(&self) -> &str {
        &self.raw[..self.name_end]
    }

    pub fn version_label(&self) -> &str {
        let suffix = &self.raw[self.name_end..];
        match suffix.strip_prefix('@').unwrap_or(suffix) {
            "" => "*",
            version => version,
        }
    }

    pub(crate) fn raw(&self) -> &str {
        &self.raw
    }

    pub(crate) fn matches(&self, name: &str, version: &str) -> bool {
        self.package() == name
            && numeric_version(version).is_some_and(|version| self.accepts(version))
    }

    pub(crate) fn system_match(&self) -> Option<(bool, String)> {
        let version = system_version(self.package())?;
        let [major, minor, patch] = version;
        Some((self.accepts(version), format!("{major}.{minor}.{patch}")))
    }

    fn accepts(&self, version: Version) -> bool {
        self.clauses.iter().all(|&(op, bound)| match op {
            Operator::Eq => version == bound,
            Operator::Lt => version < bound,
            Operator::Le => version <= bound,
            Operator::Gt => version > bound,
            Operator::Ge => version >= bound,
        })
    }
}

fn comparison(clause: &str) -> Option<(Operator, Version)> {
    [
        (">=", Operator::Ge),
        ("<=", Operator::Le),
        (">", Operator::Gt),
        ("<", Operator::Lt),
        ("=", Operator::Eq),
    ]
    .into_iter()
    .find_map(|(prefix, op)| Some((op, numeric_version(clause.strip_prefix(prefix)?)?)))
}

pub(super) fn numeric_version(value: &str) -> Option<Version> {
    let mut components = value.split('.');
    let mut number = || {
        let part = components.next()?;
        if !part.bytes().all(|byte| byte.is_ascii_digit())
            || (part.len() > 1 && part.starts_with('0'))
        {
            return None;
        }
        part.parse().ok()
    };
    let version = [number()?, number()?, number()?];
    components.next().is_none().then_some(version)
}

fn system_version(name: &str) -> Option<Version> {
    match name {
        "cuprum" => {
            let version = crate::version::HubVersion::parse(env!("CARGO_PKG_VERSION"))?;
            Some([version.major(), version.minor(), version.patch()])
        }
        "cuprum-bridge-protocol" => Some([PROTO_MAJOR.into(), PROTO_MINOR.into(), 0]),
        _ => None,
    }
}

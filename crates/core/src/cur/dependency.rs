//! CUR dependency syntax, package revision ordering, and host capability versions.

use super::valid_id;
use crate::bridge::proto::{PROTO_MAJOR, PROTO_MINOR};

type Version = [u32; 3];

/// Canonical CUR version consisting of upstream `major.minor.patch` and packaging `revision` (`pkgrel >= 1`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct CurVersion {
    pub major: u32,
    pub minor: u32,
    pub patch: u32,
    pub revision: u32,
}

impl CurVersion {
    pub fn upstream(self) -> Version {
        [self.major, self.minor, self.patch]
    }
}

/// Parses a canonical CUR version key: `"1.4.0"` (revision 1) or `"1.4.0-2"` (revision >= 2).
pub fn parse_version_key(value: &str) -> Option<CurVersion> {
    let (upstream, revision) = match value.split_once('-') {
        Some((base, rev)) => {
            let revision = parse_revision(rev)?;
            if revision < 2 {
                return None;
            }
            (base, revision)
        }
        None => (value, 1),
    };
    let [major, minor, patch] = numeric_version(upstream)?;
    Some(CurVersion {
        major,
        minor,
        patch,
        revision,
    })
}

/// Formats a canonical CUR version key (`"1.4.0"` for revision 1, `"1.4.0-2"` for revision > 1).
pub fn format_version_key(version: &str, revision: u32) -> String {
    if revision <= 1 {
        version.to_owned()
    } else {
        format!("{version}-{revision}")
    }
}

/// Compares two canonical CUR version keys by `(major, minor, patch, revision)`.
pub fn compare_versions(left: &str, right: &str) -> Option<std::cmp::Ordering> {
    Some(parse_version_key(left)?.cmp(&parse_version_key(right)?))
}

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
    exact_revision: Option<u32>,
    clauses: Vec<(Operator, Version)>,
}

impl Dependency {
    pub(crate) fn parse(raw: &str) -> Option<Self> {
        let name_end = raw.find(['@', '=', '<', '>']).unwrap_or(raw.len());
        let (name, suffix) = raw.split_at(name_end);
        let is_ts = thunderstore_package_name(name).is_some();
        let is_host = system_version(name).is_some() || name == "bepinex";
        if !valid_id(name) && !is_ts && !is_host {
            return None;
        }
        let (exact_revision, clauses) = if suffix.is_empty() {
            (None, Vec::new())
        } else if let Some(version) = suffix.strip_prefix('@') {
            if is_host || is_ts {
                (None, vec![(Operator::Eq, numeric_version(version)?)])
            } else {
                let parsed = parse_version_key(version)?;
                let rev = version.contains('-').then_some(parsed.revision);
                (rev, vec![(Operator::Eq, parsed.upstream())])
            }
        } else {
            (
                None,
                suffix.split(',').map(comparison).collect::<Option<_>>()?,
            )
        };
        Some(Self {
            raw: raw.to_owned(),
            name_end,
            exact_revision,
            clauses,
        })
    }

    pub fn package(&self) -> &str {
        &self.raw[..self.name_end]
    }

    pub fn is_bepinex(&self) -> bool {
        self.package() == "bepinex"
    }

    pub fn thunderstore_package(&self) -> Option<&str> {
        thunderstore_package_name(self.package())
    }

    pub fn matches_bepinex(&self, version: Option<Version>) -> Option<(bool, String)> {
        if !self.is_bepinex() {
            return None;
        }
        let Some(ver) = version else {
            return Some((false, "not installed".into()));
        };
        let [major, minor, patch] = ver;
        Some((self.accepts(ver), format!("{major}.{minor}.{patch}")))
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
        if let Some(ts_pkg) = self.thunderstore_package() {
            let candidate_pkg = name
                .strip_prefix(crate::thunderstore::SOURCE_PREFIX)
                .unwrap_or(name);
            if !ts_pkg.eq_ignore_ascii_case(candidate_pkg) {
                return false;
            }
            return numeric_version(version).is_some_and(|v| self.accepts(v));
        }
        if self.package() != name {
            return false;
        }
        let Some(parsed) = parse_version_key(version) else {
            return false;
        };
        if let Some(required_rev) = self.exact_revision
            && parsed.revision != required_rev
        {
            return false;
        }
        self.accepts(parsed.upstream())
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

fn parse_revision(value: &str) -> Option<u32> {
    if value.is_empty()
        || !value.bytes().all(|byte| byte.is_ascii_digit())
        || (value.len() > 1 && value.starts_with('0'))
    {
        return None;
    }
    value.parse().ok()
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

fn thunderstore_package_name(name: &str) -> Option<&str> {
    let pkg = name.strip_prefix(crate::thunderstore::SOURCE_PREFIX)?;
    crate::thunderstore::dependency(&format!("{pkg}-1.0.0")).map(|_| pkg)
}

/// Extracts a `[major, minor, patch]` triplet from a detected Mono BepInEx installation.
pub(crate) fn bepinex_version_triplet(status: &crate::install::Status) -> Option<Version> {
    if !status.complete || status.il2cpp {
        return None;
    }
    if let Some(ver) = status.version.as_deref() {
        let mut nums = ver
            .split(['.', '-', '+'])
            .take(3)
            .map(|part| part.parse::<u32>().ok());
        if let (Some(Some(maj)), Some(Some(min)), Some(Some(pat))) =
            (nums.next(), nums.next(), nums.next())
        {
            return Some([maj, min, pat]);
        }
    }
    status.major.map(|major| [u32::from(major), 0, 0])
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn orders_and_matches_pkgrel_revisions() {
        let v1 = parse_version_key("1.4.0").expect("rev 1");
        let v2 = parse_version_key("1.4.0-2").expect("rev 2");
        let v10 = parse_version_key("1.4.0-10").expect("rev 10");
        assert!(v1 < v2 && v2 < v10);
        assert!(parse_version_key("1.4.0-0").is_none());
        assert!(parse_version_key("1.4.0-1").is_none());
        assert!(parse_version_key("1.4.0-02").is_none());
        assert_eq!(format_version_key("1.4.0", 1), "1.4.0");
        assert_eq!(format_version_key("1.4.0", 2), "1.4.0-2");

        let range = Dependency::parse("cur:alice/mod>=1.4.0,<2.0.0").expect("range");
        assert!(range.matches("cur:alice/mod", "1.4.0"));
        assert!(range.matches("cur:alice/mod", "1.4.0-2"));

        let exact_upstream = Dependency::parse("cur:alice/mod@1.4.0").expect("exact upstream");
        assert!(exact_upstream.matches("cur:alice/mod", "1.4.0"));
        assert!(exact_upstream.matches("cur:alice/mod", "1.4.0-2"));

        let exact_rev = Dependency::parse("cur:alice/mod@1.4.0-2").expect("exact rev");
        assert!(!exact_rev.matches("cur:alice/mod", "1.4.0"));
        assert!(exact_rev.matches("cur:alice/mod", "1.4.0-2"));
    }
}

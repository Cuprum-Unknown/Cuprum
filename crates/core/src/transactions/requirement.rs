//! Exact transaction pins and versioned dependency requirements.

use crate::thunderstore;

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ExactRequirement {
    pub package: String,
    pub version: String,
}

impl ExactRequirement {
    pub fn parse(value: &str) -> Result<Self, String> {
        let (package, version) = if value.starts_with(crate::cur::PREFIX) {
            crate::cur::exact(value)
        } else {
            thunderstore::dependency(value)
        }
        .ok_or_else(|| format!("Invalid exact dependency: {value}"))?;
        Ok(Self {
            package: package.to_ascii_lowercase(),
            version: version.to_owned(),
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum DependencyRequirement {
    Exact(ExactRequirement),
    Cur(crate::cur::Dependency),
}

impl DependencyRequirement {
    pub fn package(&self) -> &str {
        match self {
            Self::Exact(requirement) => &requirement.package,
            Self::Cur(requirement) => requirement.package(),
        }
    }

    pub fn version_label(&self) -> &str {
        match self {
            Self::Exact(requirement) => &requirement.version,
            Self::Cur(requirement) => requirement.version_label(),
        }
    }

    pub fn matches(&self, package: &str, version: &str) -> bool {
        match self {
            Self::Exact(requirement) => {
                requirement.package == package && requirement.version == version
            }
            Self::Cur(requirement) => requirement.matches(package, version),
        }
    }

    pub(super) fn matches_provider(&self, provider: &ExactRequirement) -> bool {
        self.matches(&provider.package, &provider.version)
    }
}

impl std::fmt::Display for DependencyRequirement {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Exact(requirement) => {
                write!(f, "{}@{}", requirement.package, requirement.version)
            }
            Self::Cur(requirement) => f.write_str(requirement.raw()),
        }
    }
}

//! Validation for GitHub owner and repository names.

use std::error::Error;
use std::fmt;

const MAX_REPO_PART: usize = 100;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Repo {
    owner: String,
    name: String,
}

impl Repo {
    pub fn parse(value: &str) -> Result<Self, RepoError> {
        let mut parts = value.split('/');
        let owner = parts.next().ok_or(RepoError::NotSlug)?;
        let name = parts.next().ok_or(RepoError::NotSlug)?;
        if parts.next().is_some() {
            return Err(RepoError::NotSlug);
        }
        Ok(Self {
            owner: validate_part(owner)?.to_owned(),
            name: validate_part(name)?.to_owned(),
        })
    }

    pub fn owner(&self) -> &str {
        &self.owner
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn slug(&self) -> String {
        format!("{}/{}", self.owner, self.name)
    }
}

fn validate_part(part: &str) -> Result<&str, RepoError> {
    let allowed = part
        .chars()
        .all(|character| character.is_ascii_alphanumeric() || matches!(character, '-' | '_' | '.'));
    // Repo identifiers are pasted into api.github.com paths, so dots that could
    // walk the path are rejected instead of escaped.
    let tricky = part.contains("..") || part.to_ascii_lowercase().ends_with(".git");
    if part.is_empty()
        || part.len() > MAX_REPO_PART
        || !allowed
        || tricky
        || part.starts_with('.')
        || part.starts_with('-')
        || part.ends_with('.')
        || part.ends_with('-')
    {
        return Err(RepoError::BadPart);
    }
    Ok(part)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RepoError {
    NotSlug,
    BadPart,
}

impl fmt::Display for RepoError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotSlug => formatter.write_str("repository must be owner/name"),
            Self::BadPart => formatter.write_str("repository must use GitHub-safe characters"),
        }
    }
}

impl Error for RepoError {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repo_keeps_owner_and_name() {
        let repo = Repo::parse("starfi5h/ScavLib").expect("repo");
        assert_eq!(repo.owner(), "starfi5h");
        assert_eq!(repo.name(), "ScavLib");
        assert_eq!(repo.slug(), "starfi5h/ScavLib");
    }

    #[test]
    fn repo_rejects_path_tricks() {
        for value in [
            "",
            "owner",
            "owner/name/extra",
            "owner/..",
            "../name",
            "owner/-name",
            "owner/name.git",
            "owner/na me",
        ] {
            assert!(Repo::parse(value).is_err(), "{value} should be rejected");
        }
    }
}

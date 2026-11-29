//! GitHub release sources: manifest parsing, validation, matching and cache state. No network here.

mod cache;
mod manifest;
mod matching;
mod repo;
mod resolution;

pub use cache::{CachedSources, DEFAULT_MANIFEST_URL, SourceCache, SourceCacheError};
pub use manifest::{
    DEFAULT_SNAPSHOT_MAX_AGE_MINUTES, LoadError, ManifestError, SCHEMA_VERSION, SkippedEntry,
    SourceEntry, SourceManifest, load_manifest_optional, manifest_path,
};
pub(crate) use matching::normalize_guid;
pub use matching::{LocalMod, MatchKind, Matcher};
pub use repo::{Repo, RepoError};
pub use resolution::{
    MatchedEntry, ModResolution, SourceKind, SourceOption, best_match, default_source,
    effective_source, resolve_mod,
};

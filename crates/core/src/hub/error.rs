//! Errors exposed by the application facade.

use std::io;

use super::DeleteDrift;

use crate::bridge::server::BridgeError;
use crate::easytier::{ReleaseError, TunnelError};
use crate::launch::LaunchError;
use crate::metadata;
use crate::mods::{self, DependencyIssue, ModsError};
use crate::multiplayer::PortError;
use crate::network::NetworkError;
use crate::nexus::NexusError;
use crate::nexus_auth::KeyStoreError;
use crate::packages::PackageError;
use crate::paths::PathError;
use crate::profiles::ProfileError;
use crate::room::RoomError;
use crate::source_choice::ChoiceError;
use crate::sources;

#[derive(Debug)]
pub enum HubError {
    NoGameFolder,
    Path(PathError),
    Mods(ModsError),
    Profile(ProfileError),
    ProfileNotFound(String),
    Room(RoomError),
    Tunnel(TunnelError),
    Port(PortError),
    GamePort {
        expected: u16,
        reported: Option<u16>,
    },
    NoRoom,
    Elevation,
    EasyTier(ReleaseError),
    ManagedByProfile,
    DeleteDrift(Box<DeleteDrift>),
    Package(PackageError),
    Launch(LaunchError),
    MissingMetadataLink,
    UnsafeMetadataLink,
    UnsafeLink,
    OpenLink(io::Error),
    Bridge(BridgeError),
    Settings(io::Error),
    Network(NetworkError),
    Cache(metadata::MetadataCacheError),
    Nexus(NexusError),
    Credentials(KeyStoreError),
    MissingGithubToken,
    GithubTokenRejected,
    GithubResponse(String),
    Json(serde_json::Error),
    UnexpectedContent,
    NetworkUnavailable,
    Source(ChoiceError),
    Sources(sources::LoadError),
    SourceCache(sources::SourceCacheError),
    Dependencies(Vec<DependencyIssue>),
    Install(String),
    Plan(String),
    CupkgReleaseUnavailable(String),
    CupkgDependencyMismatch {
        release: String,
        missing: Vec<String>,
        extra: Vec<String>,
    },
    CurRegistry(String),
    DependencyResolution(crate::transactions::solver::SolveError),
    Cancelled,
    Apply(String),
    GameRunning,
    Github(String),
    Update(String),
    Io(io::Error),
}

impl std::fmt::Display for HubError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NoGameFolder => write!(
                formatter,
                "Choose the Casualties Unknown game folder first."
            ),
            Self::Path(error) => error.fmt(formatter),
            Self::Mods(error) => error.fmt(formatter),
            Self::Profile(error) => error.fmt(formatter),
            Self::ProfileNotFound(name) => {
                write!(formatter, "There is no profile named {name}.")
            }
            Self::Room(error) => error.fmt(formatter),
            Self::Tunnel(error) => error.fmt(formatter),
            Self::Port(error) => error.fmt(formatter),
            Self::GamePort { expected, reported } => match reported {
                Some(reported) => {
                    write!(
                        formatter,
                        "The game listens on port {reported} instead of {expected}."
                    )
                }
                None => write!(
                    formatter,
                    "The game did not report a listening port after hosting on port {expected}."
                ),
            },
            Self::NoRoom => formatter.write_str("Create or join a room first."),
            Self::Elevation => write!(
                formatter,
                "Cuprum cannot create the virtual network adapter. On Windows, restart Cuprum as administrator; on Linux, grant CAP_NET_ADMIN to the EasyTier core."
            ),
            Self::EasyTier(error) => error.fmt(formatter),
            Self::ManagedByProfile => write!(
                formatter,
                "This mod is deployed by a profile. Switch profiles instead of changing its files."
            ),
            Self::DeleteDrift(drift) => write!(
                formatter,
                "{} known file(s) in this mod have changed; confirm again to uninstall it.",
                drift.files().len()
            ),
            Self::Package(error) => error.fmt(formatter),
            Self::Launch(error) => error.fmt(formatter),
            Self::MissingMetadataLink => {
                write!(formatter, "This catalogue entry has no Nexus page link.")
            }
            Self::UnsafeMetadataLink => write!(
                formatter,
                "The catalogue link is not an HTTPS URL, so it was not opened."
            ),
            Self::UnsafeLink => write!(
                formatter,
                "The link is not an HTTPS URL, so it was not opened."
            ),
            Self::OpenLink(error) => write!(formatter, "Could not open the link: {error}"),
            Self::Bridge(error) => write!(formatter, "Bridge error: {error}"),
            Self::Settings(error) => write!(formatter, "Could not save settings: {error}"),
            Self::Network(error) => error.fmt(formatter),
            Self::Cache(error) => error.fmt(formatter),
            Self::Nexus(error) => error.fmt(formatter),
            Self::Credentials(error) => error.fmt(formatter),
            Self::MissingGithubToken => formatter.write_str(
                "No GitHub token is saved. Add one in Settings to raise the GitHub API rate limit.",
            ),
            Self::GithubTokenRejected => {
                formatter.write_str("GitHub rejected the token. Save a valid one in Settings.")
            }
            Self::GithubResponse(message) => {
                write!(
                    formatter,
                    "GitHub returned an unexpected response: {message}"
                )
            }
            Self::Json(error) => write!(
                formatter,
                "The community catalogue is not valid JSON: {error}"
            ),
            Self::UnexpectedContent => {
                write!(formatter, "The community catalogue is not valid UTF-8.")
            }
            Self::NetworkUnavailable => {
                write!(formatter, "The network client could not be created.")
            }
            Self::Source(error) => error.fmt(formatter),
            Self::Sources(error) => error.fmt(formatter),
            Self::SourceCache(error) => error.fmt(formatter),
            Self::Dependencies(issues) => {
                let labels = issues
                    .iter()
                    .map(|issue| match issue.kind {
                        mods::IssueKind::Missing => issue.name.clone(),
                        mods::IssueKind::Outdated => match issue.installed_version.as_deref() {
                            Some(installed) => format!("{} ({installed} installed)", issue.name),
                            None => issue.name.clone(),
                        },
                    })
                    .collect::<Vec<_>>();
                write!(
                    formatter,
                    "Install or update these mods first: {}.",
                    labels.join(", ")
                )
            }
            Self::Install(message) => write!(formatter, "Could not unpack the update: {message}"),
            Self::Plan(message) => write!(formatter, "The update cannot be installed: {message}"),
            Self::CupkgReleaseUnavailable(release) => {
                write!(
                    formatter,
                    "Thunderstore release unavailable for .cupkg: {release}"
                )
            }
            Self::CupkgDependencyMismatch {
                release,
                missing,
                extra,
            } => write!(
                formatter,
                "Thunderstore dependency mismatch for {release} (missing: [{}], extra: [{}])",
                missing.join(", "),
                extra.join(", ")
            ),
            Self::CurRegistry(message) => formatter.write_str(message),
            Self::DependencyResolution(error) => error.fmt(formatter),
            Self::Cancelled => formatter.write_str("Operation cancelled"),
            Self::Apply(message) => write!(formatter, "The update failed: {message}"),
            Self::GameRunning => {
                write!(
                    formatter,
                    "Close Casualties Unknown before changing mod files."
                )
            }
            Self::Github(message) => write!(formatter, "GitHub update failed: {message}"),
            Self::Update(message) => write!(formatter, "Could not prepare the update: {message}"),
            Self::Io(error) => write!(formatter, "I/O error: {error}"),
        }
    }
}

impl std::error::Error for HubError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::NoGameFolder | Self::UnexpectedContent | Self::NetworkUnavailable => None,
            Self::Source(error) => Some(error),
            Self::Sources(error) => Some(error),
            Self::SourceCache(error) => Some(error),
            Self::Path(error) => Some(error),
            Self::Mods(error) => Some(error),
            Self::Profile(error) => Some(error),
            Self::Room(error) => Some(error),
            Self::Tunnel(error) => Some(error),
            Self::Port(error) => Some(error),
            Self::GamePort { .. } | Self::NoRoom => None,
            Self::EasyTier(error) => Some(error),
            Self::ProfileNotFound(_)
            | Self::Elevation
            | Self::ManagedByProfile
            | Self::DeleteDrift(_) => None,
            Self::Package(error) => Some(error),
            Self::DependencyResolution(error) => Some(error),
            Self::Launch(error) => Some(error),
            Self::MissingMetadataLink | Self::UnsafeMetadataLink | Self::UnsafeLink => None,
            Self::OpenLink(error) => Some(error),
            Self::Bridge(error) => Some(error),
            Self::Settings(error) => Some(error),
            Self::Network(error) => Some(error),
            Self::Cache(error) => Some(error),
            Self::Nexus(error) => Some(error),
            Self::Credentials(error) => Some(error),
            Self::Json(error) => Some(error),
            Self::Io(error) => Some(error),
            Self::Dependencies(_)
            | Self::Install(_)
            | Self::Plan(_)
            | Self::CupkgReleaseUnavailable(_)
            | Self::CupkgDependencyMismatch { .. }
            | Self::CurRegistry(_)
            | Self::Cancelled
            | Self::Apply(_)
            | Self::GameRunning
            | Self::Github(_)
            | Self::Update(_)
            | Self::MissingGithubToken
            | Self::GithubTokenRejected
            | Self::GithubResponse(_) => None,
        }
    }
}

impl From<PathError> for HubError {
    fn from(error: PathError) -> Self {
        Self::Path(error)
    }
}

impl From<ModsError> for HubError {
    fn from(error: ModsError) -> Self {
        Self::Mods(error)
    }
}

impl From<LaunchError> for HubError {
    fn from(error: LaunchError) -> Self {
        Self::Launch(error)
    }
}

impl From<NetworkError> for HubError {
    fn from(error: NetworkError) -> Self {
        Self::Network(error)
    }
}

impl From<KeyStoreError> for HubError {
    fn from(error: KeyStoreError) -> Self {
        Self::Credentials(error)
    }
}

impl From<NexusError> for HubError {
    fn from(error: NexusError) -> Self {
        Self::Nexus(error)
    }
}

impl From<metadata::MetadataCacheError> for HubError {
    fn from(error: metadata::MetadataCacheError) -> Self {
        Self::Cache(error)
    }
}

impl From<ChoiceError> for HubError {
    fn from(error: ChoiceError) -> Self {
        Self::Source(error)
    }
}

impl From<sources::LoadError> for HubError {
    fn from(error: sources::LoadError) -> Self {
        Self::Sources(error)
    }
}

impl From<sources::SourceCacheError> for HubError {
    fn from(error: sources::SourceCacheError) -> Self {
        Self::SourceCache(error)
    }
}

impl From<serde_json::Error> for HubError {
    fn from(error: serde_json::Error) -> Self {
        Self::Json(error)
    }
}

impl From<RoomError> for HubError {
    fn from(error: RoomError) -> Self {
        Self::Room(error)
    }
}

impl From<TunnelError> for HubError {
    fn from(error: TunnelError) -> Self {
        Self::Tunnel(error)
    }
}

impl From<ReleaseError> for HubError {
    fn from(error: ReleaseError) -> Self {
        Self::EasyTier(error)
    }
}

impl From<PackageError> for HubError {
    fn from(error: PackageError) -> Self {
        Self::Package(error)
    }
}

impl From<ProfileError> for HubError {
    fn from(error: ProfileError) -> Self {
        Self::Profile(error)
    }
}

impl From<BridgeError> for HubError {
    fn from(error: BridgeError) -> Self {
        Self::Bridge(error)
    }
}

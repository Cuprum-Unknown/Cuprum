//! GitHub release checks and asset selection for the Hub.

use std::fs;
use std::path::{Path, PathBuf};

use super::{Hub, HubError, unique_download_dir};
use crate::github::{self, CheckFailure, RateLimit, ReleaseAsset, ReleaseInfo};
use crate::network::{DownloadProgress, Fetch, Network, NetworkError};
use crate::sources::Repo;

mod proxy;
use proxy::{GH_PROXY, proxy_url};

#[derive(Debug, Clone)]
pub enum CheckOutcome {
    Release(ReleaseInfo),
    Failure(CheckFailure),
}

const CHECK_MAX_BODY_BYTES: u64 = 1024 * 1024;
const GITHUB_API: &str = "api.github.com";

const GITHUB_HEADERS: [(&str, &str); 2] = [
    ("Accept", "application/vnd.github+json"),
    ("X-GitHub-Api-Version", "2022-11-28"),
];

impl Hub {
    pub fn github_token_saved(&self) -> bool {
        self.github_tokens.is_configured()
    }

    pub fn save_github_token(&mut self, token: &str) -> Result<(), HubError> {
        self.github_tokens.save(token)?;
        self.logs.activity("GitHub", "Personal GitHub token saved.");
        Ok(())
    }

    pub fn clear_github_token(&mut self) -> Result<(), HubError> {
        self.github_tokens.clear()?;
        self.logs
            .activity("GitHub", "Personal GitHub token cleared.");
        Ok(())
    }

    pub fn validate_github_token(&self) -> Result<RateLimit, HubError> {
        let network = Network::same_host(GITHUB_API)?;
        let token = self
            .github_tokens
            .load()
            .ok_or(HubError::MissingGithubToken)?;
        let authorization = format!("Bearer {token}");
        let headers = [
            ("Accept", "application/vnd.github+json"),
            ("X-GitHub-Api-Version", "2022-11-28"),
            ("Authorization", authorization.as_str()),
        ];
        let body = match network.get_with_headers(
            "https://api.github.com/rate_limit",
            &headers,
            CHECK_MAX_BODY_BYTES,
        ) {
            Ok(Fetch::Fetched { body, .. }) => body,
            Ok(Fetch::NotModified) => {
                return Err(HubError::GithubResponse(String::from(
                    "the rate endpoint answered 304",
                )));
            }
            Err(NetworkError::HttpStatus { status: 401, .. }) => {
                return Err(HubError::GithubTokenRejected);
            }
            Err(error) => return Err(HubError::Network(error)),
        };
        let text =
            String::from_utf8(body).map_err(|error| HubError::GithubResponse(error.to_string()))?;
        let limit = github::parse_rate_limit(&text)
            .map_err(|error| HubError::GithubResponse(error.to_string()))?;
        self.logs.activity(
            "GitHub",
            &format!(
                "Token accepted; {} of {} requests left.",
                limit.remaining, limit.limit
            ),
        );
        Ok(limit)
    }

    pub fn check_release(&self, repo: &Repo) -> Result<CheckOutcome, HubError> {
        match self.lookup_release(repo, self.settings.github_proxy_fallback)? {
            Ok(release) => Ok(CheckOutcome::Release(release)),
            Err(failure) => Ok(CheckOutcome::Failure(failure)),
        }
    }

    fn lookup_release(
        &self,
        repo: &Repo,
        allow_proxy: bool,
    ) -> Result<Result<ReleaseInfo, CheckFailure>, HubError> {
        let api = Network::same_host(GITHUB_API)?;
        let token = self.github_tokens.load();
        let root = format!(
            "https://{GITHUB_API}/repos/{}/{}/releases",
            repo.owner(),
            repo.name()
        );
        let latest = format!("{root}/latest");
        let list = format!("{root}?per_page=1");
        let (url, parse): (&str, ReleaseParser) = (&latest, github::parse_release);
        let direct = fetch_release(&api, token.as_deref(), url, parse);
        let (url, parse, direct) = match direct {
            Err(LookupError::Network(NetworkError::HttpStatus { status: 404, .. })) => (
                list.as_str(),
                github::parse_release_list as ReleaseParser,
                fetch_release(&api, token.as_deref(), &list, github::parse_release_list),
            ),
            result => (url, parse, result),
        };
        match direct {
            Err(LookupError::Network(error))
                if allow_proxy
                    && error.is_connection_failure()
                    && self.is_publicly_listed(repo) =>
            {
                self.logs.activity(
                    "GitHub",
                    "Release query: retrying anonymously through GH-Proxy.",
                );
                let proxy = Network::same_host(GH_PROXY)?;
                Ok(
                    fetch_release(&proxy, None, &proxy_url(url), parse).map_err(|proxy_error| {
                        CheckFailure::Network {
                            detail: format!(
                                "Release query failed. GitHub: {}; GH-Proxy: {}.",
                                error.without_url_parameters(),
                                proxy_error.failure().summary()
                            ),
                        }
                    }),
                )
            }
            result => Ok(result.map_err(LookupError::failure)),
        }
    }

    pub fn download_github_asset(
        &self,
        repo: &Repo,
        requested: Option<&str>,
        destination: &Path,
    ) -> Result<PathBuf, HubError> {
        self.download_github_asset_with_progress(repo, requested, destination, &mut |_| {})
    }

    pub fn download_github_asset_with_progress(
        &self,
        repo: &Repo,
        requested: Option<&str>,
        destination: &Path,
        progress: &mut dyn FnMut(DownloadProgress),
    ) -> Result<PathBuf, HubError> {
        let release = self.lookup_release(repo, false)?.map_err(|failure| {
            let detail = if matches!(failure, CheckFailure::Network { .. }) {
                " Try importing the downloaded file manually."
            } else {
                ""
            };
            HubError::Github(format!("Release query: {}{detail}", failure.summary()))
        })?;
        let asset = select_github_asset(&release.assets, requested).ok_or_else(|| {
            HubError::Github(match requested {
                Some(name) => format!("release has no asset named {name}"),
                None => String::from("release has no zip, 7z, rar or DLL asset"),
            })
        })?;
        let fallback = match requested {
            Some(name) if !asset.name.eq_ignore_ascii_case(name) => Some(name),
            _ => None,
        };
        let name = safe_asset_name(&asset.name)
            .ok_or_else(|| HubError::Github(String::from("release asset has an unsafe name")))?;
        let network = self.network.as_ref().ok_or(HubError::NetworkUnavailable)?;
        let target_dir = unique_download_dir(destination)?;
        let target = target_dir.join(&name);
        if let Err(error) =
            self.transfer_github_asset(network, repo, &release.tag, asset, &target, progress)
        {
            let _ = fs::remove_dir_all(&target_dir);
            return Err(error);
        }
        self.logs.activity(
            "GitHub",
            &format!("Downloaded {} to {}.", asset.name, target.display()),
        );
        if let Some(name) = fallback {
            self.logs.activity(
                "GitHub",
                &format!("Pinned asset {name} is missing; used {}.", asset.name),
            );
        }
        Ok(target)
    }
}

fn select_github_asset<'a>(
    assets: &'a [ReleaseAsset],
    requested: Option<&str>,
) -> Option<&'a ReleaseAsset> {
    let Some(name) = requested else {
        return assets.iter().find(|asset| is_installable_name(&asset.name));
    };
    if let Some(asset) = assets
        .iter()
        .find(|asset| asset.name.eq_ignore_ascii_case(name))
    {
        return Some(asset);
    }
    let shape = asset_shape(name);
    let mut matches = assets
        .iter()
        .filter(|asset| is_installable_name(&asset.name) && asset_shape(&asset.name) == shape);
    let first = matches.next()?;
    if matches.next().is_some() {
        return None;
    }
    Some(first)
}

fn asset_shape(name: &str) -> String {
    let mut shape = String::with_capacity(name.len());
    let mut chars = name.chars().peekable();
    while let Some(ch) = chars.next() {
        if !ch.is_ascii_digit() {
            shape.push(ch.to_ascii_lowercase());
            continue;
        }
        shape.push('#');
        while let Some(next) = chars.peek().copied() {
            if next.is_ascii_digit() {
                chars.next();
                continue;
            }
            if next == '.' {
                let mut lookahead = chars.clone();
                lookahead.next();
                if matches!(lookahead.peek(), Some(next) if next.is_ascii_digit()) {
                    chars.next();
                    continue;
                }
            }
            break;
        }
    }
    shape
}

fn is_installable_name(name: &str) -> bool {
    matches!(
        Path::new(name)
            .extension()
            .and_then(|extension| extension.to_str())
            .map(|extension| extension.to_ascii_lowercase())
            .as_deref(),
        Some("zip" | "7z" | "rar" | "dll")
    )
}

fn safe_asset_name(name: &str) -> Option<String> {
    if name.is_empty()
        || name.chars().count() > 200
        || name.contains('/')
        || name.contains('\\')
        || name.contains("..")
        || name.chars().any(char::is_control)
    {
        return None;
    }
    let file_name = Path::new(name).file_name()?.to_str()?;
    if file_name.is_empty() {
        None
    } else {
        Some(file_name.to_string())
    }
}

type ReleaseParser = fn(&str) -> Result<ReleaseInfo, github::ReleaseError>;

enum LookupError {
    Network(NetworkError),
    Response(CheckFailure),
}

impl LookupError {
    fn failure(self) -> CheckFailure {
        match self {
            Self::Network(NetworkError::HttpStatus { status, .. }) => {
                CheckFailure::from_status(status, None)
            }
            Self::Network(error) => CheckFailure::Network {
                detail: error.without_url_parameters().to_string(),
            },
            Self::Response(failure) => failure,
        }
    }
}

fn fetch_release(
    network: &Network,
    token: Option<&str>,
    url: &str,
    parse: ReleaseParser,
) -> Result<ReleaseInfo, LookupError> {
    let body = fetch_json(network, token, url)?;
    match parse(&body) {
        Ok(release) => Ok(release),
        Err(github::ReleaseError::NoReleases) => Err(LookupError::Response(CheckFailure::Missing)),
        Err(error) => Err(LookupError::Response(CheckFailure::Unreadable {
            detail: error.to_string(),
        })),
    }
}

fn fetch_json(network: &Network, token: Option<&str>, url: &str) -> Result<String, LookupError> {
    let authorization = token.map(|token| format!("Bearer {token}"));
    let mut headers = GITHUB_HEADERS.to_vec();
    if let Some(value) = authorization.as_deref() {
        headers.push(("Authorization", value));
    }
    match network.get_with_headers(url, &headers, CHECK_MAX_BODY_BYTES) {
        Ok(Fetch::Fetched { body, .. }) => String::from_utf8(body).map_err(|error| {
            LookupError::Response(CheckFailure::Unreadable {
                detail: error.to_string(),
            })
        }),
        Ok(Fetch::NotModified) => Err(LookupError::Response(CheckFailure::Unreadable {
            detail: String::from("GitHub answered with an unexpected 304."),
        })),
        Err(error) => Err(LookupError::Network(error)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn release_asset(name: &str) -> ReleaseAsset {
        ReleaseAsset {
            name: name.to_string(),
            download_url: format!("https://example.invalid/{name}"),
            size: 0,
            sha256: None,
        }
    }

    #[test]
    fn prefers_the_exact_asset_by_name() {
        let assets = vec![
            release_asset("Mod-1.1.0.zip"),
            release_asset("Mod-1.0.0.zip"),
        ];
        let selected = select_github_asset(&assets, Some("Mod-1.0.0.zip")).unwrap();
        assert_eq!(selected.name.as_str(), "Mod-1.0.0.zip");
    }

    #[test]
    fn falls_back_to_a_single_version_renamed_asset() {
        let assets = vec![release_asset(
            "MPMod_5.5.4_fullgame1.0.2_bepinex5.4.23.5.zip",
        )];
        let selected = select_github_asset(
            &assets,
            Some("MPMod_5.5.3_fullgame1.0.2_bepinex5.4.23.5.zip"),
        )
        .unwrap();
        assert_eq!(
            selected.name.as_str(),
            "MPMod_5.5.4_fullgame1.0.2_bepinex5.4.23.5.zip"
        );
    }

    #[test]
    fn refuses_to_guess_between_version_equivalent_assets() {
        let assets = vec![
            release_asset("Mod-1.1.0.zip"),
            release_asset("Mod-1.2.0.zip"),
        ];
        assert!(select_github_asset(&assets, Some("Mod-1.0.0.zip")).is_none());
    }

    #[test]
    fn does_not_fall_back_to_a_different_asset_shape() {
        let assets = vec![release_asset("Other-1.1.0.zip")];
        assert!(select_github_asset(&assets, Some("Mod-1.0.0.zip")).is_none());
    }
}

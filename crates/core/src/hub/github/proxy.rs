//! Anonymous fallback for public GitHub Release resources.

use std::path::Path;
use std::time::Duration;

use super::{GITHUB_API, Hub, HubError, ReleaseAsset, Repo, fetch_release, github};
use crate::install;
use crate::network::{DownloadProgress, Network};

pub(super) const GH_PROXY: &str = "gh-proxy.org";

impl Hub {
    pub(super) fn is_publicly_listed(&self, repo: &Repo) -> bool {
        self.sources_cache.load().is_some_and(|cached| {
            cached
                .manifest
                .entries
                .iter()
                .any(|entry| entry.repo.slug().eq_ignore_ascii_case(&repo.slug()))
        })
    }

    pub(super) fn transfer_github_asset(
        &self,
        network: &Network,
        repo: &Repo,
        tag: &str,
        asset: &ReleaseAsset,
        target: &Path,
        progress: &mut dyn FnMut(DownloadProgress),
    ) -> Result<(), HubError> {
        let mut download = |network: &Network, url: &str| {
            network.download_with_timeout_progress(
                url,
                target,
                install::MAX_ARCHIVE_BYTES,
                Duration::from_secs(300),
                progress,
            )
        };
        match download(network, &asset.download_url) {
            Ok(_) => return Ok(()),
            Err(error) if self.settings.github_proxy_fallback && error.is_connection_failure() => {
                self.logs.activity(
                    "GitHub",
                    "Asset download: retrying anonymously through GH-Proxy.",
                );
            }
            Err(error) => {
                self.logs
                    .activity("GitHub", "Asset download failed via GitHub.");
                return Err(HubError::Network(error.without_url_parameters()));
            }
        }
        let sha256 = asset.sha256.as_deref().ok_or_else(|| HubError::Github(String::from(
            "GH-Proxy download needs a SHA-256 digest from GitHub. Try importing the file manually.",
        )))?;
        let url = proxy_asset_url(repo, tag, asset).ok_or_else(|| {
            HubError::Github(String::from(
                "The Release asset URL does not match the selected repository, tag and filename.",
            ))
        })?;
        if self.github_tokens.is_configured() {
            verify_public_asset(repo, tag, asset)?;
        }
        let proxy = Network::same_host(GH_PROXY)?;
        download(&proxy, &url).map_err(|error| {
            HubError::Github(format!(
                "Asset download via GH-Proxy: {}",
                error.without_url_parameters(),
            ))
        })?;
        install::verify_sha256(target, sha256)
            .map_err(|error| HubError::Github(format!("GH-Proxy asset verification: {error}")))
    }
}

fn verify_public_asset(repo: &Repo, tag: &str, asset: &ReleaseAsset) -> Result<(), HubError> {
    let mut url = reqwest::Url::parse("https://api.github.com")
        .map_err(|error| HubError::Github(error.to_string()))?;
    url.path_segments_mut()
        .map_err(|()| {
            HubError::Github(String::from("Unable to build the GitHub Release endpoint"))
        })?
        .extend(["repos", repo.owner(), repo.name(), "releases", "tags", tag]);
    let api = Network::same_host(GITHUB_API)?;
    let public =
        fetch_release(&api, None, url.as_str(), github::parse_release).is_ok_and(|release| {
            release.tag == tag
                && release.assets.iter().any(|candidate| {
                    candidate.name == asset.name && candidate.sha256 == asset.sha256
                })
        });
    if !public {
        return Err(HubError::Github(String::from(
            "GitHub did not confirm this asset is public. Try importing the file manually.",
        )));
    }
    Ok(())
}

pub(super) fn proxy_url(url: &str) -> String {
    format!("https://{GH_PROXY}/{url}")
}

fn proxy_asset_url(repo: &Repo, tag: &str, asset: &ReleaseAsset) -> Option<String> {
    let url = reqwest::Url::parse(&asset.download_url).ok()?;
    let mut expected = reqwest::Url::parse("https://github.com").ok()?;
    expected.path_segments_mut().ok()?.extend([
        repo.owner(),
        repo.name(),
        "releases",
        "download",
        tag,
        asset.name.as_str(),
    ]);
    let mut actual = url.path_segments()?;
    if !actual.next()?.eq_ignore_ascii_case(repo.owner())
        || !actual.next()?.eq_ignore_ascii_case(repo.name())
        || !actual.eq(expected.path_segments()?.skip(2))
        || url.scheme() != "https"
        || url.host_str() != Some("github.com")
        || url.port().is_some()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
    {
        return None;
    }
    Some(proxy_url(url.as_str()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn proxy_accepts_only_the_selected_release_asset() {
        let repo = Repo::parse("owner/repo").unwrap();
        let mut asset = ReleaseAsset {
            name: "my mod.zip".into(),
            download_url: String::new(),
            size: 0,
            sha256: None,
        };
        let url = "https://github.com/Owner/Repo/releases/download/v1/my%20mod.zip";
        asset.download_url = url.into();
        assert_eq!(proxy_asset_url(&repo, "v1", &asset), Some(proxy_url(url)));
        assert!(proxy_asset_url(&repo, "v2", &asset).is_none());
        asset.download_url = format!("{url}?token=secret");
        assert!(proxy_asset_url(&repo, "v1", &asset).is_none());
        asset.download_url = url.replace("github.com", "github.com.example.invalid");
        assert!(proxy_asset_url(&repo, "v1", &asset).is_none());
    }
}

//! Optional anonymous fallback for pinned public GitHub release archives.

use super::{DownloadProgress, Network, NetworkError, Path, Url, io};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

pub(crate) const GH_PROXY: &str = "gh-proxy.org";

pub(crate) struct ReleaseAsset<'a> {
    pub url: &'a str,
    pub sha256: &'a str,
}

impl Network {
    pub(crate) fn with_github_proxy(mut self, enabled: bool) -> Self {
        self.github_proxy = enabled;
        self
    }

    // Each caller verifies the pinned digest before opening the downloaded archive.
    pub(crate) fn download_release(
        &self,
        asset: ReleaseAsset<'_>,
        destination: &Path,
        max_bytes: u64,
        timeout: Duration,
        progress: &mut dyn FnMut(DownloadProgress),
        cancel: Option<&AtomicBool>,
    ) -> Result<u64, NetworkError> {
        let mut download = |network: &Self, url: &str| {
            network.download_with_timeout_control(
                url,
                destination,
                max_bytes,
                timeout,
                progress,
                cancel,
            )
        };
        let direct = download(self, asset.url);
        fallback(direct, self.github_proxy, &asset, cancel, |url| {
            download(&Self::same_host_direct(GH_PROXY)?, url)
                .map_err(NetworkError::without_url_parameters)
        })
    }
}

const PROXY_RELEASE_EXTENSIONS: &[&str] = &[
    ".zip", ".7z", ".rar", ".dll", ".json", ".cfg", ".toml", ".png", ".ogg", ".wav",
];

fn fallback(
    direct: Result<u64, NetworkError>,
    enabled: bool,
    asset: &ReleaseAsset<'_>,
    cancel: Option<&AtomicBool>,
    retry: impl FnOnce(&str) -> Result<u64, NetworkError>,
) -> Result<u64, NetworkError> {
    let Err(error) = direct else { return direct };
    if !enabled
        || cancel.is_some_and(|flag| flag.load(Ordering::Relaxed))
        || !connection_failure(&error)
        || !asset.public_release_asset()
    {
        return Err(error);
    }
    // Never forward a CDN redirect (it may contain signed parameters) or API headers.
    retry(&format!("https://{GH_PROXY}/{}", asset.url))
}

impl ReleaseAsset<'_> {
    fn public_release_asset(&self) -> bool {
        if self.sha256.len() != 64 || !self.sha256.bytes().all(|b| b.is_ascii_hexdigit()) {
            return false;
        }
        let Ok(url) = Url::parse(self.url) else {
            return false;
        };
        if url.as_str() != self.url
            || !self.url.starts_with("https://github.com/")
            || url.query().is_some()
            || url.fragment().is_some()
        {
            return false;
        }
        let parts: Vec<_> = url.path().split('/').collect();
        let ["", owner, repo, "releases", "download", tag, file] = parts.as_slice() else {
            return false;
        };
        let lower_file = file.to_ascii_lowercase();
        crate::sources::Repo::parse(&format!("{owner}/{repo}")).is_ok()
            && !tag.is_empty()
            && PROXY_RELEASE_EXTENSIONS
                .iter()
                .any(|ext| lower_file.ends_with(ext))
            && ![tag, file].iter().any(|part| {
                let lower = part.to_ascii_lowercase();
                ["%2f", "%5c", "%3f", "%23", "%25", "%00", "%0d", "%0a"]
                    .iter()
                    .any(|escape| lower.contains(escape))
            })
    }
}

fn connection_failure(error: &NetworkError) -> bool {
    let source: &(dyn std::error::Error + 'static) = match error {
        NetworkError::Request(error) if error.is_redirect() => return false,
        NetworkError::Request(error) => error.as_ref(),
        NetworkError::Read { source, .. } => source,
        _ => return false,
    };
    let mut cause = Some(source);
    while let Some(error) = cause {
        if error
            .downcast_ref::<reqwest::Error>()
            .is_some_and(reqwest::Error::is_timeout)
            || error.to_string() == "dns error"
            || error.downcast_ref::<io::Error>().is_some_and(|error| {
                matches!(
                    error.kind(),
                    io::ErrorKind::ConnectionRefused
                        | io::ErrorKind::ConnectionReset
                        | io::ErrorKind::ConnectionAborted
                        | io::ErrorKind::HostUnreachable
                        | io::ErrorKind::NetworkUnreachable
                        | io::ErrorKind::TimedOut
                )
            })
        {
            return true;
        }
        cause = error.source();
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    const ASSET: ReleaseAsset<'static> = ReleaseAsset {
        url: "https://github.com/owner/repo/releases/download/v1.0/demo.zip",
        sha256: "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef",
    };

    fn disconnected() -> NetworkError {
        NetworkError::Read {
            url: "https://release-assets.githubusercontent.com/id?signature=private".into(),
            source: io::ErrorKind::ConnectionReset.into(),
        }
    }

    #[test]
    fn retry_uses_only_the_original_public_url_and_propagates_the_result() {
        let result = fallback(Err(disconnected()), true, &ASSET, None, |url| {
            assert_eq!(url, format!("https://gh-proxy.org/{}", ASSET.url));
            Ok(42)
        });
        assert!(matches!(result, Ok(42)));
        let failed = fallback(Err(disconnected()), true, &ASSET, None, |_| {
            Err(disconnected())
        });
        assert!(matches!(failed, Err(NetworkError::Read { .. })));
    }

    #[test]
    fn success_disabled_cancelled_and_policy_errors_never_retry() {
        let unexpected = |_: &str| -> Result<u64, NetworkError> { panic!("unexpected retry") };
        assert!(matches!(
            fallback(Ok(1), true, &ASSET, None, unexpected),
            Ok(1)
        ));
        assert!(fallback(Err(disconnected()), false, &ASSET, None, unexpected).is_err());
        let cancelled = AtomicBool::new(true);
        assert!(
            fallback(
                Err(disconnected()),
                true,
                &ASSET,
                Some(&cancelled),
                unexpected
            )
            .is_err()
        );
        for error in [
            NetworkError::HttpStatus {
                url: ASSET.url.into(),
                status: 403,
            },
            NetworkError::HttpStatus {
                url: ASSET.url.into(),
                status: 429,
            },
            NetworkError::HttpStatus {
                url: ASSET.url.into(),
                status: 503,
            },
            NetworkError::TooLarge {
                url: ASSET.url.into(),
                limit: 1,
            },
            NetworkError::Io {
                path: "archive".into(),
                source: io::ErrorKind::TimedOut.into(),
            },
            NetworkError::Read {
                url: ASSET.url.into(),
                source: io::ErrorKind::Interrupted.into(),
            },
        ] {
            assert!(fallback(Err(error), true, &ASSET, None, unexpected).is_err());
        }
    }

    #[test]
    #[ignore = "downloads the pinned public BepInEx LTS ZIP from gh-proxy.org"]
    fn live_github_proxy_after_connection_refused() -> Result<(), Box<dyn std::error::Error>> {
        let mut network = Network::new()?.with_github_proxy(true);
        let loopback = std::net::TcpListener::bind("127.0.0.1:0")?;
        network.client = reqwest::blocking::Client::builder()
            .no_proxy()
            .resolve("github.com", loopback.local_addr()?)
            .build()?;
        drop(loopback);
        let dir = crate::test_support::temp_dir("github-proxy");
        let pinned = crate::install::LTS;
        let path = dir.join(pinned.file_name);
        let mut received = 0;
        let result = network.download_release(
            ReleaseAsset {
                url: pinned.url,
                sha256: pinned.sha256,
            },
            &path,
            crate::install::MAX_ARCHIVE_BYTES,
            Duration::from_secs(30),
            &mut |p| received = p.written,
            None,
        );
        let verified = crate::install::verify_sha256(&path, pinned.sha256);
        std::fs::remove_dir_all(dir)?;
        assert_eq!(result?, received);
        verified?;
        Ok(())
    }

    #[test]
    fn only_pinned_public_release_assets_are_eligible() {
        assert!(ASSET.public_release_asset());
        for ok_url in [
            "https://github.com/zxq2001/GrayplanetsDelight/releases/download/v2.2.0/GrayplanetsDelight.dll",
            "https://github.com/owner/repo/releases/download/v1.0/pack.7z",
            "https://github.com/owner/repo/releases/download/v1.0/pack.rar",
            "https://github.com/owner/repo/releases/download/v1.0/zh-CN.json",
        ] {
            assert!(
                ReleaseAsset {
                    url: ok_url,
                    ..ASSET
                }
                .public_release_asset(),
                "{ok_url}"
            );
        }
        for sha256 in ["", "1234", &"x".repeat(64)] {
            assert!(!ReleaseAsset { sha256, ..ASSET }.public_release_asset());
        }
        for url in [
            "http://github.com/a/b/releases/download/v1/app.zip",
            "https://github.com.evil/a/b/releases/download/v1/app.zip",
            "https://user:pass@github.com/a/b/releases/download/v1/app.zip",
            "https://github.com:8443/a/b/releases/download/v1/app.zip",
            "https://api.github.com/repos/a/b/releases/latest",
            "https://raw.githubusercontent.com/a/b/main/index.json",
            "https://github.com/a/b/releases/download/v1/app.zip?token=private",
            "https://github.com/a/b/releases/download/v1/app.zip#part",
            "https://github.com/a/b/releases/download/v1/app%3ftoken.zip",
            "https://github.com/a/b/releases/download/v1/..%2Fapp.zip",
            "https://github.com/a/b/releases/download/v1/app.exe",
            "https://github.com/a/b/archive/main.zip",
            crate::install::EXPERIMENTAL.url,
        ] {
            assert!(
                !ReleaseAsset { url, ..ASSET }.public_release_asset(),
                "{url}"
            );
        }
    }
}

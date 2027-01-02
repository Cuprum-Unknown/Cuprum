//! Optional anonymous GH-Proxy-first routing for pinned public GitHub release archives
//! and public `raw.githubusercontent.com` assets.

use super::{DownloadProgress, Fetch, Network, NetworkError, Path, Url, io};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

pub(crate) const GH_PROXY: &str = "gh-proxy.org";

pub(crate) struct ReleaseAsset<'a> {
    pub url: &'a str,
    pub sha256: &'a str,
}

fn gh_proxy_url(url: &str) -> String {
    format!("https://{GH_PROXY}/{url}")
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
        let mut download = |via_proxy: bool, url: &str| {
            if via_proxy {
                let proxy = Self::same_host_direct(GH_PROXY)?;
                proxy
                    .download_with_timeout_control(
                        url,
                        destination,
                        max_bytes,
                        timeout,
                        progress,
                        cancel,
                    )
                    .map_err(NetworkError::without_url_parameters)
            } else {
                self.download_with_timeout_control(
                    url,
                    destination,
                    max_bytes,
                    timeout,
                    progress,
                    cancel,
                )
            }
        };
        route_release(self.github_proxy, &asset, cancel, &mut download)
    }

    pub(crate) fn get_raw_github(
        &self,
        url: &str,
        no_cache: bool,
        max_bytes: u64,
    ) -> Result<Fetch, NetworkError> {
        self.get_raw_github_with(url, |network, target| {
            if no_cache {
                network.get_with_headers(target, &[("Cache-Control", "no-cache")], max_bytes)
            } else {
                network.get(target, None, None, max_bytes)
            }
        })
    }

    pub(crate) fn get_raw_github_conditional(
        &self,
        url: &str,
        etag: Option<&str>,
        last_modified: Option<&str>,
        max_bytes: u64,
    ) -> Result<Fetch, NetworkError> {
        self.get_raw_github_with(url, |network, target| {
            network.get(target, etag, last_modified, max_bytes)
        })
    }

    fn get_raw_github_with(
        &self,
        url: &str,
        fetch_one: impl Fn(&Self, &str) -> Result<Fetch, NetworkError>,
    ) -> Result<Fetch, NetworkError> {
        if self.github_proxy && public_raw_github_url(url) {
            let proxied = (|| {
                let proxy = Self::same_host_direct(GH_PROXY)?;
                fetch_one(&proxy, &gh_proxy_url(url)).map_err(NetworkError::without_url_parameters)
            })();
            match proxied {
                Ok(fetch) => Ok(fetch),
                Err(error) if proxy_fallback_eligible(&error) => fetch_one(self, url),
                Err(error) => Err(error),
            }
        } else {
            fetch_one(self, url)
        }
    }
}

const PROXY_RELEASE_EXTENSIONS: &[&str] = &[
    ".zip", ".7z", ".rar", ".dll", ".json", ".cfg", ".toml", ".png", ".ogg", ".wav",
];

fn has_blocked_escape(part: &str) -> bool {
    let lower = part.to_ascii_lowercase();
    ["%2f", "%5c", "%3f", "%23", "%25", "%00", "%0d", "%0a"]
        .iter()
        .any(|escape| lower.contains(escape))
}

pub(crate) fn public_raw_github_url(raw: &str) -> bool {
    let Ok(url) = Url::parse(raw) else {
        return false;
    };
    if url.as_str() != raw || url.query().is_some() || url.fragment().is_some() {
        return false;
    }
    let parts: Vec<_> = url.path().split('/').collect();
    let (owner, repo, reference, rest) = if raw.starts_with("https://raw.githubusercontent.com/") {
        let ["", owner, repo, reference, rest @ ..] = parts.as_slice() else {
            return false;
        };
        (*owner, *repo, *reference, rest)
    } else if raw.starts_with("https://github.com/") {
        let ["", owner, repo, "raw", reference, rest @ ..] = parts.as_slice() else {
            return false;
        };
        (*owner, *repo, *reference, rest)
    } else {
        return false;
    };
    if rest.is_empty()
        || crate::sources::Repo::parse(&format!("{owner}/{repo}")).is_err()
        || reference.is_empty()
    {
        return false;
    }
    let tail_valid = std::iter::once(reference)
        .chain(rest.iter().copied())
        .all(|part| !part.is_empty() && part != "." && part != ".." && !has_blocked_escape(part));
    if !tail_valid {
        return false;
    }
    let lower_file = rest[rest.len() - 1].to_ascii_lowercase();
    PROXY_RELEASE_EXTENSIONS
        .iter()
        .any(|ext| lower_file.ends_with(ext))
}

fn route_release(
    enabled: bool,
    asset: &ReleaseAsset<'_>,
    cancel: Option<&AtomicBool>,
    mut attempt: impl FnMut(bool, &str) -> Result<u64, NetworkError>,
) -> Result<u64, NetworkError> {
    if !enabled || !asset.public_release_asset() {
        return attempt(false, asset.url);
    }
    // Never forward a CDN redirect (it may contain signed parameters) or API headers.
    let error = match attempt(true, &gh_proxy_url(asset.url)) {
        Ok(written) => return Ok(written),
        Err(error) => error,
    };
    if cancel.is_some_and(|flag| flag.load(Ordering::Relaxed)) || !proxy_fallback_eligible(&error) {
        return Err(error);
    }
    attempt(false, asset.url)
}

impl ReleaseAsset<'_> {
    fn public_release_asset(&self) -> bool {
        if self.sha256.len() != 64 || !self.sha256.bytes().all(|b| b.is_ascii_hexdigit()) {
            return false;
        }
        if public_raw_github_url(self.url) {
            return true;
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
            && ![tag, file].iter().any(|part| has_blocked_escape(part))
    }
}

fn proxy_fallback_eligible(error: &NetworkError) -> bool {
    connection_failure(error)
        || matches!(
            error,
            NetworkError::HttpStatus { status, .. } if *status == 429 || (500..=599).contains(status)
        )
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
            .is_some_and(|error| error.is_timeout() || error.is_connect())
            || error.to_string().to_ascii_lowercase().contains("dns error")
            || error.downcast_ref::<io::Error>().is_some_and(|error| {
                matches!(
                    error.kind(),
                    io::ErrorKind::ConnectionRefused
                        | io::ErrorKind::ConnectionReset
                        | io::ErrorKind::ConnectionAborted
                        | io::ErrorKind::HostUnreachable
                        | io::ErrorKind::NetworkUnreachable
                        | io::ErrorKind::TimedOut
                        | io::ErrorKind::UnexpectedEof
                        | io::ErrorKind::BrokenPipe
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
    fn proxy_first_skips_direct_on_success_and_falls_back_on_eligible_errors() {
        let result = route_release(true, &ASSET, None, |via_proxy, url| {
            assert!(via_proxy, "unexpected direct fallback");
            assert_eq!(url, format!("https://gh-proxy.org/{}", ASSET.url));
            Ok(42)
        });
        assert!(matches!(result, Ok(42)));

        for err in [
            disconnected(),
            NetworkError::Read {
                url: ASSET.url.into(),
                source: io::ErrorKind::UnexpectedEof.into(),
            },
            NetworkError::Read {
                url: ASSET.url.into(),
                source: io::ErrorKind::BrokenPipe.into(),
            },
            NetworkError::HttpStatus {
                url: ASSET.url.into(),
                status: 429,
            },
            NetworkError::HttpStatus {
                url: ASSET.url.into(),
                status: 503,
            },
        ] {
            let mut pending = Some(err);
            let fallback = route_release(true, &ASSET, None, |via_proxy, url| {
                if via_proxy {
                    assert_eq!(url, format!("https://gh-proxy.org/{}", ASSET.url));
                    Err(pending.take().unwrap())
                } else {
                    assert_eq!(url, ASSET.url);
                    Ok(7)
                }
            });
            assert!(matches!(fallback, Ok(7)));
        }
    }

    #[test]
    fn disabled_uses_direct_and_cancelled_or_policy_errors_never_fall_back() {
        let direct = route_release(false, &ASSET, None, |via_proxy, url| {
            assert!(!via_proxy, "unexpected proxy call");
            assert_eq!(url, ASSET.url);
            Ok(9)
        });
        assert!(matches!(direct, Ok(9)));

        let cancelled = AtomicBool::new(true);
        assert!(
            route_release(true, &ASSET, Some(&cancelled), |via_proxy, _| {
                assert!(via_proxy, "unexpected direct");
                Err(disconnected())
            })
            .is_err()
        );
        for error in [
            NetworkError::HttpStatus {
                url: ASSET.url.into(),
                status: 403,
            },
            NetworkError::HttpStatus {
                url: ASSET.url.into(),
                status: 404,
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
            let mut pending = Some(error);
            assert!(
                route_release(true, &ASSET, None, |via_proxy, _| {
                    assert!(via_proxy, "unexpected direct");
                    Err(pending.take().unwrap())
                })
                .is_err()
            );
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
    fn only_pinned_public_release_assets_and_raw_files_are_eligible() {
        assert!(ASSET.public_release_asset());
        for ok_url in [
            "https://github.com/zxq2001/GrayplanetsDelight/releases/download/v2.2.0/GrayplanetsDelight.dll",
            "https://github.com/owner/repo/releases/download/v1.0/pack.7z",
            "https://github.com/owner/repo/releases/download/v1.0/pack.rar",
            "https://github.com/owner/repo/releases/download/v1.0/zh-CN.json",
            "https://raw.githubusercontent.com/Cuprum-Unknown/Cuprum-Store/cur-v3/cur/v3/catalog.json",
            "https://raw.githubusercontent.com/owner/repo/main/assets/icon.png",
            "https://raw.githubusercontent.com/owner/repo/refs/heads/main/pack.zip",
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
        assert!(public_raw_github_url(
            "https://raw.githubusercontent.com/Cuprum-Unknown/Cuprum-Store/cur-v3/cur/v3/catalog.json"
        ));
        assert!(public_raw_github_url(crate::metadata::METADATA_URL));
        for sha256 in ["", "1234", &"x".repeat(64)] {
            assert!(!ReleaseAsset { sha256, ..ASSET }.public_release_asset());
        }
        for bad_raw in [
            "http://raw.githubusercontent.com/a/b/main/index.json",
            "https://raw.githubusercontent.com.evil/a/b/main/index.json",
            "https://raw.githubusercontent.com/a/b/main/index.json?token=1",
            "https://raw.githubusercontent.com/a/b/main/index.json#frag",
            "https://raw.githubusercontent.com/a/b/main/../index.json",
            "https://raw.githubusercontent.com/a/b/main/..%2Findex.json",
            "https://raw.githubusercontent.com/a/b/main/index%3fa.json",
            "https://raw.githubusercontent.com/a/b/main/app.exe",
            "https://raw.githubusercontent.com/a/b/main",
            "https://github.com/a/b/blob/main/index.json",
            "https://github.com/a/b/raw/main/../index.json",
            "https://github.com/a/b/raw/main/index.json?token=1",
            "https://api.github.com/repos/a/b/releases/latest",
        ] {
            assert!(!public_raw_github_url(bad_raw), "{bad_raw}");
        }
        for url in [
            "http://github.com/a/b/releases/download/v1/app.zip",
            "https://github.com.evil/a/b/releases/download/v1/app.zip",
            "https://user:pass@github.com/a/b/releases/download/v1/app.zip",
            "https://github.com:8443/a/b/releases/download/v1/app.zip",
            "https://api.github.com/repos/a/b/releases/latest",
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

//! Public catalogue artwork cache and approved Nexus browser destinations.

use std::path::{Path, PathBuf};

use crate::network::{Fetch, Network};

pub fn nexus_public_page(value: &str) -> Option<reqwest::Url> {
    let mut url = reqwest::Url::parse(value).ok()?;
    if url.scheme() != "https"
        || !matches!(url.host_str(), Some("www.nexusmods.com" | "nexusmods.com"))
        || !url.username().is_empty()
        || url.password().is_some()
        || url.port().is_some()
    {
        return None;
    }
    let mut segments = url.path_segments()?;
    if segments.next()? != "scavprototype"
        || segments.next()? != "mods"
        || !segments.next()?.parse::<u64>().is_ok_and(|id| id > 0)
        || segments.next().is_some_and(|segment| !segment.is_empty())
        || segments.next().is_some()
    {
        return None;
    }
    url.set_query(None);
    url.set_fragment(None);
    Some(url)
}

#[derive(Clone)]
pub struct CoverCache {
    root: PathBuf,
    network: Network,
}

impl CoverCache {
    pub(crate) fn new(app_data: &Path, network: Network) -> Self {
        Self {
            root: app_data.join("IconCache"),
            network,
        }
    }

    pub fn fetch(&self, source: &str) -> Option<String> {
        use sha2::{Digest, Sha256};

        let url = reqwest::Url::parse(source).ok()?;
        if !is_cover_url(&url) {
            return None;
        }
        let digest = format!("{:x}", Sha256::digest(url.as_str()));
        let path = self.root.join(format!("{}.img", &digest[..32]));
        if !std::fs::symlink_metadata(&path).is_ok_and(|entry| entry.is_file()) {
            let Fetch::Fetched { body, .. } = self.network.get_cover(url, 2 * 1024 * 1024).ok()?
            else {
                return None;
            };
            if !(body.starts_with(b"\x89PNG\r\n\x1a\n")
                || body.starts_with(b"\xff\xd8\xff")
                || (body.starts_with(b"RIFF") && body.get(8..12) == Some(b"WEBP")))
            {
                return None;
            }
            std::fs::create_dir_all(&self.root).ok()?;
            crate::atomic::replace(&path, &body).ok()?;
        }
        reqwest::Url::from_file_path(path).ok().map(String::from)
    }
}

pub(crate) fn is_cover_url(url: &reqwest::Url) -> bool {
    url.scheme() == "https"
        && url.port().is_none()
        && url.username().is_empty()
        && url.password().is_none()
        && match url.host_str() {
            Some("staticdelivery.nexusmods.com") => url.path().starts_with("/mods/"),
            Some("ccdn.thunderstore.io" | "gcdn.thunderstore.io") => {
                url.query().is_none()
                    && url.fragment().is_none()
                    && url
                        .path()
                        .strip_prefix("/live/repository/icons/")
                        .is_some_and(|name| {
                            name.ends_with(".png")
                                && name.bytes().all(|byte| {
                                    byte.is_ascii_alphanumeric()
                                        || matches!(byte, b'.' | b'_' | b'-')
                                })
                        })
            }
            _ => false,
        }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_only_expected_cover_origin() {
        let allowed = reqwest::Url::parse(
            "https://staticdelivery.nexusmods.com/mods/8391/images/67/image.png",
        )
        .unwrap();
        let unsafe_host =
            reqwest::Url::parse("https://staticdelivery.nexusmods.com.invalid/mods/same.png")
                .unwrap();
        let other_path = reqwest::Url::parse(
            "https://staticdelivery.nexusmods.com/mods-not-a-directory/image.png",
        )
        .unwrap();
        assert!(is_cover_url(&allowed));
        assert!(!is_cover_url(&unsafe_host));
        assert!(!is_cover_url(&other_path));
    }

    #[test]
    fn confines_thunderstore_artwork_to_public_cdn_icons() {
        let origin = "https://ccdn.thunderstore.io";
        let icon = "/live/repository/icons/Test-Mod-1.0.0.png";
        assert!(is_cover_url(
            &reqwest::Url::parse(&format!("{origin}{icon}")).unwrap()
        ));
        for value in [
            format!("{origin}.invalid{icon}"),
            format!("{origin}{icon}?token=x"),
            format!("{origin}/live/repository/icons/sub/Test.png"),
            format!("{origin}/live/repository/icons/Test%2fMod.png"),
            format!("{origin}/package/download/Test/Mod/1.0.0/"),
        ] {
            assert!(!is_cover_url(&reqwest::Url::parse(&value).unwrap()));
        }
    }

    #[test]
    fn strips_queries_from_approved_mod_pages() {
        let url = nexus_public_page(
            "https://www.nexusmods.com/scavprototype/mods/67?tab=files#description",
        )
        .unwrap();
        assert_eq!(
            url.as_str(),
            "https://www.nexusmods.com/scavprototype/mods/67"
        );
        assert!(nexus_public_page("https://evil.example/scavprototype/mods/67").is_none());
        assert!(
            nexus_public_page("https://www.nexusmods.com/scavprototype/mods/67/other").is_none()
        );
    }
}

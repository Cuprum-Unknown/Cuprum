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

const MAX_BYTES: u64 = 2 * 1024 * 1024;

fn image_header(bytes: &[u8]) -> bool {
    bytes.len() >= 12
        && (bytes.starts_with(b"\x89PNG\r\n\x1a\n")
            || bytes.starts_with(b"\xff\xd8\xff")
            || (bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WEBP")))
}

fn cached_file(path: &Path) -> bool {
    use std::io::Read;
    if !std::fs::symlink_metadata(path)
        .is_ok_and(|entry| entry.is_file() && (12..=MAX_BYTES).contains(&entry.len()))
    {
        return false;
    }
    let mut header = [0; 12];
    std::fs::File::open(path)
        .and_then(|mut f| f.read_exact(&mut header))
        .is_ok()
        && image_header(&header)
}

impl CoverCache {
    pub(crate) fn new(app_data: &Path, network: Network) -> Self {
        Self {
            root: app_data.join("IconCache"),
            network,
        }
    }

    fn entry(&self, source: &str) -> Option<(reqwest::Url, PathBuf)> {
        use sha2::{Digest, Sha256};

        let url = reqwest::Url::parse(source).ok()?;
        if !is_cover_url(&url) {
            return None;
        }
        let digest = format!("{:x}", Sha256::digest(url.as_str()));
        Some((url, self.root.join(format!("{}.img", &digest[..32]))))
    }

    /// Disk-only lookup. Warming the catalogue must never start a network request.
    pub fn cached(&self, source: &str) -> Option<String> {
        let (_, path) = self.entry(source)?;
        if !cached_file(&path) {
            return None;
        }
        reqwest::Url::from_file_path(path).ok().map(String::from)
    }

    pub fn fetch(&self, source: &str) -> Option<String> {
        let (url, path) = self.entry(source)?;
        if !cached_file(&path) {
            let Fetch::Fetched { body, .. } = self.network.get_cover(url, MAX_BYTES).ok()? else {
                return None;
            };
            if !image_header(&body) {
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
    fn disk_lookup_reuses_existing_files_and_rejects_invalid_entries() {
        let root = crate::test_support::temp_dir("cover-cache");
        let cache = CoverCache::new(&root, Network::new().unwrap());
        let source = "https://ccdn.thunderstore.io/live/repository/icons/Test-Mod-1.0.0.png";
        assert!(cache.cached(source).is_none());
        assert!(!cache.root.exists());
        std::fs::create_dir(&cache.root).unwrap();
        let (_, path) = cache.entry(source).unwrap();
        std::fs::write(&path, b"not an image").unwrap();
        assert!(cache.cached(source).is_none());
        std::fs::write(&path, b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR").unwrap();
        let local = cache.cached(source).unwrap();
        assert!(local.starts_with("file:"));
        let reopened = CoverCache::new(&root, Network::new().unwrap());
        assert_eq!(reopened.fetch(source), Some(local));
        assert!(reopened.cached("https://example.org/image.png").is_none());
        std::fs::OpenOptions::new()
            .write(true)
            .open(&path)
            .unwrap()
            .set_len(MAX_BYTES + 1)
            .unwrap();
        assert!(cache.cached(source).is_none());
        std::fs::remove_dir_all(root).unwrap();
    }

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

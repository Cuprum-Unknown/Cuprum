//! Bounded, on-demand PNG cache for public GitHub raw content.
use crate::network::{Fetch, Network};
use reqwest::Url;
use sha2::{Digest, Sha256};
use std::{path::Path, sync::Mutex};

const HOST: &str = "raw.githubusercontent.com";
const MAX_BYTES: u64 = 2 * 1024 * 1024;
const MAX_FILES: usize = 64;
static CACHE_LOCK: Mutex<()> = Mutex::new(());

pub fn allowed(source: &str) -> bool {
    super::clean_https(source)
        .is_some_and(|url| url.host_str() == Some(HOST) && url.path().ends_with(".png"))
}

fn bounded_png(bytes: &[u8]) -> bool {
    if bytes.len() as u64 > MAX_BYTES || !bytes.starts_with(b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR") {
        return false;
    }
    let Some(dims) = bytes.get(16..24) else {
        return false;
    };
    let w = u32::from_be_bytes([dims[0], dims[1], dims[2], dims[3]]);
    let h = u32::from_be_bytes([dims[4], dims[5], dims[6], dims[7]]);
    (1..=2048).contains(&w) && (1..=2048).contains(&h)
}

pub fn fetch(app_data: &Path, source: &str, github_proxy: bool) -> Option<String> {
    if !allowed(source) {
        return None;
    }
    let url = Url::parse(source).ok()?;
    let _lock = CACHE_LOCK.try_lock().ok()?;
    let root = app_data.join("CurDescriptionImages");
    let path = root.join(format!("{:x}.png", Sha256::digest(url.as_str())));
    std::fs::create_dir_all(&root).ok()?;
    if std::fs::symlink_metadata(&path).is_ok_and(|m| m.is_file() && m.len() <= MAX_BYTES) {
        if !bounded_png(&std::fs::read(&path).ok()?) {
            return None;
        }
    } else {
        if std::fs::read_dir(&root).ok()?.count() >= MAX_FILES {
            return None;
        }
        let network = Network::same_host(HOST).ok()?.with_github_proxy(github_proxy);
        let Fetch::Fetched { body, .. } =
            network.get_raw_github(url.as_str(), false, MAX_BYTES).ok()?
        else {
            return None;
        };
        if !bounded_png(&body) {
            return None;
        }
        crate::atomic::replace(&path, &body).ok()?;
    }
    Url::from_file_path(path).ok().map(String::from)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn invalid_cached_image_and_full_cache_fail_without_network() {
        let root =
            std::env::temp_dir().join(format!("cuprum-cur-cache-test-{}", std::process::id()));
        let cache = root.join("CurDescriptionImages");
        std::fs::create_dir_all(&cache).unwrap();
        let source = "https://raw.githubusercontent.com/test/example/main/invalid.png";
        let path = cache.join(format!("{:x}.png", Sha256::digest(source)));
        std::fs::write(&path, b"invalid").unwrap();
        assert!(fetch(&root, source, false).is_none());
        for n in 0..MAX_FILES - 1 {
            std::fs::write(cache.join(format!("{n}.png")), b"fixture").unwrap();
        }
        assert!(
            fetch(
                &root,
                "https://raw.githubusercontent.com/test/example/main/other.png",
                false
            )
            .is_none()
        );
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn unsafe_origin_fails_without_creating_cache() {
        let root =
            std::env::temp_dir().join(format!("cuprum-cur-image-test-{}", std::process::id()));
        assert!(fetch(&root, "file:///private.png", false).is_none());
        assert!(!root.exists());
    }

    #[test]
    fn rejects_unsafe_origins_and_oversized_images() {
        for src in [
            "http://raw.githubusercontent.com/a.png",
            "file:///a.png",
            "https://localhost/a.png",
            "https://raw.githubusercontent.com.evil/a.png",
            "https://raw.githubusercontent.com/a.svg",
        ] {
            assert!(!allowed(src));
        }
        assert!(allowed("https://raw.githubusercontent.com/a/b/c/d.png"));
        assert!(!bounded_png(b"invalid"));
        let mut header = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".to_vec();
        header.extend(2049u32.to_be_bytes());
        header.extend(1u32.to_be_bytes());
        assert!(!bounded_png(&header));
        assert!(!bounded_png(&vec![0; MAX_BYTES as usize + 1]));
    }
}

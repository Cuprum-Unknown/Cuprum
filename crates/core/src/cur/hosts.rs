//! Host trust classification and SSRF guards for CUR v3 download sources.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, ToSocketAddrs};

use reqwest::Url;

use super::clean_https;

/// Tier 1 built-in trusted source hosts (no extra external-host warning required).
pub const TIER1_HOSTS: &[&str] = &[
    "github.com",
    "raw.githubusercontent.com",
    "thunderstore.io",
    "old.thunderstore.io",
    "gcdn.thunderstore.io",
    "cdn.thunderstore.io",
    "ccdn.thunderstore.io",
    "gitlab.com",
    "codeberg.org",
];

/// Hosts hard-blocked from automatic CUR `https` sources (Nexus CDN / direct download bypass guard).
const BLOCKED_HOST_SUFFIXES: &[&str] = &[
    "nexus-cdn.com",
    "cf-files.nexusmods.com",
    "files.nexusmods.com",
    "supporter-files.nexus-cdn.com",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HostTrust {
    /// Built-in allow-listed platform host.
    Tier1,
    /// Public external HTTPS host requiring explicit per-transaction user consent.
    Tier2External,
    /// Prohibited host (Nexus CDN bypass, localhost, IP literal, non-HTTPS, etc.).
    Blocked,
}

/// Classifies a CUR v3 `https` source URL according to tiered trust boundaries.
pub fn classify_https_source(raw: &str) -> Option<(Url, HostTrust)> {
    let url = clean_https(raw)?;
    let host = url.host_str()?.to_ascii_lowercase();
    if is_blocked_host(&host) {
        return Some((url, HostTrust::Blocked));
    }
    if TIER1_HOSTS.iter().any(|allowed| *allowed == host) {
        return Some((url, HostTrust::Tier1));
    }
    Some((url, HostTrust::Tier2External))
}

/// Validates a clean public HTTPS browser page URL (used by `manual` sources and `upstream`).
pub fn valid_public_page_url(raw: &str) -> bool {
    let Some(url) = clean_https(raw) else {
        return false;
    };
    let Some(host) = url.host_str() else {
        return false;
    };
    !is_non_public_host(&host.to_ascii_lowercase())
}

/// Returns allowed redirect hosts for a given initial CUR source host.
pub fn redirect_allowed(initial_host: &str, trust: HostTrust, target: &Url) -> bool {
    if target.scheme() != "https"
        || target.port().is_some()
        || !target.username().is_empty()
        || target.password().is_some()
    {
        return false;
    }
    let Some(target_host) = target.host_str().map(str::to_ascii_lowercase) else {
        return false;
    };
    if is_blocked_host(&target_host) {
        return false;
    }
    let initial = initial_host.to_ascii_lowercase();
    if target_host == initial {
        return true;
    }
    match trust {
        HostTrust::Tier1 => match initial.as_str() {
            "github.com" => target_host == "release-assets.githubusercontent.com",
            "thunderstore.io"
            | "old.thunderstore.io"
            | "gcdn.thunderstore.io"
            | "cdn.thunderstore.io"
            | "ccdn.thunderstore.io" => crate::thunderstore::allowed_url(target),
            _ => false,
        },
        // Tier 2 external hosts are strictly same-host redirect only.
        HostTrust::Tier2External | HostTrust::Blocked => false,
    }
}

/// Resolves DNS for `host:443`, rejects loopback, private, link-local, CGNAT, or
/// reserved IPs, and returns the verified public addresses for client pinning.
pub fn resolve_public_dns(host: &str) -> Result<Vec<SocketAddr>, String> {
    let lower = host.to_ascii_lowercase();
    if is_blocked_host(&lower) {
        return Err(format!("Blocked host: {host}"));
    }
    let addrs = (host, 443u16)
        .to_socket_addrs()
        .map_err(|error| format!("Could not resolve {host}: {error}"))?;
    let mut verified = Vec::new();
    for socket in addrs {
        if !is_public_ip(socket.ip()) {
            return Err(format!(
                "Host {host} resolved to a non-public address and was blocked"
            ));
        }
        verified.push(socket);
    }
    if verified.is_empty() {
        return Err(format!("Host {host} resolved to no addresses"));
    }
    Ok(verified)
}

/// Resolves DNS for `host:443` and rejects loopback, private, link-local, or unspecified IPs.
pub fn verify_public_dns(host: &str) -> Result<(), String> {
    resolve_public_dns(host).map(|_| ())
}

pub fn is_public_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => is_public_v4(v4),
        IpAddr::V6(v6) => is_public_v6(v6),
    }
}

fn is_public_v4(ip: Ipv4Addr) -> bool {
    let [a, b, _, _] = ip.octets();
    let shared_cgnat = a == 100 && (64..=127).contains(&b);
    let benchmarking = a == 198 && (b == 18 || b == 19);
    !ip.is_private()
        && !ip.is_loopback()
        && !ip.is_link_local()
        && !ip.is_broadcast()
        && !ip.is_documentation()
        && !ip.is_unspecified()
        && !ip.is_multicast()
        && !shared_cgnat
        && !benchmarking
        && a != 0
        && a < 240
}

fn is_public_v6(ip: Ipv6Addr) -> bool {
    if let Some(v4) = ip.to_ipv4_mapped() {
        return is_public_v4(v4);
    }
    let first = ip.segments()[0];
    let unique_local = (first & 0xfe00) == 0xfc00;
    let link_local = (first & 0xffc0) == 0xfe80;
    !ip.is_loopback() && !ip.is_unspecified() && !ip.is_multicast() && !unique_local && !link_local
}

fn is_blocked_host(host: &str) -> bool {
    is_non_public_host(host)
        || BLOCKED_HOST_SUFFIXES
            .iter()
            .any(|suffix| host == *suffix || host.ends_with(&format!(".{suffix}")))
}

fn is_non_public_host(host: &str) -> bool {
    let trimmed = host.trim_end_matches('.');
    if trimmed.is_empty()
        || trimmed == "localhost"
        || trimmed.ends_with(".localhost")
        || trimmed.ends_with(".local")
        || trimmed.ends_with(".internal")
        || !trimmed.contains('.')
    {
        return true;
    }
    let bare = trimmed
        .strip_prefix('[')
        .and_then(|s| s.strip_suffix(']'))
        .unwrap_or(trimmed);
    bare.parse::<IpAddr>().is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_tier1_tier2_and_blocked_hosts() {
        assert_eq!(
            classify_https_source("https://github.com/a/b/releases/download/v1/m.zip")
                .map(|(_, t)| t),
            Some(HostTrust::Tier1)
        );
        assert_eq!(
            classify_https_source("https://codeberg.org/a/b/releases/download/v1/m.7z")
                .map(|(_, t)| t),
            Some(HostTrust::Tier1)
        );
        assert_eq!(
            classify_https_source("https://gitlab.com/a/b/-/releases/v1/downloads/m.zip")
                .map(|(_, t)| t),
            Some(HostTrust::Tier1)
        );
        assert_eq!(
            classify_https_source("https://mods.example.org/files/mod.zip").map(|(_, t)| t),
            Some(HostTrust::Tier2External)
        );
        for blocked in [
            "https://localhost/a.zip",
            "https://127.0.0.1/a.zip",
            "https://192.168.1.5/a.zip",
            "https://[::1]/a.zip",
            "https://intranet/a.zip",
            "https://cf-files.nexusmods.com/1/2.zip",
            "https://supporter-files.nexus-cdn.com/1/2.zip",
            "https://foo.nexus-cdn.com/1/2.zip",
        ] {
            assert_eq!(
                classify_https_source(blocked).map(|(_, t)| t),
                Some(HostTrust::Blocked),
                "expected blocked: {blocked}"
            );
        }
        // Query parameters and HTTP are rejected by clean_https.
        assert!(classify_https_source("https://mods.example.org/a.zip?token=1").is_none());
        assert!(classify_https_source("http://github.com/a/b.zip").is_none());
    }

    #[test]
    fn enforces_redirect_boundaries() {
        let gh_asset = Url::parse("https://release-assets.githubusercontent.com/abc").unwrap();
        assert!(redirect_allowed("github.com", HostTrust::Tier1, &gh_asset));
        assert!(!redirect_allowed(
            "mods.example.org",
            HostTrust::Tier2External,
            &gh_asset
        ));
        let same = Url::parse("https://mods.example.org/cdn/mod.zip").unwrap();
        assert!(redirect_allowed(
            "mods.example.org",
            HostTrust::Tier2External,
            &same
        ));
        let other = Url::parse("https://other.example.org/mod.zip").unwrap();
        assert!(!redirect_allowed(
            "mods.example.org",
            HostTrust::Tier2External,
            &other
        ));
    }

    #[test]
    fn rejects_private_and_loopback_ips() {
        assert!(is_public_ip(IpAddr::V4(Ipv4Addr::new(1, 1, 1, 1))));
        assert!(!is_public_ip(IpAddr::V4(Ipv4Addr::new(127, 0, 0, 1))));
        assert!(!is_public_ip(IpAddr::V4(Ipv4Addr::new(10, 0, 0, 1))));
        assert!(!is_public_ip(IpAddr::V4(Ipv4Addr::new(100, 64, 0, 1))));
        assert!(!is_public_ip(IpAddr::V4(Ipv4Addr::new(169, 254, 1, 1))));
        assert!(!is_public_ip(IpAddr::V6(Ipv6Addr::LOCALHOST)));
        assert!(!is_public_ip(IpAddr::V6(
            "::ffff:127.0.0.1".parse().unwrap()
        )));
    }
}

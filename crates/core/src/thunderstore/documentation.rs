//! Read-only, version-specific documentation from the Thunderstore API.

use std::io;

use serde::Deserialize;

use crate::network::{Fetch, Network, NetworkError};

use super::{invalid, valid_name, version_key};

const MAX_DOCUMENT_BYTES: u64 = 512 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DocumentKind {
    Readme,
    Changelog,
}

#[derive(Deserialize)]
struct Response {
    #[serde(deserialize_with = "Deserialize::deserialize")]
    markdown: Option<String>,
}

pub fn fetch_document(
    namespace: &str,
    package: &str,
    version: &str,
    kind: DocumentKind,
) -> io::Result<Option<String>> {
    let url = document_url(namespace, package, version, kind)?;
    let network = Network::same_host("thunderstore.io").map_err(io::Error::other)?;
    match network.get_with_headers(&url, &[("Accept", "application/json")], MAX_DOCUMENT_BYTES) {
        Ok(Fetch::Fetched { body, .. }) => parse_document(&body)
            .map_err(|error| invalid(format!("{url}: invalid Thunderstore document: {error}"))),
        Ok(Fetch::NotModified) => Err(invalid(format!("{url}: unexpected HTTP 304"))),
        Err(NetworkError::HttpStatus { status: 404, .. }) => Ok(None),
        Err(error) => Err(io::Error::other(error)),
    }
}

fn parse_document(body: &[u8]) -> serde_json::Result<Option<String>> {
    let response: Response = serde_json::from_slice(body)?;
    Ok(response.markdown.filter(|text| !text.trim().is_empty()))
}

fn document_url(
    namespace: &str,
    package: &str,
    version: &str,
    kind: DocumentKind,
) -> io::Result<String> {
    if !valid_name(namespace) || !valid_name(package) || version_key(version).is_none() {
        return Err(invalid(
            "invalid Thunderstore document package or version".to_owned(),
        ));
    }
    let document = match kind {
        DocumentKind::Readme => "readme",
        DocumentKind::Changelog => "changelog",
    };
    Ok(format!(
        "https://thunderstore.io/api/experimental/package/{namespace}/{package}/{version}/{document}/"
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn documents_use_exact_versions_and_fixed_paths() {
        let url = document_url("Jimmyking", "CUCoreLib", "1.1.0", DocumentKind::Readme).unwrap();
        assert_eq!(
            url,
            "https://thunderstore.io/api/experimental/package/Jimmyking/CUCoreLib/1.1.0/readme/"
        );
        assert!(document_url("..", "CUCoreLib", "1.1.0", DocumentKind::Changelog).is_err());
        assert!(document_url("team", "mod/name", "1.1.0", DocumentKind::Readme).is_err());
        assert!(document_url("team", "mod", "latest", DocumentKind::Readme).is_err());
    }

    #[test]
    fn document_response_distinguishes_missing_content_from_invalid_data() {
        assert_eq!(
            parse_document(br##"{"markdown":"# Mod"}"##)
                .unwrap()
                .as_deref(),
            Some("# Mod")
        );
        assert!(parse_document(br#"{"markdown":" "}"#).unwrap().is_none());
        assert!(parse_document(br#"{"markdown":null}"#).unwrap().is_none());
        assert!(parse_document(br#"{"error":"unknown"}"#).is_err());
    }
}

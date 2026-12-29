//! GitHub OAuth 2.0 Device Flow (RFC 8628, scope = gist) and local encrypted token store.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::network::{Fetch, Network, NetworkError};
use crate::secret_store::{KeyStoreError, SecretStore};

/// Public GitHub OAuth App client ID (Device Flow enabled, no client secret).
/// Can be overridden at compile time or runtime via `CUPRUM_GITHUB_CLIENT_ID`.
pub const DEFAULT_CLIENT_ID: &str = match option_env!("CUPRUM_GITHUB_CLIENT_ID") {
    Some(id) => id,
    None => "Ov23liwHpGT9mVQGmU8J",
};

const GITHUB_HOST: &str = "github.com";
const GITHUB_API_HOST: &str = "api.github.com";
const DEVICE_CODE_URL: &str = "https://github.com/login/device/code";
const ACCESS_TOKEN_URL: &str = "https://github.com/login/oauth/access_token";
const VIEWER_URL: &str = "https://api.github.com/user";
const MAX_AUTH_BYTES: u64 = 256 * 1024;
const OAUTH_DATA_FILE: &str = "GithubOAuth.dat";
const OAUTH_KEY_FILE: &str = "GithubOAuth.key";
const STATE_FILE: &str = "GithubGistState.json";

#[derive(Debug)]
pub enum GithubGistError {
    ClientIdMissing,
    NotSignedIn,
    TokenRejected,
    AccessDenied,
    Expired,
    InvalidResponse(String),
    Credentials(KeyStoreError),
    Network(NetworkError),
    Io(io::Error),
}

impl std::fmt::Display for GithubGistError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::ClientIdMissing => formatter.write_str(
                "GitHub OAuth Client ID is not configured (set CUPRUM_GITHUB_CLIENT_ID).",
            ),
            Self::NotSignedIn => formatter.write_str("Sign in to GitHub first."),
            Self::TokenRejected => {
                formatter.write_str("GitHub rejected the saved session. Sign in again to continue.")
            }
            Self::AccessDenied => formatter.write_str("GitHub sign-in was cancelled or denied."),
            Self::Expired => {
                formatter.write_str("The GitHub sign-in code expired. Start sign-in again.")
            }
            Self::InvalidResponse(detail) => {
                write!(formatter, "Unexpected GitHub response: {detail}")
            }
            Self::Credentials(error) => write!(formatter, "{error}"),
            Self::Network(error) => write!(formatter, "{error}"),
            Self::Io(error) => write!(formatter, "{error}"),
        }
    }
}

impl std::error::Error for GithubGistError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Credentials(error) => Some(error),
            Self::Network(error) => Some(error),
            Self::Io(error) => Some(error),
            _ => None,
        }
    }
}

impl From<KeyStoreError> for GithubGistError {
    fn from(error: KeyStoreError) -> Self {
        Self::Credentials(error)
    }
}

impl From<NetworkError> for GithubGistError {
    fn from(error: NetworkError) -> Self {
        match error.without_url_parameters() {
            NetworkError::HttpStatus {
                status: 401 | 403, ..
            } => Self::TokenRejected,
            other => Self::Network(other),
        }
    }
}

impl From<io::Error> for GithubGistError {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeviceFlowStart {
    pub device_code: String,
    pub user_code: String,
    pub verification_uri: String,
    pub expires_in: u64,
    pub interval: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DevicePoll {
    Pending,
    SlowDown(u64),
    Authorized(String),
    AccessDenied,
    Expired,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct GithubAccountState {
    pub login: Option<String>,
    pub gist_id: Option<String>,
}

#[derive(Clone)]
pub struct GithubAuthStore {
    secret: SecretStore,
    state_path: PathBuf,
}

impl GithubAuthStore {
    pub fn new(app_data: &Path) -> Self {
        Self {
            secret: SecretStore::new(app_data.to_path_buf(), OAUTH_DATA_FILE, OAUTH_KEY_FILE),
            state_path: app_data.join(STATE_FILE),
        }
    }

    pub fn is_signed_in(&self) -> bool {
        self.secret.is_configured()
    }

    pub fn load_token(&self) -> Option<String> {
        self.secret.load()
    }

    pub fn save_token(&self, token: &str) -> Result<(), KeyStoreError> {
        self.secret.save(token)
    }

    pub fn load_state(&self) -> GithubAccountState {
        let Ok(raw) = fs::read_to_string(&self.state_path) else {
            return GithubAccountState::default();
        };
        serde_json::from_str(&raw).unwrap_or_default()
    }

    pub fn save_state(&self, state: &GithubAccountState) -> io::Result<()> {
        let json = serde_json::to_string_pretty(state).map_err(io::Error::other)?;
        crate::atomic::replace(&self.state_path, format!("{json}\n").as_bytes())
    }

    pub fn clear(&self) -> Result<(), GithubGistError> {
        self.secret.clear()?;
        match fs::remove_file(&self.state_path) {
            Ok(()) => Ok(()),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
            Err(error) => Err(GithubGistError::Io(error)),
        }
    }
}

pub fn resolve_client_id() -> Result<String, GithubGistError> {
    if let Ok(value) = std::env::var("CUPRUM_GITHUB_CLIENT_ID") {
        let trimmed = value.trim();
        if !trimmed.is_empty() {
            return Ok(trimmed.to_owned());
        }
    }
    let trimmed = DEFAULT_CLIENT_ID.trim();
    if trimmed.is_empty() {
        return Err(GithubGistError::ClientIdMissing);
    }
    Ok(trimmed.to_owned())
}

pub fn client_id_configured() -> bool {
    resolve_client_id().is_ok()
}

#[derive(Deserialize)]
struct DeviceCodeResponse {
    device_code: String,
    user_code: String,
    verification_uri: String,
    #[serde(default = "default_expires")]
    expires_in: u64,
    #[serde(default = "default_interval")]
    interval: u64,
}

fn default_expires() -> u64 {
    900
}

fn default_interval() -> u64 {
    5
}

pub fn start_device_flow() -> Result<DeviceFlowStart, GithubGistError> {
    let client_id = resolve_client_id()?;
    let network = Network::same_host(GITHUB_HOST)?;
    let payload = serde_json::json!({
        "client_id": client_id,
        "scope": "gist",
    });
    let body = serde_json::to_vec(&payload)
        .map_err(|error| GithubGistError::InvalidResponse(error.to_string()))?;
    let raw = network.post_json_with_headers(
        DEVICE_CODE_URL,
        &[("Accept", "application/json")],
        &body,
        MAX_AUTH_BYTES,
    )?;
    parse_device_code_response(&raw)
}

fn parse_device_code_response(raw: &[u8]) -> Result<DeviceFlowStart, GithubGistError> {
    let parsed: DeviceCodeResponse = serde_json::from_slice(raw)
        .map_err(|error| GithubGistError::InvalidResponse(error.to_string()))?;
    if parsed.device_code.trim().is_empty() || parsed.user_code.trim().is_empty() {
        return Err(GithubGistError::InvalidResponse(
            "missing device or user code".into(),
        ));
    }
    if !is_valid_verification_uri(&parsed.verification_uri) {
        return Err(GithubGistError::InvalidResponse(
            "unexpected verification URL host".into(),
        ));
    }
    Ok(DeviceFlowStart {
        device_code: parsed.device_code,
        user_code: parsed.user_code,
        verification_uri: parsed.verification_uri,
        expires_in: parsed.expires_in.clamp(60, 3600),
        interval: parsed.interval.clamp(5, 60),
    })
}

fn is_valid_verification_uri(raw: &str) -> bool {
    let Ok(url) = reqwest::Url::parse(raw) else {
        return false;
    };
    url.scheme() == "https"
        && url.host_str() == Some(GITHUB_HOST)
        && url.port().is_none()
        && url.username().is_empty()
        && url.password().is_none()
}

#[derive(Deserialize)]
struct AccessTokenResponse {
    #[serde(default)]
    access_token: Option<String>,
    #[serde(default)]
    error: Option<String>,
    #[serde(default)]
    interval: Option<u64>,
}

pub fn poll_device_flow(device_code: &str) -> Result<DevicePoll, GithubGistError> {
    let client_id = resolve_client_id()?;
    let network = Network::same_host(GITHUB_HOST)?;
    let payload = serde_json::json!({
        "client_id": client_id,
        "device_code": device_code,
        "grant_type": "urn:ietf:params:oauth:grant-type:device_code",
    });
    let body = serde_json::to_vec(&payload)
        .map_err(|error| GithubGistError::InvalidResponse(error.to_string()))?;
    let raw = network.post_json_with_headers(
        ACCESS_TOKEN_URL,
        &[("Accept", "application/json")],
        &body,
        MAX_AUTH_BYTES,
    )?;
    parse_access_token_response(&raw)
}

fn parse_access_token_response(raw: &[u8]) -> Result<DevicePoll, GithubGistError> {
    let parsed: AccessTokenResponse = serde_json::from_slice(raw)
        .map_err(|error| GithubGistError::InvalidResponse(error.to_string()))?;
    if let Some(token) = parsed.access_token.filter(|t| !t.trim().is_empty()) {
        return Ok(DevicePoll::Authorized(token));
    }
    match parsed.error.as_deref() {
        Some("authorization_pending") => Ok(DevicePoll::Pending),
        Some("slow_down") => Ok(DevicePoll::SlowDown(
            parsed.interval.unwrap_or(10).clamp(5, 60),
        )),
        Some("access_denied") => Ok(DevicePoll::AccessDenied),
        Some("expired_token") => Ok(DevicePoll::Expired),
        Some(other) => Err(GithubGistError::InvalidResponse(format!(
            "OAuth error: {other}"
        ))),
        None => Err(GithubGistError::InvalidResponse(
            "missing access token and error code".into(),
        )),
    }
}

#[derive(Deserialize)]
struct ViewerResponse {
    login: String,
}

pub fn fetch_viewer(token: &str) -> Result<String, GithubGistError> {
    let network = Network::same_host(GITHUB_API_HOST)?;
    let auth = format!("Bearer {token}");
    let headers = [
        ("Accept", "application/vnd.github+json"),
        ("X-GitHub-Api-Version", "2022-11-28"),
        ("Authorization", auth.as_str()),
    ];
    let body = match network.get_with_headers(VIEWER_URL, &headers, MAX_AUTH_BYTES)? {
        Fetch::Fetched { body, .. } => body,
        Fetch::NotModified => {
            return Err(GithubGistError::InvalidResponse(
                "unexpected 304 for viewer".into(),
            ));
        }
    };
    let viewer: ViewerResponse = serde_json::from_slice(&body)
        .map_err(|error| GithubGistError::InvalidResponse(error.to_string()))?;
    let login = viewer.login.trim();
    if login.is_empty() {
        return Err(GithubGistError::InvalidResponse(
            "empty GitHub login".into(),
        ));
    }
    Ok(login.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::temp_dir;

    #[test]
    fn validates_device_flow_response_and_verification_host() {
        let ok = br#"{"device_code":"dc","user_code":"ABCD-1234","verification_uri":"https://github.com/login/device","expires_in":900,"interval":5}"#;
        let parsed = parse_device_code_response(ok).unwrap();
        assert_eq!(parsed.user_code, "ABCD-1234");
        assert_eq!(parsed.interval, 5);

        let evil = br#"{"device_code":"dc","user_code":"ABCD-1234","verification_uri":"https://evil.example/login/device"}"#;
        assert!(parse_device_code_response(evil).is_err());
    }

    #[test]
    fn parses_device_poll_states() {
        assert_eq!(
            parse_access_token_response(br#"{"error":"authorization_pending"}"#).unwrap(),
            DevicePoll::Pending
        );
        assert_eq!(
            parse_access_token_response(br#"{"error":"slow_down","interval":12}"#).unwrap(),
            DevicePoll::SlowDown(12)
        );
        assert_eq!(
            parse_access_token_response(br#"{"error":"access_denied"}"#).unwrap(),
            DevicePoll::AccessDenied
        );
        assert_eq!(
            parse_access_token_response(br#"{"error":"expired_token"}"#).unwrap(),
            DevicePoll::Expired
        );
        assert_eq!(
            parse_access_token_response(br#"{"access_token":"gho_test"}"#).unwrap(),
            DevicePoll::Authorized("gho_test".into())
        );
    }

    #[test]
    fn auth_store_round_trips_token_and_account_state() {
        let dir = temp_dir("github-auth-store");
        let store = GithubAuthStore::new(&dir);
        assert!(!store.is_signed_in());
        store.save_token("gho_secret").unwrap();
        store
            .save_state(&GithubAccountState {
                login: Some("alice".into()),
                gist_id: Some("abcdef1234".into()),
            })
            .unwrap();
        assert!(store.is_signed_in());
        assert_eq!(store.load_token().as_deref(), Some("gho_secret"));
        let state = store.load_state();
        assert_eq!(state.login.as_deref(), Some("alice"));
        assert_eq!(state.gist_id.as_deref(), Some("abcdef1234"));
        store.clear().unwrap();
        assert!(!store.is_signed_in());
        assert_eq!(store.load_state(), GithubAccountState::default());
        let _ = fs::remove_dir_all(dir);
    }
}

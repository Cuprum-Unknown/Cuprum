//! GitHub credential storage and rate-limit validation.

use super::{Hub, HubError};
use crate::github::{self, RateLimit};
use crate::network::{Fetch, Network, NetworkError};

const CHECK_MAX_BODY_BYTES: u64 = 1024 * 1024;
const GITHUB_API: &str = "api.github.com";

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
}

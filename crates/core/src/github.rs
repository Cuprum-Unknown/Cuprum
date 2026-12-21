use serde::Deserialize;
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RateLimit {
    pub limit: u64,
    pub remaining: u64,
}

#[derive(Debug, Deserialize)]
struct RateLimitPayload {
    rate: RateLimitCounts,
}

#[derive(Debug, Deserialize)]
struct RateLimitCounts {
    limit: u64,
    remaining: u64,
}

pub fn parse_rate_limit(text: &str) -> Result<RateLimit, serde_json::Error> {
    let payload: RateLimitPayload = serde_json::from_str(text)?;
    Ok(RateLimit {
        limit: payload.rate.limit,
        remaining: payload.rate.remaining,
    })
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rate_limits_are_read_from_the_rate_endpoint() {
        let text = r#"{"resources":{},"rate":{"limit":5000,"remaining":4999,"reset":1700000000}}"#;
        let limit = parse_rate_limit(text).unwrap();
        assert_eq!(limit.limit, 5000);
        assert_eq!(limit.remaining, 4999);
        assert!(parse_rate_limit(r#"{"rate":{}}"#).is_err());
        assert!(parse_rate_limit("nope").is_err());
    }
}

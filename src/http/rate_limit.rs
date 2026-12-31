//! Header-driven rate limiting for the official API.
//!
//! The limit is never hardcoded. Every response may carry RateLimit-Policy,
//! RateLimit-Limit, RateLimit-Remaining, and RateLimit-Reset headers, and
//! blocking responses carry Retry-After. This module parses those headers
//! (treating them as untrusted input) and computes how long to wait before
//! the next request. Before the first response, state is unknown and the
//! first request is allowed; the server headers then govern later requests.
//! A configurable minimum interval additionally covers callers that must
//! pace themselves regardless of headers (the HTML automatic limit in M5).

use super::http_date::parse_http_date;
use super::response::Response;
use std::time::{Duration, Instant};

/// Largest reset delay the limiter will act on. Server windows are far
/// shorter; this bounds untrusted header values. See DECISIONS.md (M2).
const MAX_RESET_DELAY: Duration = Duration::from_secs(86_400);

/// Rate limit values parsed from one response. None means the header was
/// absent or did not parse.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct RateLimitSnapshot {
    pub limit: Option<u64>,
    pub remaining: Option<u64>,
    /// Seconds until the current window resets, at response time.
    pub reset: Option<Duration>,
    /// Window length from the policy header, for example 30 seconds.
    pub window: Option<Duration>,
}

impl RateLimitSnapshot {
    pub fn from_response(response: &Response) -> Self {
        RateLimitSnapshot {
            limit: parse_u64_header(response, "ratelimit-limit"),
            remaining: parse_u64_header(response, "ratelimit-remaining"),
            reset: parse_u64_header(response, "ratelimit-reset").map(Duration::from_secs),
            window: response
                .header("ratelimit-policy")
                .and_then(parse_policy_window),
        }
    }

    /// True when the server reported no requests left in this window.
    pub fn exhausted(&self) -> bool {
        self.remaining == Some(0)
    }
}

fn parse_u64_header(response: &Response, name: &str) -> Option<u64> {
    response.header(name)?.trim().parse::<u64>().ok()
}

/// Parse the window from a policy such as `50;w=30`.
pub fn parse_policy_window(policy: &str) -> Option<Duration> {
    for part in policy.split(';') {
        let part = part.trim();
        if let Some(seconds) = part.strip_prefix("w=") {
            return seconds
                .trim()
                .split(',')
                .next()?
                .trim()
                .parse::<u64>()
                .ok()
                .map(Duration::from_secs);
        }
    }
    None
}

/// Parse a Retry-After value: delta seconds, or an HTTP-date compared
/// against `now_epoch_secs`. Returns None for values that do not parse.
pub fn parse_retry_after(value: &str, now_epoch_secs: u64) -> Option<Duration> {
    let value = value.trim();
    if let Ok(seconds) = value.parse::<u64>() {
        return Some(Duration::from_secs(seconds));
    }
    let at = parse_http_date(value)?;
    Some(Duration::from_secs(at.saturating_sub(now_epoch_secs)))
}

/// Retry-After delay from a response, checking `Retry-After` then
/// `X-Retry-After` (the Telegrams API uses the X- form).
pub fn retry_after_from_response(response: &Response, now_epoch_secs: u64) -> Option<Duration> {
    for name in ["retry-after", "x-retry-after"] {
        if let Some(value) = response.header(name) {
            if let Some(delay) = parse_retry_after(value, now_epoch_secs) {
                return Some(delay);
            }
        }
    }
    None
}

/// Stateful limiter updated from each response.
#[derive(Debug, Clone)]
pub struct RateLimiter {
    snapshot: RateLimitSnapshot,
    reset_at: Option<Instant>,
    last_request_at: Option<Instant>,
    min_interval: Duration,
}

impl RateLimiter {
    /// A limiter with no minimum interval beyond server headers.
    pub fn new() -> Self {
        RateLimiter::with_min_interval(Duration::ZERO)
    }

    /// A limiter that also waits at least `min_interval` between requests.
    pub fn with_min_interval(min_interval: Duration) -> Self {
        RateLimiter {
            snapshot: RateLimitSnapshot::default(),
            reset_at: None,
            last_request_at: None,
            min_interval,
        }
    }

    pub fn snapshot(&self) -> RateLimitSnapshot {
        self.snapshot
    }

    pub fn min_interval(&self) -> Duration {
        self.min_interval
    }

    /// Note that a request is about to be sent at `now`.
    pub fn note_request(&mut self, now: Instant) {
        self.last_request_at = Some(now);
    }

    /// Update state from a response received at `now`.
    pub fn record_response(&mut self, response: &Response, now: Instant) {
        self.snapshot = RateLimitSnapshot::from_response(response);
        // Header values are untrusted: cap the delay and use checked
        // arithmetic so a huge reset value cannot overflow Instant.
        self.reset_at = self
            .snapshot
            .reset
            .and_then(|delay| now.checked_add(delay.min(MAX_RESET_DELAY)));
        self.last_request_at = Some(now);
    }

    /// How long to wait from `now` before the next request may be sent.
    /// Zero means send now. Unknown server state allows the request, since
    /// the response headers of the first requests establish the bucket.
    pub fn wait_duration(&self, now: Instant) -> Duration {
        let mut wait = Duration::ZERO;
        if self.snapshot.exhausted() {
            if let Some(reset_at) = self.reset_at {
                if let Some(until_reset) = reset_at.checked_duration_since(now) {
                    wait = wait.max(until_reset);
                }
            }
        }
        if !self.min_interval.is_zero() {
            if let Some(last) = self.last_request_at {
                if let Some(earliest) = last.checked_add(self.min_interval) {
                    if let Some(until_interval) = earliest.checked_duration_since(now) {
                        wait = wait.max(until_interval);
                    }
                }
            }
        }
        wait
    }
}

impl Default for RateLimiter {
    fn default() -> Self {
        RateLimiter::new()
    }
}

#[cfg(test)]
mod tests {
    use super::{
        parse_policy_window, parse_retry_after, retry_after_from_response, RateLimitSnapshot,
        RateLimiter,
    };
    use crate::http::response::Response;
    use std::time::{Duration, Instant};

    fn response(headers: Vec<(&str, &str)>) -> Response {
        Response::new(
            200,
            headers
                .into_iter()
                .map(|(n, v)| (n.to_string(), v.to_string()))
                .collect(),
            Vec::new(),
        )
    }

    #[test]
    fn policy_window_parses() {
        assert_eq!(
            parse_policy_window("50;w=30"),
            Some(Duration::from_secs(30))
        );
        assert_eq!(
            parse_policy_window("50;w=30, 100;w=60"),
            Some(Duration::from_secs(30))
        );
        assert_eq!(parse_policy_window("50"), None);
        assert_eq!(parse_policy_window("50;w=abc"), None);
    }

    #[test]
    fn snapshot_parses_headers_and_ignores_garbage() {
        let snap = RateLimitSnapshot::from_response(&response(vec![
            ("RateLimit-Limit", "50"),
            ("RateLimit-Remaining", "49"),
            ("RateLimit-Reset", "30"),
            ("RateLimit-Policy", "50;w=30"),
        ]));
        assert_eq!(snap.limit, Some(50));
        assert_eq!(snap.remaining, Some(49));
        assert_eq!(snap.reset, Some(Duration::from_secs(30)));
        assert_eq!(snap.window, Some(Duration::from_secs(30)));
        assert!(!snap.exhausted());

        let bad = RateLimitSnapshot::from_response(&response(vec![("RateLimit-Limit", "many")]));
        assert_eq!(bad.limit, None);
    }

    #[test]
    fn retry_after_seconds_and_dates() {
        assert_eq!(parse_retry_after("12", 100), Some(Duration::from_secs(12)));
        // 2026-12-31 15:56:23 GMT is epoch 1798732583. At epoch ...570, wait 13.
        assert_eq!(
            parse_retry_after("Thu, 31 Dec 2026 15:56:23 GMT", 1_798_732_570),
            Some(Duration::from_secs(13))
        );
        assert_eq!(parse_retry_after("soon", 0), None);
        let resp = response(vec![("X-Retry-After", "7")]);
        assert_eq!(
            retry_after_from_response(&resp, 0),
            Some(Duration::from_secs(7))
        );
    }

    #[test]
    fn exhausted_bucket_waits_until_reset() {
        let now = Instant::now();
        let mut limiter = RateLimiter::new();
        assert_eq!(limiter.wait_duration(now), Duration::ZERO);
        limiter.record_response(
            &response(vec![
                ("RateLimit-Limit", "50"),
                ("RateLimit-Remaining", "0"),
                ("RateLimit-Reset", "30"),
            ]),
            now,
        );
        assert_eq!(limiter.wait_duration(now), Duration::from_secs(30));
        assert_eq!(
            limiter.wait_duration(now + Duration::from_secs(29)),
            Duration::from_secs(1)
        );
        assert_eq!(
            limiter.wait_duration(now + Duration::from_secs(30)),
            Duration::ZERO
        );
    }

    #[test]
    fn min_interval_paces_requests() {
        let now = Instant::now();
        let mut limiter = RateLimiter::with_min_interval(Duration::from_secs(6));
        limiter.note_request(now);
        assert_eq!(limiter.wait_duration(now), Duration::from_secs(6));
        assert_eq!(
            limiter.wait_duration(now + Duration::from_secs(6)),
            Duration::ZERO
        );
    }
}

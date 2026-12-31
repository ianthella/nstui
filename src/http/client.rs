//! Core HTTP client: sends requests through a transport with the configured
//! User-Agent, header-driven rate limiting, backoff on 429 and server
//! errors, in-memory caching of GET responses, and typed errors.
//!
//! Retry rules, decided in M2: only GET requests are retried automatically.
//! POST requests may change state (official commands), and repeating one
//! after an ambiguous server error could duplicate the action, so a POST
//! failure is returned to the caller at once. 429 and 5xx responses and
//! transport failures on GET are retried within the backoff policy, always
//! waiting at least the server supplied Retry-After delay.

use super::backoff::{BackoffPolicy, JitterRng};
use super::cache::{cache_key, Cache};
use super::error::HttpError;
use super::rate_limit::{retry_after_from_response, RateLimiter};
use super::request::{Method, Request};
use super::response::Response;
use super::transport::{Transport, UreqTransport};
use super::user_agent::UserAgent;
use crate::worker::CancellationToken;
use std::time::{Duration, Instant, SystemTime};

/// Longest single sleep while a cancellation token is set. A backoff or
/// rate limit wait is served in slices of this length, so a cancellation
/// request is noticed within this delay instead of after the whole wait.
const CANCEL_SLEEP_SLICE: Duration = Duration::from_millis(50);

/// Pinned NationStates API version: a newtype so a version is never a bare
/// stringly typed value. 13 was confirmed live on 2026-12-31 (M2 recheck).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ApiVersion(u32);

impl ApiVersion {
    /// Confirmed current on 2026-12-31. Only the two most recent versions
    /// are supported by the server, so recheck before relying on this.
    pub const CURRENT: ApiVersion = ApiVersion(13);

    pub fn new(value: u32) -> Result<Self, HttpError> {
        if value == 0 || value > 999 {
            return Err(HttpError::InvalidRequest(format!(
                "API version {value} is not usable"
            )));
        }
        Ok(ApiVersion(value))
    }

    pub fn get(&self) -> u32 {
        self.0
    }
}

/// Append `v=<version>` to an api.cgi URL that does not already pin a
/// version. Other URLs (for example daily dumps, which have no version
/// parameter) are returned unchanged.
pub fn pin_api_version(url: &str, version: ApiVersion) -> Result<String, HttpError> {
    let (path, query) = match url.split_once('?') {
        Some((path, query)) => (path, query),
        None => return Ok(url.to_string()),
    };
    if !path.ends_with("/cgi-bin/api.cgi") && path != "cgi-bin/api.cgi" {
        return Ok(url.to_string());
    }
    let has_version = query
        .split('&')
        .any(|pair| pair.split('=').next() == Some("v"));
    if has_version {
        return Ok(url.to_string());
    }
    Ok(format!("{url}&v={}", version.get()))
}

/// Client settings. Construct with `ClientConfig::new`, then adjust fields.
#[derive(Debug, Clone)]
pub struct ClientConfig {
    pub user_agent: UserAgent,
    pub timeout: Duration,
    pub backoff: BackoffPolicy,
    pub cache_enabled: bool,
    pub cache_default_ttl: Duration,
    /// Largest accepted response body. Daily dumps are tens of megabytes
    /// and are downloaded in M4 with a larger configured limit.
    pub max_body_bytes: usize,
    /// Version pinned on api.cgi requests. None sends no v parameter.
    pub api_version: Option<ApiVersion>,
    /// Extra pacing between requests, beyond server headers.
    pub min_request_interval: Duration,
}

impl ClientConfig {
    pub fn new(user_agent: UserAgent) -> Self {
        ClientConfig {
            user_agent,
            timeout: Duration::from_secs(30),
            backoff: BackoffPolicy::default(),
            cache_enabled: true,
            cache_default_ttl: Duration::from_secs(60),
            max_body_bytes: 16 * 1024 * 1024,
            api_version: Some(ApiVersion::CURRENT),
            min_request_interval: Duration::ZERO,
        }
    }

    fn validate(&self) -> Result<(), HttpError> {
        if self.timeout.is_zero() {
            return Err(HttpError::InvalidRequest(
                "timeout must be greater than zero".to_string(),
            ));
        }
        if self.max_body_bytes == 0 {
            return Err(HttpError::InvalidRequest(
                "max_body_bytes must be greater than zero".to_string(),
            ));
        }
        Ok(())
    }
}

/// The core client. Owns its transport, limiter, and cache; `execute`
/// takes `&mut self` because bursts update limiter and cache state.
pub struct Client<T: Transport> {
    transport: T,
    config: ClientConfig,
    limiter: RateLimiter,
    cache: Cache,
    rng: JitterRng,
}

impl Client<UreqTransport> {
    /// Client with the production ureq transport.
    pub fn new(config: ClientConfig) -> Result<Self, HttpError> {
        let transport = UreqTransport::new(config.timeout);
        Client::with_transport(transport, config)
    }
}

impl<T: Transport> Client<T> {
    pub fn with_transport(transport: T, config: ClientConfig) -> Result<Self, HttpError> {
        config.validate()?;
        let limiter = RateLimiter::with_min_interval(config.min_request_interval);
        let cache = Cache::new(config.cache_default_ttl);
        Ok(Client {
            transport,
            config,
            limiter,
            cache,
            rng: JitterRng::new(seed_from_system_time()),
        })
    }

    pub fn config(&self) -> &ClientConfig {
        &self.config
    }

    pub fn limiter(&self) -> &RateLimiter {
        &self.limiter
    }

    /// Execute one request. Cache hits return without network traffic.
    pub fn execute(&mut self, request: Request) -> Result<Response, HttpError> {
        self.execute_inner(request, None)
    }

    /// Execute one request with a cancellation token. The token is checked
    /// before the first attempt, before every retry, and during every wait
    /// (rate limit pacing and backoff), in slices of `CANCEL_SLEEP_SLICE`.
    /// A cancelled request returns `HttpError::Cancelled` and never retries.
    pub fn execute_cancellable(
        &mut self,
        request: Request,
        cancel: &CancellationToken,
    ) -> Result<Response, HttpError> {
        self.execute_inner(request, Some(cancel))
    }

    fn execute_inner(
        &mut self,
        request: Request,
        cancel: Option<&CancellationToken>,
    ) -> Result<Response, HttpError> {
        let mut effective = request;
        if !effective.has_header("user-agent") {
            effective = effective.header_unchecked("User-Agent", self.config.user_agent.as_str());
        }
        if let Some(version) = self.config.api_version {
            let pinned = pin_api_version(effective.url(), version)?;
            validate_pinned_url(&pinned)?;
            effective = effective.with_url(pinned);
        }

        let is_get = effective.method() == Method::Get;
        let key = cache_key(effective.method().as_str(), effective.url());
        if is_get && self.config.cache_enabled {
            if let Some(fresh) = self.cache.get_fresh(&key, Instant::now(), epoch_secs_now()) {
                return Ok(fresh);
            }
        }
        let validators = if is_get && self.config.cache_enabled {
            self.cache.validators(&key)
        } else {
            None
        };
        if let Some((etag, last_modified)) = validators {
            if let Some(etag) = etag {
                if !effective.has_header("if-none-match") {
                    effective = effective.header_unchecked("If-None-Match", &etag);
                }
            }
            if let Some(last_modified) = last_modified {
                if !effective.has_header("if-modified-since") {
                    effective = effective.header_unchecked("If-Modified-Since", &last_modified);
                }
            }
        }

        let mut attempt: u32 = 0;
        loop {
            check_cancel(cancel)?;
            attempt += 1;
            let wait = self.limiter.wait_duration(Instant::now());
            sleep(wait, cancel)?;
            self.limiter.note_request(Instant::now());
            let result = self.transport.send(&effective, self.config.max_body_bytes);
            let response = match result {
                Ok(response) => response,
                Err(err) => {
                    if is_get
                        && err.is_retryable_transport()
                        && self.config.backoff.allows_retry(attempt)
                    {
                        let delay =
                            self.config
                                .backoff
                                .delay_for(attempt, None, self.rng.next_unit());
                        sleep(delay, cancel)?;
                        continue;
                    }
                    return Err(err);
                }
            };
            if response.body().len() > self.config.max_body_bytes {
                return Err(HttpError::BodyTooLarge {
                    limit: self.config.max_body_bytes,
                    observed: Some(response.body().len()),
                });
            }
            self.limiter.record_response(&response, Instant::now());
            let status = response.status();
            let retry_after = retry_after_from_response(&response, epoch_secs_now());

            if status == 304 && is_get && self.config.cache_enabled {
                if let Some(refreshed) =
                    self.cache
                        .refresh_on_304(&key, &response, Instant::now(), epoch_secs_now())
                {
                    return Ok(refreshed);
                }
            }

            if is_get && is_retryable_status(status) && self.config.backoff.allows_retry(attempt) {
                let delay =
                    self.config
                        .backoff
                        .delay_for(attempt, retry_after, self.rng.next_unit());
                sleep(delay, cancel)?;
                continue;
            }

            if (200..300).contains(&status) {
                if is_get && self.config.cache_enabled && status == 200 {
                    self.cache
                        .store(&key, response.clone(), Instant::now(), epoch_secs_now());
                }
                return Ok(response);
            }

            let excerpt = HttpError::body_excerpt(response.body());
            if status == 429 {
                return Err(HttpError::RateLimited {
                    retry_after,
                    body_excerpt: excerpt,
                });
            }
            return Err(HttpError::Status {
                status,
                body_excerpt: excerpt,
                retry_after,
            });
        }
    }
}

fn validate_pinned_url(url: &str) -> Result<(), HttpError> {
    super::request::validate_url(url)
}

pub(crate) fn is_retryable_status(status: u16) -> bool {
    matches!(status, 408 | 429 | 500 | 502 | 503 | 504)
}

/// Return `HttpError::Cancelled` when the token is set.
fn check_cancel(cancel: Option<&CancellationToken>) -> Result<(), HttpError> {
    match cancel {
        Some(token) if token.is_cancelled() => Err(HttpError::Cancelled),
        _ => Ok(()),
    }
}

/// Sleep, checking the token between slices. Without a token this is a
/// plain sleep. A cancelled sleep returns at once instead of waiting out
/// the full delay, which can be a minute or more.
fn sleep(duration: Duration, cancel: Option<&CancellationToken>) -> Result<(), HttpError> {
    if duration.is_zero() {
        return Ok(());
    }
    let Some(token) = cancel else {
        std::thread::sleep(duration);
        return Ok(());
    };
    let mut remaining = duration;
    while !remaining.is_zero() {
        check_cancel(Some(token))?;
        let slice = remaining.min(CANCEL_SLEEP_SLICE);
        std::thread::sleep(slice);
        remaining = remaining.saturating_sub(slice);
    }
    Ok(())
}

fn epoch_secs_now() -> u64 {
    match SystemTime::now().duration_since(SystemTime::UNIX_EPOCH) {
        Ok(elapsed) => elapsed.as_secs(),
        Err(_) => 0,
    }
}

fn seed_from_system_time() -> u64 {
    let nanos = match SystemTime::now().duration_since(SystemTime::UNIX_EPOCH) {
        Ok(elapsed) => elapsed.as_nanos() as u64,
        Err(_) => 0,
    };
    nanos ^ u64::from(std::process::id()).wrapping_mul(0x9e37_79b9_7f4a_7c15)
}

#[cfg(test)]
mod tests {
    use super::{pin_api_version, ApiVersion};
    use crate::http::error::HttpError;

    fn must<T>(result: Result<T, HttpError>) -> T {
        match result {
            Ok(value) => value,
            Err(err) => panic!("unexpected error: {err}"),
        }
    }

    #[test]
    fn version_is_appended_once_to_api_urls_only() {
        let v = ApiVersion::CURRENT;
        assert_eq!(v.get(), 13);
        assert_eq!(
            must(pin_api_version(
                "https://www.nationstates.net/cgi-bin/api.cgi?a=version",
                v
            )),
            "https://www.nationstates.net/cgi-bin/api.cgi?a=version&v=13"
        );
        assert_eq!(
            must(pin_api_version(
                "https://www.nationstates.net/cgi-bin/api.cgi?a=version&v=12",
                v
            )),
            "https://www.nationstates.net/cgi-bin/api.cgi?a=version&v=12"
        );
        assert_eq!(
            must(pin_api_version(
                "https://www.nationstates.net/pages/nations.xml.gz",
                v
            )),
            "https://www.nationstates.net/pages/nations.xml.gz"
        );
        assert!(ApiVersion::new(0).is_err());
        assert!(ApiVersion::new(1000).is_err());
    }
}

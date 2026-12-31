//! In-memory response cache for GET requests.
//!
//! Freshness comes from response headers first: Cache-Control max-age wins,
//! then Expires, then the configured default TTL. Responses with no-store
//! are never kept. no-cache responses are kept but always revalidated.
//! Stale entries supply ETag and Last-Modified validators for conditional
//! requests; a 304 response refreshes the stored entry. The cache is bounded
//! in entries. Disk caching is deferred (see DECISIONS.md, M2): a stable
//! on-disk key needs a hash choice that belongs with the M3 cache location.

use super::http_date::parse_http_date;
use super::response::Response;
use std::collections::HashMap;
use std::time::{Duration, Instant};

/// Parsed Cache-Control directives used here.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct CacheControl {
    pub no_store: bool,
    pub no_cache: bool,
    pub max_age: Option<Duration>,
}

/// Parse a Cache-Control header value. Unknown directives are ignored.
pub fn parse_cache_control(value: &str) -> CacheControl {
    let mut out = CacheControl::default();
    for directive in value.split(',') {
        let directive = directive.trim();
        let lower = directive.to_ascii_lowercase();
        if lower == "no-store" {
            out.no_store = true;
        } else if lower == "no-cache" {
            out.no_cache = true;
        } else if let Some(seconds) = lower.strip_prefix("max-age=") {
            if let Ok(parsed) = seconds.trim().parse::<u64>() {
                out.max_age = Some(Duration::from_secs(parsed));
            }
        }
    }
    out
}

impl CacheControl {
    pub fn from_response(response: &Response) -> Self {
        match response.header("cache-control") {
            Some(value) => parse_cache_control(value),
            None => CacheControl::default(),
        }
    }
}

#[derive(Debug, Clone)]
struct Entry {
    response: Response,
    expires_instant: Option<Instant>,
    expires_epoch: Option<u64>,
}

impl Entry {
    fn is_fresh(&self, now: Instant, now_epoch_secs: u64) -> bool {
        if let Some(epoch) = self.expires_epoch {
            return now_epoch_secs < epoch;
        }
        match self.expires_instant {
            Some(at) => now < at,
            None => false,
        }
    }
}

/// Bounded in-memory cache keyed by method and URL.
#[derive(Debug, Clone)]
pub struct Cache {
    entries: HashMap<String, Entry>,
    max_entries: usize,
    default_ttl: Duration,
}

impl Cache {
    pub fn new(default_ttl: Duration) -> Self {
        Cache::with_capacity(default_ttl, 256)
    }

    pub fn with_capacity(default_ttl: Duration, max_entries: usize) -> Self {
        Cache {
            entries: HashMap::new(),
            max_entries: max_entries.max(1),
            default_ttl,
        }
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Fresh cached response for `key`, if one is still fresh.
    pub fn get_fresh(&self, key: &str, now: Instant, now_epoch_secs: u64) -> Option<Response> {
        let entry = self.entries.get(key)?;
        if entry.is_fresh(now, now_epoch_secs) {
            Some(entry.response.clone())
        } else {
            None
        }
    }

    /// Validators for a stale entry, for conditional revalidation.
    pub fn validators(&self, key: &str) -> Option<(Option<String>, Option<String>)> {
        let entry = self.entries.get(key)?;
        Some((
            entry.response.header("etag").map(|v| v.to_string()),
            entry
                .response
                .header("last-modified")
                .map(|v| v.to_string()),
        ))
    }

    pub fn contains(&self, key: &str) -> bool {
        self.entries.contains_key(key)
    }

    /// Store a 200 GET response unless Cache-Control forbids it.
    pub fn store(&mut self, key: &str, response: Response, now: Instant, now_epoch_secs: u64) {
        let control = CacheControl::from_response(&response);
        if control.no_store {
            self.entries.remove(key);
            return;
        }
        let (expires_instant, expires_epoch) =
            expiry(&control, &response, now, now_epoch_secs, self.default_ttl);
        if !self.entries.contains_key(key) && self.entries.len() >= self.max_entries {
            self.evict_earliest();
        }
        self.entries.insert(
            key.to_string(),
            Entry {
                response,
                expires_instant,
                expires_epoch,
            },
        );
    }

    /// Refresh a stale entry from a 304 response: merge headers, recompute
    /// freshness, keep the stored body. Returns the refreshed response.
    pub fn refresh_on_304(
        &mut self,
        key: &str,
        not_modified: &Response,
        now: Instant,
        now_epoch_secs: u64,
    ) -> Option<Response> {
        let entry = self.entries.get(key)?;
        let merged = entry.response.merged_with(not_modified);
        let control = CacheControl::from_response(&merged);
        let (expires_instant, expires_epoch) =
            expiry(&control, &merged, now, now_epoch_secs, self.default_ttl);
        let refreshed = Entry {
            response: merged,
            expires_instant,
            expires_epoch,
        };
        let response = refreshed.response.clone();
        self.entries.insert(key.to_string(), refreshed);
        Some(response)
    }

    fn evict_earliest(&mut self) {
        // Entries without an instant expiry go first, then the earliest
        // instant expiry. Epoch-only entries sort as never expiring here;
        // the bound is a safety limit, not an exact LRU.
        let victim = self
            .entries
            .iter()
            .min_by_key(|(_, entry)| (entry.expires_instant.is_some(), entry.expires_instant))
            .map(|(key, _)| key.clone());
        if let Some(key) = victim {
            self.entries.remove(&key);
        }
    }
}

/// Cache key for a request.
pub fn cache_key(method: &str, url: &str) -> String {
    format!("{method} {url}")
}

fn expiry(
    control: &CacheControl,
    response: &Response,
    now: Instant,
    now_epoch_secs: u64,
    default_ttl: Duration,
) -> (Option<Instant>, Option<u64>) {
    if control.no_cache {
        return (Some(now), None);
    }
    if let Some(max_age) = control.max_age {
        // Cap untrusted max-age so checked arithmetic cannot overflow.
        let capped = max_age.min(Duration::from_secs(86_400));
        return (now.checked_add(capped).or(Some(now)), None);
    }
    if let Some(expires) = response.header("expires") {
        if let Some(epoch) = parse_http_date(expires) {
            let _ = now_epoch_secs;
            return (None, Some(epoch));
        }
    }
    (now.checked_add(default_ttl).or(Some(now)), None)
}

#[cfg(test)]
mod tests {
    use super::{cache_key, parse_cache_control, Cache};
    use crate::http::response::Response;
    use std::time::{Duration, Instant};

    fn resp(headers: Vec<(&str, &str)>, body: &str) -> Response {
        Response::new(
            200,
            headers
                .into_iter()
                .map(|(n, v)| (n.to_string(), v.to_string()))
                .collect(),
            body.as_bytes().to_vec(),
        )
    }

    #[test]
    fn cache_control_parses() {
        let parsed = parse_cache_control("public, max-age=120");
        assert_eq!(parsed.max_age, Some(Duration::from_secs(120)));
        assert!(parse_cache_control("no-store").no_store);
        assert!(parse_cache_control("No-Cache").no_cache);
        assert_eq!(parse_cache_control("max-age=abc").max_age, None);
    }

    #[test]
    fn fresh_then_stale_with_default_ttl() {
        let now = Instant::now();
        let mut cache = Cache::new(Duration::from_secs(60));
        cache.store("k", resp(vec![], "body"), now, 1000);
        assert!(cache.get_fresh("k", now, 1000).is_some());
        assert!(cache
            .get_fresh("k", now + Duration::from_secs(61), 1000)
            .is_none());
        assert!(cache.contains("k"));
    }

    #[test]
    fn no_store_is_never_kept_and_no_cache_is_immediately_stale() {
        let now = Instant::now();
        let mut cache = Cache::new(Duration::from_secs(60));
        cache.store("a", resp(vec![("Cache-Control", "no-store")], "x"), now, 0);
        assert!(!cache.contains("a"));
        cache.store(
            "b",
            resp(vec![("Cache-Control", "no-cache"), ("ETag", "\"v1\"")], "x"),
            now,
            0,
        );
        assert!(cache.get_fresh("b", now, 0).is_none());
        assert_eq!(
            cache.validators("b"),
            Some((Some("\"v1\"".to_string()), None))
        );
    }

    #[test]
    fn expires_header_uses_epoch_and_304_refreshes() {
        let now = Instant::now();
        let mut cache = Cache::new(Duration::from_secs(60));
        // Expires at epoch 1798732583 (2026-12-31 15:56:23 GMT).
        cache.store(
            &cache_key("GET", "https://www.nationstates.net/x"),
            resp(
                vec![
                    ("Expires", "Thu, 31 Dec 2026 15:56:23 GMT"),
                    ("ETag", "\"v1\""),
                ],
                "payload",
            ),
            now,
            1_798_732_000,
        );
        let key = cache_key("GET", "https://www.nationstates.net/x");
        assert!(cache.get_fresh(&key, now, 1_798_732_500).is_some());
        assert!(cache.get_fresh(&key, now, 1_798_732_583).is_none());

        let not_modified = Response::new(
            304,
            vec![("Cache-Control".to_string(), "max-age=30".to_string())],
            Vec::new(),
        );
        let refreshed = cache.refresh_on_304(&key, &not_modified, now, 1_798_732_600);
        assert!(matches!(&refreshed, Some(r) if r.body() == b"payload"));
        assert_eq!(refreshed.map(|r| r.status()), Some(200));
        assert!(cache.get_fresh(&key, now, 1_798_732_600).is_some());
    }

    #[test]
    fn capacity_evicts_oldest_expiry() {
        let now = Instant::now();
        let mut cache = Cache::with_capacity(Duration::from_secs(60), 2);
        cache.store("a", resp(vec![], "a"), now, 0);
        cache.store(
            "b",
            resp(vec![("Cache-Control", "max-age=3600")], "b"),
            now,
            0,
        );
        cache.store("c", resp(vec![], "c"), now, 0);
        assert_eq!(cache.len(), 2);
        assert!(cache.contains("b"));
        assert!(cache.contains("c"));
    }
}

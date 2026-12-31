//! HTTP client, User-Agent, rate limiting, backoff, and caching. M2.
//!
//! - `client`: sends requests (User-Agent, rate limiting, backoff, cache)
//! - `transport`: the transport boundary and the production ureq transport
//! - `user_agent`: the informative User-Agent identifying nstui and the nation
//! - `auth`: nation identity and authentication headers, held in memory only
//! - `rate_limit`: header-driven limiting from RateLimit-* and Retry-After
//! - `backoff`: retry delays with jitter
//! - `cache`: bounded in-memory GET cache with conditional revalidation
//! - `request`, `response`, `error`, `http_date`: values, typed errors, dates

pub mod auth;
pub mod backoff;
pub mod cache;
pub mod client;
pub mod error;
pub mod http_date;
pub mod rate_limit;
pub mod request;
pub mod response;
pub mod transport;
pub mod user_agent;

pub use client::{pin_api_version, ApiVersion, Client, ClientConfig};
pub use error::HttpError;
pub use request::{Method, Request};
pub use response::Response;
pub use transport::{Transport, UreqTransport};
pub use user_agent::UserAgent;

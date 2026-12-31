//! Transport boundary. The client talks to this trait; production uses
//! ureq over rustls, tests use scripted fakes. No other module depends on
//! a concrete HTTP library.

use super::error::HttpError;
use super::request::{Method, Request};
use super::response::Response;
use std::io::Read;
use std::time::Duration;

/// Sends one request and returns the response. Implementations must return
/// an `HttpError`, never panic, for network and protocol failures.
pub trait Transport {
    fn send(&self, request: &Request, max_body_bytes: usize) -> Result<Response, HttpError>;
}

/// Production transport: ureq with rustls (webpki roots), redirects on,
/// a global timeout, and no cookies or proxy features (see DECISIONS.md).
pub struct UreqTransport {
    agent: ureq::Agent,
}

impl UreqTransport {
    pub fn new(timeout: Duration) -> Self {
        let agent = ureq::AgentBuilder::new()
            .timeout(timeout)
            .redirects(10)
            .build();
        UreqTransport { agent }
    }
}

impl Transport for UreqTransport {
    fn send(&self, request: &Request, max_body_bytes: usize) -> Result<Response, HttpError> {
        let mut call = match request.method() {
            Method::Get => self.agent.get(request.url()),
            Method::Post => self.agent.post(request.url()),
        };
        for (name, value) in request.headers() {
            call = call.set(name, value);
        }
        let result = match request.body_bytes() {
            Some(body) => call.send_bytes(body),
            None => call.call(),
        };
        let response = match result {
            Ok(response) => response,
            Err(ureq::Error::Status(_, response)) => response,
            Err(ureq::Error::Transport(err)) => {
                return Err(HttpError::Transport(truncate(&err.to_string())));
            }
        };
        let status = response.status();
        let mut headers = Vec::new();
        for name in response.headers_names() {
            if let Some(value) = response.header(&name) {
                headers.push((name, value.to_string()));
            }
        }
        // Read at most one byte past the limit so an oversized body is an
        // error without buffering unbounded input.
        let limit = (max_body_bytes as u64).saturating_add(1);
        let mut body = Vec::new();
        let read_result = response.into_reader().take(limit).read_to_end(&mut body);
        if let Err(err) = read_result {
            return Err(HttpError::Transport(truncate(&format!(
                "failed while reading the response body: {err}"
            ))));
        }
        if body.len() > max_body_bytes {
            return Err(HttpError::BodyTooLarge {
                limit: max_body_bytes,
                observed: None,
            });
        }
        Ok(Response::new(status, headers, body))
    }
}

fn truncate(text: &str) -> String {
    let mut out: String = text.chars().take(512).collect();
    out = out.trim().to_string();
    out
}

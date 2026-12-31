//! HTTP request values and validation. API responses and caller supplied
//! requests are treated as untrusted input and validated before use.

use super::error::HttpError;

/// HTTP method. Only the methods the client uses are represented.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Method {
    Get,
    Post,
}

impl Method {
    /// Wire name.
    pub fn as_str(&self) -> &'static str {
        match self {
            Method::Get => "GET",
            Method::Post => "POST",
        }
    }
}

impl std::fmt::Display for Method {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

/// One HTTP request. Construct with `Request::get` or `Request::post`, then
/// add headers and a body. Validation runs at construction, so a built
/// request is safe to send.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Request {
    method: Method,
    url: String,
    headers: Vec<(String, String)>,
    body: Option<Vec<u8>>,
}

impl Request {
    /// A GET request for an HTTPS URL.
    pub fn get(url: &str) -> Result<Self, HttpError> {
        Request::new(Method::Get, url)
    }

    /// A POST request for an HTTPS URL.
    pub fn post(url: &str) -> Result<Self, HttpError> {
        Request::new(Method::Post, url)
    }

    pub fn new(method: Method, url: &str) -> Result<Self, HttpError> {
        validate_url(url)?;
        Ok(Request {
            method,
            url: url.to_string(),
            headers: Vec::new(),
            body: None,
        })
    }

    /// Add a header, replacing any existing header with the same name.
    pub fn header(mut self, name: &str, value: &str) -> Result<Self, HttpError> {
        validate_header_name(name)?;
        validate_header_value(name, value)?;
        self.set_header(name, value);
        Ok(self)
    }

    /// Add a header without validation. Only for values this crate produced
    /// and validated itself (User-Agent, authentication, cache conditions).
    pub(crate) fn header_unchecked(mut self, name: &str, value: &str) -> Self {
        self.set_header(name, value);
        self
    }

    /// Set the request body. GET requests must not carry a body.
    pub fn body(mut self, body: Vec<u8>) -> Result<Self, HttpError> {
        if self.method == Method::Get && !body.is_empty() {
            return Err(HttpError::InvalidRequest(
                "GET requests must not have a body".to_string(),
            ));
        }
        self.body = Some(body);
        Ok(self)
    }

    fn set_header(&mut self, name: &str, value: &str) {
        if let Some(slot) = self
            .headers
            .iter_mut()
            .find(|(n, _)| n.eq_ignore_ascii_case(name))
        {
            slot.1 = value.trim().to_string();
        } else {
            self.headers
                .push((name.to_string(), value.trim().to_string()));
        }
    }

    pub fn method(&self) -> Method {
        self.method
    }

    pub fn url(&self) -> &str {
        &self.url
    }

    pub fn headers(&self) -> &[(String, String)] {
        &self.headers
    }

    pub fn body_bytes(&self) -> Option<&[u8]> {
        self.body.as_deref()
    }

    pub fn has_header(&self, name: &str) -> bool {
        self.headers
            .iter()
            .any(|(n, _)| n.eq_ignore_ascii_case(name))
    }

    pub(crate) fn with_url(mut self, url: String) -> Self {
        self.url = url;
        self
    }
}

/// Validate an HTTPS URL without pulling in a URL parser crate. The checks
/// cover the failure modes that matter here: wrong scheme, whitespace or
/// control characters, a missing host, and fragments, which are never sent.
pub fn validate_url(url: &str) -> Result<(), HttpError> {
    if url.is_empty() {
        return Err(HttpError::InvalidUrl("URL is empty".to_string()));
    }
    for ch in url.chars() {
        if ch.is_control() || ch.is_whitespace() {
            return Err(HttpError::InvalidUrl(format!(
                "URL contains whitespace or a control character: {ch:?}"
            )));
        }
    }
    if url.contains('#') {
        return Err(HttpError::InvalidUrl(
            "URL contains a fragment, which is never sent to a server".to_string(),
        ));
    }
    let rest = match url.strip_prefix("https://") {
        Some(rest) => rest,
        None => {
            return Err(HttpError::InvalidUrl(
                "URL must use https, as official API authentication requires HTTPS".to_string(),
            ));
        }
    };
    let host = rest.split(['/', '?']).next().unwrap_or("");
    if host.is_empty() {
        return Err(HttpError::InvalidUrl("URL has no host".to_string()));
    }
    let (hostname, port) = match host.rsplit_once(':') {
        Some((name, port)) if !port.is_empty() && port.bytes().all(|b| b.is_ascii_digit()) => {
            (name, Some(port))
        }
        _ => (host, None),
    };
    let _ = port;
    if hostname.is_empty()
        || !hostname
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '.' | '_'))
    {
        return Err(HttpError::InvalidUrl(format!(
            "URL host {hostname:?} contains characters that cannot be used"
        )));
    }
    Ok(())
}

pub fn validate_header_name(name: &str) -> Result<(), HttpError> {
    if name.is_empty()
        || !name.bytes().all(|b| {
            b.is_ascii_alphanumeric()
                || matches!(
                    b,
                    b'!' | b'#'
                        | b'$'
                        | b'%'
                        | b'&'
                        | b'\''
                        | b'*'
                        | b'+'
                        | b'-'
                        | b'.'
                        | b'^'
                        | b'_'
                        | b'`'
                        | b'|'
                        | b'~'
                )
        })
    {
        return Err(HttpError::InvalidHeader(format!(
            "header name {name:?} is not a valid HTTP token"
        )));
    }
    Ok(())
}

pub fn validate_header_value(name: &str, value: &str) -> Result<(), HttpError> {
    for ch in value.chars() {
        if (ch.is_control() && ch != '\t') || ch == '\u{7f}' {
            return Err(HttpError::InvalidHeader(format!(
                "header {name} contains a control character"
            )));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{validate_url, Method, Request};
    use crate::http::error::HttpError;

    fn must<T>(result: Result<T, HttpError>) -> T {
        match result {
            Ok(value) => value,
            Err(err) => panic!("unexpected error: {err}"),
        }
    }

    #[test]
    fn urls_must_be_https_without_fragments() {
        assert!(validate_url("https://www.nationstates.net/cgi-bin/api.cgi?a=version").is_ok());
        assert!(validate_url("http://www.nationstates.net/").is_err());
        assert!(validate_url("https://www.nationstates.net/\n").is_err());
        assert!(validate_url("https://www.nationstates.net/#frag").is_err());
        assert!(validate_url("https:///no-host").is_err());
        assert!(validate_url("").is_err());
        assert!(validate_url("https://www.nationstates.net:443/x").is_ok());
        assert!(validate_url("https://www.nationstates.net:abc/x").is_err());
    }

    #[test]
    fn headers_replace_and_validate() {
        let req = must(
            must(Request::get(
                "https://www.nationstates.net/cgi-bin/api.cgi?a=version",
            ))
            .header("X-Test", " one "),
        );
        let req = must(req.header("x-test", "two"));
        assert_eq!(req.headers().len(), 1);
        assert_eq!(req.headers()[0].1, "two");
        assert!(Request::get("https://www.nationstates.net/")
            .map(|r| r.header("Bad Name", "v"))
            .is_ok_and(|r| r.is_err()));
        assert!(Request::get("https://www.nationstates.net/")
            .map(|r| r.header("X-Ok", "a\nb"))
            .is_ok_and(|r| r.is_err()));
    }

    #[test]
    fn get_body_is_rejected_post_body_kept() {
        let get_req = must(Request::get("https://www.nationstates.net/"));
        assert!(get_req.body(vec![1, 2]).is_err());
        let post_req = must(
            must(Request::post(
                "https://www.nationstates.net/cgi-bin/api.cgi",
            ))
            .body(vec![1, 2]),
        );
        assert_eq!(post_req.method(), Method::Post);
        assert_eq!(post_req.body_bytes(), Some([1u8, 2].as_slice()));
    }
}

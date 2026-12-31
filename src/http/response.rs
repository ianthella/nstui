//! HTTP response values. Header names are stored lowercase. Bodies are raw
//! bytes; callers decode and validate them for their endpoint.

use super::error::HttpError;

/// One HTTP response.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Response {
    status: u16,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
}

impl Response {
    /// Build a response, normalizing header names to lowercase and trimming
    /// values. Used by the transport and by fixture and fake transports.
    pub fn new(status: u16, headers: Vec<(String, String)>, body: Vec<u8>) -> Self {
        let headers = headers
            .into_iter()
            .map(|(name, value)| (name.trim().to_ascii_lowercase(), value.trim().to_string()))
            .collect();
        Response {
            status,
            headers,
            body,
        }
    }

    pub fn status(&self) -> u16 {
        self.status
    }

    pub fn headers(&self) -> &[(String, String)] {
        &self.headers
    }

    pub fn body(&self) -> &[u8] {
        &self.body
    }

    /// First value for a header, case-insensitive. None when absent.
    pub fn header(&self, name: &str) -> Option<&str> {
        let wanted = name.to_ascii_lowercase();
        self.headers
            .iter()
            .find(|(n, _)| *n == wanted)
            .map(|(_, v)| v.as_str())
    }

    /// Body as UTF-8 text. An error, not a panic, when the body is not UTF-8.
    pub fn text(&self) -> Result<String, HttpError> {
        match std::str::from_utf8(&self.body) {
            Ok(text) => Ok(text.to_string()),
            Err(err) => Err(HttpError::InvalidBody(format!(
                "body is not valid UTF-8 ({err}). The response cannot be used as text."
            ))),
        }
    }

    /// Replace headers present in `other`, keep the rest, take its status.
    /// Used when a conditional request refreshes a cached response (304).
    pub fn merged_with(&self, other: &Response) -> Response {
        let mut headers = self.headers.clone();
        for (name, value) in &other.headers {
            if let Some(slot) = headers.iter_mut().find(|(n, _)| n == name) {
                slot.1 = value.clone();
            } else {
                headers.push((name.clone(), value.clone()));
            }
        }
        Response {
            status: self.status,
            headers,
            body: self.body.clone(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Response;

    #[test]
    fn headers_are_normalized_and_body_decodes() {
        let resp = Response::new(
            200,
            vec![("RateLimit-Limit".to_string(), " 50 ".to_string())],
            b"13".to_vec(),
        );
        assert_eq!(resp.header("RATELIMIT-LIMIT"), Some("50"));
        assert_eq!(resp.header("missing"), None);
        assert!(matches!(resp.text(), Ok(ref t) if t == "13"));
    }

    #[test]
    fn non_utf8_body_is_an_error_not_a_panic() {
        let resp = Response::new(200, Vec::new(), vec![0xff, 0xfe]);
        assert!(resp.text().is_err());
    }
}

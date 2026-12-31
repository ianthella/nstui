//! Typed errors for the HTTP layer. Normal flow does not panic.

use std::fmt;
use std::time::Duration;

/// Maximum body bytes kept in an error message.
const EXCERPT_LIMIT: usize = 512;

/// Error returned by HTTP operations.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HttpError {
    /// The request itself is invalid. The string states the cause.
    InvalidRequest(String),
    /// A header name or value is invalid. The string states the cause.
    InvalidHeader(String),
    /// The URL is invalid or is not an HTTPS URL. The string states the cause.
    InvalidUrl(String),
    /// The transport failed before a usable HTTP response arrived.
    Transport(String),
    /// The response body exceeded the configured size limit.
    BodyTooLarge {
        /// Configured limit in bytes.
        limit: usize,
        /// Observed size in bytes. None means reading stopped at the limit.
        observed: Option<usize>,
    },
    /// The response body is not valid UTF-8 where text was required.
    InvalidBody(String),
    /// The server returned a non-success status that is not a rate limit.
    Status {
        /// HTTP status code.
        status: u16,
        /// Start of the response body, for diagnosis.
        body_excerpt: String,
        /// Server supplied retry delay, when present.
        retry_after: Option<Duration>,
    },
    /// The server returned 429 after all allowed attempts.
    RateLimited {
        /// Server supplied retry delay, when present.
        retry_after: Option<Duration>,
        /// Start of the response body, for diagnosis.
        body_excerpt: String,
    },
    /// The caller cancelled the request with a `CancellationToken`. Any
    /// response already received is discarded and no retry is attempted.
    Cancelled,
}

impl HttpError {
    /// Build a short, bounded excerpt of a response body for an error.
    pub(crate) fn body_excerpt(body: &[u8]) -> String {
        let end = body.len().min(EXCERPT_LIMIT);
        String::from_utf8_lossy(&body[..end]).trim().to_string()
    }

    /// True when retrying the same GET request may succeed.
    pub fn is_retryable_transport(&self) -> bool {
        matches!(self, HttpError::Transport(_))
    }
}

impl fmt::Display for HttpError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            HttpError::InvalidRequest(reason) => {
                write!(
                    f,
                    "invalid request: {reason}. Fix the request and try again."
                )
            }
            HttpError::InvalidHeader(reason) => {
                write!(f, "invalid header: {reason}. Fix the header and try again.")
            }
            HttpError::InvalidUrl(reason) => {
                write!(f, "invalid URL: {reason}. Fix the URL and try again.")
            }
            HttpError::Transport(reason) => {
                write!(
                    f,
                    "request failed: {reason}. Check the connection and try again."
                )
            }
            HttpError::BodyTooLarge { limit, observed } => match observed {
                Some(size) => write!(
                    f,
                    "response body is {size} bytes, over the {limit} byte limit. \
                     Raise the limit or do not request this resource."
                ),
                None => write!(
                    f,
                    "response body exceeds the {limit} byte limit. \
                     Raise the limit or do not request this resource."
                ),
            },
            HttpError::InvalidBody(reason) => {
                write!(
                    f,
                    "invalid response body: {reason}. The response cannot be used."
                )
            }
            HttpError::Status {
                status,
                body_excerpt,
                retry_after,
            } => if body_excerpt.is_empty() {
                write!(
                    f,
                    "server returned status {status}. Check the request and try again."
                )
            } else {
                write!(
                    f,
                    "server returned status {status}: {body_excerpt}. \
                         Check the request and try again."
                )
            }
            .and_then(|()| match retry_after {
                Some(delay) => write!(f, " Retry after {} seconds.", delay.as_secs()),
                None => Ok(()),
            }),
            HttpError::RateLimited {
                retry_after,
                body_excerpt,
            } => if body_excerpt.is_empty() {
                write!(f, "server returned status 429.")
            } else {
                write!(f, "server returned status 429: {body_excerpt}.")
            }
            .and_then(|()| match retry_after {
                Some(delay) => {
                    write!(f, " Retry after {} seconds.", delay.as_secs())
                }
                None => write!(f, " Wait before the next request."),
            }),
            HttpError::Cancelled => {
                write!(f, "request cancelled. No result was used.")
            }
        }
    }
}

impl std::error::Error for HttpError {}

#[cfg(test)]
mod tests {
    use super::HttpError;

    #[test]
    fn excerpt_is_bounded_and_lossy() {
        let body = vec![b'a'; 600];
        assert_eq!(HttpError::body_excerpt(&body).len(), 512);
        assert_eq!(HttpError::body_excerpt(b"  hi\n"), "hi");
        assert_eq!(HttpError::body_excerpt(&[0xff, b'a']), "\u{fffd}a");
    }

    #[test]
    fn status_display_names_the_status() {
        let err = HttpError::Status {
            status: 503,
            body_excerpt: "down".to_string(),
            retry_after: None,
        };
        assert!(err.to_string().contains("503"));
        assert!(err.to_string().contains("down"));
    }
}

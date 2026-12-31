//! Nation identity and authentication headers for the official API.
//!
//! Credentials are held in memory only. This module never writes a secret to
//! disk, to the config file, or to a log. Debug output is redacted.

use super::error::HttpError;
use super::request::Request;
use super::response::Response;
use std::fmt;

/// Maximum accepted nation name length in bytes, after normalization.
const MAX_NATION_BYTES: usize = 100;

/// A nation name, normalized for API use: trimmed, lowercased, and with each
/// run of whitespace replaced by one underscore. NationStates names are not
/// case sensitive, and spaces in URLs are encoded as underscores.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct NationName(String);

impl NationName {
    /// Normalize and validate a nation name.
    pub fn new(input: &str) -> Result<Self, HttpError> {
        let mut out = String::new();
        let mut last_was_underscore = false;
        for ch in input.trim().chars() {
            if ch.is_control()
                || matches!(
                    ch,
                    '<' | '>'
                        | '"'
                        | '\\'
                        | '/'
                        | '('
                        | ')'
                        | '['
                        | ']'
                        | '{'
                        | '}'
                        | ';'
                        | ':'
                        | ','
                        | '?'
                        | '#'
                )
            {
                return Err(HttpError::InvalidRequest(format!(
                    "nation name contains a character that cannot be used: {ch:?}"
                )));
            }
            if ch.is_whitespace() {
                if !out.is_empty() && !last_was_underscore {
                    out.push('_');
                    last_was_underscore = true;
                }
                continue;
            }
            for lower in ch.to_lowercase() {
                out.push(lower);
            }
            last_was_underscore = out.ends_with('_');
        }
        let out = out.trim_matches('_').to_string();
        if out.is_empty() {
            return Err(HttpError::InvalidRequest(
                "nation name is empty".to_string(),
            ));
        }
        if out.len() > MAX_NATION_BYTES {
            return Err(HttpError::InvalidRequest(format!(
                "nation name is over {MAX_NATION_BYTES} bytes"
            )));
        }
        Ok(NationName(out))
    }

    /// Normalized name, suitable for URLs and the User-Agent.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for NationName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

fn validate_secret(kind: &str, value: &str, allow_whitespace: bool) -> Result<(), HttpError> {
    if value.is_empty() {
        return Err(HttpError::InvalidRequest(format!("{kind} value is empty")));
    }
    for ch in value.chars() {
        if ch.is_control() || ch == '\r' || ch == '\n' || (!allow_whitespace && ch.is_whitespace())
        {
            return Err(HttpError::InvalidHeader(format!(
                "{kind} value contains a character that cannot be sent in a header"
            )));
        }
    }
    Ok(())
}

/// An X-Pin session value. Docs describe it as an integer.
#[derive(Clone, PartialEq, Eq)]
pub struct Pin(String);

impl Pin {
    pub fn new(value: &str) -> Result<Self, HttpError> {
        validate_secret("pin", value, false)?;
        if !value.bytes().all(|b| b.is_ascii_digit()) {
            return Err(HttpError::InvalidRequest(
                "pin value is not all digits".to_string(),
            ));
        }
        Ok(Pin(value.to_string()))
    }

    pub(crate) fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for Pin {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Pin(***)")
    }
}

/// A nation password, for X-Password. Held in memory only.
#[derive(Clone, PartialEq, Eq)]
pub struct Password(String);

impl Password {
    pub fn new(value: &str) -> Result<Self, HttpError> {
        validate_secret("password", value, true)?;
        Ok(Password(value.to_string()))
    }

    pub(crate) fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for Password {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Password(***)")
    }
}

/// An X-Autologin value returned by the server after password authentication.
#[derive(Clone, PartialEq, Eq)]
pub struct Autologin(String);

impl Autologin {
    pub fn new(value: &str) -> Result<Self, HttpError> {
        validate_secret("autologin", value, false)?;
        Ok(Autologin(value.to_string()))
    }

    pub(crate) fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for Autologin {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Autologin(***)")
    }
}

/// One authentication method for private shards and commands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NationCredentials {
    /// Send X-Pin. Preferred for bursts after a login.
    Pin(Pin),
    /// Send X-Password. A password login invalidates any earlier session.
    Password(Password),
    /// Send X-Autologin, the code returned after a password login.
    Autologin(Autologin),
}

impl NationCredentials {
    fn header(&self) -> (&'static str, &str) {
        match self {
            NationCredentials::Pin(pin) => ("X-Pin", pin.as_str()),
            NationCredentials::Password(password) => ("X-Password", password.as_str()),
            NationCredentials::Autologin(autologin) => ("X-Autologin", autologin.as_str()),
        }
    }
}

/// Session state for one nation: its normalized name and, when logged in,
/// the current credential. In memory only, for the life of this value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuthSession {
    nation: NationName,
    credentials: Option<NationCredentials>,
}

impl AuthSession {
    /// A session with no credential yet. Public shards need none.
    pub fn new(nation: NationName) -> Self {
        AuthSession {
            nation,
            credentials: None,
        }
    }

    /// A session with a credential to send on requests.
    pub fn with_credentials(nation: NationName, credentials: NationCredentials) -> Self {
        AuthSession {
            nation,
            credentials: Some(credentials),
        }
    }

    pub fn nation(&self) -> &NationName {
        &self.nation
    }

    pub fn credentials(&self) -> Option<&NationCredentials> {
        self.credentials.as_ref()
    }

    /// Add the authentication header to a request, when a credential is set.
    pub fn apply_to(&self, request: Request) -> Request {
        match &self.credentials {
            Some(credentials) => {
                let (name, value) = credentials.header();
                request.header_unchecked(name, value)
            }
            None => request,
        }
    }

    /// Capture an X-Pin response header after a login, per the official docs.
    /// Returns true when a pin was captured and stored.
    pub fn capture_pin_from_response(&mut self, response: &Response) -> bool {
        match response
            .header("x-pin")
            .and_then(|value| Pin::new(value).ok())
        {
            Some(pin) => {
                self.credentials = Some(NationCredentials::Pin(pin));
                true
            }
            None => false,
        }
    }

    /// Capture an X-Autologin response header after a password login.
    /// Returns true when a code was captured and stored.
    pub fn capture_autologin_from_response(&mut self, response: &Response) -> bool {
        match response
            .header("x-autologin")
            .and_then(|value| Autologin::new(value).ok())
        {
            Some(code) => {
                self.credentials = Some(NationCredentials::Autologin(code));
                true
            }
            None => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{AuthSession, NationCredentials, NationName, Password, Pin};
    use crate::http::error::HttpError;
    use crate::http::request::Request;
    use crate::http::response::Response;

    fn must<T>(result: Result<T, HttpError>) -> T {
        match result {
            Ok(value) => value,
            Err(err) => panic!("unexpected error: {err}"),
        }
    }

    fn nation() -> NationName {
        must(NationName::new("testlandia"))
    }

    fn get(url: &str) -> Request {
        must(Request::get(url))
    }

    fn request_header<'a>(request: &'a Request, name: &str) -> Option<&'a str> {
        request
            .headers()
            .iter()
            .find(|(n, _)| n.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    }

    #[test]
    fn nation_name_is_normalized() {
        assert_eq!(
            must(NationName::new("  Test Landia  ")).as_str(),
            "test_landia"
        );
        assert_eq!(
            must(NationName::new("The   Grendels")).as_str(),
            "the_grendels"
        );
        assert!(NationName::new("").is_err());
        assert!(NationName::new("   ").is_err());
        assert!(NationName::new("bad\nname").is_err());
        assert!(NationName::new("bad/name").is_err());
    }

    #[test]
    fn credentials_are_validated_and_redacted() {
        assert!(Pin::new("1234567890").is_ok());
        assert!(Pin::new("12a34").is_err());
        assert!(Pin::new("").is_err());
        assert!(Password::new("").is_err());
        assert!(Password::new("bad\npw").is_err());
        assert!(Password::new("a password with spaces").is_ok());
        assert_eq!(format!("{:?}", must(Pin::new("123"))), "Pin(***)");
        assert_eq!(
            format!("{:?}", must(Password::new("secret"))),
            "Password(***)"
        );
    }

    #[test]
    fn session_applies_header_and_captures_pin() {
        let anonymous = AuthSession::new(nation());
        let req = anonymous.apply_to(get(
            "https://www.nationstates.net/cgi-bin/api.cgi?a=version",
        ));
        assert_eq!(request_header(&req, "X-Pin"), None);

        let mut session = AuthSession::with_credentials(
            nation(),
            NationCredentials::Password(must(Password::new("hunter2"))),
        );
        let req = session.apply_to(get(
            "https://www.nationstates.net/cgi-bin/api.cgi?nation=testlandia&q=unread",
        ));
        assert_eq!(request_header(&req, "X-Password"), Some("hunter2"));

        let login_response = Response::new(
            200,
            vec![
                ("X-Pin".to_string(), "9876543210".to_string()),
                ("X-Autologin".to_string(), "rjK,CEu9".to_string()),
            ],
            Vec::new(),
        );
        assert!(session.capture_pin_from_response(&login_response));
        assert!(matches!(
            session.credentials(),
            Some(NationCredentials::Pin(_))
        ));
        let req = session.apply_to(get(
            "https://www.nationstates.net/cgi-bin/api.cgi?nation=testlandia&q=unread",
        ));
        assert_eq!(request_header(&req, "X-Pin"), Some("9876543210"));

        assert!(session.capture_autologin_from_response(&login_response));
        assert!(matches!(
            session.credentials(),
            Some(NationCredentials::Autologin(_))
        ));
    }
}

//! Typed errors for parsing official API responses. Normal flow does not panic.

use std::fmt;

/// A response body could not be parsed into the expected value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ParseError {
    /// The root element is not the one the parser expects.
    WrongRoot {
        /// Root element name the parser expected.
        expected: &'static str,
        /// Root element name found, or empty when none was found.
        found: String,
    },
    /// A required element is absent or empty.
    MissingElement(&'static str),
    /// An element is present but its value is not valid.
    InvalidValue {
        /// Element or field name.
        field: &'static str,
        /// Short reason.
        reason: String,
    },
}

impl fmt::Display for ParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ParseError::WrongRoot { expected, found } => write!(
                f,
                "API response root is {found:?}, expected {expected:?}. The response may be an error page or a different API version."
            ),
            ParseError::MissingElement(name) => write!(
                f,
                "API response has no {name} element. Check the nation or region name and try again."
            ),
            ParseError::InvalidValue { field, reason } => {
                write!(f, "API response field {field} is not valid: {reason}")
            }
        }
    }
}

impl std::error::Error for ParseError {}

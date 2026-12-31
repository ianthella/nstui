//! Parsing of `a=version`. Source: official API documentation, read 2026-12-31.
//! Live check on 2026-12-31 returned `13`.

use super::error::ParseError;
use crate::http::client::ApiVersion;

/// Parse the body of `a=version`: a single decimal number with optional
/// surrounding whitespace.
pub fn parse_version_body(body: &str) -> Result<ApiVersion, ParseError> {
    let text = body.trim();
    if text.is_empty() || !text.bytes().all(|b| b.is_ascii_digit()) {
        return Err(ParseError::InvalidValue {
            field: "version",
            reason: "expected a decimal number".to_string(),
        });
    }
    let value: u32 = text.parse().map_err(|_| ParseError::InvalidValue {
        field: "version",
        reason: "number is out of range".to_string(),
    })?;
    ApiVersion::new(value).map_err(|err| ParseError::InvalidValue {
        field: "version",
        reason: err.to_string(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_plain_number_with_newline() {
        assert_eq!(parse_version_body("13\n").map(|v| v.get()), Ok(13));
    }

    #[test]
    fn rejects_text_and_empty_bodies() {
        assert!(parse_version_body("").is_err());
        assert!(parse_version_body("version 13").is_err());
        assert!(parse_version_body("-1").is_err());
        assert!(parse_version_body("1.3").is_err());
    }

    #[test]
    fn rejects_zero_and_huge_values() {
        assert!(parse_version_body("0").is_err());
        assert!(parse_version_body("1000").is_err());
        assert!(parse_version_body("99999999999999999999").is_err());
    }
}

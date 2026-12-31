//! Parsing of the public nation shard summary: `nation=(name)&q=name+region`.
//! Source: official API documentation, read 2026-12-31. Verified against the
//! recorded fixture `tests/fixtures/nation_testlandia.txt` (live, 2026-12-31).

use super::error::ParseError;
use super::xml::{decode_entities, element_text, root_element_name};
use crate::api::official::query::RegionName;
use crate::http::auth::NationName;

/// The public summary of a nation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NationSummary {
    /// Normalized nation name, used in URLs.
    pub id: NationName,
    /// Display name as the server returned it, entity-decoded.
    pub name: String,
    /// Region the nation is in.
    pub region: RegionName,
}

/// Parse a nation response with the `name` and `region` shards.
/// The id is derived from NAME with the same normalization as every other
/// nation name in the client, so the `id` attribute is not needed.
pub fn parse_nation_summary(xml: &str) -> Result<NationSummary, ParseError> {
    match root_element_name(xml) {
        Some("NATION") => {}
        other => {
            return Err(ParseError::WrongRoot {
                expected: "NATION",
                found: other.unwrap_or("").to_string(),
            })
        }
    }
    let raw_name = element_text(xml, "NAME").ok_or(ParseError::MissingElement("NAME"))?;
    let name = decode_entities(raw_name);
    if name.is_empty() {
        return Err(ParseError::MissingElement("NAME"));
    }
    let id = NationName::new(&name).map_err(|err| ParseError::InvalidValue {
        field: "NAME",
        reason: err.to_string(),
    })?;
    let raw_region = element_text(xml, "REGION").ok_or(ParseError::MissingElement("REGION"))?;
    let region =
        RegionName::new(&decode_entities(raw_region)).map_err(|err| ParseError::InvalidValue {
            field: "REGION",
            reason: err.to_string(),
        })?;
    Ok(NationSummary { id, name, region })
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIXTURE: &str = "<NATION id=\"testlandia\">\n<NAME>Testlandia</NAME>\n<REGION>Testregionia</REGION>\n</NATION>\n";

    #[test]
    fn parses_name_and_region() {
        let summary = parse_nation_summary(FIXTURE);
        let summary = match summary {
            Ok(summary) => summary,
            Err(err) => panic!("fixture rejected: {err}"),
        };
        assert_eq!(summary.id.as_str(), "testlandia");
        assert_eq!(summary.name, "Testlandia");
        assert_eq!(summary.region.as_str(), "testregionia");
    }

    #[test]
    fn decodes_entities_in_name() {
        let xml = "<NATION id=\"a\"><NAME>A &amp; B</NAME><REGION>R</REGION></NATION>";
        let summary = parse_nation_summary(xml);
        assert!(matches!(summary, Ok(ref s) if s.name == "A & B"));
    }

    #[test]
    fn wrong_root_is_typed() {
        let err = parse_nation_summary("<REGION><NAME>x</NAME></REGION>");
        assert_eq!(
            err,
            Err(ParseError::WrongRoot {
                expected: "NATION",
                found: "REGION".to_string()
            })
        );
    }

    #[test]
    fn missing_elements_are_typed() {
        assert_eq!(
            parse_nation_summary("<NATION id=\"a\"><REGION>R</REGION></NATION>"),
            Err(ParseError::MissingElement("NAME"))
        );
        assert_eq!(
            parse_nation_summary("<NATION id=\"a\"><NAME>A</NAME></NATION>"),
            Err(ParseError::MissingElement("REGION"))
        );
    }

    #[test]
    fn error_page_is_not_a_nation() {
        let err = parse_nation_summary("Unknown nation.");
        assert!(matches!(err, Err(ParseError::WrongRoot { .. })));
    }

    #[test]
    fn invalid_name_is_typed() {
        let err =
            parse_nation_summary("<NATION id=\"a\"><NAME>a/b</NAME><REGION>R</REGION></NATION>");
        assert!(matches!(
            err,
            Err(ParseError::InvalidValue { field: "NAME", .. })
        ));
    }
}

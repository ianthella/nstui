//! Parsing of public region shards. Source: official API documentation, read
//! 2026-12-31. Verified against the recorded fixture
//! `tests/fixtures/region_the_north_pacific.txt` (live, 2026-12-31).
//!
//! The summary combines the name, delegate, factbook, flag, embassies,
//! officers, and tags shards. Happenings are a separate list because a
//! region can have many of them and the shard accepts its own parameters.

use super::error::ParseError;
use super::query::RegionName;
use super::xml::{
    decode_entities_full, element_inners, element_texts, first_element_text, root_element_name,
    strip_cdata,
};
use crate::http::auth::NationName;

/// The public summary of a region.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RegionSummary {
    /// Region id derived from NAME, normalized like every other region name.
    pub id: RegionName,
    /// Display name as the server returned it, entity-decoded.
    pub name: String,
    /// Delegate, or None when the shard is absent or the server sends 0,
    /// which means the region has no WA delegate.
    pub delegate: Option<NationName>,
    /// Factbook body, or None when the shard was not requested. The body is
    /// returned as written, with CDATA and one entity decode undone.
    pub factbook: Option<String>,
    /// Flag image URL, when present.
    pub flag: Option<String>,
    /// Regions this region has an embassy with, in server order.
    pub embassies: Vec<RegionName>,
    /// Regional officers, in server order.
    pub officers: Vec<Officer>,
    /// Region tags, in server order.
    pub tags: Vec<String>,
}

/// One regional officer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Officer {
    pub nation: NationName,
    pub office: String,
    /// Authority letter codes, or None when the server sent none.
    pub authority: Option<String>,
    /// Unix time the office was assigned, when present.
    pub time: Option<u64>,
    /// Nation that assigned the office, when present.
    pub by: Option<NationName>,
    /// Display order, when present. Signed: the server sends negative
    /// values (live recheck 2027-01-01: ORDER -10).
    pub order: Option<i64>,
}

/// One happening line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Happening {
    /// Unix time of the event.
    pub timestamp: u64,
    /// Event text with `@@nation@@` and `%%region%%` markers left as written.
    pub text: String,
}

fn require_root(xml: &str, expected: &'static str) -> Result<(), ParseError> {
    match root_element_name(xml) {
        Some(found) if found == expected => Ok(()),
        other => Err(ParseError::WrongRoot {
            expected,
            found: other.unwrap_or("").to_string(),
        }),
    }
}

fn raw_element<'a>(xml: &'a str, tag: &str) -> Option<&'a str> {
    element_inners(xml, tag).into_iter().next()
}

fn parse_nation_field(xml: &str, tag: &'static str) -> Result<Option<NationName>, ParseError> {
    match first_element_text(xml, tag) {
        Some(text) => {
            let nation = NationName::new(&text).map_err(|err| ParseError::InvalidValue {
                field: tag,
                reason: err.to_string(),
            })?;
            Ok(Some(nation))
        }
        None => Ok(None),
    }
}

fn parse_officer(inner: &str) -> Result<Officer, ParseError> {
    let nation_text =
        first_element_text(inner, "NATION").ok_or(ParseError::MissingElement("NATION"))?;
    let nation = NationName::new(&nation_text).map_err(|err| ParseError::InvalidValue {
        field: "NATION",
        reason: err.to_string(),
    })?;
    let office = first_element_text(inner, "OFFICE").ok_or(ParseError::MissingElement("OFFICE"))?;
    let authority = first_element_text(inner, "AUTHORITY");
    let time = match first_element_text(inner, "TIME") {
        Some(text) => Some(text.parse::<u64>().map_err(|_| ParseError::InvalidValue {
            field: "TIME",
            reason: "expected a unix timestamp".to_string(),
        })?),
        None => None,
    };
    let by = parse_nation_field(inner, "BY")?;
    let order = match first_element_text(inner, "ORDER") {
        Some(text) => Some(text.parse::<i64>().map_err(|_| ParseError::InvalidValue {
            field: "ORDER",
            reason: "expected an integer".to_string(),
        })?),
        None => None,
    };
    Ok(Officer {
        nation,
        office,
        authority,
        time,
        by,
        order,
    })
}

/// Parse a region response carrying the name, delegate, factbook, flag,
/// embassies, officers, and tags shards. Shards that were not requested are
/// None or empty; NAME is required.
pub fn parse_region_summary(xml: &str) -> Result<RegionSummary, ParseError> {
    require_root(xml, "REGION")?;
    let name = first_element_text(xml, "NAME").ok_or(ParseError::MissingElement("NAME"))?;
    if name.is_empty() {
        return Err(ParseError::MissingElement("NAME"));
    }
    let id = RegionName::new(&name).map_err(|err| ParseError::InvalidValue {
        field: "NAME",
        reason: err.to_string(),
    })?;
    // A delegate value of 0 means the region has no WA delegate, confirmed
    // live on 2027-01-01 against the site page for the same region, which
    // shows "WA Delegate: None" while the API sends <DELEGATE>0</DELEGATE>.
    let delegate = match first_element_text(xml, "DELEGATE") {
        Some(text) if text.trim() == "0" => None,
        _ => parse_nation_field(xml, "DELEGATE")?,
    };
    let factbook = raw_element(xml, "FACTBOOK")
        .map(|raw| decode_entities_full(strip_cdata(raw)).trim().to_string());
    let flag = first_element_text(xml, "FLAG");
    let mut embassies = Vec::new();
    for text in element_texts(xml, "EMBASSY") {
        let region = RegionName::new(&text).map_err(|err| ParseError::InvalidValue {
            field: "EMBASSY",
            reason: err.to_string(),
        })?;
        embassies.push(region);
    }
    let mut officers = Vec::new();
    for inner in element_inners(xml, "OFFICER") {
        officers.push(parse_officer(inner)?);
    }
    let tags = element_texts(xml, "TAG");
    Ok(RegionSummary {
        id,
        name,
        delegate,
        factbook,
        flag,
        embassies,
        officers,
        tags,
    })
}

/// Parse a happenings list from a REGION or WORLD response.
pub fn parse_happenings(
    xml: &str,
    expected_root: &'static str,
) -> Result<Vec<Happening>, ParseError> {
    require_root(xml, expected_root)?;
    let mut out = Vec::new();
    for inner in element_inners(xml, "EVENT") {
        let stamp = first_element_text(inner, "TIMESTAMP")
            .ok_or(ParseError::MissingElement("TIMESTAMP"))?;
        let timestamp = stamp.parse::<u64>().map_err(|_| ParseError::InvalidValue {
            field: "TIMESTAMP",
            reason: "expected a unix timestamp".to_string(),
        })?;
        let text = first_element_text(inner, "TEXT").ok_or(ParseError::MissingElement("TEXT"))?;
        out.push(Happening { timestamp, text });
    }
    Ok(out)
}

/// Parse region happenings.
pub fn parse_region_happenings(xml: &str) -> Result<Vec<Happening>, ParseError> {
    parse_happenings(xml, "REGION")
}

/// Parse world happenings.
pub fn parse_world_happenings(xml: &str) -> Result<Vec<Happening>, ParseError> {
    parse_happenings(xml, "WORLD")
}

#[cfg(test)]
mod tests {
    use super::{
        parse_happenings, parse_region_happenings, parse_region_summary, Happening, Officer,
        RegionSummary,
    };
    use crate::api::official::error::ParseError;

    const SUMMARY: &str = "<REGION id=\"test_region\">\n\
<NAME>Test Region</NAME>\n\
<DELEGATE>test_delegate</DELEGATE>\n\
<FACTBOOK><![CDATA[Hello &amp; welcome]]></FACTBOOK>\n\
<FLAG>https://example.invalid/flag.png</FLAG>\n\
<EMBASSIES>\n<EMBASSY>Test Region Two</EMBASSY>\n<EMBASSY>Other Region</EMBASSY>\n</EMBASSIES>\n\
<OFFICERS>\n<OFFICER><NATION>test_delegate</NATION>\n<OFFICE>Vice &#x26; Minister</OFFICE>\n<AUTHORITY>ACP</AUTHORITY>\n<TIME>1794554706</TIME>\n<BY>test_founder</BY>\n<ORDER>1</ORDER>\n</OFFICER>\n</OFFICERS>\n\
<TAGS><TAG>Security Council</TAG>\n<TAG>Game Player</TAG></TAGS>\n\
</REGION>\n";

    #[test]
    fn parses_the_summary_shards() {
        let summary = match parse_region_summary(SUMMARY) {
            Ok(summary) => summary,
            Err(err) => panic!("summary rejected: {err}"),
        };
        assert_eq!(summary.id.as_str(), "test_region");
        assert_eq!(summary.name, "Test Region");
        assert_eq!(
            summary.delegate.as_ref().map(|n| n.as_str()),
            Some("test_delegate")
        );
        assert_eq!(summary.factbook.as_deref(), Some("Hello & welcome"));
        assert_eq!(
            summary.flag.as_deref(),
            Some("https://example.invalid/flag.png")
        );
        let embassies: Vec<&str> = summary.embassies.iter().map(|r| r.as_str()).collect();
        assert_eq!(embassies, vec!["test_region_two", "other_region"]);
        assert_eq!(
            summary.tags,
            vec!["Security Council".to_string(), "Game Player".to_string()]
        );
    }

    #[test]
    fn parses_officer_fields() {
        let summary = match parse_region_summary(SUMMARY) {
            Ok(summary) => summary,
            Err(err) => panic!("summary rejected: {err}"),
        };
        let officer = match summary.officers.first() {
            Some(officer) => officer,
            None => panic!("officer must be parsed"),
        };
        assert_eq!(officer.nation.as_str(), "test_delegate");
        assert_eq!(officer.office, "Vice & Minister");
        assert_eq!(officer.authority.as_deref(), Some("ACP"));
        assert_eq!(officer.time, Some(1794554706));
        assert_eq!(
            officer.by.as_ref().map(|n| n.as_str()),
            Some("test_founder")
        );
        assert_eq!(officer.order, Some(1));
    }

    #[test]
    fn negative_order_and_zero_delegate_parse() {
        // Live shapes confirmed 2027-01-01 (see DECISIONS.md, M4.3a live
        // smoke entry): ORDER can be negative, and DELEGATE 0 means the
        // region has no WA delegate.
        let xml = "<REGION><NAME>R</NAME><DELEGATE>0</DELEGATE><OFFICERS>\
                   <OFFICER><NATION>n</NATION><OFFICE>O</OFFICE><ORDER>-10</ORDER></OFFICER>\
                   </OFFICERS></REGION>";
        let summary = match parse_region_summary(xml) {
            Ok(summary) => summary,
            Err(err) => panic!("summary rejected: {err}"),
        };
        assert_eq!(summary.delegate, None);
        let officer = match summary.officers.first() {
            Some(officer) => officer,
            None => panic!("officer must be parsed"),
        };
        assert_eq!(officer.order, Some(-10));
    }

    #[test]
    fn absent_optional_shards_are_none_or_empty() {
        let xml = "<REGION><NAME>Test Region</NAME></REGION>";
        let summary = match parse_region_summary(xml) {
            Ok(summary) => summary,
            Err(err) => panic!("summary rejected: {err}"),
        };
        assert_eq!(summary.delegate, None);
        assert_eq!(summary.factbook, None);
        assert_eq!(summary.flag, None);
        assert!(summary.embassies.is_empty());
        assert!(summary.officers.is_empty());
        assert!(summary.tags.is_empty());
    }

    #[test]
    fn wrong_root_is_typed() {
        let err = parse_region_summary("<WORLD><NAME>x</NAME></WORLD>");
        assert_eq!(
            err,
            Err(ParseError::WrongRoot {
                expected: "REGION",
                found: "WORLD".to_string()
            })
        );
    }

    #[test]
    fn missing_name_is_typed() {
        assert_eq!(
            parse_region_summary("<REGION><DELEGATE>x</DELEGATE></REGION>"),
            Err(ParseError::MissingElement("NAME"))
        );
    }

    #[test]
    fn invalid_embassy_is_typed() {
        let xml =
            "<REGION><NAME>R</NAME><EMBASSIES><EMBASSY>a&amp;b</EMBASSY></EMBASSIES></REGION>";
        assert!(matches!(
            parse_region_summary(xml),
            Err(ParseError::InvalidValue {
                field: "EMBASSY",
                ..
            })
        ));
    }

    #[test]
    fn invalid_officer_field_is_typed() {
        let xml = "<REGION><NAME>R</NAME><OFFICERS><OFFICER><NATION>a/b</NATION><OFFICE>x</OFFICE></OFFICER></OFFICERS></REGION>";
        assert!(matches!(
            parse_region_summary(xml),
            Err(ParseError::InvalidValue {
                field: "NATION",
                ..
            })
        ));
    }

    #[test]
    fn error_page_is_not_a_region() {
        assert!(matches!(
            parse_region_summary("Unknown region."),
            Err(ParseError::WrongRoot { .. })
        ));
    }

    const HAPPENINGS: &str = "<REGION id=\"r\">\n<HAPPENINGS>\n<EVENT>\n<TIMESTAMP>1798755093</TIMESTAMP>\n<TEXT>@@big_bejr@@ was founded.</TEXT>\n</EVENT>\n<EVENT>\n<TIMESTAMP>1798754216</TIMESTAMP>\n<TEXT>@@x@@ departed this region for %%y%%.</TEXT>\n</EVENT>\n\n</HAPPENINGS>\n</REGION>\n";

    #[test]
    fn parses_happenings_in_order() {
        let events = match parse_region_happenings(HAPPENINGS) {
            Ok(events) => events,
            Err(err) => panic!("happenings rejected: {err}"),
        };
        assert_eq!(events.len(), 2);
        assert_eq!(events[0].timestamp, 1798755093);
        assert_eq!(events[0].text, "@@big_bejr@@ was founded.");
        assert_eq!(events[1].timestamp, 1798754216);
    }

    #[test]
    fn happenings_root_must_match() {
        assert!(matches!(
            parse_happenings(HAPPENINGS, "WORLD"),
            Err(ParseError::WrongRoot {
                expected: "WORLD",
                ..
            })
        ));
    }

    #[test]
    fn happening_missing_text_is_typed() {
        let xml =
            "<REGION><HAPPENINGS><EVENT><TIMESTAMP>1</TIMESTAMP></EVENT></HAPPENINGS></REGION>";
        assert_eq!(
            parse_region_happenings(xml),
            Err(ParseError::MissingElement("TEXT"))
        );
    }

    #[test]
    fn happening_summary_type_is_available_for_screens() {
        // Compile-time check that the payload types are nameable and cloneable.
        let summary = RegionSummary {
            id: match crate::api::official::query::RegionName::new("r") {
                Ok(id) => id,
                Err(_) => panic!("id rejected"),
            },
            name: "R".to_string(),
            delegate: None,
            factbook: None,
            flag: None,
            embassies: Vec::new(),
            officers: Vec::new(),
            tags: Vec::new(),
        };
        let officer = Officer {
            nation: match crate::http::auth::NationName::new("n") {
                Ok(n) => n,
                Err(_) => panic!("nation rejected"),
            },
            office: "O".to_string(),
            authority: None,
            time: None,
            by: None,
            order: None,
        };
        let event = Happening {
            timestamp: 1,
            text: "t".to_string(),
        };
        let cloned = (summary, officer, event);
        assert_eq!(cloned.2.timestamp, 1);
    }
}

//! Parsing of public world shards. Source: official API documentation, read
//! 2026-12-31. Verified against the recorded fixtures
//! `tests/fixtures/world_summary.txt` and
//! `tests/fixtures/world_regionsbytag.txt` (live, 2026-12-31).
//!
//! The summary combines the numnations, numregions, newnations,
//! featuredregion, and lasteventid shards. Regions by tag is a separate
//! list because the shard accepts its own tag parameter.

use super::error::ParseError;
use super::query::RegionName;
use super::xml::{first_element_text, root_element_name};
use crate::http::auth::NationName;

/// The public summary of the game world.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorldSummary {
    pub num_nations: u64,
    pub num_regions: u64,
    /// Newest nations, in server order.
    pub new_nations: Vec<NationName>,
    /// Today's featured region, when present.
    pub featured_region: Option<RegionName>,
    /// Highest event id the server has issued, when present.
    pub last_event_id: Option<u64>,
}

/// A list of region names returned by the regionsbytag shard.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RegionsByTag {
    pub regions: Vec<RegionName>,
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

fn parse_u64_field(xml: &str, tag: &'static str) -> Result<Option<u64>, ParseError> {
    match first_element_text(xml, tag) {
        Some(text) => {
            let value = text.parse::<u64>().map_err(|_| ParseError::InvalidValue {
                field: tag,
                reason: "expected an integer".to_string(),
            })?;
            Ok(Some(value))
        }
        None => Ok(None),
    }
}

fn split_commas(text: &str) -> Vec<&str> {
    text.split(',')
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .collect()
}

/// Parse a world response carrying the numnations, numregions, newnations,
/// featuredregion, and lasteventid shards. NUMNATIONS and NUMREGIONS are
/// required; the rest are None or empty when not requested.
pub fn parse_world_summary(xml: &str) -> Result<WorldSummary, ParseError> {
    require_root(xml, "WORLD")?;
    let num_nations =
        parse_u64_field(xml, "NUMNATIONS")?.ok_or(ParseError::MissingElement("NUMNATIONS"))?;
    let num_regions =
        parse_u64_field(xml, "NUMREGIONS")?.ok_or(ParseError::MissingElement("NUMREGIONS"))?;
    let mut new_nations = Vec::new();
    if let Some(text) = first_element_text(xml, "NEWNATIONS") {
        for part in split_commas(&text) {
            let nation = NationName::new(part).map_err(|err| ParseError::InvalidValue {
                field: "NEWNATIONS",
                reason: err.to_string(),
            })?;
            new_nations.push(nation);
        }
    }
    let featured_region = match first_element_text(xml, "FEATUREDREGION") {
        Some(text) => {
            let region = RegionName::new(&text).map_err(|err| ParseError::InvalidValue {
                field: "FEATUREDREGION",
                reason: err.to_string(),
            })?;
            Some(region)
        }
        None => None,
    };
    let last_event_id = parse_u64_field(xml, "LASTEVENTID")?;
    Ok(WorldSummary {
        num_nations,
        num_regions,
        new_nations,
        featured_region,
        last_event_id,
    })
}

/// Parse the REGIONS element of a regionsbytag response: a comma-separated
/// list of region names.
pub fn parse_regions_by_tag(xml: &str) -> Result<RegionsByTag, ParseError> {
    require_root(xml, "WORLD")?;
    let text = first_element_text(xml, "REGIONS").ok_or(ParseError::MissingElement("REGIONS"))?;
    let mut regions = Vec::new();
    for part in split_commas(&text) {
        let region = RegionName::new(part).map_err(|err| ParseError::InvalidValue {
            field: "REGIONS",
            reason: err.to_string(),
        })?;
        regions.push(region);
    }
    Ok(RegionsByTag { regions })
}

#[cfg(test)]
mod tests {
    use super::{parse_regions_by_tag, parse_world_summary, RegionsByTag, WorldSummary};
    use crate::api::official::error::ParseError;

    const SUMMARY: &str = "<WORLD>\n\
<NUMNATIONS>339555</NUMNATIONS>\n\
<NUMREGIONS>32443</NUMREGIONS>\n\
<FEATUREDREGION>effort</FEATUREDREGION>\n\
<NEWNATIONS>christian_card_fellowship,jsn3, balinghoy ,</NEWNATIONS>\n\
<LASTEVENTID>398543387</LASTEVENTID>\n\
</WORLD>\n";

    #[test]
    fn parses_the_summary_shards() {
        let summary = match parse_world_summary(SUMMARY) {
            Ok(summary) => summary,
            Err(err) => panic!("summary rejected: {err}"),
        };
        assert_eq!(summary.num_nations, 339555);
        assert_eq!(summary.num_regions, 32443);
        assert_eq!(
            summary
                .new_nations
                .iter()
                .map(|n| n.as_str())
                .collect::<Vec<_>>(),
            vec!["christian_card_fellowship", "jsn3", "balinghoy"]
        );
        assert_eq!(
            summary.featured_region.as_ref().map(|r| r.as_str()),
            Some("effort")
        );
        assert_eq!(summary.last_event_id, Some(398543387));
    }

    #[test]
    fn absent_optional_shards_are_none_or_empty() {
        let xml = "<WORLD><NUMNATIONS>1</NUMNATIONS><NUMREGIONS>2</NUMREGIONS></WORLD>";
        let summary = match parse_world_summary(xml) {
            Ok(summary) => summary,
            Err(err) => panic!("summary rejected: {err}"),
        };
        assert_eq!(summary.new_nations, Vec::new());
        assert_eq!(summary.featured_region, None);
        assert_eq!(summary.last_event_id, None);
    }

    #[test]
    fn missing_required_counts_are_typed() {
        assert_eq!(
            parse_world_summary("<WORLD><NUMREGIONS>2</NUMREGIONS></WORLD>"),
            Err(ParseError::MissingElement("NUMNATIONS"))
        );
        assert_eq!(
            parse_world_summary("<WORLD><NUMNATIONS>1</NUMNATIONS></WORLD>"),
            Err(ParseError::MissingElement("NUMREGIONS"))
        );
    }

    #[test]
    fn wrong_root_is_typed() {
        assert_eq!(
            parse_world_summary("<REGION><NUMNATIONS>1</NUMNATIONS></REGION>"),
            Err(ParseError::WrongRoot {
                expected: "WORLD",
                found: "REGION".to_string()
            })
        );
    }

    #[test]
    fn invalid_count_is_typed() {
        let xml = "<WORLD><NUMNATIONS>many</NUMNATIONS><NUMREGIONS>2</NUMREGIONS></WORLD>";
        assert!(matches!(
            parse_world_summary(xml),
            Err(ParseError::InvalidValue {
                field: "NUMNATIONS",
                ..
            })
        ));
    }

    #[test]
    fn invalid_new_nation_is_typed() {
        let xml = "<WORLD><NUMNATIONS>1</NUMNATIONS><NUMREGIONS>2</NUMREGIONS><NEWNATIONS>a/b</NEWNATIONS></WORLD>";
        assert!(matches!(
            parse_world_summary(xml),
            Err(ParseError::InvalidValue {
                field: "NEWNATIONS",
                ..
            })
        ));
    }

    #[test]
    fn error_page_is_not_the_world() {
        assert!(matches!(
            parse_world_summary("Unknown shard."),
            Err(ParseError::WrongRoot { .. })
        ));
    }

    #[test]
    fn parses_regions_by_tag_list() {
        let xml = "<WORLD><REGIONS>Aeternum,Aggregate,Alliance of Storage Power</REGIONS></WORLD>";
        let parsed = match parse_regions_by_tag(xml) {
            Ok(parsed) => parsed,
            Err(err) => panic!("regions rejected: {err}"),
        };
        let regions: Vec<&str> = parsed.regions.iter().map(|r| r.as_str()).collect();
        assert_eq!(
            regions,
            vec!["aeternum", "aggregate", "alliance_of_storage_power"]
        );
    }

    #[test]
    fn regions_by_tag_requires_the_regions_element() {
        assert_eq!(
            parse_regions_by_tag("<WORLD></WORLD>"),
            Err(ParseError::MissingElement("REGIONS"))
        );
    }

    #[test]
    fn invalid_region_name_is_typed() {
        let xml = "<WORLD><REGIONS>a&amp;b</REGIONS></WORLD>";
        assert!(matches!(
            parse_regions_by_tag(xml),
            Err(ParseError::InvalidValue {
                field: "REGIONS",
                ..
            })
        ));
    }

    #[test]
    fn payload_types_are_nameable_for_screens() {
        let summary = WorldSummary {
            num_nations: 1,
            num_regions: 2,
            new_nations: Vec::new(),
            featured_region: None,
            last_event_id: None,
        };
        let list = RegionsByTag {
            regions: Vec::new(),
        };
        let cloned = (summary, list);
        assert_eq!(cloned.0.num_regions, 2);
        assert!(cloned.1.regions.is_empty());
    }
}

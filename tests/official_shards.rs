//! Integration tests for the M4.3 public region and world shard parsers.
//! These run against recorded fixtures only. They never call the live
//! NationStates API.

use nstui::api::official::region::{
    parse_happenings, parse_region_happenings, parse_region_summary,
};
use nstui::api::official::world::{parse_regions_by_tag, parse_world_summary};

/// Fixtures keep the status line and headers, then a blank line, then the body.
fn fixture_body(raw: &str) -> &str {
    match raw.split_once("\n\n") {
        Some((_, body)) => body,
        None => raw,
    }
}

#[test]
fn region_fixture_parses_the_summary() {
    let raw = include_str!("fixtures/region_the_north_pacific.txt");
    let summary = match parse_region_summary(fixture_body(raw)) {
        Ok(summary) => summary,
        Err(err) => panic!("region fixture rejected: {err}"),
    };
    assert_eq!(summary.id.as_str(), "the_north_pacific");
    assert_eq!(summary.name, "The North Pacific");
    assert_eq!(
        summary.delegate.as_ref().map(|n| n.as_str()),
        Some("islandwalk")
    );
    assert_eq!(
        summary.flag.as_deref(),
        Some("https://www.nationstates.net/images/flags/uploads/rflags/the_north_pacific__543939.png")
    );
    // Two embassies carry type="invited"; the reader accepts attributes on
    // the opening tag, so all 45 entries are parsed.
    assert_eq!(summary.embassies.len(), 45);
    assert_eq!(summary.embassies[0].as_str(), "the_west_pacific");
    assert_eq!(summary.embassies[43].as_str(), "inter_galactical_assembly");
    assert_eq!(summary.embassies[44].as_str(), "the_peaceplaician_hotel");
    assert_eq!(summary.officers.len(), 12);
    assert_eq!(summary.officers[0].nation.as_str(), "chipoli");
    assert_eq!(summary.officers[0].order, Some(2));
    assert_eq!(summary.tags.len(), 24);
    assert!(summary.tags.contains(&"Security Council".to_string()));
    assert!(summary
        .factbook
        .as_deref()
        .is_some_and(|body| body.starts_with("[b][color=#245896]")));
}

#[test]
fn region_fixture_parses_happenings() {
    let raw = include_str!("fixtures/region_happenings.txt");
    let events = match parse_region_happenings(fixture_body(raw)) {
        Ok(events) => events,
        Err(err) => panic!("happenings fixture rejected: {err}"),
    };
    assert_eq!(events.len(), 10);
    assert_eq!(events[0].timestamp, 1798755093);
    assert_eq!(events[0].text, "@@big_bejr@@ was founded.");
    assert_eq!(
        events[1].text,
        "@@florao_da_america@@ departed this region for %%the_leftist_assembly%%."
    );
    assert!(events
        .windows(2)
        .all(|pair| pair[0].timestamp >= pair[1].timestamp));
}

#[test]
fn happenings_parser_accepts_a_world_root() {
    let xml = "<WORLD><HAPPENINGS><EVENT><TIMESTAMP>1</TIMESTAMP><TEXT>x</TEXT></EVENT></HAPPENINGS></WORLD>";
    let events = match parse_happenings(xml, "WORLD") {
        Ok(events) => events,
        Err(err) => panic!("world happenings rejected: {err}"),
    };
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].timestamp, 1);
}

#[test]
fn world_fixture_parses_the_summary() {
    let raw = include_str!("fixtures/world_summary.txt");
    let summary = match parse_world_summary(fixture_body(raw)) {
        Ok(summary) => summary,
        Err(err) => panic!("world fixture rejected: {err}"),
    };
    assert_eq!(summary.num_nations, 339555);
    assert_eq!(summary.num_regions, 32443);
    assert_eq!(summary.new_nations.len(), 50);
    assert_eq!(summary.new_nations[0].as_str(), "christian_card_fellowship");
    assert_eq!(
        summary.featured_region.as_ref().map(|r| r.as_str()),
        Some("effort")
    );
    assert_eq!(summary.last_event_id, Some(398543387));
}

#[test]
fn world_fixture_parses_regions_by_tag() {
    let raw = include_str!("fixtures/world_regionsbytag.txt");
    let parsed = match parse_regions_by_tag(fixture_body(raw)) {
        Ok(parsed) => parsed,
        Err(err) => panic!("regionsbytag fixture rejected: {err}"),
    };
    assert_eq!(parsed.regions.len(), 89);
    assert_eq!(parsed.regions[0].as_str(), "aeternum");
    assert_eq!(parsed.regions[1].as_str(), "aggregate");
    assert_eq!(
        parsed.regions.last().map(|r| r.as_str()),
        Some("vylixan_prime")
    );
}

//! Integration tests for the M4 official read endpoints (item 1). These run
//! against recorded fixtures only. They never call the live NationStates API.

use nstui::api::official::nation::parse_nation_summary;
use nstui::api::official::query::{shard_url, RegionName, Scope, ShardList};
use nstui::api::official::version::parse_version_body;
use nstui::http::auth::NationName;

/// Fixtures keep the status line and headers, then a blank line, then the body.
fn fixture_body(raw: &str) -> &str {
    match raw.split_once("\n\n") {
        Some((_, body)) => body,
        None => raw,
    }
}

#[test]
fn version_fixture_parses_to_pinned_version() {
    let raw = include_str!("fixtures/version.txt");
    let version = parse_version_body(fixture_body(raw));
    assert_eq!(version.map(|v| v.get()), Ok(13));
}

#[test]
fn nation_fixture_parses_name_and_region() {
    let raw = include_str!("fixtures/nation_testlandia.txt");
    let summary = match parse_nation_summary(fixture_body(raw)) {
        Ok(summary) => summary,
        Err(err) => panic!("nation fixture rejected: {err}"),
    };
    assert_eq!(summary.id.as_str(), "testlandia");
    assert_eq!(summary.name, "Testlandia");
    assert_eq!(summary.region.as_str(), "testregionia");
}

#[test]
fn nation_request_url_matches_fixture_request() {
    let nation = match NationName::new("Testlandia") {
        Ok(nation) => nation,
        Err(err) => panic!("nation rejected: {err}"),
    };
    let shards = match ShardList::new(&["name", "region"]) {
        Ok(shards) => shards,
        Err(err) => panic!("shards rejected: {err}"),
    };
    assert_eq!(
        shard_url(&Scope::Nation(nation), &shards),
        "https://www.nationstates.net/cgi-bin/api.cgi?nation=testlandia&q=name+region"
    );
}

#[test]
fn region_names_with_spaces_normalize_for_urls() {
    let region = match RegionName::new("Testregionia Two") {
        Ok(region) => region,
        Err(err) => panic!("region rejected: {err}"),
    };
    let shards = match ShardList::new(&["census"]) {
        Ok(shards) => shards,
        Err(err) => panic!("shards rejected: {err}"),
    };
    assert_eq!(
        shard_url(&Scope::Region(region), &shards),
        "https://www.nationstates.net/cgi-bin/api.cgi?region=testregionia_two&q=census"
    );
}

#[test]
fn error_page_body_is_rejected_as_nation() {
    assert!(parse_nation_summary("Unknown nation.").is_err());
}

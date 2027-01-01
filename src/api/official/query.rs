//! Public api.cgi request URLs built from validated scopes and shard lists.
//!
//! Source: official API documentation, read 2026-12-31. Shards are requested
//! with `q=shard1+shard2`. Scope is `nation=`, `region=`, or none for world
//! shards. Many shards in one request count as one request against the
//! official rate limit. The client adds the pinned `v=` version.

use crate::http::auth::NationName;
use crate::http::error::HttpError;

/// Base URL for the official API. HTTPS only.
pub const API_CGI_URL: &str = "https://www.nationstates.net/cgi-bin/api.cgi";

const MAX_SHARD_NAME_BYTES: usize = 32;
const MAX_REGION_NAME_BYTES: usize = 100;

/// A region name, normalized like a nation name: trimmed, lowercased, and
/// with each run of whitespace replaced by one underscore.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct RegionName(String);

impl RegionName {
    /// Normalize and validate a region name.
    pub fn new(input: &str) -> Result<Self, HttpError> {
        let mut out = String::new();
        let mut pending_space = false;
        for ch in input.trim().chars() {
            if ch.is_control()
                || matches!(
                    ch,
                    '<' | '>' | '"' | '\\' | '/' | '?' | '#' | '&' | '=' | '+' | '%'
                )
            {
                return Err(HttpError::InvalidRequest(format!(
                    "region name contains a character that cannot be used: {ch:?}"
                )));
            }
            if ch.is_whitespace() {
                pending_space = !out.is_empty();
                continue;
            }
            if pending_space {
                out.push('_');
                pending_space = false;
            }
            out.extend(ch.to_lowercase());
        }
        if out.is_empty() {
            return Err(HttpError::InvalidRequest(
                "region name is empty".to_string(),
            ));
        }
        if out.len() > MAX_REGION_NAME_BYTES {
            return Err(HttpError::InvalidRequest(format!(
                "region name is over {MAX_REGION_NAME_BYTES} bytes"
            )));
        }
        Ok(RegionName(out))
    }

    /// Normalized name, suitable for URLs.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// The entity a shard request is about.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Scope {
    /// A nation, for `nation=`.
    Nation(NationName),
    /// A region, for `region=`.
    Region(RegionName),
    /// World shards, with no scope parameter.
    World,
}

fn validate_shard_name(name: &str) -> Result<String, HttpError> {
    let valid = !name.is_empty()
        && name.len() <= MAX_SHARD_NAME_BYTES
        && name
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_');
    if !valid {
        return Err(HttpError::InvalidRequest(format!(
            "shard name {name:?} must be 1 to {MAX_SHARD_NAME_BYTES} lowercase letters, digits, or underscores"
        )));
    }
    Ok(name.to_string())
}

/// One shard in a `q=` list, with optional parameters appended after `;`.
/// For example `regionsbytag;tags=socialist,-minuscule` or
/// `happenings;limit=5`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShardSpec {
    name: String,
    parameters: Vec<(String, String)>,
}

impl ShardSpec {
    /// A shard with no parameters. The name uses lowercase ASCII letters,
    /// digits, and underscores.
    pub fn new(name: &str) -> Result<Self, HttpError> {
        Ok(ShardSpec {
            name: validate_shard_name(name)?,
            parameters: Vec::new(),
        })
    }

    /// Append one `;key=value` parameter. The key uses the same alphabet as
    /// a shard name. The value is percent-encoded where it could otherwise
    /// change the query structure.
    pub fn with_parameter(mut self, key: &str, value: &str) -> Result<Self, HttpError> {
        let key = validate_shard_name(key)?;
        if value.is_empty() {
            return Err(HttpError::InvalidRequest(format!(
                "parameter {key} needs a value"
            )));
        }
        let value = encode_parameter_value(value)?;
        self.parameters.push((key, value));
        Ok(self)
    }

    /// The shard name without parameters.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The parameters in the order they were added.
    pub fn parameters(&self) -> &[(String, String)] {
        &self.parameters
    }

    /// The shard as it appears in `q=`: `name`, then `;key=value` for each
    /// parameter.
    pub fn as_query_value(&self) -> String {
        let mut out = self.name.clone();
        for (key, value) in &self.parameters {
            out.push(';');
            out.push_str(key);
            out.push('=');
            out.push_str(value);
        }
        out
    }
}

/// Percent-encode a shard parameter value. Unreserved characters, `+`, and
/// the tag separators `,` and `-` are left as written. `&`, `=`, `;`, `#`,
/// and `%` are rejected because they would change the query structure or an
/// escape. Spaces become `%20`. The server decodes `%20`, confirmed live on
/// 2026-12-31.
fn encode_parameter_value(value: &str) -> Result<String, HttpError> {
    let mut out = String::with_capacity(value.len());
    for byte in value.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'+' | b',' | b'.' | b'-' | b'_') {
            out.push(char::from(byte));
        } else if byte == b' ' {
            out.push_str("%20");
        } else if byte.is_ascii_control() || matches!(byte, b'&' | b'=' | b';' | b'#' | b'%') {
            return Err(HttpError::InvalidRequest(format!(
                "shard parameter value contains a character that cannot be used: {byte:?}"
            )));
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    Ok(out)
}

/// A non-empty list of shard specs, each validated.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShardList(Vec<ShardSpec>);

impl ShardList {
    /// Validate shard names. Names use lowercase ASCII letters, digits, and
    /// underscores. The list must not be empty.
    pub fn new(names: &[&str]) -> Result<Self, HttpError> {
        if names.is_empty() {
            return Err(HttpError::InvalidRequest(
                "at least one shard name is required".to_string(),
            ));
        }
        let mut out = Vec::with_capacity(names.len());
        for name in names {
            out.push(ShardSpec::new(name)?);
        }
        Ok(ShardList(out))
    }

    /// A list from already-validated shard specs. The list must not be
    /// empty.
    pub fn from_specs(specs: Vec<ShardSpec>) -> Result<Self, HttpError> {
        if specs.is_empty() {
            return Err(HttpError::InvalidRequest(
                "at least one shard name is required".to_string(),
            ));
        }
        Ok(ShardList(specs))
    }

    /// Shard specs joined with `+`, as the API expects in `q=`.
    pub fn as_query_value(&self) -> String {
        self.0
            .iter()
            .map(ShardSpec::as_query_value)
            .collect::<Vec<_>>()
            .join("+")
    }
}

/// Build a GET URL for a shard request. The result is not pinned to a
/// version; the client adds `v=` when it sends the request.
pub fn shard_url(scope: &Scope, shards: &ShardList) -> String {
    let q = shards.as_query_value();
    match scope {
        Scope::World => format!("{API_CGI_URL}?q={q}"),
        Scope::Nation(name) => format!(
            "{API_CGI_URL}?nation={}&q={q}",
            encode_component(name.as_str())
        ),
        Scope::Region(name) => format!(
            "{API_CGI_URL}?region={}&q={q}",
            encode_component(name.as_str())
        ),
    }
}

/// Percent-encode everything outside the unreserved set, so a name can never
/// add or change a query parameter.
fn encode_component(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for byte in value.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~') {
            out.push(char::from(byte));
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn nation(input: &str) -> NationName {
        match NationName::new(input) {
            Ok(name) => name,
            Err(err) => panic!("test nation name rejected: {err}"),
        }
    }

    #[test]
    fn region_name_normalizes_case_and_spaces() {
        let region = RegionName::new("  The  North Pacific ");
        assert_eq!(
            region.map(|r| r.as_str().to_string()).ok().as_deref(),
            Some("the_north_pacific")
        );
    }

    #[test]
    fn region_name_rejects_query_characters() {
        assert!(RegionName::new("a&b").is_err());
        assert!(RegionName::new("a=b").is_err());
        assert!(RegionName::new("a+b").is_err());
        assert!(RegionName::new("   ").is_err());
    }

    #[test]
    fn shard_list_rejects_empty_and_bad_names() {
        assert!(ShardList::new(&[]).is_err());
        assert!(ShardList::new(&["name", ""]).is_err());
        assert!(ShardList::new(&["Name"]).is_err());
        assert!(ShardList::new(&["a+b"]).is_err());
        assert!(ShardList::new(&["a b"]).is_err());
        let long = "x".repeat(MAX_SHARD_NAME_BYTES + 1);
        assert!(ShardList::new(&[long.as_str()]).is_err());
    }

    #[test]
    fn shard_list_joins_with_plus() {
        let shards = ShardList::new(&["name", "region", "fullname"]);
        assert_eq!(
            shards.map(|s| s.as_query_value()).ok().as_deref(),
            Some("name+region+fullname")
        );
    }

    #[test]
    fn nation_url_has_scope_then_shards() {
        let shards = ShardList::new(&["name", "region"]);
        let shards = match shards {
            Ok(shards) => shards,
            Err(err) => panic!("shards rejected: {err}"),
        };
        let url = shard_url(&Scope::Nation(nation("Testlandia")), &shards);
        assert_eq!(
            url,
            "https://www.nationstates.net/cgi-bin/api.cgi?nation=testlandia&q=name+region"
        );
    }

    #[test]
    fn world_url_has_no_scope_parameter() {
        let shards = ShardList::new(&["numnations"]);
        let shards = match shards {
            Ok(shards) => shards,
            Err(err) => panic!("shards rejected: {err}"),
        };
        assert_eq!(
            shard_url(&Scope::World, &shards),
            "https://www.nationstates.net/cgi-bin/api.cgi?q=numnations"
        );
    }

    #[test]
    fn region_url_encodes_components() {
        let region = match RegionName::new("Test Region") {
            Ok(region) => region,
            Err(err) => panic!("region rejected: {err}"),
        };
        let shards = match ShardList::new(&["census"]) {
            Ok(shards) => shards,
            Err(err) => panic!("shards rejected: {err}"),
        };
        assert_eq!(
            shard_url(&Scope::Region(region), &shards),
            "https://www.nationstates.net/cgi-bin/api.cgi?region=test_region&q=census"
        );
    }

    #[test]
    fn encode_component_escapes_reserved_characters() {
        assert_eq!(encode_component("a&b=c d"), "a%26b%3Dc%20d");
        assert_eq!(encode_component("plain-name_1.2~x"), "plain-name_1.2~x");
    }

    #[test]
    fn shard_spec_renders_parameters_after_a_semicolon() {
        let spec = match ShardSpec::new("regionsbytag")
            .and_then(|spec| spec.with_parameter("tags", "socialist,-minuscule"))
        {
            Ok(spec) => spec,
            Err(err) => panic!("spec rejected: {err}"),
        };
        assert_eq!(spec.name(), "regionsbytag");
        assert_eq!(
            spec.as_query_value(),
            "regionsbytag;tags=socialist,-minuscule"
        );
        assert_eq!(spec.parameters().len(), 1);
    }

    #[test]
    fn shard_spec_encodes_spaces_in_values() {
        let spec = match ShardSpec::new("regionsbytag")
            .and_then(|spec| spec.with_parameter("tags", "Security Council"))
        {
            Ok(spec) => spec,
            Err(err) => panic!("spec rejected: {err}"),
        };
        assert_eq!(
            spec.as_query_value(),
            "regionsbytag;tags=Security%20Council"
        );
    }

    #[test]
    fn shard_spec_rejects_bad_names_and_values() {
        assert!(ShardSpec::new("").is_err());
        assert!(ShardSpec::new("Name").is_err());
        assert!(ShardSpec::new("a+b").is_err());
        let spec = match ShardSpec::new("happenings") {
            Ok(spec) => spec,
            Err(err) => panic!("spec rejected: {err}"),
        };
        assert!(spec.clone().with_parameter("limit", "").is_err());
        assert!(spec.clone().with_parameter("Bad", "1").is_err());
        assert!(spec.clone().with_parameter("limit", "1&2").is_err());
        assert!(spec.clone().with_parameter("limit", "1;2").is_err());
        assert_eq!(
            spec.with_parameter("limit", "5")
                .map(|s| s.as_query_value())
                .ok()
                .as_deref(),
            Some("happenings;limit=5")
        );
    }

    #[test]
    fn shard_list_from_specs_joins_with_plus() {
        let first = match ShardSpec::new("numnations") {
            Ok(spec) => spec,
            Err(err) => panic!("spec rejected: {err}"),
        };
        let second = match ShardSpec::new("regionsbytag")
            .and_then(|spec| spec.with_parameter("tags", "gargantuan"))
        {
            Ok(spec) => spec,
            Err(err) => panic!("spec rejected: {err}"),
        };
        let list = match ShardList::from_specs(vec![first, second]) {
            Ok(list) => list,
            Err(err) => panic!("list rejected: {err}"),
        };
        assert_eq!(
            list.as_query_value(),
            "numnations+regionsbytag;tags=gargantuan"
        );
        assert!(ShardList::from_specs(Vec::new()).is_err());
    }

    #[test]
    fn parameterized_world_url_is_well_formed() {
        let spec = match ShardSpec::new("regionsbytag")
            .and_then(|spec| spec.with_parameter("tags", "gargantuan"))
        {
            Ok(spec) => spec,
            Err(err) => panic!("spec rejected: {err}"),
        };
        let list = match ShardList::from_specs(vec![spec]) {
            Ok(list) => list,
            Err(err) => panic!("list rejected: {err}"),
        };
        assert_eq!(
            shard_url(&Scope::World, &list),
            "https://www.nationstates.net/cgi-bin/api.cgi?q=regionsbytag;tags=gargantuan"
        );
    }
}

//! Official documented NationStates API endpoints.
//!
//! M4 is split into items (see MASTER.md). Item 1 covers public, unauthenticated
//! reads only:
//!
//! - `query`: validated scopes and shard lists, and the api.cgi URLs built from them
//! - `version`: parsing of `a=version`
//! - `nation`: parsing of the public nation shard summary (NAME and REGION)
//! - `region`: parsing of the public region summary (name, delegate, factbook,
//!   flag, embassies, officers, tags) and region happenings
//! - `world`: parsing of the public world summary (numnations, numregions,
//!   newnations, featuredregion, lasteventid) and the regionsbytag list
//! - `xml`: a small reader for flat and one-level-nested elements in API
//!   responses
//! - `error`: typed parse errors
//! - `jobs`: worker-thread jobs for official requests, the shared client
//!   they use (M4.2), and the typed `OfficialPayload` they return (M4.3a)
//!
//! Item 2 added worker plumbing only: `jobs::version_job` is the first real
//! request, and it is a public version check, not an endpoint screen.
//!
//! Item 3 adds public region and world shard parsers. Item 3a (M4.3a) adds
//! the Region and World screens and the region and world jobs that feed
//! them through the shared client. No authenticated request is made.
//!
//! Source for the endpoint shapes: official API documentation, read 2026-12-31.
//! Last verified live on 2026-12-31: `a=version` returned 13. The nation shard
//! parsing is verified against the recorded fixture `tests/fixtures/nation_testlandia.txt`.
//! The region and world parsers are verified against
//! `tests/fixtures/region_the_north_pacific.txt`,
//! `tests/fixtures/region_happenings.txt`, `tests/fixtures/world_summary.txt`,
//! and `tests/fixtures/world_regionsbytag.txt`.
//! Private shards and commands (X-Pin, X-Password, X-Autologin) are not in this module yet.

pub mod error;
pub mod jobs;
pub mod nation;
pub mod query;
pub mod region;
pub mod version;
pub mod world;
pub mod xml;

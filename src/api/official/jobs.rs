//! Jobs that run official requests on a worker thread. M4.2.
//!
//! This is the only place where the UI layer meets the HTTP client. Two
//! pieces live here:
//!
//! - `OfficialClient`: the shared client, built once and reused so the rate
//!   limiter and the response cache keep their state across jobs. Creating a
//!   client per job would forget the `RateLimit-*` state between requests,
//!   which AGENTS.md does not allow: the limit must be enforced in code.
//! - `version_job`: the first real job, a public `a=version` request that
//!   reports the API version in the footer. It is plumbing, not an endpoint
//!   screen: it exercises the worker thread, the User-Agent, the rate
//!   limiter, the cache, and the M4.1 version parser end to end.
//! - `region_job` and `world_job` (M4.3a): one public request each for the
//!   Region and World screens, parsed with the M4.3 parsers. Each screen
//!   load is one request on the one wait the shell allows.
//!
//! Jobs return the typed `OfficialPayload`, not a bare status line, so a
//! screen receives structured data and the footer line comes from the same
//! completion. The worker stays generic; this enum is the payload type the
//! shell uses (M4.3a).
//!
//! No authenticated request is made from here. Private shards wait for M4.6
//! and the secure-store decision.

use super::query::{shard_url, RegionName, Scope, ShardList};
use super::region::{parse_region_summary, RegionSummary};
use super::world::{parse_world_summary, WorldSummary};
use crate::http::auth::NationName;
use crate::http::client::ApiVersion;
use crate::http::{Client, ClientConfig, HttpError, Request, UreqTransport, UserAgent};
use crate::worker::{CancellationToken, Job, JobFailure, JobOutcome};
use std::fmt;
use std::sync::{Arc, Mutex, OnceLock};

/// Request URL for `a=version`. Source: official API documentation, read
/// 2026-12-31. The client appends the pinned `v` parameter.
pub const VERSION_URL: &str = "https://www.nationstates.net/cgi-bin/api.cgi?a=version";

/// Footer text for a successful version check.
pub fn version_status(version: ApiVersion) -> String {
    format!("NationStates API version {}.", version.get())
}

/// What an official job hands back to the loop (M4.3a). `StatusLine` keeps
/// the M4.2 version check working unchanged in behavior; the other two
/// variants carry parsed screen data, so no job flattens a summary into
/// display text and the screens stay testable against typed values.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OfficialPayload {
    /// A footer status line, for a job that loads no screen data.
    StatusLine(String),
    /// A parsed region summary, for the Region screen.
    Region(RegionSummary),
    /// A parsed world summary, for the World screen.
    World(WorldSummary),
}

/// URL for the region summary shards the Region screen shows: name,
/// delegate, embassies, factbook, flag, officers, and tags, in one request.
/// Source: official API documentation, read 2026-12-31, verified live the
/// same day (MASTER.md, M4.3 recheck). The client adds the pinned `v`.
pub fn region_summary_url(region: &RegionName) -> Result<String, HttpError> {
    let shards = ShardList::new(&[
        "name",
        "delegate",
        "embassies",
        "factbook",
        "flag",
        "officers",
        "tags",
    ])?;
    Ok(shard_url(&Scope::Region(region.clone()), &shards))
}

/// URL for the world summary shards the World screen shows: numnations,
/// numregions, newnations, featuredregion, and lasteventid, in one request.
/// Source: official API documentation, read 2026-12-31, verified live the
/// same day (MASTER.md, M4.3 recheck). The client adds the pinned `v`.
pub fn world_summary_url() -> Result<String, HttpError> {
    let shards = ShardList::new(&[
        "numnations",
        "numregions",
        "newnations",
        "featuredregion",
        "lasteventid",
    ])?;
    Ok(shard_url(&Scope::World, &shards))
}

/// The client instance shared by every official job of one session.
type SharedClient = Arc<Mutex<Client<UreqTransport>>>;

/// Holds the shared client, built on first use.
///
/// Construction is deferred so a socket or TLS setup failure is reported as
/// the outcome of a request the user asked for, not as a startup failure.
/// The nation comes from the config and is used only in the User-Agent.
pub struct OfficialClient {
    nation: Option<NationName>,
    slot: OnceLock<Result<SharedClient, String>>,
}

impl OfficialClient {
    /// A client handle for the configured nation. Nothing is built here.
    pub fn new(nation: Option<NationName>) -> Self {
        OfficialClient {
            nation,
            slot: OnceLock::new(),
        }
    }

    /// The shared client, building it on first use.
    fn shared(&self) -> Result<&SharedClient, JobFailure> {
        let built = self
            .slot
            .get_or_init(|| OfficialClient::build(self.nation.as_ref()));
        match built {
            Ok(shared) => Ok(shared),
            Err(reason) => Err(JobFailure::new(reason.clone())),
        }
    }

    fn build(nation: Option<&NationName>) -> Result<SharedClient, String> {
        let config = ClientConfig::new(UserAgent::current(nation));
        let client = Client::new(config)
            .map_err(|err| format!("could not set up the HTTP client: {err}"))?;
        Ok(Arc::new(Mutex::new(client)))
    }

    /// Run `f` with the shared client locked.
    ///
    /// A poisoned lock is recovered rather than reported: the client holds
    /// plain limiter and cache state, and refusing every later request until
    /// the app restarts would be a worse failure than reusing that state.
    pub fn with_client<R>(
        &self,
        f: impl FnOnce(&mut Client<UreqTransport>) -> R,
    ) -> Result<R, JobFailure> {
        let shared = self.shared()?;
        let mut client = match shared.lock() {
            Ok(guard) => guard,
            Err(poisoned) => poisoned.into_inner(),
        };
        Ok(f(&mut client))
    }
}

impl fmt::Debug for OfficialClient {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("OfficialClient")
            .field("nation", &self.nation.as_ref().map(NationName::as_str))
            .field("built", &self.slot.get().is_some())
            .finish()
    }
}

/// A public `a=version` check. Public and unauthenticated: no credential is
/// read, sent, or stored.
///
/// Success carries the footer line. A cancelled request, a network failure,
/// and an unrecognized body are separate outcomes, so the loop can tell the
/// user which one happened.
pub fn version_job(client: Arc<OfficialClient>) -> Job<OfficialPayload> {
    Box::new(move |cancel| {
        if cancel.is_cancelled() {
            return JobOutcome::Cancelled;
        }
        let request = match Request::get(VERSION_URL) {
            Ok(request) => request,
            Err(err) => {
                return JobOutcome::Failed(JobFailure::new(format!(
                    "could not build the version request: {err}"
                )))
            }
        };
        let executed = client.with_client(|client| client.execute_cancellable(request, cancel));
        let response = match executed {
            Ok(Ok(response)) => response,
            Ok(Err(HttpError::Cancelled)) => return JobOutcome::Cancelled,
            Ok(Err(err)) => {
                return JobOutcome::Failed(JobFailure::new(format!("version check failed: {err}")))
            }
            Err(failure) => return JobOutcome::Failed(failure),
        };
        let body = match response.text() {
            Ok(text) => text,
            Err(err) => {
                return JobOutcome::Failed(JobFailure::new(format!("version check failed: {err}")))
            }
        };
        match super::version::parse_version_body(&body) {
            Ok(version) => JobOutcome::Done(OfficialPayload::StatusLine(version_status(version))),
            Err(err) => JobOutcome::Failed(JobFailure::new(format!(
                "version response not understood: {err}. The API may have changed."
            ))),
        }
    })
}

/// How fetching one URL can fail, before the calling job maps it to a
/// `JobOutcome`. A separate small enum (not `JobOutcome` itself) keeps the
/// `Result` error value small: `JobOutcome<OfficialPayload>` carries a whole
/// summary in its `Done` variant, and clippy rejects returning it by value
/// as an error (see DECISIONS.md, M4.3a clippy entry).
enum FetchFailure {
    Cancelled,
    Failed(JobFailure),
}

impl FetchFailure {
    fn into_outcome<T>(self) -> JobOutcome<T> {
        match self {
            FetchFailure::Cancelled => JobOutcome::Cancelled,
            FetchFailure::Failed(failure) => JobOutcome::Failed(failure),
        }
    }
}

/// Fetch one public URL through the shared client and return its body.
/// Cancellation, request failures, and body failures map to the same
/// outcome shapes as `version_job`, with `label` naming the load in the
/// failure text (for example "region load failed: ...").
fn fetch_text(
    client: &OfficialClient,
    url: &str,
    cancel: &CancellationToken,
    label: &str,
) -> Result<String, FetchFailure> {
    if cancel.is_cancelled() {
        return Err(FetchFailure::Cancelled);
    }
    let request = Request::get(url).map_err(|err| {
        FetchFailure::Failed(JobFailure::new(format!(
            "{label} failed: could not build the request: {err}"
        )))
    })?;
    let executed = client.with_client(|client| client.execute_cancellable(request, cancel));
    let response = match executed {
        Ok(Ok(response)) => response,
        Ok(Err(HttpError::Cancelled)) => return Err(FetchFailure::Cancelled),
        Ok(Err(err)) => {
            return Err(FetchFailure::Failed(JobFailure::new(format!(
                "{label} failed: {err}"
            ))))
        }
        Err(failure) => return Err(FetchFailure::Failed(failure)),
    };
    response
        .text()
        .map_err(|err| FetchFailure::Failed(JobFailure::new(format!("{label} failed: {err}"))))
}

/// Load one region summary for the Region screen. Public and
/// unauthenticated: the region is the typed `RegionName` the user entered
/// or picked from the World screen, never a credential.
pub fn region_job(client: Arc<OfficialClient>, region: RegionName) -> Job<OfficialPayload> {
    Box::new(move |cancel| {
        if cancel.is_cancelled() {
            return JobOutcome::Cancelled;
        }
        let url = match region_summary_url(&region) {
            Ok(url) => url,
            Err(err) => {
                return JobOutcome::Failed(JobFailure::new(format!("region load failed: {err}")))
            }
        };
        let body = match fetch_text(&client, &url, cancel, "region load") {
            Ok(body) => body,
            Err(failure) => return failure.into_outcome(),
        };
        match parse_region_summary(&body) {
            Ok(summary) => JobOutcome::Done(OfficialPayload::Region(summary)),
            Err(err) => JobOutcome::Failed(JobFailure::new(format!(
                "region response not understood: {err}. The API may have changed."
            ))),
        }
    })
}

/// Load the world summary for the World screen. Public and
/// unauthenticated, with no scope parameter.
pub fn world_job(client: Arc<OfficialClient>) -> Job<OfficialPayload> {
    Box::new(move |cancel| {
        if cancel.is_cancelled() {
            return JobOutcome::Cancelled;
        }
        let url = match world_summary_url() {
            Ok(url) => url,
            Err(err) => {
                return JobOutcome::Failed(JobFailure::new(format!("world load failed: {err}")))
            }
        };
        let body = match fetch_text(&client, &url, cancel, "world load") {
            Ok(body) => body,
            Err(failure) => return failure.into_outcome(),
        };
        match parse_world_summary(&body) {
            Ok(summary) => JobOutcome::Done(OfficialPayload::World(summary)),
            Err(err) => JobOutcome::Failed(JobFailure::new(format!(
                "world response not understood: {err}. The API may have changed."
            ))),
        }
    })
}

#[cfg(test)]
mod tests {
    use super::{
        region_job, region_summary_url, version_job, version_status, world_job, world_summary_url,
        OfficialClient, OfficialPayload, VERSION_URL,
    };
    use crate::api::official::query::RegionName;
    use crate::http::client::ApiVersion;
    use crate::worker::{CancellationToken, JobOutcome, WaitId, Worker};
    use std::sync::Arc;
    use std::time::{Duration, Instant};

    #[test]
    fn status_line_names_the_version() {
        assert_eq!(
            version_status(ApiVersion::CURRENT),
            "NationStates API version 13."
        );
    }

    #[test]
    fn version_url_is_https_api_cgi_without_a_version_parameter() {
        assert!(VERSION_URL.starts_with("https://www.nationstates.net/cgi-bin/api.cgi?"));
        assert!(VERSION_URL.contains("a=version"));
        // The client pins the version; the URL must not pin one itself.
        assert!(!VERSION_URL.contains("v="));
    }

    #[test]
    fn region_and_world_urls_carry_the_summary_shards() {
        let region = match RegionName::new("The North Pacific") {
            Ok(region) => region,
            Err(err) => panic!("test region rejected: {err}"),
        };
        assert_eq!(
            region_summary_url(&region).ok().as_deref(),
            Some(
                "https://www.nationstates.net/cgi-bin/api.cgi?region=the_north_pacific&q=name+delegate+embassies+factbook+flag+officers+tags"
            )
        );
        assert_eq!(
            world_summary_url().ok().as_deref(),
            Some(
                "https://www.nationstates.net/cgi-bin/api.cgi?q=numnations+numregions+newnations+featuredregion+lasteventid"
            )
        );
    }

    /// A job that starts with a cancelled token must not touch the network.
    /// This is the only check of the job body that can run in CI: the request
    /// itself needs the live API, which CI never calls.
    #[test]
    fn cancelled_job_reports_cancelled_without_a_request() {
        let client = Arc::new(OfficialClient::new(None));
        let mut worker: Worker<OfficialPayload> = Worker::new();
        let id = WaitId::next();
        let token = CancellationToken::new();
        token.cancel();
        let spawned = worker.spawn(id, token, version_job(Arc::clone(&client)));
        assert!(spawned.is_ok(), "spawn must succeed");
        let deadline = Instant::now() + Duration::from_secs(5);
        while Instant::now() < deadline {
            if let Some(completion) = worker.try_recv() {
                assert_eq!(completion.into_outcome(), JobOutcome::Cancelled);
                return;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        panic!("the version job did not report within 5 seconds");
    }

    #[test]
    fn cancelled_region_and_world_jobs_report_cancelled_without_a_request() {
        let client = Arc::new(OfficialClient::new(None));
        let region = match RegionName::new("test region") {
            Ok(region) => region,
            Err(err) => panic!("test region rejected: {err}"),
        };
        let token = CancellationToken::new();
        token.cancel();
        assert_eq!(
            region_job(Arc::clone(&client), region)(&token),
            JobOutcome::Cancelled
        );
        assert_eq!(
            world_job(Arc::clone(&client))(&token),
            JobOutcome::Cancelled
        );
    }
}

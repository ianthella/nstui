//! Integration tests for the M4.2 worker plumbing: the worker thread, the
//! cancellation token, the wait id round trip, and the cancellable client.
//! These use fake transports and recorded values only. They never call the
//! live NationStates API.

use nstui::api::official::jobs::OfficialPayload;
use nstui::app::{App, Effect};
use nstui::config::Config;
use nstui::http::backoff::BackoffPolicy;
use nstui::http::{Client, ClientConfig, HttpError, Request, Response, Transport, UserAgent};
use nstui::ui;
use nstui::worker::{CancellationToken, JobOutcome, WaitId, Worker};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

const TEST_URL: &str = "https://www.nationstates.net/cgi-bin/api.cgi?a=version";

/// A transport that answers from a script. `statuses` are returned in order;
/// the last one repeats. `cancel_on_first` cancels the token during the first
/// send, which is how a test requests cancellation at a deterministic point
/// instead of racing a timer.
struct ScriptedTransport {
    statuses: Vec<u16>,
    calls: Arc<AtomicUsize>,
    cancel_on_first: Option<CancellationToken>,
}

impl ScriptedTransport {
    fn new(statuses: Vec<u16>, calls: Arc<AtomicUsize>) -> Self {
        ScriptedTransport {
            statuses,
            calls,
            cancel_on_first: None,
        }
    }

    fn cancelling_on_first(mut self, token: CancellationToken) -> Self {
        self.cancel_on_first = Some(token);
        self
    }
}

impl Transport for ScriptedTransport {
    fn send(&self, _request: &Request, _max_body_bytes: usize) -> Result<Response, HttpError> {
        let call = self.calls.fetch_add(1, Ordering::SeqCst);
        if call == 0 {
            if let Some(token) = &self.cancel_on_first {
                token.cancel();
            }
        }
        let index = call.min(self.statuses.len().saturating_sub(1));
        let status = self.statuses[index];
        let body = if status == 200 {
            b"13".to_vec()
        } else {
            b"busy".to_vec()
        };
        Ok(Response::new(status, Vec::new(), body))
    }
}

fn config(backoff: BackoffPolicy) -> ClientConfig {
    let mut config = ClientConfig::new(UserAgent::current(None));
    config.backoff = backoff;
    config.cache_enabled = false;
    config
}

fn fast_backoff() -> BackoffPolicy {
    match BackoffPolicy::try_new(3, Duration::from_millis(5), Duration::from_millis(10)) {
        Ok(policy) => policy,
        Err(err) => panic!("test policy rejected: {err}"),
    }
}

fn request() -> Request {
    match Request::get(TEST_URL) {
        Ok(request) => request,
        Err(err) => panic!("test request rejected: {err}"),
    }
}

fn must_client(config: ClientConfig, transport: ScriptedTransport) -> Client<ScriptedTransport> {
    match Client::with_transport(transport, config) {
        Ok(client) => client,
        Err(err) => panic!("test client rejected: {err}"),
    }
}

#[test]
fn an_already_cancelled_request_sends_nothing() {
    let calls = Arc::new(AtomicUsize::new(0));
    let mut client = must_client(
        config(fast_backoff()),
        ScriptedTransport::new(vec![200], Arc::clone(&calls)),
    );
    let token = CancellationToken::new();
    token.cancel();

    assert_eq!(
        client.execute_cancellable(request(), &token),
        Err(HttpError::Cancelled)
    );
    assert_eq!(calls.load(Ordering::SeqCst), 0, "no request may be sent");
}

#[test]
fn cancellation_during_a_retry_wait_stops_the_next_attempt() {
    let calls = Arc::new(AtomicUsize::new(0));
    let token = CancellationToken::new();
    let transport = ScriptedTransport::new(vec![503, 200], Arc::clone(&calls))
        .cancelling_on_first(token.clone());
    let mut client = must_client(config(fast_backoff()), transport);

    let started = Instant::now();
    let result = client.execute_cancellable(request(), &token);
    let elapsed = started.elapsed();

    assert_eq!(result, Err(HttpError::Cancelled));
    assert_eq!(calls.load(Ordering::SeqCst), 1, "the retry must not run");
    // The token is checked before the backoff sleep, so the call returns
    // without waiting out the delay.
    assert!(elapsed < Duration::from_secs(1), "took {elapsed:?}");
}

#[test]
fn a_retryable_status_is_still_retried_without_a_cancelled_token() {
    let calls = Arc::new(AtomicUsize::new(0));
    let mut client = must_client(
        config(fast_backoff()),
        ScriptedTransport::new(vec![503, 200], Arc::clone(&calls)),
    );
    let token = CancellationToken::new();

    let response = match client.execute_cancellable(request(), &token) {
        Ok(response) => response,
        Err(err) => panic!("expected a retried success, got {err}"),
    };
    assert_eq!(response.status(), 200);
    assert_eq!(calls.load(Ordering::SeqCst), 2);
}

/// The full path the shell uses: a wait is recorded, the job runs on a worker
/// thread, the client is cancelled mid retry, and the completion ends the
/// wait with the cancelled status.
#[test]
fn worker_job_reports_cancellation_to_the_app() {
    let calls = Arc::new(AtomicUsize::new(0));
    let mut app = App::new(Config {
        updates_enabled: Some(false),
        nation: None,
    });
    let mut worker: Worker<OfficialPayload> = Worker::new();

    let handle = app.begin_wait("Checking API version");
    let token = handle.cancel().clone();
    let transport = ScriptedTransport::new(vec![503, 200], Arc::clone(&calls))
        .cancelling_on_first(token.clone());
    let job: nstui::worker::Job<OfficialPayload> = Box::new(move |cancel| {
        let mut client = match Client::with_transport(transport, config(fast_backoff())) {
            Ok(client) => client,
            Err(err) => {
                return JobOutcome::Failed(nstui::worker::JobFailure::new(format!(
                    "could not set up the HTTP client: {err}"
                )))
            }
        };
        match client.execute_cancellable(request(), cancel) {
            Ok(_) => JobOutcome::Done(OfficialPayload::StatusLine(
                "unexpected success".to_string(),
            )),
            Err(HttpError::Cancelled) => JobOutcome::Cancelled,
            Err(err) => JobOutcome::Failed(nstui::worker::JobFailure::new(format!(
                "version check failed: {err}"
            ))),
        }
    });

    let spawned = worker.spawn(handle.id(), token, job);
    assert!(spawned.is_ok(), "spawn must succeed");

    let deadline = Instant::now() + Duration::from_secs(5);
    let mut completion = None;
    while Instant::now() < deadline && completion.is_none() {
        completion = worker.try_recv();
        std::thread::sleep(Duration::from_millis(5));
    }
    let completion = match completion {
        Some(completion) => completion,
        None => panic!("the worker did not report within 5 seconds"),
    };
    assert_eq!(completion.id(), handle.id());
    ui::apply_completion(&mut app, completion);

    assert!(!app.is_waiting());
    match app.status() {
        Some(status) => {
            assert!(!status.is_error);
            assert_eq!(status.text, "Cancelled.");
        }
        None => panic!("a finished job must report in the footer"),
    }
    assert_eq!(calls.load(Ordering::SeqCst), 1);
}

/// One job at a time from the app's point of view: a second request is
/// refused while a wait is recorded, so the footer has one owner.
#[test]
fn a_running_request_refuses_a_second_one() {
    let mut app = App::new(Config {
        updates_enabled: Some(false),
        nation: None,
    });
    assert_eq!(
        app.handle(nstui::app::Action::CheckVersion),
        Effect::CheckVersion
    );
    let wait = app.begin_wait("Checking API version");
    assert_eq!(app.handle(nstui::app::Action::CheckVersion), Effect::None);
    assert!(app.finish_wait(wait.id()));
    assert_eq!(
        app.handle(nstui::app::Action::CheckVersion),
        Effect::CheckVersion
    );
}

/// Wait ids are never reused, so a late completion cannot match a newer wait.
#[test]
fn wait_ids_do_not_repeat() {
    let first = WaitId::next();
    let second = WaitId::next();
    assert!(second.value() > first.value());
}

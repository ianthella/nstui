//! Integration tests for the M2 core client. These run against recorded
//! fixtures and a scripted fake transport. They never call the live
//! NationStates API. The single ignored test at the end is a manual live
//! smoke check and is skipped in CI.

use nstui::http::auth::NationName;
use nstui::http::backoff::BackoffPolicy;
use nstui::http::client::{Client, ClientConfig};
use nstui::http::error::HttpError;
use nstui::http::rate_limit::RateLimitSnapshot;
use nstui::http::request::Request;
use nstui::http::response::Response;
use nstui::http::transport::Transport;
use nstui::http::user_agent::UserAgent;
use std::cell::RefCell;
use std::collections::VecDeque;
use std::rc::Rc;
use std::time::Duration;

fn must<T>(result: Result<T, HttpError>) -> T {
    match result {
        Ok(value) => value,
        Err(err) => panic!("unexpected error: {err}"),
    }
}

fn user_agent() -> UserAgent {
    let nation = must(NationName::new("testlandia"));
    must(UserAgent::new("0.1.0", Some(&nation)))
}

fn test_config() -> ClientConfig {
    let mut config = ClientConfig::new(user_agent());
    config.backoff = must(BackoffPolicy::try_new(3, Duration::ZERO, Duration::ZERO));
    config
}

fn get(url: &str) -> Request {
    must(Request::get(url))
}

fn header_value<'a>(request: &'a Request, name: &str) -> Option<&'a str> {
    request
        .headers()
        .iter()
        .find(|(n, _)| n.eq_ignore_ascii_case(name))
        .map(|(_, v)| v.as_str())
}

fn text_response(status: u16, headers: Vec<(&str, &str)>, body: &str) -> Response {
    Response::new(
        status,
        headers
            .into_iter()
            .map(|(n, v)| (n.to_string(), v.to_string()))
            .collect(),
        body.as_bytes().to_vec(),
    )
}

fn ok(body: &str) -> Response {
    text_response(
        200,
        vec![
            ("RateLimit-Limit", "50"),
            ("RateLimit-Remaining", "49"),
            ("RateLimit-Reset", "30"),
            ("RateLimit-Policy", "50;w=30"),
        ],
        body,
    )
}

#[derive(Debug)]
struct FakeInner {
    scripted: VecDeque<Result<Response, HttpError>>,
    requests: Vec<Request>,
}

#[derive(Debug, Clone)]
struct FakeTransport {
    inner: Rc<RefCell<FakeInner>>,
}

impl FakeTransport {
    fn new(scripted: Vec<Result<Response, HttpError>>) -> Self {
        FakeTransport {
            inner: Rc::new(RefCell::new(FakeInner {
                scripted: VecDeque::from(scripted),
                requests: Vec::new(),
            })),
        }
    }

    fn request_count(&self) -> usize {
        self.inner.borrow().requests.len()
    }

    fn requests(&self) -> Vec<Request> {
        self.inner.borrow().requests.clone()
    }
}

impl Transport for FakeTransport {
    fn send(&self, request: &Request, _max_body_bytes: usize) -> Result<Response, HttpError> {
        let mut inner = self.inner.borrow_mut();
        inner.requests.push(request.clone());
        match inner.scripted.pop_front() {
            Some(result) => result,
            None => Err(HttpError::Transport(
                "no scripted response left".to_string(),
            )),
        }
    }
}

fn load_fixture(name: &str) -> Response {
    let path = format!("tests/fixtures/{name}");
    let text = match std::fs::read_to_string(&path) {
        Ok(text) => text,
        Err(err) => panic!("cannot read fixture {path}: {err}"),
    };
    let (head, body) = match text.split_once("\n\n") {
        Some(pair) => pair,
        None => panic!("fixture {path} has no header and body separator"),
    };
    let mut lines = head.lines();
    let status_line = match lines.next() {
        Some(line) => line,
        None => panic!("fixture {path} is empty"),
    };
    let status_text = match status_line.split_whitespace().nth(1) {
        Some(part) => part,
        None => panic!("fixture {path} status line has no code"),
    };
    let status: u16 = match status_text.parse() {
        Ok(value) => value,
        Err(err) => panic!("fixture {path} status does not parse: {err}"),
    };
    let mut headers = Vec::new();
    for line in lines {
        match line.split_once(':') {
            Some((name, value)) => {
                headers.push((name.trim().to_string(), value.trim().to_string()));
            }
            None => panic!("fixture {path} header line has no colon: {line}"),
        }
    }
    Response::new(status, headers, body.as_bytes().to_vec())
}

#[test]
fn recorded_fixtures_parse() {
    let version = load_fixture("version.txt");
    assert_eq!(version.status(), 200);
    assert_eq!(
        version.text().ok().map(|t| t.trim().to_string()),
        Some("13".to_string())
    );
    let snap = RateLimitSnapshot::from_response(&version);
    assert_eq!(snap.limit, Some(50));
    assert_eq!(snap.remaining, Some(49));
    assert_eq!(snap.window, Some(Duration::from_secs(30)));

    let echo = load_fixture("useragent.txt");
    let expected = format!("Your UserAgent is: {}", user_agent().as_str());
    assert_eq!(
        echo.text().ok().map(|t| t.trim().to_string()),
        Some(expected)
    );

    let nation = load_fixture("nation_testlandia.txt");
    let body = nation.text();
    assert!(matches!(&body, Ok(t) if t.contains("<NAME>Testlandia</NAME>")));
    assert!(matches!(&body, Ok(t) if t.contains("<REGION>Testregionia</REGION>")));
    assert_eq!(
        RateLimitSnapshot::from_response(&nation).remaining,
        Some(46)
    );

    let world = load_fixture("world_numnations.txt");
    assert!(matches!(&world.text(), Ok(t) if t.contains("<NUMNATIONS>")));
}

#[test]
fn sends_user_agent_and_pins_api_version() {
    let fake = FakeTransport::new(vec![Ok(ok("13"))]);
    let probe = fake.clone();
    let mut client = must(Client::with_transport(fake, test_config()));
    let response = must(client.execute(get(
        "https://www.nationstates.net/cgi-bin/api.cgi?a=version",
    )));
    assert_eq!(response.status(), 200);
    let requests = probe.requests();
    assert_eq!(requests.len(), 1);
    let sent = &requests[0];
    assert_eq!(
        header_value(sent, "User-Agent"),
        Some(user_agent().as_str())
    );
    assert!(sent.url().ends_with("a=version&v=13"));
}

#[test]
fn caller_user_agent_is_kept() {
    let fake = FakeTransport::new(vec![Ok(ok("13"))]);
    let probe = fake.clone();
    let mut client = must(Client::with_transport(fake, test_config()));
    let req = must(
        get("https://www.nationstates.net/cgi-bin/api.cgi?a=version")
            .header("User-Agent", "custom/1"),
    );
    let _ = must(client.execute(req));
    let requests = probe.requests();
    assert_eq!(header_value(&requests[0], "User-Agent"), Some("custom/1"));
}

#[test]
fn second_get_is_served_from_cache() {
    let fake = FakeTransport::new(vec![Ok(ok("payload"))]);
    let probe = fake.clone();
    let mut client = must(Client::with_transport(fake, test_config()));
    let url = "https://www.nationstates.net/cgi-bin/api.cgi?a=version";
    let first = must(client.execute(get(url)));
    let second = must(client.execute(get(
        "https://www.nationstates.net/cgi-bin/api.cgi?a=version&v=13",
    )));
    assert_eq!(first.body(), second.body());
    assert_eq!(probe.request_count(), 1);
}

#[test]
fn no_store_responses_are_not_cached() {
    let no_store = text_response(200, vec![("Cache-Control", "no-store")], "one");
    let fake = FakeTransport::new(vec![Ok(no_store), Ok(ok("two"))]);
    let probe = fake.clone();
    let mut client = must(Client::with_transport(fake, test_config()));
    let url = "https://www.nationstates.net/cgi-bin/api.cgi?q=numnations";
    let _ = must(client.execute(get(url)));
    let second = must(client.execute(get(url)));
    assert_eq!(second.body(), b"two");
    assert_eq!(probe.request_count(), 2);
}

#[test]
fn stale_entry_revalidates_with_validators_on_304() {
    let stored = text_response(
        200,
        vec![("ETag", "\"v1\""), ("Cache-Control", "max-age=0")],
        "payload",
    );
    let not_modified = text_response(304, vec![("Cache-Control", "max-age=60")], "");
    let fake = FakeTransport::new(vec![Ok(stored), Ok(not_modified)]);
    let probe = fake.clone();
    let mut client = must(Client::with_transport(fake, test_config()));
    let url = "https://www.nationstates.net/cgi-bin/api.cgi?q=numnations";
    let _ = must(client.execute(get(url)));
    let refreshed = must(client.execute(get(url)));
    assert_eq!(refreshed.body(), b"payload");
    assert_eq!(refreshed.status(), 200);
    let requests = probe.requests();
    assert_eq!(requests.len(), 2);
    assert_eq!(header_value(&requests[1], "If-None-Match"), Some("\"v1\""));
    // The 304 gave a fresh max-age, so a third call stays in cache.
    let _ = must(client.execute(get(url)));
    assert_eq!(probe.request_count(), 2);
}

#[test]
fn get_retries_once_after_429_then_succeeds() {
    let limited = text_response(429, vec![("Retry-After", "0")], "slow down");
    let fake = FakeTransport::new(vec![Ok(limited), Ok(ok("fine"))]);
    let probe = fake.clone();
    let mut client = must(Client::with_transport(fake, test_config()));
    let response = must(client.execute(get(
        "https://www.nationstates.net/cgi-bin/api.cgi?a=version",
    )));
    assert_eq!(response.body(), b"fine");
    assert_eq!(probe.request_count(), 2);
}

#[test]
fn exhausted_429_returns_typed_rate_limited_error() {
    let limited = || text_response(429, vec![("Retry-After", "0")], "slow down");
    let fake = FakeTransport::new(vec![Ok(limited()), Ok(limited()), Ok(limited())]);
    let probe = fake.clone();
    let mut client = must(Client::with_transport(fake, test_config()));
    let result = client.execute(get(
        "https://www.nationstates.net/cgi-bin/api.cgi?a=version",
    ));
    match result {
        Err(HttpError::RateLimited {
            retry_after: Some(delay),
            ..
        }) if delay == Duration::ZERO => {}
        other => panic!("expected a typed rate-limited error, got {other:?}"),
    }
    assert_eq!(probe.request_count(), 3);
}

#[test]
fn post_is_not_retried_after_503() {
    let down = text_response(503, vec![], "down");
    let fake = FakeTransport::new(vec![Ok(down), Ok(ok("unused"))]);
    let probe = fake.clone();
    let mut client = must(Client::with_transport(fake, test_config()));
    let req = must(must(Request::post(
        "https://www.nationstates.net/cgi-bin/api.cgi?nation=testlandia&c=issue&issue=1&option=1",
    ))
    .body(b"nation=testlandia".to_vec()));
    let result = client.execute(req);
    match result {
        Err(HttpError::Status { status: 503, .. }) => {}
        other => panic!("expected status 503, got {other:?}"),
    }
    assert_eq!(probe.request_count(), 1);
}

#[test]
fn get_transport_errors_retry_then_give_up() {
    let fake = FakeTransport::new(vec![
        Err(HttpError::Transport("boom".to_string())),
        Ok(ok("recovered")),
    ]);
    let probe = fake.clone();
    let mut client = must(Client::with_transport(fake, test_config()));
    let response = must(client.execute(get(
        "https://www.nationstates.net/cgi-bin/api.cgi?a=version",
    )));
    assert_eq!(response.body(), b"recovered");
    assert_eq!(probe.request_count(), 2);

    let failing = FakeTransport::new(vec![
        Err(HttpError::Transport("boom".to_string())),
        Err(HttpError::Transport("boom".to_string())),
        Err(HttpError::Transport("boom".to_string())),
    ]);
    let mut client = must(Client::with_transport(failing, test_config()));
    let result = client.execute(get(
        "https://www.nationstates.net/cgi-bin/api.cgi?a=version",
    ));
    match result {
        Err(HttpError::Transport(_)) => {}
        other => panic!("expected a transport error, got {other:?}"),
    }
}

#[test]
fn oversized_body_and_error_status_are_typed() {
    let mut config = test_config();
    config.max_body_bytes = 4;
    let fake = FakeTransport::new(vec![Ok(ok("12345"))]);
    let mut client = must(Client::with_transport(fake, config));
    let result = client.execute(get(
        "https://www.nationstates.net/cgi-bin/api.cgi?a=version",
    ));
    match result {
        Err(HttpError::BodyTooLarge {
            limit: 4,
            observed: Some(5),
        }) => {}
        other => panic!("expected a body-too-large error, got {other:?}"),
    }

    let missing = text_response(404, vec![], "no such nation");
    let fake = FakeTransport::new(vec![Ok(missing)]);
    let mut client = must(Client::with_transport(fake, test_config()));
    let result = client.execute(get(
        "https://www.nationstates.net/cgi-bin/api.cgi?nation=nope",
    ));
    match result {
        Err(HttpError::Status {
            status: 404,
            body_excerpt,
            ..
        }) if body_excerpt.contains("no such nation") => {}
        other => panic!("expected status 404 with excerpt, got {other:?}"),
    }
}

/// Manual live smoke check. Ignored by default and never run in CI.
/// Run with: NSTUI_LIVE_NATION=testlandia cargo test --locked live_ -- --ignored
#[test]
#[ignore = "live NationStates check, set NSTUI_LIVE_NATION to run manually"]
fn live_version_and_useragent_echo() {
    let nation_name = match std::env::var("NSTUI_LIVE_NATION") {
        Ok(value) => value,
        Err(_) => return,
    };
    let nation = must(NationName::new(&nation_name));
    let agent = UserAgent::current(Some(&nation));
    let mut client = match Client::new(ClientConfig::new(agent.clone())) {
        Ok(client) => client,
        Err(err) => panic!("cannot build live client: {err}"),
    };
    let version = must(client.execute(get(
        "https://www.nationstates.net/cgi-bin/api.cgi?a=version",
    )));
    let version_text = match version.text() {
        Ok(text) => text.trim().to_string(),
        Err(err) => panic!("version body is not text: {err}"),
    };
    assert_eq!(version_text, "13");
    let echo = must(client.execute(get(
        "https://www.nationstates.net/cgi-bin/api.cgi?a=useragent",
    )));
    let echo_text = match echo.text() {
        Ok(text) => text,
        Err(err) => panic!("useragent body is not text: {err}"),
    };
    assert!(echo_text.contains(agent.as_str()));
}

//! Integration tests for the M4.3a Region and World screens: the typed
//! worker payload, the typed region name flow, the featured-region jump,
//! and rendering of loaded summaries. These use recorded fixtures only.
//! They never call the live NationStates API.

use nstui::api::official::jobs::OfficialPayload;
use nstui::api::official::region::parse_region_summary;
use nstui::api::official::world::parse_world_summary;
use nstui::app::{Action, App, Effect, Screen};
use nstui::config::Config;
use nstui::ui;
use nstui::worker::{JobOutcome, Worker};
use ratatui::backend::TestBackend;
use ratatui::Terminal;
use std::time::{Duration, Instant};

fn must<T, E: std::fmt::Display>(result: Result<T, E>, what: &str) -> T {
    match result {
        Ok(value) => value,
        Err(err) => panic!("{what} failed: {err}"),
    }
}

/// Fixtures keep the status line and headers, then a blank line, then the body.
fn fixture_body(raw: &str) -> &str {
    match raw.split_once("\n\n") {
        Some((_, body)) => body,
        None => raw,
    }
}

fn app() -> App {
    App::new(Config {
        updates_enabled: Some(false),
        nation: None,
    })
}

fn draw_text(app: &App, width: u16, height: u16) -> String {
    let backend = TestBackend::new(width, height);
    let mut terminal = must(Terminal::new(backend), "test terminal");
    let mut hits = ui::HitState::default();
    must(
        terminal.draw(|frame| ui::draw(frame, app, &mut hits)),
        "draw screen",
    );
    let buffer = terminal.backend().buffer();
    let area = buffer.area;
    let mut out = String::new();
    for y in area.top()..area.bottom() {
        for x in area.left()..area.right() {
            out.push_str(buffer[(x, y)].symbol());
        }
        out.push('\n');
    }
    out
}

#[test]
fn empty_region_and_world_screens_name_the_next_step() {
    let mut region_app = app();
    region_app.handle(Action::SelectScreen(Screen::Region));
    let text = draw_text(&region_app, 80, 24);
    assert!(text.contains("No region data loaded yet."), "{text}");
    assert!(text.contains("Press e to type a region name"), "{text}");

    let mut world_app = app();
    world_app.handle(Action::SelectScreen(Screen::World));
    let text = draw_text(&world_app, 80, 24);
    assert!(text.contains("No world data loaded yet."), "{text}");
    assert!(text.contains("Press r to load it."), "{text}");
}

#[test]
fn region_screen_renders_the_loaded_summary() {
    let raw = include_str!("fixtures/region_the_north_pacific.txt");
    let summary = must(
        parse_region_summary(fixture_body(raw)),
        "parse region fixture",
    );
    let mut app = app();
    app.set_region(summary);
    app.handle(Action::SelectScreen(Screen::Region));

    let text = draw_text(&app, 100, 40);
    assert!(text.contains("Region: the_north_pacific"), "{text}");
    assert!(
        text.contains("The North Pacific (the_north_pacific)"),
        "{text}"
    );
    assert!(text.contains("Delegate: islandwalk"), "{text}");
    assert!(text.contains("Tags:"), "{text}");
    assert!(text.contains("Security Council"), "{text}");
    assert!(text.contains("Officers:"), "{text}");
    assert!(text.contains("chipoli"), "{text}");
    assert!(text.contains("Embassies (45)"), "{text}");
    assert!(text.contains("the_west_pacific"), "{text}");
    assert!(text.contains("Factbook:"), "{text}");
}

#[test]
fn world_screen_renders_the_loaded_summary() {
    let raw = include_str!("fixtures/world_summary.txt");
    let summary = must(
        parse_world_summary(fixture_body(raw)),
        "parse world fixture",
    );
    let mut app = app();
    app.set_world(summary);
    app.handle(Action::SelectScreen(Screen::World));

    let text = draw_text(&app, 100, 30);
    assert!(text.contains("Nations: 339555"), "{text}");
    assert!(text.contains("Regions: 32443"), "{text}");
    assert!(
        text.contains("Featured region: effort (press g to open)"),
        "{text}"
    );
    assert!(text.contains("Last event: 398543387"), "{text}");
    assert!(text.contains("New nations:"), "{text}");
    assert!(text.contains("christian_card_fellowship"), "{text}");
}

#[test]
fn typing_a_region_name_loads_it() {
    let mut app = app();
    app.handle(Action::SelectScreen(Screen::Region));
    assert_eq!(app.handle(Action::EditRegionName), Effect::None);
    for ch in "the north pacific".chars() {
        app.handle(Action::RegionNameChar(ch));
    }
    // The input line renders the name being typed, with the cursor marker.
    let text = draw_text(&app, 80, 24);
    assert!(text.contains("Region: the north pacific_"), "{text}");

    assert_eq!(app.handle(Action::SubmitRegionName), Effect::LoadRegion);
    assert_eq!(
        app.region_target().map(|target| target.as_str()),
        Some("the_north_pacific")
    );
}

#[test]
fn featured_region_jumps_from_world_to_region() {
    let raw = include_str!("fixtures/world_summary.txt");
    let summary = must(
        parse_world_summary(fixture_body(raw)),
        "parse world fixture",
    );
    let mut app = app();
    app.set_world(summary);
    app.handle(Action::SelectScreen(Screen::World));

    assert_eq!(app.handle(Action::OpenFeaturedRegion), Effect::LoadRegion);
    assert_eq!(app.screen(), Screen::Region);
    assert_eq!(
        app.region_target().map(|target| target.as_str()),
        Some("effort")
    );
}

#[test]
fn world_payload_completion_stores_data_for_the_screen() {
    let raw = include_str!("fixtures/world_summary.txt");
    let summary = must(
        parse_world_summary(fixture_body(raw)),
        "parse world fixture",
    );
    let mut app = app();
    app.handle(Action::SelectScreen(Screen::World));
    let mut worker: Worker<OfficialPayload> = Worker::new();
    let handle = app.begin_wait("Loading world");
    let spawned = worker.spawn(
        handle.id(),
        handle.cancel().clone(),
        Box::new(move |_| JobOutcome::Done(OfficialPayload::World(summary))),
    );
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
    ui::apply_completion(&mut app, completion);

    assert!(!app.is_waiting());
    assert!(app.loaded_world().is_some());
    let text = draw_text(&app, 100, 30);
    assert!(text.contains("Nations: 339555"), "{text}");
}

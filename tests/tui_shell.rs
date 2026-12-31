//! M3 public API tests: config round trip through a real file, the
//! first-launch prompt flow, and rendering to a test backend. No terminal
//! and no live API are involved.

use nstui::app::{Action, App, Effect, Screen};
use nstui::config::Config;
use nstui::ui;
use ratatui::backend::TestBackend;
use ratatui::Terminal;

fn must<T, E: std::fmt::Display>(result: Result<T, E>, what: &str) -> T {
    match result {
        Ok(value) => value,
        Err(err) => panic!("{what} failed: {err}"),
    }
}

#[test]
fn config_save_load_and_prompt_flow() {
    let dir = std::env::temp_dir().join(format!("nstui-shell-test-{}", std::process::id()));
    let path = dir.join("nstui").join("config.txt");

    // Missing file: defaults, so the prompt shows on first launch.
    let config = must(Config::load_from(&path), "load missing config");
    assert_eq!(config.updates_enabled, None);
    let mut app = App::new(config);
    assert_eq!(app.screen(), Screen::FirstLaunch);

    // Answering saves through the public config API.
    assert_eq!(app.handle(Action::AnswerUpdates(false)), Effect::SaveConfig);
    must(app.config().save_to(&path), "save config");

    let reloaded = must(Config::load_from(&path), "reload config");
    assert_eq!(reloaded.updates_enabled, Some(false));
    let app = App::new(reloaded);
    assert_eq!(app.screen(), Screen::Home);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn renders_home_to_a_test_backend() {
    let app = App::new(Config {
        updates_enabled: Some(false),
        nation: None,
    });
    let backend = TestBackend::new(80, 24);
    let mut terminal = must(Terminal::new(backend), "test terminal");
    let mut hits = ui::HitState::default();
    must(
        terminal.draw(|frame| ui::draw(frame, &app, &mut hits)),
        "draw home",
    );
    assert_eq!(hits.screen_at(3, 2), Some(Screen::Home));
}

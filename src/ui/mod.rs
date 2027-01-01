//! Terminal rendering, input translation, and the event loop. M3.
//!
//! The loop polls crossterm with a short timeout and redraws each pass. It
//! never blocks on work: while a wait is running (`App::begin_wait`), input
//! stays responsive, the footer shows the wait, and Esc cancels the token.
//! Requests run on worker threads (`src/worker`) and report completion back
//! to this loop, which calls `App::finish_wait` with the wait id and shows
//! the outcome. See the wait rule in `src/app/mod.rs`.
//!
//! The loop owns two things beyond the terminal: one `Worker` for jobs and
//! one shared `OfficialClient`. Both are cancelled and joined before the
//! terminal is restored.

pub mod terminal;

/// Payload a job hands back to the loop: a status line for the version
/// check or parsed summary data for the Region and World screens (M4.3a).
/// Re-exported here because the loop is the consumer.
pub use crate::api::official::jobs::OfficialPayload;
use crate::api::official::jobs::{region_job, version_job, world_job, OfficialClient};
use crate::app::{Action, App, Effect, Screen};
use crate::worker::{Completion, JobOutcome, Worker};
use crossterm::event::{
    self, Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers, MouseButton, MouseEvent,
    MouseEventKind,
};
use ratatui::backend::CrosstermBackend;
use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Paragraph, Wrap};
use ratatui::{Frame, Terminal};
use std::io;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;
use terminal::{TerminalGuard, UiError};

/// How long the event loop waits for input before redrawing. Short enough
/// that waits, mouse input, and key presses feel immediate.
pub const POLL_TIMEOUT: Duration = Duration::from_millis(100);

/// Below this width the nav list is hidden and the main pane takes the
/// full width. Number keys and Tab still navigate.
const NAV_MIN_WIDTH: u16 = 56;
/// Nav pane width when shown.
const NAV_WIDTH: u16 = 18;

const ACCENT: Color = Color::Cyan;
const SELECTED_BG: Color = Color::DarkGray;
const MUTED: Color = Color::DarkGray;

/// Footer text shown when a wait ends in cancellation with no message.
const CANCELLED_TEXT: &str = "Cancelled.";

/// Mouse hit rectangles from the last draw, for the nav list.
#[derive(Debug, Default)]
pub struct HitState {
    nav_rects: Vec<(Screen, Rect)>,
}

impl HitState {
    /// The screen whose nav row contains this cell, when the cell is on a
    /// nav row from the last draw.
    pub fn screen_at(&self, column: u16, row: u16) -> Option<Screen> {
        self.nav_rects
            .iter()
            .find(|(_, rect)| {
                column >= rect.x
                    && column < rect.x.saturating_add(rect.width)
                    && row >= rect.y
                    && row < rect.y.saturating_add(rect.height)
            })
            .map(|(screen, _)| *screen)
    }
}

/// Translate a terminal event into an app action. Pure, so the mapping is
/// testable without a terminal. Key release events are ignored.
pub fn action_for_event(event: Event, hits: &HitState) -> Option<Action> {
    match event {
        Event::Key(key) => action_for_key(key),
        Event::Mouse(mouse) => action_for_mouse(mouse, hits),
        Event::Resize(_, _) => Some(Action::Tick),
        _ => None,
    }
}

fn action_for_key(key: KeyEvent) -> Option<Action> {
    if key.kind == KeyEventKind::Release {
        return None;
    }
    let control = key.modifiers.contains(KeyModifiers::CONTROL);
    if control {
        if let KeyCode::Char('c' | 'C') = key.code {
            return Some(Action::Quit);
        }
        return None;
    }
    if key.modifiers.contains(KeyModifiers::ALT) {
        return None;
    }
    match key.code {
        KeyCode::Esc => Some(Action::Back),
        KeyCode::Tab => Some(Action::NextScreen),
        KeyCode::BackTab => Some(Action::PrevScreen),
        KeyCode::Down | KeyCode::Right => Some(Action::NextScreen),
        KeyCode::Up | KeyCode::Left => Some(Action::PrevScreen),
        KeyCode::Char('q') => Some(Action::Quit),
        KeyCode::Char('?') | KeyCode::Char('h') => Some(Action::OpenHelp),
        KeyCode::Char('y' | 'Y') => Some(Action::AnswerUpdates(true)),
        KeyCode::Char('n' | 'N') => Some(Action::AnswerUpdates(false)),
        KeyCode::Char('v' | 'V') => Some(Action::CheckVersion),
        KeyCode::Enter => Some(Action::Reload),
        KeyCode::Char('r' | 'R') => Some(Action::Reload),
        KeyCode::Char('e' | 'E') => Some(Action::EditRegionName),
        KeyCode::Char('g' | 'G') => Some(Action::OpenFeaturedRegion),
        KeyCode::Char(digit @ '1'..='6') => {
            let index = digit as usize - '1' as usize;
            Screen::navigable()
                .get(index)
                .map(|screen| Action::SelectScreen(*screen))
        }
        _ => None,
    }
}

/// Translate a key while the Region screen input is open. Printable keys
/// type into the input instead of running global actions, so region names
/// containing q, v, n, or digits still type correctly. Enter submits, Esc
/// cancels entry (through the normal Back action, which the app routes to
/// the input first), Backspace deletes one character, Ctrl+U clears the
/// input, and Ctrl+C still quits. Navigation
/// keys do nothing while typing. Mouse events keep their normal meaning;
/// the runner only calls this for key events.
pub fn region_edit_action_for_event(event: Event) -> Option<Action> {
    let Event::Key(key) = event else {
        return None;
    };
    if key.kind == KeyEventKind::Release {
        return None;
    }
    if key.modifiers.contains(KeyModifiers::CONTROL) {
        if let KeyCode::Char('c' | 'C') = key.code {
            return Some(Action::Quit);
        }
        if let KeyCode::Char('u' | 'U') = key.code {
            return Some(Action::ClearRegionName);
        }
        return None;
    }
    if key.modifiers.contains(KeyModifiers::ALT) {
        return None;
    }
    match key.code {
        KeyCode::Esc => Some(Action::Back),
        KeyCode::Enter => Some(Action::SubmitRegionName),
        KeyCode::Backspace => Some(Action::RegionNameBackspace),
        KeyCode::Char(ch) => Some(Action::RegionNameChar(ch)),
        _ => None,
    }
}

fn action_for_mouse(mouse: MouseEvent, hits: &HitState) -> Option<Action> {
    match mouse.kind {
        MouseEventKind::Down(MouseButton::Left) => hits
            .screen_at(mouse.column, mouse.row)
            .map(Action::SelectScreen),
        MouseEventKind::ScrollDown => Some(Action::NextScreen),
        MouseEventKind::ScrollUp => Some(Action::PrevScreen),
        _ => None,
    }
}

/// Draw one frame. Records the nav hit rectangles in `hits` for the next
/// mouse event.
pub fn draw(frame: &mut Frame<'_>, app: &App, hits: &mut HitState) {
    hits.nav_rects.clear();
    let area = frame.area();
    if area.width < 12 || area.height < 5 {
        let too_small =
            Paragraph::new("Terminal too small.").style(Style::default().fg(Color::Red));
        frame.render_widget(too_small, area);
        return;
    }

    let rows = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(1),
            Constraint::Min(0),
            Constraint::Length(1),
        ])
        .split(area);

    frame.render_widget(header(app), rows[0]);

    let show_nav = area.width >= NAV_MIN_WIDTH;
    let nav_width = if show_nav { NAV_WIDTH } else { 0 };
    let body = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Length(nav_width), Constraint::Min(0)])
        .split(rows[1]);
    if show_nav {
        draw_nav(frame, app, body[0], hits);
    }
    draw_main(frame, app, body[1]);

    frame.render_widget(footer(app), rows[2]);
}

fn nation_label(app: &App) -> String {
    match &app.config().nation {
        Some(nation) => nation.as_str().to_string(),
        None => "not set".to_string(),
    }
}

fn header(app: &App) -> Paragraph<'static> {
    let text = format!(
        "nstui {} | {} | nation: {}",
        env!("CARGO_PKG_VERSION"),
        app.screen().title(),
        nation_label(app)
    );
    Paragraph::new(text).style(Style::default().fg(ACCENT).add_modifier(Modifier::BOLD))
}

fn draw_nav(frame: &mut Frame<'_>, app: &App, area: Rect, hits: &mut HitState) {
    let block = Block::default()
        .title("Screens")
        .borders(Borders::ALL)
        .border_style(Style::default().fg(MUTED));
    let inner = block.inner(area);
    let mut lines: Vec<Line<'static>> = Vec::new();
    for (index, screen) in Screen::navigable().iter().enumerate() {
        let selected = app.screen() == *screen;
        let marker = if selected { ">" } else { " " };
        let text = format!("{marker} {} {}", index + 1, screen.title());
        let mut style = Style::default();
        if selected {
            style = style
                .fg(Color::White)
                .bg(SELECTED_BG)
                .add_modifier(Modifier::BOLD);
        }
        lines.push(Line::from(Span::styled(text, style)));
        if (index as u16) < inner.height {
            hits.nav_rects.push((
                *screen,
                Rect {
                    x: inner.x,
                    y: inner.y.saturating_add(index as u16),
                    width: inner.width,
                    height: 1,
                },
            ));
        }
    }
    frame.render_widget(
        Paragraph::new(lines)
            .block(block)
            .wrap(Wrap { trim: false }),
        area,
    );
}

fn draw_main(frame: &mut Frame<'_>, app: &App, area: Rect) {
    let block = Block::default()
        .title(app.screen().title().to_string())
        .borders(Borders::ALL)
        .border_style(Style::default().fg(MUTED));
    let body = Paragraph::new(main_lines(app))
        .block(block)
        .wrap(Wrap { trim: true });
    frame.render_widget(body, area);
}

fn main_lines(app: &App) -> Vec<Line<'static>> {
    match app.screen() {
        Screen::FirstLaunch => vec![
            Line::from("Check for updates on launch?"),
            Line::from(""),
            Line::from("Updates are off by default."),
            Line::from("Press y to enable updates, n to keep updates off, or Esc to decide later."),
            Line::from(""),
            Line::from("Update checks ship in M6. This prompt only saves your choice."),
        ],
        Screen::Home => {
            let mut lines = vec![Line::from(format!("Nation: {}", nation_label(app)))];
            lines.push(Line::from(""));
            lines.push(Line::from(
                "No nation data loaded yet. Nation screens arrive in a later M4 item.",
            ));
            lines
        }
        Screen::Region => region_lines(app),
        Screen::World => world_lines(app),
        Screen::Settings => vec![
            Line::from(format!(
                "Updates: {}",
                match app.config().updates_enabled {
                    Some(true) => "on",
                    Some(false) => "off",
                    None => "not set",
                }
            )),
            Line::from(""),
            Line::from("Press y to enable updates. Press n to disable updates."),
            Line::from("Updates are checked on launch only, in M6."),
            Line::from(""),
            Line::from(format!("Nation: {}", nation_label(app))),
        ],
        Screen::Help => vec![
            Line::from("Tab, Right, Down: next screen"),
            Line::from("BackTab, Left, Up: previous screen"),
            Line::from("1 to 6: go to screen"),
            Line::from("Mouse click on Screens: go to screen"),
            Line::from("Mouse wheel: next or previous screen"),
            Line::from("y or n: answer the update prompt, or set updates in Settings"),
            Line::from("v: check the NationStates API version"),
            Line::from("r or Enter: load or reload Region or World data"),
            Line::from("e: type or edit a region name (Region screen)"),
            Line::from(
                "While typing a region name: Enter loads it, Esc cancels entry, Ctrl+U clears it",
            ),
            Line::from("g: open the featured region (World screen)"),
            Line::from("Esc: cancel a wait, close Help, or defer the update prompt"),
            Line::from("q or Ctrl+C: quit"),
        ],
        screen => vec![
            Line::from(format!("{}: no data yet.", screen.title())),
            Line::from(""),
            Line::from("This screen arrives in M4."),
        ],
    }
}

/// Region screen body (M4.3a). The input line comes first so the name being
/// typed, the selected target, or the loaded region is always visible; the
/// summary fields follow in server order. There is no scrolling yet, so a
/// long factbook is clipped by the pane like every other screen body.
fn region_lines(app: &App) -> Vec<Line<'static>> {
    let mut lines: Vec<Line<'static>> = Vec::new();
    if app.is_editing_region() {
        lines.push(Line::from(format!("Region: {}_", app.region_input())));
    } else if let Some(target) = app.region_target() {
        lines.push(Line::from(format!("Region: {}", target.as_str())));
    }
    match app.loaded_region() {
        Some(region) => {
            lines.push(Line::from(format!(
                "{} ({})",
                region.name,
                region.id.as_str()
            )));
            match &region.delegate {
                Some(delegate) => {
                    lines.push(Line::from(format!("Delegate: {}", delegate.as_str())));
                }
                None => lines.push(Line::from("Delegate: none")),
            }
            if let Some(flag) = &region.flag {
                lines.push(Line::from(format!("Flag: {flag}")));
            }
            if region.tags.is_empty() {
                lines.push(Line::from("Tags: none"));
            } else {
                lines.push(Line::from(format!("Tags: {}", region.tags.join(", "))));
            }
            if region.officers.is_empty() {
                lines.push(Line::from("Officers: none"));
            } else {
                lines.push(Line::from("Officers:"));
                for officer in &region.officers {
                    lines.push(Line::from(format!(
                        "  {}: {}",
                        officer.nation.as_str(),
                        officer.office
                    )));
                }
            }
            if region.embassies.is_empty() {
                lines.push(Line::from("Embassies: none"));
            } else {
                let names: Vec<&str> = region
                    .embassies
                    .iter()
                    .map(|embassy| embassy.as_str())
                    .collect();
                lines.push(Line::from(format!(
                    "Embassies ({}): {}",
                    names.len(),
                    names.join(", ")
                )));
            }
            if let Some(factbook) = &region.factbook {
                lines.push(Line::from(""));
                lines.push(Line::from("Factbook:"));
                for factbook_line in factbook.lines() {
                    lines.push(Line::from(factbook_line.to_string()));
                }
            }
        }
        None => {
            lines.push(Line::from("No region data loaded yet."));
            if app.region_target().is_none() && !app.is_editing_region() {
                lines.push(Line::from(
                    "Press e to type a region name, then press Enter to load it.",
                ));
            }
        }
    }
    lines
}

/// World screen body (M4.3a): counts, the featured region, the last event
/// id, and the newest nations, in that order.
fn world_lines(app: &App) -> Vec<Line<'static>> {
    match app.loaded_world() {
        Some(world) => {
            let mut lines = vec![
                Line::from(format!("Nations: {}", world.num_nations)),
                Line::from(format!("Regions: {}", world.num_regions)),
            ];
            if let Some(featured) = &world.featured_region {
                lines.push(Line::from(format!(
                    "Featured region: {} (press g to open)",
                    featured.as_str()
                )));
            }
            if let Some(last_event_id) = world.last_event_id {
                lines.push(Line::from(format!("Last event: {last_event_id}")));
            }
            if world.new_nations.is_empty() {
                lines.push(Line::from("New nations: none"));
            } else {
                let names: Vec<&str> = world
                    .new_nations
                    .iter()
                    .map(|nation| nation.as_str())
                    .collect();
                lines.push(Line::from("New nations:"));
                lines.push(Line::from(names.join(", ")));
            }
            lines
        }
        None => vec![
            Line::from("No world data loaded yet."),
            Line::from("Press r to load it."),
        ],
    }
}

fn footer(app: &App) -> Paragraph<'static> {
    if let Some(wait) = app.wait() {
        let text = if wait.cancel_requested() {
            format!("Cancelling: {}.", wait.label())
        } else {
            format!("Waiting: {}. Esc cancels.", wait.label())
        };
        return Paragraph::new(text).style(
            Style::default()
                .fg(Color::Yellow)
                .add_modifier(Modifier::BOLD),
        );
    }
    if let Some(status) = app.status() {
        let style = if status.is_error {
            Style::default().fg(Color::Red).add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(ACCENT)
        };
        return Paragraph::new(status.text.clone()).style(style);
    }
    let hint = if app.is_editing_region() {
        "Enter load | Ctrl+U clear | Esc cancel typing"
    } else {
        match app.screen() {
            Screen::FirstLaunch => "y enable | n disable | Esc later",
            Screen::Help => "Esc back",
            Screen::Region => {
                "Tab navigate | e region name | r reload | v check API | ? help | q quit"
            }
            Screen::World => {
                "Tab navigate | r reload | g featured region | v check API | ? help | q quit"
            }
            _ => "Tab navigate | 1-6 screens | v check API | ? help | q quit",
        }
    };
    Paragraph::new(hint).style(Style::default().fg(MUTED))
}

/// Run the event loop until the app quits. Saves the config when the app
/// asks for it, and reports a failed save in the footer instead of
/// aborting the session.
///
/// This function polls with a timeout and never sleeps on work, so input
/// stays responsive during a wait. Requests run on worker threads that
/// receive the token from `App::begin_wait` and report completion here.
/// Workers are cancelled and joined before the terminal is restored.
pub fn run(app: &mut App, config_path: &Path) -> Result<(), UiError> {
    let client = Arc::new(OfficialClient::new(app.config().nation.clone()));
    let mut worker: Worker<OfficialPayload> = Worker::new();

    let mut guard = TerminalGuard::install()?;
    let backend = CrosstermBackend::new(io::stdout());
    let mut terminal = Terminal::new(backend)?;
    terminal.clear()?;

    let mut hits = HitState::default();
    loop {
        // Completions are drained before the draw so the footer shows the
        // result on the frame that follows the worker.
        while let Some(completion) = worker.try_recv() {
            apply_completion(app, completion);
        }
        terminal.draw(|frame| draw(frame, app, &mut hits))?;
        if app.should_quit() {
            break;
        }
        if event::poll(POLL_TIMEOUT)? {
            let terminal_event = event::read()?;
            // While the region input is open, application keys type into
            // the name instead of running. Mouse events keep working, and
            // leaving the Region screen closes the input in the app.
            let editing_key = app.is_editing_region() && matches!(terminal_event, Event::Key(_));
            let action = if editing_key {
                region_edit_action_for_event(terminal_event)
            } else {
                action_for_event(terminal_event, &hits)
            };
            if let Some(action) = action {
                match app.handle(action) {
                    Effect::SaveConfig => {
                        if let Err(err) = app.config().save_to(config_path) {
                            app.set_error(format!("Could not save config: {err}"));
                        }
                    }
                    Effect::CheckVersion => start_version_job(app, &mut worker, &client),
                    Effect::LoadRegion => start_region_job(app, &mut worker, &client),
                    Effect::LoadWorld => start_world_job(app, &mut worker, &client),
                    Effect::Quit => break,
                    Effect::None => {}
                }
            }
        }
    }

    // Running jobs are stopped before the terminal is handed back, so no
    // worker is sleeping on a request while the app exits.
    worker.shutdown();
    terminal.show_cursor()?;
    guard.restore()?;
    Ok(())
}

/// Start the version check on a worker thread. The wait is recorded before
/// the thread starts, so the footer is correct even if the spawn fails. A
/// spawn failure ends the wait at once and reports the reason.
pub fn start_version_job(
    app: &mut App,
    worker: &mut Worker<OfficialPayload>,
    client: &Arc<OfficialClient>,
) {
    let handle = app.begin_wait("Checking API version");
    let spawned = worker.spawn(
        handle.id(),
        handle.cancel().clone(),
        version_job(Arc::clone(client)),
    );
    if let Err(err) = spawned {
        app.finish_wait(handle.id());
        app.set_error(err.to_string());
    }
}

/// Start loading the app's region target on a worker thread (M4.3a). The
/// effect only reaches here after the app checked the single-wait rule and
/// that a target is selected; the target check repeats here because the
/// runner is the code that reads the value.
pub fn start_region_job(
    app: &mut App,
    worker: &mut Worker<OfficialPayload>,
    client: &Arc<OfficialClient>,
) {
    let Some(target) = app.region_target().cloned() else {
        app.set_error(
            "No region selected. Press e, type a region name, then press Enter to load it.",
        );
        return;
    };
    let handle = app.begin_wait(format!("Loading region {}", target.as_str()));
    let spawned = worker.spawn(
        handle.id(),
        handle.cancel().clone(),
        region_job(Arc::clone(client), target),
    );
    if let Err(err) = spawned {
        app.finish_wait(handle.id());
        app.set_error(err.to_string());
    }
}

/// Start loading the world summary on a worker thread (M4.3a).
pub fn start_world_job(
    app: &mut App,
    worker: &mut Worker<OfficialPayload>,
    client: &Arc<OfficialClient>,
) {
    let handle = app.begin_wait("Loading world");
    let spawned = worker.spawn(
        handle.id(),
        handle.cancel().clone(),
        world_job(Arc::clone(client)),
    );
    if let Err(err) = spawned {
        app.finish_wait(handle.id());
        app.set_error(err.to_string());
    }
}

/// Show the result of one finished job. A completion whose id is no longer
/// the current wait is dropped, so a cancelled worker that reports late
/// cannot overwrite a newer wait or its result.
pub fn apply_completion(app: &mut App, completion: Completion<OfficialPayload>) {
    let id = completion.id();
    let outcome = completion.into_outcome();
    if !app.finish_wait(id) {
        return;
    }
    match outcome {
        JobOutcome::Done(payload) => match payload {
            OfficialPayload::StatusLine(status) => app.set_status(status),
            OfficialPayload::Region(summary) => {
                let text = format!("Region {} loaded.", summary.id.as_str());
                app.set_region(summary);
                app.set_status(text);
            }
            OfficialPayload::World(summary) => {
                let text = format!(
                    "World loaded: {} nations, {} regions.",
                    summary.num_nations, summary.num_regions
                );
                app.set_world(summary);
                app.set_status(text);
            }
        },
        JobOutcome::Failed(failure) => app.set_error(failure.message().to_string()),
        JobOutcome::Cancelled => app.set_status(CANCELLED_TEXT),
    }
}

#[cfg(test)]
mod tests {
    use super::{
        action_for_event, apply_completion, draw, region_edit_action_for_event, HitState,
        OfficialPayload,
    };
    use crate::app::{Action, App, Effect, Screen};
    use crate::config::Config;
    use crate::worker::{JobOutcome, Worker};
    use crossterm::event::{
        Event, KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind,
    };
    use ratatui::backend::TestBackend;
    use ratatui::Terminal;
    use std::time::{Duration, Instant};

    fn app() -> App {
        App::new(Config {
            updates_enabled: Some(false),
            nation: None,
        })
    }

    fn buffer_text(terminal: &Terminal<TestBackend>) -> String {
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
    fn key_mapping_covers_navigation_prompt_and_quit() {
        let hits = HitState::default();
        let cases = [
            (
                KeyEvent::new(KeyCode::Char('q'), KeyModifiers::NONE),
                Some(Action::Quit),
            ),
            (
                KeyEvent::new(KeyCode::Char('c'), KeyModifiers::CONTROL),
                Some(Action::Quit),
            ),
            (
                KeyEvent::new(KeyCode::Tab, KeyModifiers::NONE),
                Some(Action::NextScreen),
            ),
            (
                KeyEvent::new(KeyCode::BackTab, KeyModifiers::NONE),
                Some(Action::PrevScreen),
            ),
            (
                KeyEvent::new(KeyCode::Down, KeyModifiers::NONE),
                Some(Action::NextScreen),
            ),
            (
                KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE),
                Some(Action::Back),
            ),
            (
                KeyEvent::new(KeyCode::Char('?'), KeyModifiers::NONE),
                Some(Action::OpenHelp),
            ),
            (
                KeyEvent::new(KeyCode::Char('y'), KeyModifiers::NONE),
                Some(Action::AnswerUpdates(true)),
            ),
            (
                KeyEvent::new(KeyCode::Char('n'), KeyModifiers::NONE),
                Some(Action::AnswerUpdates(false)),
            ),
            (
                KeyEvent::new(KeyCode::Char('3'), KeyModifiers::NONE),
                Some(Action::SelectScreen(Screen::Region)),
            ),
            (
                KeyEvent::new(KeyCode::Char('v'), KeyModifiers::NONE),
                Some(Action::CheckVersion),
            ),
            (
                KeyEvent::new(KeyCode::Char('r'), KeyModifiers::NONE),
                Some(Action::Reload),
            ),
            (
                KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE),
                Some(Action::Reload),
            ),
            (
                KeyEvent::new(KeyCode::Char('e'), KeyModifiers::NONE),
                Some(Action::EditRegionName),
            ),
            (
                KeyEvent::new(KeyCode::Char('g'), KeyModifiers::NONE),
                Some(Action::OpenFeaturedRegion),
            ),
            (KeyEvent::new(KeyCode::Char('x'), KeyModifiers::NONE), None),
            (
                KeyEvent::new(KeyCode::Char('y'), KeyModifiers::CONTROL),
                None,
            ),
        ];
        for (key, expected) in cases {
            assert_eq!(action_for_event(Event::Key(key), &hits), expected);
        }
    }

    #[test]
    fn mouse_click_selects_the_drawn_nav_row() {
        let app = app();
        let backend = TestBackend::new(80, 24);
        let mut terminal = match Terminal::new(backend) {
            Ok(terminal) => terminal,
            Err(err) => panic!("unexpected terminal error: {err}"),
        };
        let mut hits = HitState::default();
        let drawn = terminal.draw(|frame| draw(frame, &app, &mut hits));
        match drawn {
            Ok(_) => {}
            Err(err) => panic!("unexpected draw error: {err}"),
        }
        assert_eq!(hits.screen_at(3, 2), Some(Screen::Home));
        assert_eq!(hits.screen_at(3, 4), Some(Screen::Region));

        let click = MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Left),
            column: 3,
            row: 4,
            modifiers: KeyModifiers::NONE,
        };
        assert_eq!(
            action_for_event(Event::Mouse(click), &hits),
            Some(Action::SelectScreen(Screen::Region))
        );

        let wheel = MouseEvent {
            kind: MouseEventKind::ScrollDown,
            column: 40,
            row: 10,
            modifiers: KeyModifiers::NONE,
        };
        assert_eq!(
            action_for_event(Event::Mouse(wheel), &hits),
            Some(Action::NextScreen)
        );
    }

    #[test]
    fn first_launch_frame_shows_the_update_prompt() {
        let app = App::new(Config::default());
        let backend = TestBackend::new(80, 24);
        let mut terminal = match Terminal::new(backend) {
            Ok(terminal) => terminal,
            Err(err) => panic!("unexpected terminal error: {err}"),
        };
        let mut hits = HitState::default();
        let drawn = terminal.draw(|frame| draw(frame, &app, &mut hits));
        match drawn {
            Ok(_) => {}
            Err(err) => panic!("unexpected draw error: {err}"),
        }
        let text = buffer_text(&terminal);
        assert!(text.contains("Check for updates on launch?"), "{text}");
        assert!(text.contains("y enable"), "{text}");
    }

    /// Wait for one completion, with a bound so a broken worker fails the
    /// test instead of hanging it.
    fn next_completion(worker: &mut Worker<OfficialPayload>) -> super::Completion<OfficialPayload> {
        let deadline = Instant::now() + Duration::from_secs(5);
        while Instant::now() < deadline {
            if let Some(completion) = worker.try_recv() {
                return completion;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        panic!("the worker did not report within 5 seconds");
    }

    #[test]
    fn done_completion_ends_the_wait_and_shows_the_status() {
        let mut app = app();
        let mut worker: Worker<OfficialPayload> = Worker::new();
        let handle = app.begin_wait("Checking API version");
        let spawned = worker.spawn(
            handle.id(),
            handle.cancel().clone(),
            Box::new(|_| {
                JobOutcome::Done(OfficialPayload::StatusLine(
                    "NationStates API version 13.".to_string(),
                ))
            }),
        );
        assert!(spawned.is_ok(), "spawn must succeed");

        apply_completion(&mut app, next_completion(&mut worker));
        assert!(!app.is_waiting());
        match app.status() {
            Some(status) => {
                assert!(!status.is_error);
                assert_eq!(status.text, "NationStates API version 13.");
            }
            None => panic!("a finished job must report in the footer"),
        }
    }

    #[test]
    fn failed_completion_sets_an_error_status() {
        let mut app = app();
        let mut worker: Worker<OfficialPayload> = Worker::new();
        let handle = app.begin_wait("Checking API version");
        let spawned = worker.spawn(
            handle.id(),
            handle.cancel().clone(),
            Box::new(|_| {
                JobOutcome::Failed(crate::worker::JobFailure::new(
                    "version check failed: no route to host.",
                ))
            }),
        );
        assert!(spawned.is_ok(), "spawn must succeed");

        apply_completion(&mut app, next_completion(&mut worker));
        match app.status() {
            Some(status) => {
                assert!(status.is_error);
                assert!(status.text.contains("no route to host"), "{}", status.text);
            }
            None => panic!("a failed job must report in the footer"),
        }
    }

    #[test]
    fn cancelled_completion_says_so() {
        let mut app = app();
        let mut worker: Worker<OfficialPayload> = Worker::new();
        let handle = app.begin_wait("Checking API version");
        let spawned = worker.spawn(
            handle.id(),
            handle.cancel().clone(),
            Box::new(|_| JobOutcome::Cancelled),
        );
        assert!(spawned.is_ok(), "spawn must succeed");

        apply_completion(&mut app, next_completion(&mut worker));
        assert!(!app.is_waiting());
        match app.status() {
            Some(status) => {
                assert!(!status.is_error);
                assert_eq!(status.text, super::CANCELLED_TEXT);
            }
            None => panic!("a cancelled job must report in the footer"),
        }
    }

    #[test]
    fn region_edit_keys_type_into_the_input() {
        let cases = [
            (
                KeyEvent::new(KeyCode::Char('q'), KeyModifiers::NONE),
                Some(Action::RegionNameChar('q')),
            ),
            (
                KeyEvent::new(KeyCode::Char('1'), KeyModifiers::NONE),
                Some(Action::RegionNameChar('1')),
            ),
            (
                KeyEvent::new(KeyCode::Backspace, KeyModifiers::NONE),
                Some(Action::RegionNameBackspace),
            ),
            (
                KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE),
                Some(Action::SubmitRegionName),
            ),
            (
                KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE),
                Some(Action::Back),
            ),
            (
                KeyEvent::new(KeyCode::Char('c'), KeyModifiers::CONTROL),
                Some(Action::Quit),
            ),
            (
                KeyEvent::new(KeyCode::Char('u'), KeyModifiers::CONTROL),
                Some(Action::ClearRegionName),
            ),
            // Navigation keys do nothing while typing.
            (KeyEvent::new(KeyCode::Tab, KeyModifiers::NONE), None),
            (KeyEvent::new(KeyCode::Down, KeyModifiers::NONE), None),
        ];
        for (key, expected) in cases {
            assert_eq!(
                region_edit_action_for_event(Event::Key(key)),
                expected,
                "{key:?}"
            );
        }
        // Non-key events are not edit actions.
        assert_eq!(region_edit_action_for_event(Event::Resize(80, 24)), None);
    }

    #[test]
    fn region_completion_stores_the_summary_and_reports() {
        use crate::api::official::region::parse_region_summary;
        let xml = "<REGION id=\"test_region\"><NAME>Test Region</NAME>\
                   <DELEGATE>test_delegate</DELEGATE></REGION>";
        let summary = match parse_region_summary(xml) {
            Ok(summary) => summary,
            Err(err) => panic!("test region rejected: {err}"),
        };
        let mut app = app();
        let mut worker: Worker<OfficialPayload> = Worker::new();
        let handle = app.begin_wait("Loading region test_region");
        let spawned = worker.spawn(
            handle.id(),
            handle.cancel().clone(),
            Box::new(move |_| JobOutcome::Done(OfficialPayload::Region(summary))),
        );
        assert!(spawned.is_ok(), "spawn must succeed");

        apply_completion(&mut app, next_completion(&mut worker));
        assert!(!app.is_waiting());
        match app.loaded_region() {
            Some(region) => {
                assert_eq!(region.name, "Test Region");
                assert_eq!(region.id.as_str(), "test_region");
            }
            None => panic!("a region completion must store the summary"),
        }
        assert_eq!(
            app.region_target().map(|target| target.as_str()),
            Some("test_region")
        );
        match app.status() {
            Some(status) => assert_eq!(status.text, "Region test_region loaded."),
            None => panic!("a region completion must report in the footer"),
        }
    }

    #[test]
    fn world_completion_stores_the_summary_and_reports() {
        use crate::api::official::world::parse_world_summary;
        let xml = "<WORLD><NUMNATIONS>10</NUMNATIONS><NUMREGIONS>3</NUMREGIONS>\
                   <FEATUREDREGION>effort</FEATUREDREGION></WORLD>";
        let summary = match parse_world_summary(xml) {
            Ok(summary) => summary,
            Err(err) => panic!("test world rejected: {err}"),
        };
        let mut app = app();
        let mut worker: Worker<OfficialPayload> = Worker::new();
        let handle = app.begin_wait("Loading world");
        let spawned = worker.spawn(
            handle.id(),
            handle.cancel().clone(),
            Box::new(move |_| JobOutcome::Done(OfficialPayload::World(summary))),
        );
        assert!(spawned.is_ok(), "spawn must succeed");

        apply_completion(&mut app, next_completion(&mut worker));
        match app.loaded_world() {
            Some(world) => assert_eq!(world.num_nations, 10),
            None => panic!("a world completion must store the summary"),
        }
        match app.status() {
            Some(status) => {
                assert_eq!(status.text, "World loaded: 10 nations, 3 regions.");
            }
            None => panic!("a world completion must report in the footer"),
        }
    }

    #[test]
    fn late_completion_for_a_replaced_wait_is_dropped() {
        let mut app = app();
        let mut worker: Worker<OfficialPayload> = Worker::new();
        let first = app.begin_wait("Checking API version");
        let spawned = worker.spawn(
            first.id(),
            first.cancel().clone(),
            Box::new(|_| JobOutcome::Done(OfficialPayload::StatusLine("stale result".to_string()))),
        );
        assert!(spawned.is_ok(), "spawn must succeed");
        // A second wait replaces the first before the first worker reports.
        let second = app.begin_wait("Checking API version");
        apply_completion(&mut app, next_completion(&mut worker));

        assert!(app.is_waiting());
        match app.wait() {
            Some(wait) => assert_eq!(wait.id(), second.id()),
            None => panic!("the newer wait must still be recorded"),
        }
        assert!(app.status().is_none());
    }

    #[test]
    fn cancelled_wait_sets_the_worker_token() {
        let mut app = app();
        let handle = app.begin_wait("Checking API version");
        assert_eq!(app.handle(Action::Back), Effect::None);
        assert!(handle.cancel().is_cancelled());
        match app.wait() {
            Some(wait) => assert!(wait.cancel_requested()),
            None => panic!("the wait must stay until the worker reports"),
        }
    }

    #[test]
    fn main_frame_shows_header_nav_and_footer() {
        let app = app();
        let backend = TestBackend::new(80, 24);
        let mut terminal = match Terminal::new(backend) {
            Ok(terminal) => terminal,
            Err(err) => panic!("unexpected terminal error: {err}"),
        };
        let mut hits = HitState::default();
        let drawn = terminal.draw(|frame| draw(frame, &app, &mut hits));
        match drawn {
            Ok(_) => {}
            Err(err) => panic!("unexpected draw error: {err}"),
        }
        let text = buffer_text(&terminal);
        assert!(text.contains("Home"), "{text}");
        assert!(text.contains("Screens"), "{text}");
        assert!(text.contains("Tab navigate"), "{text}");
    }
}

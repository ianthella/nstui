//! Terminal rendering, input translation, and the event loop. M3.
//!
//! The loop polls crossterm with a short timeout and redraws each pass. It
//! never blocks on work: while a wait is running (`App::begin_wait`), input
//! stays responsive, the footer shows the wait, and Esc sets the shared
//! cancellation flag. Workers from M4 run off this thread and report
//! completion back to the loop, which calls `App::finish_wait`. See the
//! wait rule in `src/app/mod.rs`.

pub mod terminal;

use crate::app::{Action, App, Effect, Screen};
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
        KeyCode::Char(digit @ '1'..='6') => {
            let index = digit as usize - '1' as usize;
            Screen::navigable()
                .get(index)
                .map(|screen| Action::SelectScreen(*screen))
        }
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
                "No data loaded yet. Nation screens arrive in M4.",
            ));
            lines
        }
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
    let hint = match app.screen() {
        Screen::FirstLaunch => "y enable | n disable | Esc later",
        Screen::Help => "Esc back",
        _ => "Tab navigate | 1-6 screens | ? help | q quit",
    };
    Paragraph::new(hint).style(Style::default().fg(MUTED))
}

/// Run the event loop until the app quits. Saves the config when the app
/// asks for it, and reports a failed save in the footer instead of
/// aborting the session.
///
/// This function polls with a timeout and never sleeps on work, so input
/// stays responsive during a wait. No network call runs here in M3; from
/// M4, requests run on a worker thread that receives the cancellation
/// flag from `App::begin_wait` and reports completion to this loop.
pub fn run(app: &mut App, config_path: &Path) -> Result<(), UiError> {
    let mut guard = TerminalGuard::install()?;
    let backend = CrosstermBackend::new(io::stdout());
    let mut terminal = Terminal::new(backend)?;
    terminal.clear()?;

    let mut hits = HitState::default();
    loop {
        terminal.draw(|frame| draw(frame, app, &mut hits))?;
        if app.should_quit() {
            break;
        }
        if event::poll(POLL_TIMEOUT)? {
            let terminal_event = event::read()?;
            if let Some(action) = action_for_event(terminal_event, &hits) {
                match app.handle(action) {
                    Effect::SaveConfig => {
                        if let Err(err) = app.config().save_to(config_path) {
                            app.set_error(format!("Could not save config: {err}"));
                        }
                    }
                    Effect::Quit => break,
                    Effect::None => {}
                }
            }
        }
    }

    terminal.show_cursor()?;
    guard.restore()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{action_for_event, draw, HitState};
    use crate::app::{Action, App, Screen};
    use crate::config::Config;
    use crossterm::event::{
        Event, KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind,
    };
    use ratatui::backend::TestBackend;
    use ratatui::Terminal;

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

//! Application state and event handling. M3.
//!
//! This module owns no terminal code and does no I/O. The UI layer
//! translates terminal events into `Action` values, calls `App::handle`,
//! and carries out the returned `Effect` (for example saving the config).
//! That split keeps navigation, the first-launch update prompt, and wait
//! state testable without a terminal.
//!
//! Long work rule, decided in M3 for the M2 synchronous client:
//! `Client::execute` sleeps while it waits out rate limits and backoff, so
//! it must never run on the event loop thread. From M4, a request runs on
//! a worker thread. The worker gets the cancellation flag returned by
//! `begin_wait`, the event loop keeps polling input with a short timeout,
//! the footer shows the wait, and Esc sets the flag. Cancellation is
//! cooperative: the worker (and any future cancellable sleep in the
//! client) checks the flag and reports completion, at which point the
//! loop calls `finish_wait`. Until a worker reports, the wait stays
//! visible even after cancellation is requested.

use crate::config::Config;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

/// One screen. `FirstLaunch` is transient: it is reachable only at startup
/// when the update preference is unanswered, or not at all. `Help` remembers
/// the screen it was opened from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Screen {
    /// First-launch update prompt.
    FirstLaunch,
    /// Overview. The default screen after the prompt.
    Home,
    /// The user's nation. Endpoint content arrives in M4.
    Nation,
    /// A region. Endpoint content arrives in M4.
    Region,
    /// World views. Endpoint content arrives in M4.
    World,
    /// World Assembly views. Endpoint content arrives in M4.
    Wa,
    /// Local settings, including the update preference.
    Settings,
    /// Key reference, opened with `?` and closed with Esc.
    Help,
}

impl Screen {
    /// Short title for the header, the main pane, and the nav list.
    pub fn title(self) -> &'static str {
        match self {
            Screen::FirstLaunch => "First launch",
            Screen::Home => "Home",
            Screen::Nation => "Nation",
            Screen::Region => "Region",
            Screen::World => "World",
            Screen::Wa => "WA",
            Screen::Settings => "Settings",
            Screen::Help => "Help",
        }
    }

    /// The navigable screens, in order. Number keys 1 to 6 and mouse clicks
    /// on the nav list select these. `FirstLaunch` and `Help` are excluded.
    pub fn navigable() -> [Screen; 6] {
        [
            Screen::Home,
            Screen::Nation,
            Screen::Region,
            Screen::World,
            Screen::Wa,
            Screen::Settings,
        ]
    }

    /// Index in `navigable`, or None for `FirstLaunch` and `Help`.
    pub fn nav_index(self) -> Option<usize> {
        Screen::navigable()
            .iter()
            .position(|screen| *screen == self)
    }
}

/// An input intent, already translated from terminal events by the UI layer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    /// Quit the app (`q` or Ctrl+C).
    Quit,
    /// Esc. Meaning depends on state: cancel a wait, close Help, defer the
    /// first-launch prompt, otherwise do nothing.
    Back,
    /// Move to the next navigable screen (Tab, Right, Down, wheel down).
    NextScreen,
    /// Move to the previous navigable screen (BackTab, Left, Up, wheel up).
    PrevScreen,
    /// Select a navigable screen directly (number keys, nav mouse click).
    SelectScreen(Screen),
    /// Open Help from a navigable screen.
    OpenHelp,
    /// Answer the update prompt, or change the update preference in
    /// Settings. Ignored on other screens.
    AnswerUpdates(bool),
    /// A timer tick or resize. Redraw only.
    Tick,
}

/// What the caller (the UI runner) must do after handling an action.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Effect {
    /// Nothing.
    None,
    /// Exit the event loop.
    Quit,
    /// Save `app.config` to the config file now. A save failure is reported
    /// in the footer; the in-memory answer still counts for this session.
    SaveConfig,
}

/// A footer message. Errors render in a different color from plain status.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Status {
    /// Short, direct text. No greeting, no filler.
    pub text: String,
    /// True for an error the user should act on.
    pub is_error: bool,
}

/// A wait in progress, with its cooperative cancellation flag.
///
/// The flag is shared with the worker doing the wait. Setting it asks the
/// worker to stop; it does not interrupt a sleep already in progress in
/// the M2 client, which is why M4 workers must check the flag between
/// attempts and report completion instead of being waited on directly.
#[derive(Debug, Clone)]
pub struct WaitState {
    label: String,
    cancel: Arc<AtomicBool>,
    cancel_requested: bool,
}

impl WaitState {
    /// The label shown in the footer, for example "Loading nation".
    pub fn label(&self) -> &str {
        &self.label
    }

    /// True after cancellation was requested but before the worker reports
    /// completion.
    pub fn cancel_requested(&self) -> bool {
        self.cancel_requested
    }

    /// True when the shared flag is set.
    pub fn is_cancelled(&self) -> bool {
        self.cancel.load(Ordering::SeqCst)
    }
}

/// Application state for the TUI shell.
#[derive(Debug)]
pub struct App {
    config: Config,
    screen: Screen,
    help_from: Option<Screen>,
    status: Option<Status>,
    should_quit: bool,
    wait: Option<WaitState>,
}

impl App {
    /// New app from a loaded config. If the update preference is
    /// unanswered, the app starts on the first-launch prompt. Updates are
    /// off by default, matching AGENTS.md.
    pub fn new(config: Config) -> Self {
        let screen = if config.updates_enabled.is_none() {
            Screen::FirstLaunch
        } else {
            Screen::Home
        };
        App {
            config,
            screen,
            help_from: None,
            status: None,
            should_quit: false,
            wait: None,
        }
    }

    /// The current configuration. The UI runner saves it on `SaveConfig`.
    pub fn config(&self) -> &Config {
        &self.config
    }

    /// Mutable config access for the runner, for example after a failed
    /// load is replaced. Normal changes go through `handle`.
    pub fn config_mut(&mut self) -> &mut Config {
        &mut self.config
    }

    /// The current screen.
    pub fn screen(&self) -> Screen {
        self.screen
    }

    /// True after a quit action. The runner exits its loop.
    pub fn should_quit(&self) -> bool {
        self.should_quit
    }

    /// The footer status, when set.
    pub fn status(&self) -> Option<&Status> {
        self.status.as_ref()
    }

    /// The wait in progress, when one is running.
    pub fn wait(&self) -> Option<&WaitState> {
        self.wait.as_ref()
    }

    /// True when a wait is running. The event loop still polls input in
    /// this state; it never blocks on the worker.
    pub fn is_waiting(&self) -> bool {
        self.wait.is_some()
    }

    /// Set a plain status line.
    pub fn set_status(&mut self, text: impl Into<String>) {
        self.status = Some(Status {
            text: text.into(),
            is_error: false,
        });
    }

    /// Set an error status line. The text states what failed and what to
    /// do next.
    pub fn set_error(&mut self, text: impl Into<String>) {
        self.status = Some(Status {
            text: text.into(),
            is_error: true,
        });
    }

    /// Clear the footer status.
    pub fn clear_status(&mut self) {
        self.status = None;
    }

    /// Begin a wait. Returns the cancellation flag to hand to the worker.
    /// A new wait replaces any previous one; the caller owns reporting the
    /// old worker's completion, and holds at most one wait at a time.
    pub fn begin_wait(&mut self, label: impl Into<String>) -> Arc<AtomicBool> {
        let cancel = Arc::new(AtomicBool::new(false));
        self.wait = Some(WaitState {
            label: label.into(),
            cancel: Arc::clone(&cancel),
            cancel_requested: false,
        });
        cancel
    }

    /// Request cancellation of the current wait. Returns true when a wait
    /// was cancelled-by-request. The wait stays until `finish_wait`, so the
    /// footer can show that cancellation is pending.
    pub fn request_cancel_wait(&mut self) -> bool {
        match &mut self.wait {
            Some(wait) => {
                wait.cancel.store(true, Ordering::SeqCst);
                wait.cancel_requested = true;
                true
            }
            None => false,
        }
    }

    /// End the current wait. Called when the worker reports completion,
    /// success or failure. A completion arriving with no wait recorded is
    /// ignored.
    pub fn finish_wait(&mut self) {
        self.wait = None;
    }

    /// Handle one action and return the effect for the runner.
    pub fn handle(&mut self, action: Action) -> Effect {
        match action {
            Action::Quit => {
                self.should_quit = true;
                Effect::Quit
            }
            Action::Tick => Effect::None,
            Action::Back => self.handle_back(),
            Action::NextScreen => {
                self.cycle_screen(1);
                Effect::None
            }
            Action::PrevScreen => {
                self.cycle_screen(-1);
                Effect::None
            }
            Action::SelectScreen(screen) => {
                if screen.nav_index().is_some() {
                    self.screen = screen;
                    self.help_from = None;
                    self.clear_status();
                }
                Effect::None
            }
            Action::OpenHelp => {
                if self.screen != Screen::Help && self.screen != Screen::FirstLaunch {
                    self.help_from = Some(self.screen);
                    self.screen = Screen::Help;
                }
                Effect::None
            }
            Action::AnswerUpdates(enabled) => self.answer_updates(enabled),
        }
    }

    fn handle_back(&mut self) -> Effect {
        if self.wait.is_some() {
            if self.request_cancel_wait() {
                self.set_status("Cancelling.");
            }
            return Effect::None;
        }
        match self.screen {
            Screen::Help => {
                self.screen = self.help_from.take().unwrap_or(Screen::Home);
                Effect::None
            }
            Screen::FirstLaunch => {
                // Defer: nothing is saved, so the prompt returns next launch.
                self.screen = Screen::Home;
                self.set_status("Update prompt deferred. Set updates later in Settings.");
                Effect::None
            }
            _ => Effect::None,
        }
    }

    fn answer_updates(&mut self, enabled: bool) -> Effect {
        if self.screen != Screen::FirstLaunch && self.screen != Screen::Settings {
            return Effect::None;
        }
        self.config.updates_enabled = Some(enabled);
        if self.screen == Screen::FirstLaunch {
            self.screen = Screen::Home;
        }
        if enabled {
            self.set_status("Updates on. Checks run on launch.");
        } else {
            self.set_status("Updates off.");
        }
        Effect::SaveConfig
    }

    fn cycle_screen(&mut self, step: i32) {
        let Some(index) = self.screen.nav_index() else {
            return;
        };
        let screens = Screen::navigable();
        let count = screens.len() as i32;
        let next = (index as i32 + step).rem_euclid(count) as usize;
        self.screen = screens[next];
        self.help_from = None;
        self.clear_status();
    }
}

#[cfg(test)]
mod tests {
    use super::{Action, App, Effect, Screen};
    use crate::config::Config;

    fn app_with_updates(value: Option<bool>) -> App {
        App::new(Config {
            updates_enabled: value,
            nation: None,
        })
    }

    #[test]
    fn first_launch_only_when_unanswered() {
        assert_eq!(app_with_updates(None).screen(), Screen::FirstLaunch);
        assert_eq!(app_with_updates(Some(false)).screen(), Screen::Home);
        assert_eq!(app_with_updates(Some(true)).screen(), Screen::Home);
    }

    #[test]
    fn answering_updates_saves_and_leaves_the_prompt() {
        let mut app = app_with_updates(None);
        assert_eq!(app.handle(Action::AnswerUpdates(true)), Effect::SaveConfig);
        assert_eq!(app.config().updates_enabled, Some(true));
        assert_eq!(app.screen(), Screen::Home);

        let mut app = app_with_updates(None);
        assert_eq!(app.handle(Action::AnswerUpdates(false)), Effect::SaveConfig);
        assert_eq!(app.config().updates_enabled, Some(false));
        assert_eq!(app.screen(), Screen::Home);

        // Ignored outside the prompt and Settings.
        let mut app = app_with_updates(Some(false));
        assert_eq!(app.handle(Action::AnswerUpdates(true)), Effect::None);
        assert_eq!(app.config().updates_enabled, Some(false));
    }

    #[test]
    fn deferring_the_prompt_saves_nothing() {
        let mut app = app_with_updates(None);
        assert_eq!(app.handle(Action::Back), Effect::None);
        assert_eq!(app.screen(), Screen::Home);
        assert_eq!(app.config().updates_enabled, None);
    }

    #[test]
    fn settings_can_change_the_preference_later() {
        let mut app = app_with_updates(Some(false));
        app.handle(Action::SelectScreen(Screen::Settings));
        assert_eq!(app.handle(Action::AnswerUpdates(true)), Effect::SaveConfig);
        assert_eq!(app.config().updates_enabled, Some(true));
        assert_eq!(app.screen(), Screen::Settings);
    }

    #[test]
    fn navigation_cycles_and_selects() {
        let mut app = app_with_updates(Some(false));
        app.handle(Action::NextScreen);
        assert_eq!(app.screen(), Screen::Nation);
        app.handle(Action::PrevScreen);
        assert_eq!(app.screen(), Screen::Home);
        app.handle(Action::PrevScreen);
        assert_eq!(app.screen(), Screen::Settings);

        app.handle(Action::SelectScreen(Screen::Wa));
        assert_eq!(app.screen(), Screen::Wa);
        // Direct selection of non-navigable screens is ignored.
        app.handle(Action::SelectScreen(Screen::Help));
        assert_eq!(app.screen(), Screen::Wa);
        app.handle(Action::SelectScreen(Screen::FirstLaunch));
        assert_eq!(app.screen(), Screen::Wa);
    }

    #[test]
    fn help_opens_and_back_returns() {
        let mut app = app_with_updates(Some(false));
        app.handle(Action::SelectScreen(Screen::Region));
        app.handle(Action::OpenHelp);
        assert_eq!(app.screen(), Screen::Help);
        // Navigation keys do nothing while Help is open.
        app.handle(Action::NextScreen);
        assert_eq!(app.screen(), Screen::Help);
        app.handle(Action::Back);
        assert_eq!(app.screen(), Screen::Region);
    }

    #[test]
    fn quit_sets_should_quit() {
        let mut app = app_with_updates(Some(false));
        assert!(!app.should_quit());
        assert_eq!(app.handle(Action::Quit), Effect::Quit);
        assert!(app.should_quit());
    }

    #[test]
    fn wait_lifecycle_and_cancellation() {
        let mut app = app_with_updates(Some(false));
        let flag = app.begin_wait("Loading nation");
        assert!(app.is_waiting());
        assert!(!flag.load(std::sync::atomic::Ordering::SeqCst));
        match app.wait() {
            Some(wait) => assert_eq!(wait.label(), "Loading nation"),
            None => panic!("wait must be recorded"),
        }

        // Back cancels the wait instead of leaving the screen.
        app.handle(Action::SelectScreen(Screen::Nation));
        app.handle(Action::Back);
        assert!(app.is_waiting());
        match app.wait() {
            Some(wait) => assert!(wait.cancel_requested() && wait.is_cancelled()),
            None => panic!("wait must stay until the worker reports"),
        }
        assert!(flag.load(std::sync::atomic::Ordering::SeqCst));

        // The worker reports completion, then Back is free again.
        app.finish_wait();
        assert!(!app.is_waiting());
        app.handle(Action::Back);
        assert_eq!(app.screen(), Screen::Nation);
    }
}

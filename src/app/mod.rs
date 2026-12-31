//! Application state and event handling. M3.
//!
//! This module owns no terminal code and does no I/O. The UI layer
//! translates terminal events into `Action` values, calls `App::handle`,
//! and carries out the returned `Effect` (for example saving the config).
//! That split keeps navigation, the first-launch update prompt, and wait
//! state testable without a terminal.
//!
//! Long work rule, decided in M3 for the M2 synchronous client and wired in
//! M4.2: `Client::execute` sleeps while it waits out rate limits and
//! backoff, so it never runs on the event loop thread. A request runs on a
//! worker thread (`src/worker`). `begin_wait` returns a `WaitHandle`, which
//! carries the `WaitId` and the `CancellationToken` the worker gets. The
//! loop keeps polling input with a short timeout, the footer shows the
//! wait, and Esc cancels the token. Cancellation is cooperative: the job
//! checks the token between attempts, and `Client::execute_cancellable`
//! checks it before each attempt and during each backoff sleep. When the
//! worker reports, the loop calls `finish_wait` with the same id. A
//! completion for an id that is no longer current is ignored. Until a
//! worker reports, the wait stays visible even after cancellation is
//! requested.

use crate::config::Config;
use crate::worker::{CancellationToken, WaitId};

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
    /// Ask for a public API version check. Ignored while a request runs and
    /// on the screens that are not navigable. This is the first real job on
    /// the worker thread (M4.2), not an endpoint screen.
    CheckVersion,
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
    /// Start the version check job. The runner calls `begin_wait`, spawns
    /// the job on a worker thread, and reports its completion.
    CheckVersion,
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
    id: WaitId,
    label: String,
    cancel: CancellationToken,
    cancel_requested: bool,
}

impl WaitState {
    /// The id a completion must carry to end this wait.
    pub fn id(&self) -> WaitId {
        self.id
    }

    /// The label shown in the footer, for example "Loading nation".
    pub fn label(&self) -> &str {
        &self.label
    }

    /// True after cancellation was requested but before the worker reports
    /// completion.
    pub fn cancel_requested(&self) -> bool {
        self.cancel_requested
    }

    /// True when the shared token is cancelled.
    pub fn is_cancelled(&self) -> bool {
        self.cancel.is_cancelled()
    }
}

/// A started wait: the id to match against the worker's completion, and the
/// cancellation token to hand to the worker.
#[derive(Debug, Clone)]
pub struct WaitHandle {
    id: WaitId,
    cancel: CancellationToken,
}

impl WaitHandle {
    /// The wait id, also recorded in `WaitState::id`.
    pub fn id(&self) -> WaitId {
        self.id
    }

    /// The token the worker checks. Set with `request_cancel_wait` or Esc.
    pub fn cancel(&self) -> &CancellationToken {
        &self.cancel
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

    /// Begin a wait. The returned handle carries the id the worker's
    /// completion must report and the token the worker checks. A new wait
    /// replaces any previous one; the caller holds at most one wait at a
    /// time and starts at most one job for it.
    pub fn begin_wait(&mut self, label: impl Into<String>) -> WaitHandle {
        let id = WaitId::next();
        let cancel = CancellationToken::new();
        self.wait = Some(WaitState {
            id,
            label: label.into(),
            cancel: cancel.clone(),
            cancel_requested: false,
        });
        WaitHandle { id, cancel }
    }

    /// Request cancellation of the current wait. Returns true when a wait
    /// was cancelled-by-request. The wait stays until `finish_wait`, so the
    /// footer can show that cancellation is pending.
    pub fn request_cancel_wait(&mut self) -> bool {
        match &mut self.wait {
            Some(wait) => {
                wait.cancel.cancel();
                wait.cancel_requested = true;
                true
            }
            None => false,
        }
    }

    /// End the current wait, when the worker reports completion, success or
    /// failure. Returns true when the id matched the current wait and the
    /// wait was cleared. False when no wait is recorded or the id belongs
    /// to a wait that was already replaced, in which case the completion is
    /// ignored: a stale worker cannot end a newer wait.
    pub fn finish_wait(&mut self, id: WaitId) -> bool {
        match &self.wait {
            Some(wait) if wait.id == id => {
                self.wait = None;
                true
            }
            _ => false,
        }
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
            Action::CheckVersion => self.start_version_check(),
        }
    }

    /// Allow a version check only from a navigable screen and only when no
    /// request is already running. One job at a time keeps the footer and
    /// the cancellation token unambiguous.
    fn start_version_check(&mut self) -> Effect {
        if self.screen.nav_index().is_none() {
            return Effect::None;
        }
        if self.wait.is_some() {
            self.set_status("A request is already running. Wait for it to finish.");
            return Effect::None;
        }
        Effect::CheckVersion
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
        let handle = app.begin_wait("Loading nation");
        assert!(app.is_waiting());
        assert!(!handle.cancel().is_cancelled());
        match app.wait() {
            Some(wait) => {
                assert_eq!(wait.label(), "Loading nation");
                assert_eq!(wait.id(), handle.id());
            }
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
        assert!(handle.cancel().is_cancelled());

        // The worker reports completion, then Back is free again.
        assert!(app.finish_wait(handle.id()));
        assert!(!app.is_waiting());
        app.handle(Action::Back);
        assert_eq!(app.screen(), Screen::Nation);
    }

    #[test]
    fn completion_for_a_replaced_wait_is_ignored() {
        let mut app = app_with_updates(Some(false));
        let first = app.begin_wait("Loading nation");
        let second = app.begin_wait("Loading region");
        assert_ne!(first.id(), second.id());
        // The first worker reports after its wait was replaced.
        assert!(!app.finish_wait(first.id()));
        assert!(app.is_waiting());
        match app.wait() {
            Some(wait) => assert_eq!(wait.id(), second.id()),
            None => panic!("the newer wait must still be recorded"),
        }
        // A completion with no wait recorded is ignored too.
        assert!(app.finish_wait(second.id()));
        assert!(!app.finish_wait(second.id()));
        assert!(!app.is_waiting());
    }

    #[test]
    fn version_check_is_requested_only_when_idle_on_a_navigable_screen() {
        let mut app = app_with_updates(Some(false));
        assert_eq!(app.handle(Action::CheckVersion), Effect::CheckVersion);

        // The prompt defers to Home; Help is not a place to start requests.
        app.handle(Action::OpenHelp);
        assert_eq!(app.handle(Action::CheckVersion), Effect::None);
        app.handle(Action::Back);

        // A running wait refuses a second request.
        let wait = app.begin_wait("Checking API version");
        assert_eq!(app.handle(Action::CheckVersion), Effect::None);
        match app.status() {
            Some(status) => {
                assert!(!status.is_error);
                assert!(status.text.contains("already running"), "{}", status.text);
            }
            None => panic!("a refusing request must explain itself"),
        }
        assert!(app.finish_wait(wait.id()));
    }

    #[test]
    fn first_launch_prompt_does_not_start_requests() {
        let mut app = app_with_updates(None);
        assert_eq!(app.screen(), Screen::FirstLaunch);
        assert_eq!(app.handle(Action::CheckVersion), Effect::None);
    }
}

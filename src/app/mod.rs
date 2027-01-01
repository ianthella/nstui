//! Application state and event handling. M3.
//!
//! This module owns no terminal code and does no I/O. The UI layer
//! translates terminal events into `Action` values, calls `App::handle`,
//! and carries out the returned `Effect` (for example saving the config).
//! That split keeps navigation, the first-launch update prompt, and wait
//! state testable without a terminal. From M4.3a this module also holds
//! the summaries worker jobs have delivered and the Region screen's name
//! input state; it still does no I/O, and the runner stores a job payload
//! here when its completion arrives.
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

use crate::api::official::query::RegionName;
use crate::api::official::region::RegionSummary;
use crate::api::official::world::WorldSummary;
use crate::config::Config;
use crate::worker::{CancellationToken, WaitId};

/// Longest region name buffer accepted while typing, in bytes. Matches the
/// `RegionName` limit; submission still validates through `RegionName`.
const MAX_REGION_INPUT_BYTES: usize = 100;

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
    /// A region summary, loaded by a worker job (M4.3a).
    Region,
    /// World summary, loaded by a worker job (M4.3a).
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
    /// Load or reload the current screen's data: the region named by
    /// `region_target` on the Region screen, the world summary on the World
    /// screen. Ignored on other screens and while a request runs (M4.3a).
    Reload,
    /// Open the region name input on the Region screen. Typing then goes to
    /// the input, not to the global keys, until Enter submits or Esc cancels
    /// the entry. Ignored on other screens and while a request runs.
    EditRegionName,
    /// Append one character to the region name input. Only acts while the
    /// input is open.
    RegionNameChar(char),
    /// Remove the last character of the region name input. Only acts while
    /// the input is open.
    RegionNameBackspace,
    /// Clear the whole region name input (Ctrl+U while typing), so a name
    /// typed over the previous target starts fresh. Only acts while the
    /// input is open.
    ClearRegionName,
    /// Validate the region name input and load it. An invalid name stays in
    /// the input with an error status; a valid name becomes `region_target`
    /// and closes the input.
    SubmitRegionName,
    /// Open the featured region from the loaded world summary on the World
    /// screen: it becomes `region_target` and loads on the Region screen.
    /// Ignored without a loaded featured region.
    OpenFeaturedRegion,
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
    /// Start loading `region_target` on a worker thread (M4.3a). The runner
    /// reads the target from the app when it handles this effect.
    LoadRegion,
    /// Start loading the world summary on a worker thread (M4.3a).
    LoadWorld,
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
    /// Last region summary a worker job delivered, when one has loaded.
    loaded_region: Option<RegionSummary>,
    /// Last world summary a worker job delivered, when one has loaded.
    loaded_world: Option<WorldSummary>,
    /// Region the Region screen loads next. Set by submitting a typed name,
    /// by opening the featured region, or by a loaded summary. None until
    /// the user picks a region one of those ways (M4.3a decision).
    region_target: Option<RegionName>,
    /// Region name being typed in the Region screen input. Kept between
    /// editing sessions in one run, so cancelling entry does not lose it.
    region_input: String,
    /// True while the Region screen input is open. While true, printable
    /// keys type into `region_input` instead of running global actions, and
    /// no wait is running.
    region_editing: bool,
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
            loaded_region: None,
            loaded_world: None,
            region_target: None,
            region_input: String::new(),
            region_editing: false,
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

    /// The loaded region summary, when a region job has delivered one.
    pub fn loaded_region(&self) -> Option<&RegionSummary> {
        self.loaded_region.as_ref()
    }

    /// Record a region summary delivered by a worker job. The summary id
    /// becomes the current region target and fills the name input, so a
    /// reload loads the same region again.
    pub fn set_region(&mut self, summary: RegionSummary) {
        self.region_target = Some(summary.id.clone());
        self.region_input = summary.id.as_str().to_string();
        self.loaded_region = Some(summary);
    }

    /// The loaded world summary, when a world job has delivered one.
    pub fn loaded_world(&self) -> Option<&WorldSummary> {
        self.loaded_world.as_ref()
    }

    /// Record a world summary delivered by a worker job.
    pub fn set_world(&mut self, summary: WorldSummary) {
        self.loaded_world = Some(summary);
    }

    /// The region the Region screen will load, when one is selected.
    pub fn region_target(&self) -> Option<&RegionName> {
        self.region_target.as_ref()
    }

    /// The region name currently in the Region screen input.
    pub fn region_input(&self) -> &str {
        &self.region_input
    }

    /// True while the Region screen input is open.
    pub fn is_editing_region(&self) -> bool {
        self.region_editing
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
                    self.region_editing = false;
                    self.clear_status();
                }
                Effect::None
            }
            Action::OpenHelp => {
                if self.region_editing {
                    return Effect::None;
                }
                if self.screen != Screen::Help && self.screen != Screen::FirstLaunch {
                    self.help_from = Some(self.screen);
                    self.screen = Screen::Help;
                }
                Effect::None
            }
            Action::AnswerUpdates(enabled) => self.answer_updates(enabled),
            Action::CheckVersion => self.start_version_check(),
            Action::Reload => self.reload_current_screen(),
            Action::EditRegionName => self.start_region_edit(),
            Action::RegionNameChar(ch) => self.region_edit_char(ch),
            Action::RegionNameBackspace => self.region_edit_backspace(),
            Action::ClearRegionName => self.clear_region_name(),
            Action::SubmitRegionName => self.submit_region_name(),
            Action::OpenFeaturedRegion => self.open_featured_region(),
        }
    }

    /// Refuse to start a second request while a wait is recorded. One job
    /// at a time keeps the footer and the cancellation token unambiguous.
    /// Returns true when a request was refused, with the reason in the
    /// footer.
    fn refused_while_waiting(&mut self) -> bool {
        if self.wait.is_some() {
            self.set_status("A request is already running. Wait for it to finish.");
            true
        } else {
            false
        }
    }

    /// Allow a version check only from a navigable screen and only when no
    /// request is already running.
    fn start_version_check(&mut self) -> Effect {
        if self.screen.nav_index().is_none() || self.region_editing {
            return Effect::None;
        }
        if self.refused_while_waiting() {
            return Effect::None;
        }
        Effect::CheckVersion
    }

    /// Load or reload the data the current screen shows (M4.3a): the target
    /// region on the Region screen, the world summary on the World screen.
    /// Other screens have nothing to load.
    fn reload_current_screen(&mut self) -> Effect {
        if self.region_editing {
            return Effect::None;
        }
        match self.screen {
            Screen::Region => self.start_region_load(),
            Screen::World => self.start_world_load(),
            _ => Effect::None,
        }
    }

    fn start_region_load(&mut self) -> Effect {
        if self.screen != Screen::Region {
            return Effect::None;
        }
        if self.refused_while_waiting() {
            return Effect::None;
        }
        if self.region_target.is_none() {
            self.set_error(
                "No region selected. Press e, type a region name, then press Enter to load it.",
            );
            return Effect::None;
        }
        Effect::LoadRegion
    }

    fn start_world_load(&mut self) -> Effect {
        if self.screen != Screen::World {
            return Effect::None;
        }
        if self.refused_while_waiting() {
            return Effect::None;
        }
        Effect::LoadWorld
    }

    /// Open the region name input on the Region screen. Refused while a
    /// request runs, so editing and waiting never overlap.
    fn start_region_edit(&mut self) -> Effect {
        if self.screen != Screen::Region {
            return Effect::None;
        }
        if self.refused_while_waiting() {
            return Effect::None;
        }
        self.region_editing = true;
        self.clear_status();
        Effect::None
    }

    fn region_edit_char(&mut self, ch: char) -> Effect {
        if !self.region_editing || ch.is_control() {
            return Effect::None;
        }
        if self.region_input.len() < MAX_REGION_INPUT_BYTES {
            self.region_input.push(ch);
        }
        self.clear_status();
        Effect::None
    }

    fn region_edit_backspace(&mut self) -> Effect {
        if !self.region_editing {
            return Effect::None;
        }
        self.region_input.pop();
        self.clear_status();
        Effect::None
    }

    fn clear_region_name(&mut self) -> Effect {
        if !self.region_editing {
            return Effect::None;
        }
        self.region_input.clear();
        self.clear_status();
        Effect::None
    }

    /// Validate the typed name through `RegionName`. Valid: the name becomes
    /// the target (normalized) and loading starts. Invalid: stay in the
    /// input with an error that names the next step.
    fn submit_region_name(&mut self) -> Effect {
        if !self.region_editing {
            return Effect::None;
        }
        match RegionName::new(&self.region_input) {
            Ok(name) => {
                self.region_input = name.as_str().to_string();
                self.region_target = Some(name);
                self.region_editing = false;
                self.start_region_load()
            }
            Err(err) => {
                self.set_error(format!(
                    "Region name {:?} cannot be used: {err}. Fix the name and press Enter again.",
                    self.region_input
                ));
                Effect::None
            }
        }
    }

    /// Open the featured region of the loaded world summary: it becomes the
    /// region target, the screen switches to Region, and loading starts.
    fn open_featured_region(&mut self) -> Effect {
        if self.screen != Screen::World || self.region_editing {
            return Effect::None;
        }
        if self.refused_while_waiting() {
            return Effect::None;
        }
        let featured = self
            .loaded_world
            .as_ref()
            .and_then(|world| world.featured_region.clone());
        match featured {
            Some(region) => {
                self.region_input = region.as_str().to_string();
                self.region_target = Some(region);
                self.screen = Screen::Region;
                self.help_from = None;
                Effect::LoadRegion
            }
            None => {
                self.set_error("No featured region to open. Press r to load the world first.");
                Effect::None
            }
        }
    }

    fn handle_back(&mut self) -> Effect {
        if self.region_editing {
            // Esc inside the region input cancels entry only. The typed
            // text stays in the buffer for the next editing session, no
            // request starts, and no wait is cancelled because none runs
            // while editing.
            self.region_editing = false;
            self.set_status("Region name entry cancelled.");
            return Effect::None;
        }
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
        self.region_editing = false;
        self.clear_status();
    }
}

#[cfg(test)]
mod tests {
    use super::{Action, App, Effect, Screen};
    use crate::api::official::query::RegionName;
    use crate::api::official::world::WorldSummary;
    use crate::config::Config;

    fn test_world(featured: Option<&str>) -> WorldSummary {
        let featured_region = match featured {
            Some(name) => match RegionName::new(name) {
                Ok(region) => Some(region),
                Err(err) => panic!("test region rejected: {err}"),
            },
            None => None,
        };
        WorldSummary {
            num_nations: 10,
            num_regions: 3,
            new_nations: Vec::new(),
            featured_region,
            last_event_id: None,
        }
    }

    fn type_region_name(app: &mut App, text: &str) {
        for ch in text.chars() {
            app.handle(Action::RegionNameChar(ch));
        }
    }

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

    #[test]
    fn typing_a_region_name_and_submitting_loads_it() {
        let mut app = app_with_updates(Some(false));
        app.handle(Action::SelectScreen(Screen::Region));

        // Typing actions do nothing until the input is open.
        assert_eq!(app.handle(Action::RegionNameChar('x')), Effect::None);
        assert_eq!(app.region_input(), "");

        assert_eq!(app.handle(Action::EditRegionName), Effect::None);
        assert!(app.is_editing_region());
        type_region_name(&mut app, "The North Pacific");
        assert_eq!(app.region_input(), "The North Pacific");
        app.handle(Action::RegionNameBackspace);
        assert_eq!(app.region_input(), "The North Pacifi");
        app.handle(Action::RegionNameChar('c'));

        assert_eq!(app.handle(Action::SubmitRegionName), Effect::LoadRegion);
        assert!(!app.is_editing_region());
        assert_eq!(
            app.region_target().map(|r| r.as_str()),
            Some("the_north_pacific")
        );
        assert_eq!(app.region_input(), "the_north_pacific");
    }

    #[test]
    fn clearing_the_input_starts_a_new_name_fresh() {
        // Edit-in-place keeps the previous name in the buffer; clearing it
        // (Ctrl+U, mapped by the UI layer) is how a different region is
        // typed without appending to the old one.
        let mut app = app_with_updates(Some(false));
        app.handle(Action::SelectScreen(Screen::Region));
        app.handle(Action::EditRegionName);
        type_region_name(&mut app, "effort");
        assert_eq!(app.handle(Action::ClearRegionName), Effect::None);
        assert!(app.is_editing_region());
        assert_eq!(app.region_input(), "");
        type_region_name(&mut app, "test region");
        assert_eq!(app.handle(Action::SubmitRegionName), Effect::LoadRegion);
        assert_eq!(app.region_target().map(|r| r.as_str()), Some("test_region"));
    }

    #[test]
    fn an_invalid_region_name_stays_in_the_input_with_an_error() {
        let mut app = app_with_updates(Some(false));
        app.handle(Action::SelectScreen(Screen::Region));
        app.handle(Action::EditRegionName);
        type_region_name(&mut app, "a&b");
        assert_eq!(app.handle(Action::SubmitRegionName), Effect::None);
        assert!(app.is_editing_region());
        assert_eq!(app.region_target(), None);
        match app.status() {
            Some(status) => {
                assert!(status.is_error);
                assert!(status.text.contains("Fix the name"), "{}", status.text);
            }
            None => panic!("an invalid name must explain itself"),
        }
        // Fixing the name clears the error as the user types.
        app.handle(Action::RegionNameBackspace);
        assert!(app.status().is_none());
    }

    #[test]
    fn esc_cancels_region_entry_and_keeps_the_text() {
        let mut app = app_with_updates(Some(false));
        app.handle(Action::SelectScreen(Screen::Region));
        app.handle(Action::EditRegionName);
        type_region_name(&mut app, "partial");
        assert_eq!(app.handle(Action::Back), Effect::None);
        assert!(!app.is_editing_region());
        assert_eq!(app.region_input(), "partial");
        assert_eq!(app.region_target(), None);
    }

    #[test]
    fn reload_loads_the_current_screen_only() {
        let mut app = app_with_updates(Some(false));
        // Home has nothing to load.
        assert_eq!(app.handle(Action::Reload), Effect::None);

        // Region with no target selected explains the next step.
        app.handle(Action::SelectScreen(Screen::Region));
        assert_eq!(app.handle(Action::Reload), Effect::None);
        match app.status() {
            Some(status) => {
                assert!(status.is_error);
                assert!(
                    status.text.contains("No region selected"),
                    "{}",
                    status.text
                );
            }
            None => panic!("a reload with no target must explain itself"),
        }

        // World loads its summary.
        app.handle(Action::SelectScreen(Screen::World));
        assert_eq!(app.handle(Action::Reload), Effect::LoadWorld);
    }

    #[test]
    fn a_running_wait_refuses_region_entry_and_loads() {
        let mut app = app_with_updates(Some(false));
        app.handle(Action::SelectScreen(Screen::Region));
        app.handle(Action::EditRegionName);
        type_region_name(&mut app, "test region");
        assert_eq!(app.handle(Action::SubmitRegionName), Effect::LoadRegion);
        let wait = app.begin_wait("Loading region test_region");

        assert_eq!(app.handle(Action::Reload), Effect::None);
        assert_eq!(app.handle(Action::EditRegionName), Effect::None);
        assert!(!app.is_editing_region());
        match app.status() {
            Some(status) => assert!(status.text.contains("already running"), "{}", status.text),
            None => panic!("a refused load must explain itself"),
        }
        assert!(app.finish_wait(wait.id()));
    }

    #[test]
    fn featured_region_opens_on_the_region_screen_and_loads() {
        let mut app = app_with_updates(Some(false));
        // No world loaded yet: the jump explains the next step.
        app.handle(Action::SelectScreen(Screen::World));
        assert_eq!(app.handle(Action::OpenFeaturedRegion), Effect::None);
        assert_eq!(app.screen(), Screen::World);

        app.set_world(test_world(Some("effort")));
        assert_eq!(app.handle(Action::OpenFeaturedRegion), Effect::LoadRegion);
        assert_eq!(app.screen(), Screen::Region);
        assert_eq!(app.region_target().map(|r| r.as_str()), Some("effort"));

        // A world without a featured region cannot jump.
        let mut app = app_with_updates(Some(false));
        app.handle(Action::SelectScreen(Screen::World));
        app.set_world(test_world(None));
        assert_eq!(app.handle(Action::OpenFeaturedRegion), Effect::None);
        assert_eq!(app.screen(), Screen::World);
    }

    #[test]
    fn leaving_the_region_screen_closes_the_input() {
        let mut app = app_with_updates(Some(false));
        app.handle(Action::SelectScreen(Screen::Region));
        app.handle(Action::EditRegionName);
        assert!(app.is_editing_region());
        app.handle(Action::SelectScreen(Screen::Home));
        assert!(!app.is_editing_region());
        app.handle(Action::SelectScreen(Screen::Region));
        app.handle(Action::EditRegionName);
        app.handle(Action::NextScreen);
        assert!(!app.is_editing_region());
    }
}

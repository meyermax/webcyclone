//! What `webcyclone --benchmark` does: it types in a file of the project or opens one the way the user
//! does and prints how long that took, also once the language server answers for the file, and wakes and reloads
//! third-party plugins. What the numbers mean and why: `docs/decisions/0023`, with the language server:
//! `docs/decisions/0034`, with third-party plugins: `docs/decisions/0083`.

use std::{
    cell::{Cell, RefCell},
    fmt,
    io::{self, Write as _},
    path::PathBuf,
    rc::Rc,
    str::FromStr,
    sync::Arc,
    time::{Duration, Instant},
};

use async_channel::{Receiver, Sender};
use gpui_kit::{
    AnyWindowHandle, App, AppContext as _, AsyncApp, Entity, Keystroke, Modifiers, Window,
    component::{
        Theme,
        highlighter::read_syntax_highlighter,
        input::{EditorState, Position, RopeExt as _},
    },
};
use webcyclone_core::{
    ContextKeys, NotificationStore, ProjectTrust, SearchResults, StatusItems,
    api::{
        commands::{Argument, Command, Commands as _},
        errors::ApiError,
        processes::ProcessCommand,
        terminals::Terminals,
    },
};
use webcyclone_editor::{Assist, EditorTabs, OPEN_FILE};
use webcyclone_plugin_host::lifecycle::{PluginState, PluginStatus, ProjectPlugins};
use webcyclone_ui::{MainWindow, commands::CommandRunner};

use crate::{
    application::Application,
    startup_report::{Milestone, report_startup},
};

mod search;
mod server;

/// What the application does once the project is shown. The path of the file is relative to the project.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Scenario {
    /// `typing:KEYSTROKES:PATH`
    Typing { keystrokes: usize, path: String },
    /// `open:PATH`
    Open { path: String },
    /// `search:QUERY`: Search Everywhere by the names of files.
    Search { query: String },
    /// `server:` before `typing:…` or `open:PATH`: the same once the language server of the file answered
    /// with a list of completions, as it does for the user who works in the project.
    WithServer(Box<Scenario>),
    /// `git:` before another scenario: first the repository of the project is read — its branch is in the
    /// status bar — and the window Git shows its log (stage 3, docs/decisions/0061).
    WithGit(Box<Scenario>),
    /// `terminal:` before another scenario: first the window Terminal shows a tab with the shell of the user.
    WithTerminal(Box<Scenario>),
    /// `stream:yes:` or `stream:cat:PATH:` before another scenario: the same with a program in a tab of the
    /// terminal that writes without end — `yes`, or `cat` of PATH (relative to the project) again and again —
    /// while the scenario runs. Only in a trusted project, as any run of a plugin in the terminal (SEC-2).
    WithStream {
        stream: Stream,
        inner: Box<Scenario>,
    },
    /// `operations:` before another scenario: the same while two operations are shown in the status bar (UI-10,
    /// docs/decisions/0115) — one without a known fraction, whose segment moves, and one whose fraction changes ten
    /// times a second.
    WithOperations(Box<Scenario>),
    /// `plugins:COUNT:` before another scenario: first at least COUNT third-party plugins are registered — their
    /// contributions are known, none of their code ran (PL-3); after the scenario, what each one cost
    /// ([`Measurement::Plugin`]). Stage 4, docs/decisions/0083.
    WithPlugins { count: usize, inner: Box<Scenario> },
    /// `wake:COMMAND,COMMAND…`: runs commands of third-party plugins that are not woken, one after another, each to
    /// the end of its call: the call takes the activation of its plugin ([`Measurement::Activation`]).
    Wake { commands: Vec<String> },
    /// `reload:EDITS:COMMAND`: the command wakes its plugin, a draft; then [`VERSION_FILE`] of the folder of the
    /// plugin is written EDITS times, each time with another `VERSION`, and after each write the command runs again
    /// and again until a notification says that version ([`Measurement::Reload`]). The plugins that the benchmark
    /// writes keep their version there and show it (`crates/app/benchmark`).
    Reload { edits: usize, command: String },
}

/// The module of a plugin that [`Scenario::Reload`] writes: `export const VERSION = "…";`.
pub const VERSION_FILE: &str = "src/version.ts";

/// What writes into the terminal while a scenario runs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Stream {
    Yes,
    Cat(String),
}

impl FromStr for Scenario {
    type Err = ();

    fn from_str(text: &str) -> Result<Self, ()> {
        if let Some(rest) = text.strip_prefix("plugins:") {
            let (count, inner) = rest.split_once(':').ok_or(())?;
            return match count.parse() {
                Ok(count @ 1..) => Ok(Self::WithPlugins {
                    count,
                    inner: Box::new(inner.parse()?),
                }),
                _ => Err(()),
            };
        }
        if let Some(commands) = text.strip_prefix("wake:") {
            let commands: Vec<String> = commands.split(',').map(str::to_owned).collect();
            return match commands.iter().any(String::is_empty) {
                true => Err(()),
                false => Ok(Self::Wake { commands }),
            };
        }
        if let Some(rest) = text.strip_prefix("reload:") {
            let (edits, command) = rest.split_once(':').ok_or(())?;
            return match edits.parse() {
                Ok(edits @ 1..) if !command.is_empty() => Ok(Self::Reload {
                    edits,
                    command: command.to_owned(),
                }),
                _ => Err(()),
            };
        }
        if let Some(rest) = text.strip_prefix("operations:") {
            return Ok(Self::WithOperations(Box::new(rest.parse()?)));
        }
        if let Some(rest) = text.strip_prefix("git:") {
            return Ok(Self::WithGit(Box::new(rest.parse()?)));
        }
        if let Some(rest) = text.strip_prefix("terminal:") {
            return Ok(Self::WithTerminal(Box::new(rest.parse()?)));
        }
        if let Some(rest) = text.strip_prefix("stream:") {
            let (stream, inner) = match rest.strip_prefix("yes:") {
                Some(inner) => (Stream::Yes, inner),
                None => {
                    let rest = rest.strip_prefix("cat:").ok_or(())?;
                    let (path, inner) = rest.split_once(':').ok_or(())?;
                    if path.is_empty() {
                        return Err(());
                    }
                    (Stream::Cat(path.to_owned()), inner)
                }
            };
            let inner = Box::new(inner.parse()?);
            return Ok(Self::WithStream { stream, inner });
        }
        if let Some(rest) = text.strip_prefix("server:") {
            return match rest.parse()? {
                inner @ (Self::Typing { .. } | Self::Open { .. }) => {
                    Ok(Self::WithServer(Box::new(inner)))
                }
                _ => Err(()),
            };
        }
        if let Some(query) = text.strip_prefix("search:") {
            return match query.is_empty() {
                true => Err(()),
                false => Ok(Self::Search {
                    query: query.to_owned(),
                }),
            };
        }
        if let Some(path) = text.strip_prefix("open:") {
            let path = path.to_owned();
            return if path.is_empty() {
                Err(())
            } else {
                Ok(Self::Open { path })
            };
        }
        let (keystrokes, path) = text
            .strip_prefix("typing:")
            .and_then(|rest| rest.split_once(':'))
            .ok_or(())?;
        match keystrokes.parse() {
            Ok(keystrokes @ 1..) if !path.is_empty() => Ok(Self::Typing {
                keystrokes,
                path: path.to_owned(),
            }),
            _ => Err(()),
        }
    }
}

/// A line of the report.
#[derive(Clone, Debug, PartialEq)]
pub enum Measurement {
    Keystroke(KeystrokeTimes),
    /// From the command that opens the file to the first frame with its text.
    Text(Duration),
    /// The same to the first frame with the colours of its syntax.
    Highlighting(Duration),
    /// From the frame with the project to the moment the list of files of the search is complete.
    List(Duration),
    /// From the last key of the query to the first frame with files found for it.
    Search(Duration),
    /// From the frame with the text of the file to the first list of completions of its language server.
    /// It comes before the keystrokes are typed.
    Server(Duration),
    /// How many keystrokes had their frame with the list of completions in it.
    CompletionList(usize),
    /// From the command of a third-party plugin that was not woken to the end of its call.
    Activation(Duration),
    /// From the write of the source of a draft to the first call of its command that behaves the new way.
    Reload(Duration),
    /// What a third-party plugin cost while the scenario ran (PL-18).
    Plugin(PluginCost),
    /// Nothing comes after that.
    Done,
    /// The window is out of sight or not active: frames come less often or not at all. Nothing comes
    /// after that.
    Disturbed,
    /// Nothing comes after that.
    Failed(String),
}

/// What a third-party plugin cost: its state at the end and the calls the core counted, with the ones that ended
/// with an error or a timeout.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PluginCost {
    pub id: String,
    /// `registered`, `running`, `failed` and so on: [`state_name`].
    pub state: &'static str,
    pub calls: u64,
    pub errors: u64,
}

/// One word for the state of a plugin.
pub fn state_name(state: &PluginState) -> &'static str {
    match state {
        PluginState::Found => "found",
        PluginState::WaitsForPermissions => "waits-for-permissions",
        PluginState::Registered => "registered",
        PluginState::Running => "running",
        PluginState::Failed(_) => "failed",
        PluginState::SafeMode => "safe-mode",
        PluginState::UntrustedProject => "untrusted-project",
        PluginState::Disabled => "disabled",
    }
}

/// Where the time of one keystroke went.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct KeystrokeTimes {
    /// The main thread was busy with something else.
    pub queued: Duration,
    /// The main thread worked on the keystroke.
    pub handled: Duration,
    /// The main thread worked on the first frame after that. The time between the two is not here: the
    /// display was waited for.
    pub drawn: Duration,
    /// From the keystroke to the end of showing that frame.
    pub shown: Duration,
}

impl fmt::Display for Measurement {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Keystroke(times) => {
                let [queued, handled, drawn, shown] =
                    [times.queued, times.handled, times.drawn, times.shown]
                        .map(|time| time.as_micros());
                write!(f, "benchmark keystroke {queued} {handled} {drawn} {shown}")
            }
            Self::Text(time) => write!(f, "benchmark text {}", time.as_micros()),
            Self::Highlighting(time) => write!(f, "benchmark highlighting {}", time.as_micros()),
            Self::List(time) => write!(f, "benchmark list {}", time.as_micros()),
            Self::Search(time) => write!(f, "benchmark search {}", time.as_micros()),
            Self::Server(time) => write!(f, "benchmark server {}", time.as_micros()),
            Self::CompletionList(keystrokes) => write!(f, "benchmark completion-list {keystrokes}"),
            Self::Activation(time) => write!(f, "benchmark activation {}", time.as_micros()),
            Self::Reload(time) => write!(f, "benchmark reload {}", time.as_micros()),
            // An id of a plugin has no spaces.
            Self::Plugin(PluginCost {
                id,
                state,
                calls,
                errors,
            }) => write!(f, "benchmark plugin {id} {state} {calls} {errors}"),
            Self::Done => f.write_str("benchmark done"),
            Self::Disturbed => f.write_str("benchmark disturbed"),
            Self::Failed(reason) => write!(f, "benchmark failed {}", reason.escape_debug()),
        }
    }
}

impl Measurement {
    pub fn print(self) {
        // Nobody may be reading.
        let _ = writeln!(io::stdout(), "{self}");
    }
}

/// Between two keystrokes: slower than frames come, with a jitter so that the keystrokes do not fall into
/// step with the display.
const PAUSE: Duration = Duration::from_millis(30);
const JITTER: Duration = Duration::from_millis(20);

/// What is typed, over and over: whole lines, so the file stays the TypeScript it was. Brackets and quotes
/// that the editor closes by itself are typed too.
const LINES: [&str; 3] = [
    "const total = prices.reduce((sum, price) => sum + price, 0);\n",
    "// the sum of all the prices, сумма всех цен\n",
    "log(\"total\", total > limit ? `over ${limit}` : total);\n",
];

/// After the file is shown and highlighted: whatever goes on around it is over.
const QUIET: Duration = Duration::from_secs(1);

/// How long the repository may take to be read before a scenario with `git:`.
const REPOSITORY_LIMIT: Duration = Duration::from_secs(30);

/// The status item of the branch of the plugin git: the repository is read when it is there.
const BRANCH_ITEM: &str = "git.branch";

/// How long the third-party plugins may take to be registered before a scenario with `plugins:`.
const PLUGINS_LIMIT: Duration = Duration::from_secs(30);

/// How long a new version of a plugin may take to be seen after its source is written.
const RELOAD_LIMIT: Duration = Duration::from_secs(30);

/// Between two edits of the source of a plugin: more than the pause of the watcher of the folders of plugins, so
/// each edit is a version of its own (`webcyclone_plugin_host::lifecycle::PAUSE`).
const BETWEEN_EDITS: Duration = Duration::from_millis(200);

/// The locale whose texts of notifications [`Scenario::Reload`] reads.
const LOCALE: &str = "en";

/// How the frames of the measured window come.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Frames {
    /// The display draws them; a window out of sight or not active stops the measurement.
    Screen,
    /// Nobody draws them: the window of a process that does not take the focus ([`benchmark_without_focus`]). The
    /// measurement draws each frame itself right after what it waits for and never looks whether the window is
    /// seen.
    OnPurpose,
}

/// Runs the scenario when the project is shown. `milestone` and `measurement` are told what
/// `--report-startup` and what this module say.
pub fn benchmark(
    app: &Application,
    scenario: Scenario,
    milestone: impl Fn(Milestone) + 'static,
    measurement: impl Fn(Measurement) + 'static,
    cx: &mut App,
) {
    let (content, shown) = async_channel::bounded(1);
    let report = move |reached: Milestone| {
        let is_content = matches!(reached, Milestone::Content(_));
        milestone(reached);
        if is_content {
            let _ = content.try_send(());
        }
    };
    report_startup(app, report, cx);
    let measurement: Rc<dyn Fn(Measurement)> = Rc::new(measurement);
    let run = Run::of(app, measurement.clone(), Frames::Screen);
    cx.spawn(async move |cx| {
        if shown.recv().await.is_err() {
            return; // there is no project, the milestones say so
        }
        run.to_the_end(scenario, &*measurement, cx).await;
    })
    .detach();
}

/// Runs the scenario in the window of a process that does not take the focus of the screen, at once: for the examples
/// that measure while a person works at the machine (docs/decisions/0083). Such a window may get no frame from the
/// system, so each frame is drawn on purpose right after what is measured — `drawn` is the work of that frame, and
/// `shown` ends with it, without a display to wait for — and nothing checks that the window is seen. The code of the
/// third-party plugins may run from now on, as after a first frame. The search is not measured this way.
pub fn benchmark_without_focus(
    app: &Application,
    scenario: Scenario,
    measurement: impl Fn(Measurement) + 'static,
    cx: &mut App,
) {
    app.plugins.first_frame();
    let measurement: Rc<dyn Fn(Measurement)> = Rc::new(measurement);
    let run = Run::of(app, measurement.clone(), Frames::OnPurpose);
    cx.spawn(async move |cx| run.to_the_end(scenario, &*measurement, cx).await)
        .detach();
}

struct Run {
    window: AnyWindowHandle,
    tabs: Entity<EditorTabs>,
    runner: CommandRunner,
    search: SearchResults,
    main_window: Entity<MainWindow>,
    trust: ProjectTrust,
    status_items: StatusItems,
    terminals: Arc<dyn Terminals>,
    plugins: ProjectPlugins,
    notifications: NotificationStore,
    /// The operations of the project (UI-10).
    operations: Option<webcyclone_core::Operations>,
    frames: Frames,
    /// What must be said right away, before the measurement goes on.
    say: Rc<dyn Fn(Measurement)>,
}

/// The measurement says why.
type Stopped = Measurement;

fn failed(reason: &str) -> Stopped {
    Measurement::Failed(reason.to_owned())
}

impl Run {
    fn of(app: &Application, say: Rc<dyn Fn(Measurement)>, frames: Frames) -> Self {
        Self {
            window: app.window,
            tabs: app.tabs.clone(),
            runner: app.runner.clone(),
            search: app.services.search.clone(),
            main_window: app.main_window.clone(),
            trust: app.trust.clone(),
            status_items: app.services.status_items.clone(),
            terminals: app.terminals.clone(),
            plugins: app.plugins.clone(),
            notifications: app.services.notifications.clone(),
            operations: app.registry.operations(),
            frames,
            say,
        }
    }

    /// Runs the scenario and says what it found, then that it is done; or why it stopped.
    async fn to_the_end(
        &self,
        scenario: Scenario,
        measurement: &dyn Fn(Measurement),
        cx: &mut AsyncApp,
    ) {
        match self.scenario(scenario, cx).await {
            Ok(measurements) => {
                measurements.into_iter().for_each(measurement);
                measurement(Measurement::Done);
            }
            Err(stopped) => measurement(stopped),
        }
    }

    async fn scenario(
        &self,
        scenario: Scenario,
        cx: &mut AsyncApp,
    ) -> Result<Vec<Measurement>, Stopped> {
        match scenario {
            Scenario::WithPlugins { count, inner } => {
                self.wait_for_plugins(count, cx).await?;
                let mut measured = Box::pin(self.scenario(*inner, cx)).await?;
                let statuses = self.plugins.statuses().into_iter();
                measured.extend(statuses.map(|status| Measurement::Plugin(cost_of(&status))));
                Ok(measured)
            }
            Scenario::Wake { commands } => self.wake(&commands, cx).await,
            Scenario::Reload { edits, command } => self.reload(edits, &command, cx).await,
            Scenario::Search { .. } if self.frames == Frames::OnPurpose => {
                Err(failed("the search is measured with the display only"))
            }
            Scenario::Open { path } => {
                let times = self.open(path, cx).await?;
                Ok(vec![
                    Measurement::Text(times.text),
                    Measurement::Highlighting(times.highlighting),
                ])
            }
            Scenario::Typing { keystrokes, path } => {
                self.open(path.clone(), cx).await?;
                let editor = self
                    .editor(&path, cx)
                    .ok_or_else(|| failed("the tab is gone"))?;
                self.go_to_middle(&editor, cx)?;
                cx.background_executor().timer(QUIET).await;
                let (keystrokes, _) = self.type_in(&editor, keystrokes, None, cx).await?;
                Ok(keystrokes)
            }
            Scenario::Search { query } => self.search(&query, cx).await,
            Scenario::WithGit(inner) => {
                self.show_the_log(cx).await?;
                Box::pin(self.scenario(*inner, cx)).await
            }
            Scenario::WithTerminal(inner) => {
                self.show_the_terminal(cx).await?;
                Box::pin(self.scenario(*inner, cx)).await
            }
            Scenario::WithOperations(inner) => {
                let operations = self
                    .operations
                    .clone()
                    .ok_or_else(|| failed("the project has no store of operations"))?;
                let data = |text: &str| {
                    webcyclone_core::OperationText::Core(webcyclone_core::CoreText::Data(
                        text.into(),
                    ))
                };
                let _going_on = operations.begin(data("Indexing"));
                let measured = operations.begin(data("Fetching origin"));
                // Ten reports a second, as a plugin that reports more is held to.
                let executor = cx.background_executor().clone();
                let reporting = cx.background_spawn(async move {
                    let mut tenth = 0u32;
                    loop {
                        executor.timer(Duration::from_millis(100)).await;
                        tenth = (tenth + 1) % 100;
                        measured.report(None, Some(tenth as f32 / 100.));
                    }
                });
                cx.background_executor()
                    .timer(webcyclone_core::SHOWN_AFTER * 2)
                    .await;
                let result = Box::pin(self.scenario(*inner, cx)).await;
                drop(reporting);
                result
            }
            Scenario::WithStream { stream, inner } => {
                self.show_the_terminal(cx).await?;
                let run = self.start_the_stream(stream, cx).await?;
                let measured = Box::pin(self.scenario(*inner, cx)).await;
                let _ = self.terminals.stop(run);
                measured
            }
            Scenario::WithServer(inner) => match *inner {
                Scenario::Open { path } => {
                    self.open(path.clone(), cx).await?;
                    let editor = self
                        .editor(&path, cx)
                        .ok_or_else(|| failed("the tab is gone"))?;
                    self.go_to_middle(&editor, cx)?;
                    let answered = self.wait_for_server(&path, cx).await?;
                    Ok(vec![Measurement::Server(answered)])
                }
                Scenario::Typing { keystrokes, path } => {
                    self.open(path.clone(), cx).await?;
                    let editor = self
                        .editor(&path, cx)
                        .ok_or_else(|| failed("the tab is gone"))?;
                    self.go_to_middle(&editor, cx)?;
                    let answered = self.wait_for_server(&path, cx).await?;
                    // Now: the benchmark looks at the server from here on.
                    (self.say)(Measurement::Server(answered));
                    cx.background_executor().timer(QUIET).await;
                    let assist = self.assist(&path, cx);
                    let (mut measured, with_list) =
                        self.type_in(&editor, keystrokes, assist, cx).await?;
                    measured.push(Measurement::CompletionList(with_list));
                    Ok(measured)
                }
                _ => Err(failed(
                    "only typing and opening wait for the language server",
                )),
            },
        }
    }

    fn execute(&self, command: &str) -> Result<(), Stopped> {
        let ran = self.runner.execute(command.into(), Vec::new());
        ran.map_err(|error| Measurement::Failed(error.message))
    }

    /// Waits for the repository of the project to be read — the branch is in the status bar — and shows the
    /// window Git: the plugin reads its log while the scenario runs.
    async fn show_the_log(&self, cx: &mut AsyncApp) -> Result<(), Stopped> {
        let began = Instant::now();
        let has_branch = || {
            let items = self.status_items.items("en");
            items.iter().any(|item| item.id == BRANCH_ITEM)
        };
        while !has_branch() {
            if began.elapsed() > REPOSITORY_LIMIT {
                return Err(failed(
                    "the repository was not read: no branch in the status bar",
                ));
            }
            cx.background_executor()
                .timer(Duration::from_millis(50))
                .await;
        }
        self.execute("git.toggle-log")?;
        cx.background_executor().timer(QUIET).await;
        Ok(())
    }

    /// Shows the window Terminal with the shell of the user in a tab.
    async fn show_the_terminal(&self, cx: &mut AsyncApp) -> Result<(), Stopped> {
        self.execute("terminal.toggle")?;
        cx.background_executor().timer(QUIET).await;
        Ok(())
    }

    /// Starts a program that writes into a tab of the terminal without end; the number of its run.
    async fn start_the_stream(&self, stream: Stream, cx: &mut AsyncApp) -> Result<u32, Stopped> {
        if !self.trust.is_trusted() {
            return Err(failed("a stream runs in a trusted project only"));
        }
        let command = match stream {
            Stream::Yes => ProcessCommand::new("/usr/bin/yes", Vec::<String>::new()),
            Stream::Cat(path) => ProcessCommand::new(
                "/bin/sh",
                ["-c", "while :; do cat \"$1\"; done", "sh", path.as_str()],
            ),
        };
        let terminals = self.terminals.clone();
        let started = cx
            .background_spawn(async move { terminals.run("benchmark".into(), command).await })
            .await;
        let run = started.map_err(|error| Measurement::Failed(error.message))?;
        cx.background_executor().timer(QUIET).await;
        Ok(run)
    }

    fn editor(&self, path: &str, cx: &AsyncApp) -> Option<Entity<EditorState>> {
        cx.read_entity(&self.tabs, |tabs, cx| {
            Some(tabs.tab(path)?.read(cx).editor().clone())
        })
    }

    fn update<R>(
        &self,
        cx: &mut AsyncApp,
        update: impl FnOnce(&mut Window, &mut App) -> R,
    ) -> Result<R, Stopped> {
        self.window
            .update(cx, |_, window, cx| update(window, cx))
            .map_err(|_| failed("the window is closed"))
    }

    fn check_in_sight(&self, cx: &mut AsyncApp) -> Result<(), Stopped> {
        if self.frames == Frames::OnPurpose {
            return Ok(());
        }
        let is_in_sight = self.update(cx, |window, _| {
            window.is_window_active() && window.is_visible()
        })?;
        if is_in_sight {
            Ok(())
        } else {
            Err(Measurement::Disturbed)
        }
    }

    /// Opens a file by the command a user runs and looks at the frames until it is highlighted.
    async fn open(&self, path: String, cx: &mut AsyncApp) -> Result<OpenTimes, Stopped> {
        self.check_in_sight(cx)?;
        let began = Instant::now();
        let argument = Argument::new("path", path.as_str());
        self.runner
            .execute(OPEN_FILE.into(), vec![argument])
            .map_err(|error| Measurement::Failed(error.message))?;
        let mut text = None;
        loop {
            let (tabs, path) = (self.tabs.clone(), path.clone());
            let look = move |cx: &App| {
                let tab = tabs.read(cx).tab(&path);
                let editor = tab.map(|tab| tab.read(cx).editor().clone());
                let is_highlighted = editor
                    .as_ref()
                    .is_some_and(|editor| is_highlighted(editor.read(cx), cx));
                (editor, is_highlighted)
            };
            let (editor, is_highlighted) = match self.frames {
                Frames::Screen => {
                    let (drawing, drawn) = async_channel::bounded(1);
                    self.update(cx, |window, _| {
                        // Runs right before the frame is drawn, so the frame has what is seen here.
                        window.on_next_frame(move |_, cx| {
                            let _ = drawing.try_send(look(cx));
                        });
                    })?;
                    // The main thread draws and presents the frame before it goes on with this task.
                    let Ok(looked) = drawn.recv().await else {
                        return Err(failed("the window is closed"));
                    };
                    looked
                }
                Frames::OnPurpose => {
                    // The tasks of the main thread run between two frames, as they would between two of the display.
                    cx.background_executor()
                        .timer(Duration::from_millis(1))
                        .await;
                    self.update(cx, |window, cx| {
                        let looked = look(cx);
                        window.refresh();
                        window.draw(cx).clear(cx);
                        looked
                    })?
                }
            };
            let shown = began.elapsed();
            self.check_in_sight(cx)?;
            let has_text = editor.is_some_and(|editor| {
                cx.read_entity(&editor, |editor, _| editor.visible_row_range().is_some())
            });
            if !has_text {
                continue;
            }
            let text = *text.get_or_insert(shown);
            if is_highlighted {
                return Ok(OpenTimes {
                    text,
                    highlighting: shown,
                });
            }
        }
    }

    /// To the first empty line of the second half of the file: it is between two declarations.
    fn go_to_middle(&self, editor: &Entity<EditorState>, cx: &mut AsyncApp) -> Result<(), Stopped> {
        self.update(cx, |window, cx| {
            editor.update(cx, |editor, cx| {
                let text = editor.text();
                let lines = text.lines_len();
                let is_empty = |line: &usize| text.slice_line(*line).len() == 0;
                let line = (lines / 2..lines).find(is_empty).unwrap_or(lines / 2);
                #[expect(clippy::cast_possible_truncation, reason = "a number of a line")]
                let position = Position::new(line as u32, 0);
                editor.set_cursor_position(position, window, cx);
            });
        })
    }

    /// The keystrokes and how many of them had the list of completions of `assist` in their frame.
    async fn type_in(
        &self,
        editor: &Entity<EditorState>,
        count: usize,
        assist: Option<Entity<Assist>>,
        cx: &mut AsyncApp,
    ) -> Result<(Vec<Measurement>, usize), Stopped> {
        let length = |cx: &AsyncApp| cx.read_entity(editor, |editor, _| editor.text().len());
        let before = length(cx);
        let characters: Vec<char> = LINES.concat().chars().cycle().take(count).collect();

        let presses = press_keys(count, cx);
        let (draw, frames) = async_channel::unbounded();
        let pressed = Rc::new(RefCell::new(Vec::new()));
        let shown = cx.spawn(async move |_| collect(count, frames).await);
        for &character in &characters {
            let Ok(sent) = presses.recv().await else {
                break;
            };
            self.check_in_sight(cx)?;
            let began = Instant::now();
            self.press(character, &pressed, &draw, assist.as_ref(), cx)?;
            // What the keystroke changed is told around before the update ends.
            let handled = began.elapsed();
            if let Some(last) = pressed.borrow_mut().last_mut() {
                let last: &mut Pressed = last;
                last.sent = sent;
                last.queued = began.duration_since(sent);
                last.handled = handled;
            }
            if self.frames == Frames::OnPurpose {
                // The frame that shows the keystroke, drawn now as the display would ask for it right after it.
                self.update(cx, |window, cx| {
                    draw_frame(window, cx, &pressed, &draw, assist.as_ref());
                })?;
            }
        }
        drop(draw);
        let (keystrokes, with_list) = shown.await;
        if keystrokes.len() < count {
            return Err(failed("a keystroke has no frame"));
        }
        // Less than the characters by the closing brackets and quotes that were there already.
        if length(cx) < before + count / 2 {
            return Err(failed("the keystrokes did not reach the editor"));
        }
        let keystrokes = keystrokes.into_iter().map(Measurement::Keystroke);
        Ok((keystrokes.collect(), with_list))
    }

    /// Dispatches a keystroke and asks for the next frame, which draws what it changed.
    fn press(
        &self,
        character: char,
        pressed: &Rc<RefCell<Vec<Pressed>>>,
        draw: &Sender<Frame>,
        assist: Option<&Entity<Assist>>,
        cx: &mut AsyncApp,
    ) -> Result<(), Stopped> {
        let (pending, draw, assist) = (pressed.clone(), draw.clone(), assist.cloned());
        let frames = self.frames;
        self.update(cx, |window, cx| {
            window.dispatch_keystroke(keystroke(character), cx);
            pressed.borrow_mut().push(Pressed::new());
            if frames == Frames::Screen {
                // GPUI would draw right after the callbacks, here the time is seen. It does not draw again, only
                // presents.
                window.on_next_frame(move |window, cx| {
                    draw_frame(window, cx, &pending, &draw, assist.as_ref());
                });
            }
        })
    }

    /// Waits until at least `count` third-party plugins are registered; a plugin that failed or waits for a person
    /// stops the measurement.
    async fn wait_for_plugins(&self, count: usize, cx: &mut AsyncApp) -> Result<(), Stopped> {
        let began = Instant::now();
        loop {
            let statuses = self.plugins.statuses();
            for status in &statuses {
                match &status.state {
                    PluginState::Failed(error) => {
                        let ApiError { code, message, .. } = error;
                        let id = &status.id;
                        return Err(failed(&format!(
                            "the plugin {id} failed: {code}: {message}"
                        )));
                    }
                    PluginState::WaitsForPermissions => {
                        let id = &status.id;
                        return Err(failed(&format!(
                            "the plugin {id} waits for a person to allow what it asks for"
                        )));
                    }
                    _ => {}
                }
            }
            let is_registered = |status: &&PluginStatus| {
                matches!(status.state, PluginState::Registered | PluginState::Running)
            };
            let registered = statuses.iter().filter(is_registered).count();
            if registered >= count {
                return Ok(());
            }
            if began.elapsed() > PLUGINS_LIMIT {
                return Err(failed(&format!(
                    "{registered} of {count} third-party plugins were registered"
                )));
            }
            cx.background_executor()
                .timer(Duration::from_millis(5))
                .await;
        }
    }

    /// The status of the third-party plugin that contributes the command.
    fn plugin_of(&self, command: &str) -> Result<PluginStatus, Stopped> {
        let registry = self.runner.catalog().registry();
        let owner = registry
            .find::<Command>(command)
            .map(|entry| entry.plugin.clone());
        let owner = owner.ok_or_else(|| failed(&format!("there is no command {command}")))?;
        let statuses = self.plugins.statuses().into_iter();
        let mut of_owner = statuses.filter(|status| status.id == owner.as_str());
        of_owner.next_back().ok_or_else(|| {
            failed(&format!(
                "the command {command} is not of a third-party plugin"
            ))
        })
    }

    /// Runs the command to the end of its call.
    async fn call(&self, command: &str) -> Result<(), Stopped> {
        let failed = |error: ApiError| Measurement::Failed(format!("{command}: {}", error.message));
        let call = self
            .runner
            .catalog()
            .run(command, Vec::new(), &ContextKeys::default());
        call.map_err(failed)?.await.map_err(failed)
    }

    /// Each command wakes its plugin: the time of its call.
    async fn wake(
        &self,
        commands: &[String],
        cx: &mut AsyncApp,
    ) -> Result<Vec<Measurement>, Stopped> {
        let mut measured = Vec::new();
        for command in commands {
            let plugin = self.plugin_of(command)?;
            if plugin.state != PluginState::Registered {
                let state = state_name(&plugin.state);
                let id = &plugin.id;
                return Err(failed(&format!(
                    "the plugin {id} is {state} before its command {command}: it would not be woken by it"
                )));
            }
            let began = Instant::now();
            self.call(command).await?;
            measured.push(Measurement::Activation(began.elapsed()));
            // The next one does not start in the middle of what this one left to the main thread.
            cx.background_executor()
                .timer(Duration::from_millis(1))
                .await;
        }
        Ok(measured)
    }

    /// The command wakes its plugin, then each edit of its version is timed to the call that says it. The file is
    /// put back as it was at the end.
    async fn reload(
        &self,
        edits: usize,
        command: &str,
        cx: &mut AsyncApp,
    ) -> Result<Vec<Measurement>, Stopped> {
        let file = self.plugin_of(command)?.folder.join(VERSION_FILE);
        let read = file.clone();
        let original = cx
            .background_spawn(async move { std::fs::read(read) })
            .await;
        let original = original
            .map_err(|error| failed(&format!("cannot read {}: {error}", file.display())))?;
        self.call(command).await?;
        let mut measured = Vec::new();
        let mut edited = Ok(());
        for edit in 1..=edits {
            cx.background_executor().timer(BETWEEN_EDITS).await;
            // Not a part of another one: `version 1 of 20` is not in `version 11 of 20`.
            let version = format!("version {edit} of {edits}");
            let source = format!("export const VERSION = \"{version}\";\n");
            let written = Instant::now();
            edited = write(cx, file.clone(), source.into_bytes()).await;
            if edited.is_err() {
                break;
            }
            edited = self.until_said(command, &version, cx).await;
            if edited.is_err() {
                break;
            }
            measured.push(Measurement::Reload(written.elapsed()));
        }
        let restored = write(cx, file, original).await;
        edited?;
        restored?;
        Ok(measured)
    }

    /// Runs the command again and again until a notification has `text`.
    async fn until_said(
        &self,
        command: &str,
        text: &str,
        cx: &mut AsyncApp,
    ) -> Result<(), Stopped> {
        let began = Instant::now();
        loop {
            // While the plugin is reloaded a call may end with an error or say the version before.
            let _ = self.call(command).await;
            let said = self.notifications.history(LOCALE);
            if said.iter().any(|shown| shown.text.contains(text)) {
                return Ok(());
            }
            if began.elapsed() > RELOAD_LIMIT {
                return Err(failed(&format!(
                    "no notification said `{text}` {} s after the edit of the plugin of {command}",
                    RELOAD_LIMIT.as_secs()
                )));
            }
            cx.background_executor()
                .timer(Duration::from_millis(1))
                .await;
        }
    }
}

/// Writes a file whole on a thread that may wait for the disk.
async fn write(cx: &AsyncApp, file: PathBuf, bytes: Vec<u8>) -> Result<(), Stopped> {
    let path = file.clone();
    let written = cx
        .background_spawn(async move { std::fs::write(path, bytes) })
        .await;
    written.map_err(|error| failed(&format!("cannot write {}: {error}", file.display())))
}

fn cost_of(status: &PluginStatus) -> PluginCost {
    PluginCost {
        id: status.id.clone(),
        state: state_name(&status.state),
        calls: status.account.calls,
        errors: status.account.errors,
    }
}

/// Draws the frame of the keystrokes that wait for one and sends what it took. Keystrokes that came before one
/// frame are drawn by it.
fn draw_frame(
    window: &mut Window,
    cx: &mut App,
    pending: &Rc<RefCell<Vec<Pressed>>>,
    draw: &Sender<Frame>,
    assist: Option<&Entity<Assist>>,
) {
    let pressed = pending.take();
    if pressed.is_empty() {
        return;
    }
    let began = Instant::now();
    window.draw(cx).clear(cx);
    let drawn = began.elapsed();
    let with_list = assist.is_some_and(|assist| assist.read(cx).is_completion_shown());
    let _ = draw.try_send(Frame {
        pressed,
        drawn,
        with_list,
    });
}

struct OpenTimes {
    text: Duration,
    highlighting: Duration,
}

/// A keystroke that waits for its frame.
struct Pressed {
    sent: Instant,
    queued: Duration,
    handled: Duration,
}

impl Pressed {
    fn new() -> Self {
        Self {
            sent: Instant::now(),
            queued: Duration::ZERO,
            handled: Duration::ZERO,
        }
    }
}

struct Frame {
    pressed: Vec<Pressed>,
    drawn: Duration,
    /// The list of completions is in it.
    with_list: bool,
}

/// Whether the syntax tree is of the text as it is. A text without anything in it has none. A highlighter that is not
/// one of tree-sitter in the process — the grammar of a language of a plugin, which colours from WASM
/// (docs/decisions/0080) — has highlighted once the beginning of the text has a colour.
fn is_highlighted(editor: &EditorState, cx: &App) -> bool {
    if editor.text().len() == 0 {
        return true;
    }
    let is_parsed = read_syntax_highlighter(editor, |highlighter| {
        highlighter
            .tree()
            .is_some_and(|tree| !tree.root_node().has_changes())
    });
    if let Some(is_parsed) = is_parsed {
        return is_parsed;
    }
    let theme = Theme::global(cx).highlight_theme.clone();
    let end = editor.text().len().min(COLOURED_BEGINNING);
    let styles = editor.read_highlighter(|highlighter| highlighter.styles(&(0..end), &*theme));
    styles.is_some_and(|styles| styles.iter().any(|(_, style)| style.color.is_some()))
}

/// The bytes at the beginning of a text whose colours tell that a highlighter that is not tree-sitter's has coloured.
const COLOURED_BEGINNING: usize = 4096;

/// Sends the moments the keys are pressed at. They come from another thread: what the main thread is busy
/// with does not move them.
fn press_keys(count: usize, cx: &AsyncApp) -> Receiver<Instant> {
    let (press, presses) = async_channel::unbounded();
    let executor = cx.background_executor().clone();
    let timer = executor.clone();
    executor
        .spawn(async move {
            let random = Random::default();
            for _ in 0..count {
                timer.timer(PAUSE + random.up_to(JITTER)).await;
                if press.send(Instant::now()).await.is_err() {
                    return;
                }
            }
        })
        .detach();
    presses
}

/// Waits for the frames of all the keystrokes. Fewer if the window is closed. And how many keystrokes had
/// the list of completions in their frame.
async fn collect(count: usize, frames: Receiver<Frame>) -> (Vec<KeystrokeTimes>, usize) {
    let mut keystrokes = Vec::with_capacity(count);
    let mut with_list = 0;
    while keystrokes.len() < count
        && let Ok(frame) = frames.recv().await
    {
        if frame.with_list {
            with_list += frame.pressed.len();
        }
        for pressed in frame.pressed {
            keystrokes.push(KeystrokeTimes {
                queued: pressed.queued,
                handled: pressed.handled,
                drawn: frame.drawn,
                shown: pressed.sent.elapsed(),
            });
        }
    }
    (keystrokes, with_list)
}

fn keystroke(character: char) -> Keystroke {
    let (key, key_char) = match character {
        '\n' => ("enter".to_owned(), None),
        ' ' => ("space".to_owned(), Some(" ".to_owned())),
        other => (other.to_lowercase().to_string(), Some(other.to_string())),
    };
    Keystroke {
        modifiers: Modifiers::default(),
        key,
        key_char,
    }
}

/// The same numbers every time (xorshift).
struct Random(Cell<u64>);

impl Default for Random {
    fn default() -> Self {
        Self(Cell::new(0x9e37_79b9_7f4a_7c15))
    }
}

impl Random {
    fn up_to(&self, limit: Duration) -> Duration {
        let mut state = self.0.get();
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        self.0.set(state);
        #[expect(clippy::cast_possible_truncation, reason = "a fraction of a second")]
        let micros = limit.as_micros() as u64;
        Duration::from_micros(state % (micros + 1))
    }
}

#[cfg(test)]
mod tests {
    use gpui_kit::{
        AppContext as _, Context, Entity, IntoElement, ParentElement as _, Render, Styled as _,
        TestAppContext, Window, WindowOptions,
        component::input::{Editor, EditorState},
        div,
        test::TestWindowExt as _,
    };

    use super::is_highlighted;

    struct Root(Entity<EditorState>);

    impl Render for Root {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div().size_full().child(Editor::new(&self.0).size_full())
        }
    }

    /// The application in the test parses as fast as it draws, so the frames do not tell this apart.
    #[gpui_kit::test]
    fn qa1_a_file_is_highlighted_when_its_tree_is_the_one_of_its_text(cx: &mut TestAppContext) {
        let large = "const value = 1;\n".repeat(300 * 1024 / 17);
        for (text, is_parsed_at_once) in [("", true), ("const a = 1;\n", true), (&large, false)] {
            let (text, length) = (text.to_owned(), text.len());
            let (window, root) = cx.update(|cx| {
                gpui_kit::init(cx);
                gpui_kit::open_window(WindowOptions::default(), cx, |window, cx| {
                    let editor = cx.new(|cx| {
                        EditorState::new(window, cx)
                            .language("typescript")
                            .default_value(text)
                    });
                    cx.new(|_| Root(editor))
                })
                .expect("the window opens")
            });
            let editor = cx.read(|cx| root.read(cx).0.clone());
            let highlighted =
                |cx: &TestAppContext| cx.read(|cx| is_highlighted(editor.read(cx), cx));
            let draw = |cx: &mut TestAppContext| {
                let drawn = cx.update_window(window, |_, window, cx| window.render_frame(cx));
                drawn.expect("the window is open");
            };
            draw(cx);
            assert_eq!(highlighted(cx), is_parsed_at_once, "{length}");
            cx.run_until_parked();
            cx.executor()
                .advance_clock(std::time::Duration::from_secs(1));
            cx.run_until_parked();
            draw(cx);
            assert!(highlighted(cx));
        }
    }
}

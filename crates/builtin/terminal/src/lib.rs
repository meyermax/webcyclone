//! Built-in plugin: the terminal (RUN-1, RUN-3) — the tool window Terminal at the bottom with its tabs, the
//! shell of the user in the directory of the project, and the provider of the terminal for the other plugins
//! (`terminals`, such as Claude Code of the plugin Agent).
//!
//! Who does what (docs/decisions/0050, 0051, 0055): the core holds the pseudoterminal and the shell
//! (`processes` with a `terminal`): it starts it, resizes it, says what runs in its foreground and ends it with
//! the tab, the project and the application. The plugin has the model of the screen (`alacritty_terminal`),
//! parses what the shell writes in the background, draws the screen in its view and turns the keys and the
//! mouse into what a terminal sends. The core gives the view the keys before its bindings
//! (`native-content.key-context`); the ones the IDE keeps over the terminal are data: [`KEPT_BY_THE_IDE`].
//!
//! - [`session`]: one tab — the model, the task that parses, the copy of the screen for the frame;
//! - [`marks`], [`blocks`] and [`integration`]: where the commands of the shell are in its output, their folding, and the
//!   scripts that make the shell say it;
//! - [`links`]: paths and links in the text of the screen;
//! - [`frames`]: the frames of a stack trace in the output, and a trace from the clipboard;
//! - [`rang`]: the bell of a program for a person who is in another window;
//! - [`shell`]: what the shell of a new tab is;
//! - [`sessions`]: what else a tab may run, another shell or `ssh`, and the list to choose it from;
//! - [`settings`]: the shell, the font and Option as Meta of the settings (step 11 of stage 3);
//! - [`views`]: the window, its tabs, the grid, the keys and the mouse — the only module that draws (on Rune, the
//!   station R5 of stage R, docs/decisions/0155).

// AR-3: no `unsafe`, so no `extern "C"`, and no path that crates/builtin/clippy.toml forbids; `forbid`
// cannot be undone by an `allow` below it (crates/app/tests/policy/disk.rs).
#![forbid(unsafe_code, clippy::disallowed_methods, clippy::disallowed_types)]

pub mod blocks;
pub mod frames;
pub mod integration;
pub mod kept;
pub mod limits;
pub mod links;
pub mod marks;
pub mod rang;
pub mod search;
pub mod session;
pub mod sessions;
pub mod settings;
pub mod shell;
mod signal;
pub mod views;

use std::{
    collections::{BTreeMap, VecDeque},
    sync::{
        Arc, Mutex, MutexGuard, PoisonError,
        atomic::{AtomicUsize, Ordering},
    },
};

use webcyclone_plugin_api::{
    BoxFuture, Handlers, Host, Plugin, VERSION,
    command_handler::CommandHandler,
    commands::{Argument, Command, Parameter},
    diagnostics::Severity,
    dialogs::TextPrompt,
    errors::ApiError,
    icons::{ActionIcon, Icon},
    keymap::{KeyBinding, Platform},
    manifest::{Contribution, Manifest, StringResource},
    native_views::EditorView,
    notifications::Notification,
    pick_list_handler::PickListHandler,
    pick_lists::{PickAnchor, PickItem, PickList},
    processes::{EnvironmentVariable, Process, ProcessCommand},
    settings_handler::SettingsHandler,
    storage::Store,
    terminal_handler::TerminalHandler,
    terminals::TerminalProvider,
    texts::{Message, MessageArgument},
    tool_windows::{ContentKind, Dock, NativeContent, ToolWindow},
    values::{Value, ValueKind},
};
use webcyclone_view_api::{BEHIND, MainThreadCommands, NativeViews, OF_A_RUN};

use sessions::Runs;
pub use signal::Signal;

/// The tool window and the id of the factory of its view.
pub const WINDOW: &str = "terminal.window";
/// Shows and hides the window.
pub const TOGGLE: &str = "terminal.toggle";
/// The window Run (R5, docs/decisions/0201): the terminals of what a person runs, a tab for each. The core contributes it with
/// the first run.
pub const RUN_WINDOW: &str = "terminal.run";
pub const TOGGLE_RUN: &str = "terminal.toggle-run";
/// The program of the tab in front is started again, by the runs of the core, and is ended: gently the first time.
pub const RERUN: &str = "terminal.rerun";
pub const STOP_PROGRAM: &str = "terminal.stop-program";
/// The tab in front keeps its place: another run does not take it, and Close Other Tabs leaves it.
pub const PIN: &str = "terminal.pin-tab";
pub const CLOSE_OTHERS: &str = "terminal.close-other-tabs";
/// What the core starts a run again with: the number of the run in the terminal.
const RERUN_OF_THE_CORE: &str = "runs.rerun";
const OF_THE_TERMINAL: &str = "terminal";
/// The commands of the view: they work where the focus is in the terminal.
pub const NEW_TAB: &str = "terminal.new-tab";
pub const CLOSE_TAB: &str = "terminal.close-tab";
pub const NEXT_TAB: &str = "terminal.next-tab";
pub const PREVIOUS_TAB: &str = "terminal.previous-tab";
/// Copies the selection; with Cmd+C, which no terminal sends to a program on macOS.
pub const COPY: &str = "terminal.copy";
/// Pastes the clipboard as the program asked for it (bracketed paste).
pub const PASTE: &str = "terminal.paste";
/// Clears the screen and the scrollback, as Cmd+K of the terminals of macOS (review C of stage 3, finding 3).
pub const CLEAR: &str = "terminal.clear";
/// The search in the output of the tab in front (U4, docs/decisions/0190): opens its bar, goes to the next and to the
/// previous match, tells capital letters from small ones or not.
pub const FIND: &str = "terminal.find";
pub const FIND_NEXT: &str = "terminal.find-next";
pub const FIND_PREVIOUS: &str = "terminal.find-previous";
pub const FIND_MATCH_CASE: &str = "terminal.find-match-case";
/// More than one terminal in a tab (U5, docs/decisions/0190): a shell beside the one that has the keys or under it, the
/// tab in front beside the one before it or under it, every terminal of the tab in a tab of its own, and the keys to the
/// next and to the previous terminal of the tab.
pub const SPLIT_RIGHT: &str = "terminal.split-right";
pub const SPLIT_DOWN: &str = "terminal.split-down";
pub const MOVE_RIGHT: &str = "terminal.split-and-move-right";
pub const MOVE_DOWN: &str = "terminal.split-and-move-down";
pub const UNSPLIT: &str = "terminal.unsplit";
pub const NEXT_PANE: &str = "terminal.next-split";
pub const PREVIOUS_PANE: &str = "terminal.previous-split";
/// The name of a tab, which a person gives (U27, UI-145): the command asks for it, and the answer goes to the second one —
/// `text`, the name, empty for the one of the program, and `tab`, which one; without it the tab in front.
pub const RENAME_TAB: &str = "terminal.rename-tab";
pub const RENAME_TAB_TO: &str = "terminal.rename-tab-to";
pub const NAME_PROMPT: &str = "terminal.rename-tab-name";
pub const NAME: &str = "text";
pub const TAB: &str = "tab";
/// The commands of the shell in the output (U29, UI-151): to the one above and to the next one; the output of one selected,
/// copied, folded into a line or put back; the command itself copied. They are about the command that the menu was opened
/// at, else the one of the selection, else the last one in sight.
pub const PREVIOUS_COMMAND: &str = "terminal.previous-command";
pub const NEXT_COMMAND: &str = "terminal.next-command";
/// The output stops and goes on, and its end comes into sight (R6).
pub const PAUSE: &str = "terminal.pause-output";
pub const SCROLL_TO_END: &str = "terminal.scroll-to-end";
/// Up and Down the Stack Trace: the frames in the output, each opens in the editor (R19, [`frames`]). They have no keys of
/// their own: Next Occurrence of the core, whose keys go through every list of places, runs them, also from the editor
/// that the frame before opened in.
pub const PREVIOUS_FRAME: &str = "terminal.previous-frame";
pub const NEXT_FRAME: &str = "terminal.next-frame";
/// Analyze Stack Trace…: the text on the clipboard in a tab with its links.
pub const ANALYZE: &str = "terminal.analyze-stack-trace";
/// The clipboard has no text.
const NOTHING_TO_ANALYZE: &str = "terminal.nothing-to-analyze";
pub const SELECT_OUTPUT: &str = "terminal.select-output";
pub const COPY_OUTPUT: &str = "terminal.copy-output";
/// Gives what is selected, or the output of the command, to the agent of the person (LG-126, docs/decisions/0212): to the
/// command of the plugin `agent`. That plugin is there when its setting is.
pub const EXPLAIN: &str = "terminal.explain-with-ai";
const EXPLAIN_OUTPUT: &str = "agent.explain-output";
const AGENT: &str = "agent.claude-path";
pub const COPY_COMMAND: &str = "terminal.copy-command";
pub const FOLD_OUTPUT: &str = "terminal.fold-output";
/// The list of what may stand at the cursor of the shell (UI-150).
pub const COMPLETE: &str = "terminal.complete";
/// The tab in front as a tab of the editors, and back into the window, with what runs in it (U28, UI-148).
pub const OPEN_AS_EDITOR_TAB: &str = "terminal.open-as-editor-tab";
pub const RETURN_TO_WINDOW: &str = "terminal.return-to-tool-window";
/// The `editor-view` of such a tab; it is opened with the number of the tab.
pub const EDITOR_TAB: &str = "terminal.editor";
/// A new tab with the shell of the user in a directory of the project (`directory`, from the root), the window shown
/// with the focus: Open in Terminal of the window Project (UI-23, docs/decisions/0147). With its required parameter it
/// is not in Find Action; the window Project runs it with the directory of its row.
pub const NEW_TAB_IN_DIRECTORY: &str = "terminal.new-tab-in-directory";
const DIRECTORY: &str = "directory";
/// A new tab with something else than the shell of the settings (U55, UI-149): the first command shows the list
/// [`SESSIONS`], the second one asks for a server; what a person chose goes to the last two — `shell`, the path of a shell,
/// and `text`, a server for `ssh`. Those two start a program that the caller names, so only a person runs them.
pub const NEW_SESSION: &str = "terminal.new-predefined-session";
pub const START_SSH_SESSION: &str = "terminal.start-ssh-session";
pub const NEW_SHELL_SESSION: &str = "terminal.new-shell-session";
pub const NEW_SSH_SESSION: &str = "terminal.new-ssh-session";
pub const SHELL_PATH: &str = "shell";
pub const SESSIONS: &str = "terminal.sessions";
pub const SERVER_PROMPT: &str = "terminal.ssh-server";

/// For the plugin that ran a program in a tab (L10, docs/decisions/0212): shows the tab of the run, and puts a text where the
/// program reads the keys, as a paste does. The text is one line without control characters, so it runs nothing.
pub const SHOW_RUN: &str = "terminal.show-run";
pub const TYPE_INTO_RUN: &str = "terminal.type-into-run";
/// The program of a run asks for the person, as if it printed `BEL` ([`rang`]): for a plugin that hears of it another way, with
/// the name of the tab as the text (L38).
pub const RING_RUN: &str = "terminal.ring-run";
pub const RUN: &str = "run";
pub const TEXT: &str = "text";

/// Whether a program may put a text on the clipboard (OSC 52): [`settings::PROGRAMS_WRITE_THE_CLIPBOARD`].
pub const CLIPBOARD_SETTING: &str = settings::PROGRAMS_WRITE_THE_CLIPBOARD;

/// The process of every tab: the shell of the user and the programs other plugins run.
pub const SHELL: &str = "terminal.shell";
/// The provider of the terminal for the other plugins (`terminals`).
pub const PROVIDER: &str = "terminal.provider";

/// The key context of the window: while the focus is in it, the view gets the keys before the bindings,
/// except the ones with Cmd and the ones of the bindings whose condition names this key.
pub const KEYS: &str = "terminal";

/// The condition of the bindings of the commands of the window: the terminal, which is never an editor or a
/// tab of a view.
const VIEW_CONTEXT: &str = "terminal && !editor && !view";
/// Of the ones that work in a tab of the editors too, and in such a tab alone.
const EVERY_CONTEXT: &str = "terminal && !editor && (!view || view == terminal.editor)";
const EDITOR_TAB_CONTEXT: &str = "terminal && view == terminal.editor";
const IN_THE_RUNS: &str = "terminal && !editor && !view && tool-window == terminal.run";

/// What the IDE keeps over the terminal: the bindings of these commands in the context of the terminal, on
/// every platform. Everything else without Cmd goes to the shell — Escape, Ctrl+M, the arrows, F1 and F12
/// (report of the probe of the terminal, "Правило клавиш"). The double Shift of Search Everywhere is the
/// IDE's anyway. Owner's question 10 of docs/decisions/0050 is open: this is its recommendation, and the
/// set changes with this table alone.
pub const KEPT_BY_THE_IDE: [(&str, &str); 4] = [
    // Hides the window and gives the focus back to the editor.
    (TOGGLE, "alt-f12"),
    ("ui.hide-active-tool-window", "shift-escape"),
    // The Switcher of the open files.
    ("navigation.switcher", "ctrl-tab"),
    ("navigation.switcher", "ctrl-shift-tab"),
];

/// The keys of the commands of the view, from the keymap data of OpenIDEA (commit
/// 5006e1934da26a991b6369120aef39681755a997, `src/platform/keymaps`, see NOTICE; step 11 of stage 3,
/// docs/decisions/0061): `terminal.new` for a new tab, and for the others the actions of tabs that the reference
/// gives the tabs of the terminal too — `editor.closeTab`, `editor.nextTab`, `editor.prevTab`. On macOS only the
/// keys with Cmd of them, which the shell never gets (Ctrl+Left and Ctrl+Right go to the shell); macOS writes
/// Shift with `]` as `}`, as the system reports it. Copy and Paste: the convention of the systems, and on Windows
/// and Linux the one of the terminals, where Ctrl+C and Ctrl+V are the shell's.
///
/// Cmd+C, Cmd+V and Cmd+W are the editor's too: the condition of these bindings ([`VIEW_CONTEXT`]) says that
/// they are not where the editor is, so the keymap sees that the two never meet (`keymap.conflicts`), as GPUI
/// does, which takes the binding of the deeper context.
///
/// Clear is Cmd+K, as in Terminal.app, iTerm2 and the terminal of VS Code (review C of stage 3, finding 3,
/// docs/decisions/0064): the same keys commit outside the terminal. The terminals of Windows and Linux have no
/// common keys for it (Ctrl+L of the shell clears the screen): none there, as the empty keys say.
///
/// Find is Cmd+F with Cmd+G, as in the editor and in the terminals of macOS; the ones of Windows and Linux have
/// Ctrl+Shift+F, since Ctrl+F is a key of the shell. F3 is a key of programs too (`mc`, `htop`): there the next match has
/// it in the field of the search only ([`FIND_KEYS`]).
pub const VIEW_KEYS: [(&str, &str, &str); 13] = [
    (NEW_TAB, "cmd-t", "ctrl-shift-t"),
    (CLOSE_TAB, "cmd-w", "ctrl-f4"),
    (NEXT_TAB, "cmd-}", "alt-right"),
    (PREVIOUS_TAB, "cmd-{", "alt-left"),
    (COPY, "cmd-c", "ctrl-shift-c"),
    (PASTE, "cmd-v", "ctrl-shift-v"),
    (CLEAR, "cmd-k", ""),
    (FIND, "cmd-f", "ctrl-shift-f"),
    (FIND_NEXT, "cmd-g", ""),
    (FIND_PREVIOUS, "cmd-shift-g", ""),
    (PREVIOUS_COMMAND, "cmd-up", ""),
    (NEXT_COMMAND, "cmd-down", ""),
    (SCROLL_TO_END, "cmd-end", ""),
];

/// The keys of [`COMPLETE`] on macOS and elsewhere: the ones of the completion in the editor, where Ctrl+Space is of the
/// system on macOS. The program gets them unless the shell of the terminal reads a line.
pub const COMPLETE_KEYS: (&str, &str) = ("ctrl-shift-space", "ctrl-space");

/// The keys that go over the terminals of a split tab, on macOS: elsewhere the system has them for its windows. In a tab
/// with one terminal they are the shell's. They go over the editors that are split too, where the focus is there.
pub const SPLIT_KEYS: [(&str, &str); 2] =
    [(NEXT_PANE, "alt-tab"), (PREVIOUS_PANE, "alt-shift-tab")];

/// The commands of [`VIEW_KEYS`] that a tab of the editors has too: the others are about the tabs of the window, and the
/// editors have the same keys for theirs.
const OF_A_TERMINAL: [&str; 9] = [
    COPY,
    PASTE,
    CLEAR,
    FIND,
    FIND_NEXT,
    FIND_PREVIOUS,
    PREVIOUS_COMMAND,
    NEXT_COMMAND,
    SCROLL_TO_END,
];

/// The key that takes a tab into the editors and back, on every platform.
pub const EDITOR_TAB_KEYS: &str = "alt-shift-enter";

/// The key context of the bar of the search, and the keys that work while the focus is in it: the command, the keys and
/// whether macOS has them too. They are the ones of the search in a file.
pub const FIND_CONTEXT: &str = "terminal-find";
pub const FIND_KEYS: [(&str, &str, bool); 3] = [
    (FIND_NEXT, "f3", false),
    (FIND_PREVIOUS, "shift-f3", false),
    (FIND_MATCH_CASE, "alt-c", true),
];

/// What the plugin and its view share: the runs that other plugins ask for, until the view takes them.
#[derive(Default)]
pub struct Shared {
    requests: Mutex<VecDeque<Request>>,
    /// Wakes the view: there are requests.
    pub signal: Signal,
    /// The same for the window Run.
    of_the_runs: Mutex<VecDeque<Request>>,
    pub signal_of_the_runs: Signal,
    /// What the settings say, as the plugin read them last, and how many times they were another ones.
    settings: Mutex<settings::Settings>,
    changes_of_the_settings: AtomicUsize,
    /// The programs that run in the terminals of each view, for the question before the project closes.
    running: Mutex<BTreeMap<usize, Vec<String>>>,
}

/// What the provider of the terminal is asked (`terminal-handler`).
#[derive(Clone, Debug, PartialEq)]
pub enum Request {
    /// A program of another plugin in a new tab.
    Run {
        run: u32,
        title: String,
        command: ProcessCommand,
    },
    /// Ends the program of a run; the tab stays.
    Stop(u32),
    /// The tab of a run comes to the front.
    ShowRun(u32),
    /// The program of a run rang.
    Ring(u32),
    /// A text for the program of a run, whose tab comes to the front.
    TypeIntoRun(u32, String),
    /// The window is shown: a window without tabs opens a shell.
    Shown,
    /// A new tab with the shell in a directory of the project (`terminal.new-tab-in-directory`).
    ShellIn(String),
    /// A new tab with what a person chose (U55).
    Session(Runs),
    /// A new tab that shows a text and runs nothing (R19).
    Text(String),
}

impl Shared {
    fn requests(&self) -> MutexGuard<'_, VecDeque<Request>> {
        self.requests.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn ask(&self, request: Request) {
        self.requests().push_back(request);
        self.signal.notify();
    }

    fn ask_the_runs(&self, request: Request) {
        let mut requests = self
            .of_the_runs
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        requests.push_back(request);
        drop(requests);
        self.signal_of_the_runs.notify();
    }

    /// For the window Run: what was asked since the last time.
    pub fn take_requests_of_the_runs(&self) -> Vec<Request> {
        let requests = self.of_the_runs.lock();
        let mut requests = requests.unwrap_or_else(PoisonError::into_inner);
        requests.drain(..).collect()
    }

    /// For the view: what was asked since the last time.
    pub fn take_requests(&self) -> Vec<Request> {
        self.requests().drain(..).collect()
    }

    /// What the settings say now.
    pub fn settings(&self) -> settings::Settings {
        self.settings
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// Reads the settings again; the views hear of it when they changed ([`Self::changes_of_the_settings`]).
    pub fn read_settings(&self, host: &Host) {
        let now = settings::Settings::read(host.settings.as_ref());
        let mut settings = self.settings.lock().unwrap_or_else(PoisonError::into_inner);
        if *settings != now {
            *settings = now;
            drop(settings);
            self.changes_of_the_settings.fetch_add(1, Ordering::Release);
            self.signal.notify();
        }
    }

    /// Another number than the last time: a setting changed, and a view draws again with it.
    pub fn changes_of_the_settings(&self) -> usize {
        self.changes_of_the_settings.load(Ordering::Acquire)
    }

    /// The programs that run in the terminals of the view `view` now. Marks what closing the project would end in any of
    /// the views (`leaving`); whether the core took the mark.
    pub fn runs(&self, host: &Host, view: usize, programs: Vec<String>) -> bool {
        // Held until the core has the mark: another view would put an older one over it.
        let mut running = self.running.lock().unwrap_or_else(PoisonError::into_inner);
        running.insert(view, programs);
        running.retain(|_, programs| !programs.is_empty());
        let programs: Vec<&str> = running.values().flatten().map(String::as_str).collect();
        let doing = (!programs.is_empty())
            .then(|| Message::new("leaving.running").with("programs", programs.join(", ")));
        host.leaving.mark(doing).is_ok()
    }
}

pub fn plugin(host: Host) -> (Plugin, NativeViews) {
    let shared = Arc::new(Shared::default());
    let views = views::views(shared.clone(), host.clone());
    let handler = Arc::new(Handler {
        host,
        shared,
        main_thread: views.main_thread(),
    });
    let plugin = Plugin {
        manifest: manifest(),
        handlers: Handlers {
            command_handler: Some(handler.clone()),
            pick_list_handler: Some(handler.clone()),
            settings_handler: Some(handler.clone()),
            terminal_handler: Some(handler),
            ..Handlers::default()
        },
    };
    (plugin, views)
}

struct Handler {
    host: Host,
    shared: Arc<Shared>,
    main_thread: MainThreadCommands,
}

impl CommandHandler for Handler {
    fn run(&self, command: String, args: Vec<Argument>) -> BoxFuture<'_, Result<(), ApiError>> {
        Box::pin(async move {
            match command.as_str() {
                TOGGLE => {
                    self.shared.ask(Request::Shown);
                    self.host.tool_windows.toggle(WINDOW.into())
                }
                TOGGLE_RUN => self.host.tool_windows.toggle(RUN_WINDOW.into()),
                // Taken by the view when it is there, made at the first show (`Request`), then the window in front.
                NEW_TAB_IN_DIRECTORY => {
                    let directory = text_of(&args, DIRECTORY);
                    self.shared.ask(Request::ShellIn(directory));
                    self.host.tool_windows.show(WINDOW.into(), true)
                }
                NEW_SESSION => {
                    let lists = &self.host.pick_lists;
                    lists.show(SESSIONS.into(), None, PickAnchor::Center)
                }
                START_SSH_SESSION => {
                    let dialogs = &self.host.dialogs;
                    dialogs.ask_text(SERVER_PROMPT.into(), String::new(), None, Vec::new())
                }
                NEW_SHELL_SESSION | NEW_SSH_SESSION => {
                    let runs = match command == NEW_SSH_SESSION {
                        true => Runs::server(&text_of(&args, NAME)),
                        false => {
                            let path = text_of(&args, SHELL_PATH);
                            // The shell of a new tab is the one of the settings, with its arguments.
                            Some(match path == shell::program(&self.shared.settings()) {
                                true => Runs::Shell,
                                false => Runs::ShellAt(path),
                            })
                        }
                    };
                    let Some(runs) = runs else {
                        return Ok(());
                    };
                    self.shared.ask(Request::Session(runs));
                    self.host.tool_windows.show(WINDOW.into(), true)
                }
                RING_RUN => {
                    if let Some(run) = run_of(&args) {
                        self.shared.ask(Request::Ring(run));
                    }
                    if self.shared.settings().bell {
                        let tab = MessageArgument {
                            name: "tab".into(),
                            value: text_of(&args, TEXT),
                        };
                        let notifications = &self.host.notifications;
                        return notifications.show(rang::RANG.into(), vec![tab]);
                    }
                    Ok(())
                }
                SHOW_RUN | TYPE_INTO_RUN => {
                    let Some(run) = run_of(&args) else {
                        return Ok(());
                    };
                    let text = text_of(&args, TEXT);
                    if text.chars().any(char::is_control) {
                        return Err(not_one_line());
                    }
                    // Its tab is in the window Terminal or in the window Run: the one that has it shows itself.
                    if command == SHOW_RUN {
                        self.shared.ask_the_runs(Request::ShowRun(run));
                        self.shared.ask(Request::ShowRun(run));
                        return Ok(());
                    }
                    self.shared.ask(Request::TypeIntoRun(run, text));
                    self.host.tool_windows.show(WINDOW.into(), true)
                }
                // What the view does, when another plugin runs it: the window of the view does it.
                NEW_TAB | CLOSE_TAB | NEXT_TAB | PREVIOUS_TAB | COPY | PASTE | CLEAR | FIND
                | FIND_NEXT | FIND_PREVIOUS | FIND_MATCH_CASE | SPLIT_RIGHT | SPLIT_DOWN
                | MOVE_RIGHT | MOVE_DOWN | UNSPLIT | NEXT_PANE | PREVIOUS_PANE | RENAME_TAB
                | RENAME_TAB_TO | OPEN_AS_EDITOR_TAB | RETURN_TO_WINDOW | PREVIOUS_COMMAND
                | NEXT_COMMAND | SELECT_OUTPUT | COPY_OUTPUT | COPY_COMMAND | FOLD_OUTPUT
                | EXPLAIN | COMPLETE | PREVIOUS_FRAME | NEXT_FRAME | PAUSE | SCROLL_TO_END
                | RERUN | STOP_PROGRAM | PIN | CLOSE_OTHERS => {
                    self.main_thread.run(command, args).await
                }
                ANALYZE => {
                    let text = self.host.clipboard.read_text().await?.unwrap_or_default();
                    if text.trim().is_empty() {
                        let nothing = NOTHING_TO_ANALYZE.into();
                        return self.host.notifications.show(nothing, Vec::new());
                    }
                    self.shared.ask(Request::Text(text));
                    self.host.tool_windows.show(WINDOW.into(), true)
                }
                _ => Err(unexpected(&format!("command {command}"))),
            }
        })
    }
}

/// The text of an argument of a command; empty: it is not there.
fn text_of(args: &[Argument], name: &str) -> String {
    let text = args.iter().find_map(|argument| match &argument.value {
        Value::Text(text) if argument.name == name => Some(text.clone()),
        _ => None,
    });
    text.unwrap_or_default()
}

/// The number of a run in the arguments of a command.
fn run_of(args: &[Argument]) -> Option<u32> {
    args.iter().find_map(|argument| match argument.value {
        Value::Integer(run) if argument.name == RUN => u32::try_from(run).ok(),
        _ => None,
    })
}

/// A line break or an escape sequence would do more than write.
fn not_one_line() -> ApiError {
    ApiError {
        code: "terminal.not-one-line".into(),
        place: format!("command {TYPE_INTO_RUN}, the argument {TEXT}"),
        message: "the text has a control character".into(),
        expected: "one line of text".into(),
        fix: "take the line breaks and the other control characters out".into(),
        source: None,
    }
}

/// The list of what a new tab may run (U55).
impl PickListHandler for Handler {
    fn items(
        &self,
        list: String,
        _context: Option<String>,
    ) -> BoxFuture<'_, Result<Vec<PickItem>, ApiError>> {
        Box::pin(async move {
            if list != SESSIONS {
                return Err(unexpected(&format!("pick list {list}")));
            }
            let own = shell::program(&self.shared.settings());
            Ok(sessions::items(&*self.host.processes, &own).await)
        })
    }
}

/// A setting of the terminal changed: it works from now on, without a restart (docs/decisions/0061).
impl SettingsHandler for Handler {
    fn changed(&self, _key: String, _value: Value) -> BoxFuture<'_, Result<(), ApiError>> {
        Box::pin(async move {
            self.shared.read_settings(&self.host);
            // What is not to be kept any more goes now, also when the window was not shown in this run.
            let storage = &self.host.storage;
            let _ = storage.flush(Store::Project).await;
            kept::forget(&**storage, self.shared.settings().restore);
            Ok(())
        })
    }
}

/// The provider of the terminal: the view opens the tab, the core has checked the trust.
impl TerminalHandler for Handler {
    fn run(
        &self,
        _provider: String,
        run: u32,
        title: String,
        mut command: ProcessCommand,
    ) -> BoxFuture<'_, Result<(), ApiError>> {
        Box::pin(async move {
            // What a person runs has a window of its own (R5). The mark is for the terminal, not for the program.
            let is_a_run = |variable: &EnvironmentVariable| variable.name == OF_A_RUN;
            let mark = command.environment.iter().find(|it| is_a_run(it));
            let mark = mark.map(|mark| mark.value.clone().unwrap_or_default());
            command.environment.retain(|variable| !is_a_run(variable));
            let windows = &self.host.tool_windows;
            let is_of_the_runs = match mark.as_deref() {
                None => false,
                // Who started it has made the view.
                Some(BEHIND) => true,
                Some(_) => windows.show(RUN_WINDOW.into(), false).is_ok(),
            };
            if is_of_the_runs {
                self.shared.ask_the_runs(Request::Run {
                    run,
                    title,
                    command,
                });
                return Ok(());
            }
            self.shared.ask(Request::Run {
                run,
                title,
                command,
            });
            // The view is made when the window is shown: it takes the run then.
            self.host.tool_windows.show(WINDOW.into(), false)
        })
    }

    fn stop(&self, _provider: String, run: u32) -> BoxFuture<'_, Result<(), ApiError>> {
        Box::pin(async move {
            // Whichever window has it.
            self.shared.ask(Request::Stop(run));
            self.shared.ask_the_runs(Request::Stop(run));
            Ok(())
        })
    }
}

fn unexpected(place: &str) -> ApiError {
    ApiError {
        code: "terminal.unexpected-call".into(),
        place: place.into(),
        message: "the plugin has nothing of this name".into(),
        expected: "a command or a list of the manifest".into(),
        fix: "call it as the manifest says".into(),
        source: None,
    }
}

fn manifest() -> Manifest {
    Manifest {
        id: "terminal".into(),
        name_key: "plugin.name".into(),
        version: env!("CARGO_PKG_VERSION").into(),
        api_version: VERSION.into(),
        contributions: contributions(),
        strings: vec![StringResource {
            locale: "en".into(),
            toml: include_str!("../locales/en.toml").into(),
        }],
        author: None,
        implementation: None,
        main: None,
        activation: Vec::new(),
        permissions: None,
    }
}

fn command(id: &str, title_key: &str, condition: Option<&str>) -> Contribution {
    Command {
        id: id.into(),
        title_key: title_key.into(),
        condition: condition.map(Into::into),
        parameters: Vec::new(),
    }
    .into()
}

fn keys(command: &str, keys: &str, platforms: Vec<Platform>, context: &str) -> Contribution {
    KeyBinding {
        command: command.into(),
        keys: keys.into(),
        platforms,
        context: Some(context.into()),
    }
    .into()
}

fn contributions() -> Vec<Contribution> {
    let mut contributions = vec![
        ToolWindow {
            id: WINDOW.into(),
            title_key: "tool_windows.terminal".into(),
            location: Dock::Bottom,
            icon: Some(Icon::Action(ActionIcon::Terminal)),
            toggle_command: TOGGLE.into(),
            // The plugin draws it, and the shell gets the keys.
            content: ContentKind::Native(NativeContent {
                key_context: Some(KEYS.into()),
            }),
            open_at_start: false,
            actions: Vec::new(),
        }
        .into(),
        EditorView {
            id: EDITOR_TAB.into(),
        }
        .into(),
        Process { id: SHELL.into() }.into(),
        TerminalProvider {
            id: PROVIDER.into(),
        }
        .into(),
        command(TOGGLE, "commands.toggle", None),
        command(TOGGLE_RUN, "tool_windows.run", None),
        Command {
            id: NEW_TAB_IN_DIRECTORY.into(),
            title_key: "commands.new_tab_in_directory".into(),
            condition: None,
            parameters: vec![Parameter {
                name: DIRECTORY.into(),
                kind: ValueKind::Text,
                required: true,
            }],
        }
        .into(),
        Command {
            id: RENAME_TAB_TO.into(),
            title_key: "commands.rename_tab_to".into(),
            condition: None,
            parameters: vec![
                Parameter {
                    name: NAME.into(),
                    kind: ValueKind::Text,
                    required: true,
                },
                Parameter {
                    name: TAB.into(),
                    kind: ValueKind::Integer,
                    required: false,
                },
            ],
        }
        .into(),
        TextPrompt {
            id: NAME_PROMPT.into(),
            title_key: "rename.title".into(),
            placeholder_key: Some("rename.placeholder".into()),
            command: RENAME_TAB_TO.into(),
        }
        .into(),
        rang::contribution(),
        command(ANALYZE, "commands.analyze", None),
        Notification {
            id: NOTHING_TO_ANALYZE.into(),
            severity: Severity::Information,
            text_key: "window.nothing_to_analyze".into(),
            actions: Vec::new(),
        }
        .into(),
        command(NEW_SESSION, "commands.new_session", None),
        command(START_SSH_SESSION, "commands.start_ssh_session", None),
        Command {
            id: NEW_SHELL_SESSION.into(),
            title_key: "commands.new_shell_session".into(),
            condition: None,
            parameters: vec![Parameter {
                name: SHELL_PATH.into(),
                kind: ValueKind::Text,
                required: true,
            }],
        }
        .into(),
        Command {
            id: NEW_SSH_SESSION.into(),
            title_key: "commands.new_ssh_session".into(),
            condition: None,
            parameters: vec![Parameter {
                name: NAME.into(),
                kind: ValueKind::Text,
                required: true,
            }],
        }
        .into(),
        Command {
            id: SHOW_RUN.into(),
            title_key: "commands.show_run".into(),
            condition: None,
            parameters: vec![Parameter {
                name: RUN.into(),
                kind: ValueKind::Integer,
                required: true,
            }],
        }
        .into(),
        Command {
            id: TYPE_INTO_RUN.into(),
            title_key: "commands.type_into_run".into(),
            condition: None,
            parameters: vec![
                Parameter {
                    name: RUN.into(),
                    kind: ValueKind::Integer,
                    required: true,
                },
                Parameter {
                    name: TEXT.into(),
                    kind: ValueKind::Text,
                    required: true,
                },
            ],
        }
        .into(),
        Command {
            id: RING_RUN.into(),
            title_key: "commands.ring_run".into(),
            condition: None,
            parameters: vec![
                Parameter {
                    name: RUN.into(),
                    kind: ValueKind::Integer,
                    required: true,
                },
                Parameter {
                    name: TEXT.into(),
                    kind: ValueKind::Text,
                    required: true,
                },
            ],
        }
        .into(),
        PickList {
            id: SESSIONS.into(),
            title_key: "sessions.title".into(),
            placeholder_key: Some("sessions.filter".into()),
        }
        .into(),
        TextPrompt {
            id: SERVER_PROMPT.into(),
            title_key: "sessions.server_title".into(),
            placeholder_key: Some("sessions.server_placeholder".into()),
            command: NEW_SSH_SESSION.into(),
        }
        .into(),
        // OpenIDEA, toolwindow.terminal (see NOTICE): Alt+F12 shows the window everywhere and hides it from
        // inside (KEPT_BY_THE_IDE).
        KeyBinding {
            command: TOGGLE.into(),
            keys: "alt-f12".into(),
            platforms: Vec::new(),
            context: None,
        }
        .into(),
    ];
    let condition = Some(KEYS);
    for (id, title) in [
        (NEW_TAB, "commands.new_tab"),
        (CLOSE_TAB, "commands.close_tab"),
        (NEXT_TAB, "commands.next_tab"),
        (PREVIOUS_TAB, "commands.previous_tab"),
        (COPY, "commands.copy"),
        (PASTE, "commands.paste"),
        (CLEAR, "commands.clear"),
        (FIND, "commands.find"),
        (FIND_NEXT, "commands.find_next"),
        (FIND_PREVIOUS, "commands.find_previous"),
        (FIND_MATCH_CASE, "commands.find_match_case"),
        (SPLIT_RIGHT, "commands.split_right"),
        (SPLIT_DOWN, "commands.split_down"),
        (MOVE_RIGHT, "commands.move_right"),
        (MOVE_DOWN, "commands.move_down"),
        (UNSPLIT, "commands.unsplit"),
        (NEXT_PANE, "commands.next_split"),
        (PREVIOUS_PANE, "commands.previous_split"),
        (RENAME_TAB, "commands.rename_tab"),
        (PREVIOUS_COMMAND, "commands.previous_command"),
        (NEXT_COMMAND, "commands.next_command"),
        (SELECT_OUTPUT, "commands.select_output"),
        (COPY_OUTPUT, "commands.copy_output"),
        (EXPLAIN, "commands.explain"),
        (COPY_COMMAND, "commands.copy_command"),
        (FOLD_OUTPUT, "commands.fold_output"),
        (COMPLETE, "commands.complete"),
        (PREVIOUS_FRAME, "commands.previous_frame"),
        (NEXT_FRAME, "commands.next_frame"),
        (PAUSE, "commands.pause"),
        (SCROLL_TO_END, "commands.scroll_to_end"),
        (PIN, "commands.pin"),
        (CLOSE_OTHERS, "commands.close_others"),
    ] {
        contributions.push(command(id, title, condition));
    }
    for (id, title, macos, others) in [
        (RERUN, "commands.rerun", "cmd-r", "ctrl-f5"),
        (STOP_PROGRAM, "commands.stop_program", "", ""),
    ] {
        contributions.push(command(id, title, Some(IN_THE_RUNS)));
        for (own, platforms) in [
            (macos, vec![Platform::Macos]),
            (others, vec![Platform::Windows, Platform::Linux]),
        ] {
            if !own.is_empty() {
                contributions.push(keys(id, own, platforms, IN_THE_RUNS));
            }
        }
    }
    for (own, platforms) in [
        ("cmd-4", vec![Platform::Macos]),
        ("alt-4", vec![Platform::Windows, Platform::Linux]),
    ] {
        let binding = KeyBinding {
            command: TOGGLE_RUN.into(),
            keys: own.into(),
            platforms,
            context: None,
        };
        contributions.push(binding.into());
    }
    // The keys of the reference for the first one (UI-148); the same keys take the tab back.
    for (id, title, context) in [
        (
            OPEN_AS_EDITOR_TAB,
            "commands.open_as_editor_tab",
            VIEW_CONTEXT,
        ),
        (
            RETURN_TO_WINDOW,
            "commands.return_to_window",
            EDITOR_TAB_CONTEXT,
        ),
    ] {
        contributions.push(command(id, title, Some(context)));
        // Find in Files has these keys too, and its card may be over the terminal.
        let context = format!("{context} && !find-in-files");
        contributions.push(keys(id, EDITOR_TAB_KEYS, Vec::new(), &context));
    }
    for (id, macos, others) in VIEW_KEYS {
        let context = match OF_A_TERMINAL.contains(&id) {
            true => EVERY_CONTEXT,
            false => VIEW_CONTEXT,
        };
        contributions.push(keys(id, macos, vec![Platform::Macos], context));
        if !others.is_empty() {
            let others_platforms = vec![Platform::Windows, Platform::Linux];
            contributions.push(keys(id, others, others_platforms, context));
        }
    }
    let (macos, others) = COMPLETE_KEYS;
    for (completes, platforms) in [
        (macos, vec![Platform::Macos]),
        (others, vec![Platform::Windows, Platform::Linux]),
    ] {
        contributions.push(keys(COMPLETE, completes, platforms, EVERY_CONTEXT));
    }
    for (id, over_the_split) in SPLIT_KEYS {
        contributions.push(keys(
            id,
            over_the_split,
            vec![Platform::Macos],
            EVERY_CONTEXT,
        ));
    }
    for (id, of_the_field, is_everywhere) in FIND_KEYS {
        let platforms = match is_everywhere {
            true => Vec::new(),
            false => vec![Platform::Windows, Platform::Linux],
        };
        contributions.push(keys(id, of_the_field, platforms, FIND_CONTEXT));
    }
    for (id, kept) in KEPT_BY_THE_IDE {
        contributions.push(keys(id, kept, Vec::new(), KEYS));
    }
    contributions.extend(settings::Settings::contributions());
    contributions
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RUN-1: the set of what the IDE keeps over the terminal is the bindings of one table, in the context of
    /// the terminal; the commands of the view need the focus in the terminal.
    #[test]
    fn run1_the_keys_the_ide_keeps_are_bindings_in_the_context_of_the_terminal() {
        let contributions = contributions();
        let bindings: Vec<_> = contributions
            .iter()
            .filter_map(|contribution| match contribution {
                Contribution::KeyBinding(binding) => Some(binding),
                _ => None,
            })
            .collect();
        for (command, keys) in KEPT_BY_THE_IDE {
            let found = bindings.iter().any(|binding| {
                binding.command == command
                    && binding.keys == keys
                    && binding.context.as_deref() == Some(KEYS)
                    && binding.platforms.is_empty()
            });
            assert!(found, "{command} on {keys}");
        }
        for contribution in &contributions {
            // Toggle, the new tab in a directory that the window Project runs (UI-23), and the name of a tab that the
            // question gives while it has the focus (U27), what a person chose for a new tab (U55): from outside the
            // terminal. The window Run is another one, where a run may have no terminal yet (R5).
            let from_outside = [
                TOGGLE,
                TOGGLE_RUN,
                NEW_TAB_IN_DIRECTORY,
                RENAME_TAB_TO,
                NEW_SESSION,
                START_SSH_SESSION,
                NEW_SHELL_SESSION,
                NEW_SSH_SESSION,
                // Of the plugin that ran the program (L10), and of the window Services (R20).
                SHOW_RUN,
                TYPE_INTO_RUN,
                RING_RUN,
                ANALYZE,
            ];
            if let Contribution::Command(command) = contribution
                && !from_outside.contains(&command.id.as_str())
            {
                let condition = command.condition.as_deref().unwrap_or_default();
                let of_the_terminal = condition.split(" && ").next();
                assert_eq!(of_the_terminal, Some(KEYS), "{}", command.id);
            }
        }
    }
}

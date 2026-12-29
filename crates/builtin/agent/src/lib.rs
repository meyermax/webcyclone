//! Built-in plugin: Claude Code in a tab of the terminal, with the skill about the plugins of WebCyclone and its
//! control API (AG-18, docs/decisions/0111, 0112).
//!
//! Of our crates it depends only on `webcyclone-plugin-api` (AR-3): the command line comes from the service
//! `plugins.agent-session` of the core, which writes the folder of the plugin of the session — the skill, the pages
//! for agents, the bridge of MCP, the command `webcyclone` — and answers the command; the plugin runs it with
//! `terminals.run` in a tab of the terminal of the project. A build without this plugin or without the terminal
//! works (AR-1): the second says so.
//!
//! - The command [`START`] is in Find Action without keys. Only a person runs it: an agent of the control API and a
//!   plugin are refused (`core::PERSON_ONLY_COMMANDS`, decision 6 of docs/decisions/0111). Its argument [`PROMPT`],
//!   which the application gives when a person ports a plugin to Rust (docs/decisions/0130), is the first message of
//!   the session: Claude Code gets it right after the folder of the session, before the arguments of the person.
//! - [`OPEN`] (⌘Esc, and the item of the status bar) goes to the Claude Code that runs, or starts it; the same keys go
//!   back from the terminal to the editor. [`REFERENCE`] (⌥⌘K) writes the file and the selected lines into its prompt
//!   (L10, docs/decisions/0212). Which file the person is at goes to it by itself, by a hook of the folder of the session
//!   (`webcyclone_control_api::hook`), unless [`SHARE_SELECTION`] is off.
//! - [`ACTIONS`] lists what can be asked about the selected code (L35): a request goes into the prompt of the Claude Code
//!   that runs, and the person sends it; without one it begins a session. [`FIX_PROBLEM`] is the row of the list of
//!   Alt+Enter at a problem.
//! - [`inline::EDIT_HERE`] (⌘\\) asks what to change in the selected code, or what to write at the caret, and shows the
//!   difference before the file changes (L34).
//! - The window [`SESSIONS`] has the sessions of Claude Code in this project (L38, [`sessions`]): who works, who asks something,
//!   and the ones that are over. Enter goes to the tab of one, or goes on with it in a new tab.
//! - The settings [`CLAUDE_PATH`] and [`CLAUDE_ARGUMENTS`] name a program and its arguments: only a person changes
//!   them (`program`, docs/decisions/0102).
//! - What keeps Claude Code from starting is a card with what to do: a project that is not trusted, the control API
//!   off, `--safe-mode`, a folder the disk refused, a build without the terminal; and, heard from the end of the run,
//!   a program that is not there or that ended at once — an old Claude Code without `--plugin-dir` ([`watch`]).

// AR-3: no `unsafe`, so no `extern "C"`, and no path that crates/builtin/clippy.toml forbids; `forbid`
// cannot be undone by an `allow` below it (crates/app/tests/policy/disk.rs).
#![forbid(unsafe_code, clippy::disallowed_methods, clippy::disallowed_types)]

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use webcyclone_plugin_api::{
    BoxFuture, Handlers, Host, Plugin,
    background::BackgroundTask,
    background_handler::BackgroundHandler,
    command_handler::CommandHandler,
    commands::{Argument, Command, Parameter},
    diagnostics::Severity,
    dialogs::TextPrompt,
    errors::ApiError,
    icons::{ActionIcon, Icon},
    keymap::{KeyBinding, Platform},
    listeners::ProjectListener,
    manifest::{Contribution, Manifest, StringResource},
    menus::{Menu, MenuItem},
    notifications::{Notification, NotificationAction},
    pick_list_handler::PickListHandler,
    pick_lists::{PickAnchor, PickItem, PickList},
    processes::{EnvironmentVariable, Process},
    project::ProjectEvent,
    project_handler::ProjectHandler,
    search::CommandTarget,
    settings::Setting,
    status_bar::{Side, Status, StatusItem, StatusLevel},
    storage::Store,
    text::{Position, Range},
    texts::{Label, Message, MessageArgument},
    tool_window_handler::ToolWindowHandler,
    tool_windows::{
        ContentKind, Dock, FormContent, ListItem, TablePage, TableSort, ToolWindow,
        ToolWindowEvent, TreeNode, WindowAction,
    },
    values::{Value, ValueKind},
};

mod elsewhere;
pub mod inline;
mod others;
mod reference;
mod requests;
mod sessions;
mod watch;

use reference::reference;
use sessions::{Event, Session, Sessions};
use watch::{Ended, Watch};

/// Starts Claude Code in a new tab of the terminal of the project.
pub const START: &str = "agent.start-claude-code";
/// The argument of [`START`] with the first message of the session; without it the session begins empty.
pub const PROMPT: &str = "prompt";
/// Goes to the Claude Code that was started last and still runs, or starts one.
pub const OPEN: &str = "agent.open-claude-code";
/// Writes the file in front and its selected lines into the prompt of Claude Code: `@src/auth.ts#L1-99`.
pub const REFERENCE: &str = "agent.insert-reference";
/// Lists the agents that are on this computer (L39); a row runs [`START_OTHER`] with the name of one.
pub const AGENTS: &str = "agent.start-an-agent";
pub const START_OTHER: &str = "agent.start-other";
pub const NAME: &str = "agent";
/// Copies the settings of MCP for an agent that takes them from its own settings: a command of the application.
const COPY_SETTINGS: &str = "app.copy-mcp-settings";
/// Lists what can be asked about the code at hand (L35): the requests that are there, the ones of the person, and a field for
/// their words. A row runs [`ASK`] with the words.
pub const ACTIONS: &str = "agent.actions";
pub const ASK: &str = "agent.ask";
/// The argument of [`ASK`]: without it the field is shown. `{code}` in it is the place of the code.
pub const REQUEST: &str = "request";
/// Asks about an output of the terminal: [`TEXT`], as it is there (the plugin `terminal`).
pub const EXPLAIN_OUTPUT: &str = "agent.explain-output";
/// Claude Code was not there: it starts, and the person asks again.
pub const ASK_AGAIN: &str = "agent.ask-again";
const ASK_WORDS: &str = "agent.ask-words";
/// Says the words of the argument [`TEXT`] as they are: the notes of the person about the changes (L37, the plugin git).
pub const TELL: &str = "agent.tell";
/// The request to fix a problem of the code: its words and its line, from zero.
pub const FIX_PROBLEM: &str = "agent.fix-problem";
pub const PROBLEM: &str = "problem";
pub const LINE: &str = "line";
/// The requests of the person, `Title :: words`.
pub const REQUESTS: &str = "agent.requests";
/// Whether Claude Code hears with each message which file the person is at and what is selected there.
pub const SHARE_SELECTION: &str = "agent.share-selection";
/// The window with the sessions of Claude Code (L38).
pub const SESSIONS: &str = "agent.sessions";
pub const TOGGLE_SESSIONS: &str = "agent.toggle-sessions";
/// Starts Claude Code in a new working tree of the repository (LG-140): the plugin git makes the tree and opens it.
pub const START_IN_WORKTREE: &str = "agent.start-in-worktree";
const NEW_WORKTREE: &str = "git.new-worktree-for-an-agent";
/// The project that opens in the directory begins with a session ([`elsewhere`]): the plugin git says so of the new tree.
pub const BEGIN_IN: &str = "agent.begin-in-directory";
const DIRECTORY: &str = "directory";
/// These are about a row of it (`element`), else about the selected one.
pub const OPEN_SESSION: &str = "agent.open-session";
pub const FORGET_SESSION: &str = "agent.forget-session";
const ELEMENT: &str = "element";
/// A hook of a session says how it is (`webcyclone_control_api::hook`).
pub const SESSION_EVENT: &str = "agent.session-event";
const EVENT: &str = "event";
const SESSION: &str = "session";
const WORDS: &str = "words";
const TAB_NUMBER: &str = "tab";
/// Whether the window asks about each edit of Claude Code with its difference (L11), instead of the terminal.
pub const REVIEW_EDITS: &str = "agent.review-edits";
/// The button in the status bar.
pub const BUTTON: &str = "agent.claude";
/// The keys of the reference on macOS and elsewhere.
const OPEN_KEYS: (&str, &str) = ("cmd-escape", "ctrl-escape");
const REFERENCE_KEYS: (&str, &str) = ("alt-cmd-k", "ctrl-alt-k");
const EDIT_KEYS: (&str, &str) = ("cmd-\\", "ctrl-\\");
/// The program of Claude Code: a name looked for in the `PATH` of the shell, or an absolute path.
pub const CLAUDE_PATH: &str = "agent.claude-path";
/// What the program gets after the arguments of the session.
pub const CLAUDE_ARGUMENTS: &str = "agent.claude-arguments";
/// The program by default.
pub const CLAUDE: &str = "claude";
/// The name of the agent in the history of changes of the configuration (`WEBCYCLONE_AGENT`, `ctl --agent`).
pub const AGENT: &str = "claude-code";
/// The title of the tab.
pub const TAB: &str = "Claude Code";

/// The cards of what keeps Claude Code from starting.
pub const UNTRUSTED: &str = "agent.untrusted";
pub const NO_TERMINAL: &str = "agent.no-terminal";
pub const CONTROL_API_OFF: &str = "agent.control-api-off";
pub const SAFE_MODE: &str = "agent.safe-mode";
pub const NOT_WRITTEN: &str = "agent.not-written";
pub const NOT_FOUND: &str = "agent.not-found";
pub const ENDED: &str = "agent.ended";

/// The task that hears how the runs end.
const WATCH: &str = "agent.watch";
/// The task that writes the folder of the session and starts the run: a folder the system refused is written again
/// for up to minutes (docs/decisions/0114), longer than a command may take.
const STARTING: &str = "agent.starting";
/// The task of a project that has opened: whether it is to begin with a session.
const BEGIN: &str = "agent.begin";
/// The words of the plugin of the other project may come so much later than the project itself.
const LATE_MILLISECONDS: u32 = 2_000;
/// Commands of the core the cards offer.
const TRUST: &str = "app.trust-project";
const OPEN_SETTINGS: &str = "ui.open-settings";
const FOCUS_EDITOR: &str = "ui.focus-editor";
/// Commands of the terminal, for the run with this number.
const SHOW_RUN: &str = "terminal.show-run";
const TYPE_INTO_RUN: &str = "terminal.type-into-run";
const RING_RUN: &str = "terminal.ring-run";
const RUN: &str = "run";
const TEXT: &str = "text";

pub fn plugin(host: Host) -> Plugin {
    let agent = Arc::new(Agent {
        host,
        watch: Watch::default(),
        first: Mutex::default(),
        sessions: Sessions::default(),
        selected: Mutex::default(),
        editing: Mutex::default(),
    });
    Plugin {
        manifest: manifest(),
        handlers: Handlers {
            command_handler: Some(agent.clone()),
            pick_list_handler: Some(agent.clone()),
            tool_window_handler: Some(agent.clone()),
            project_handler: Some(agent.clone()),
            background_handler: Some(agent),
            ..Handlers::default()
        },
    }
}

fn manifest() -> Manifest {
    Manifest {
        id: "agent".into(),
        name_key: "plugin.name".into(),
        version: env!("CARGO_PKG_VERSION").into(),
        api_version: "0.4.0".into(),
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

fn contributions() -> Vec<Contribution> {
    let setting = |key: &str, kind, default, description: &str| -> Contribution {
        Setting {
            key: key.into(),
            kind,
            default,
            description_key: description.into(),
            choices: Vec::new(),
            // A program and its arguments: only a person names them (docs/decisions/0102).
            program: true,
        }
        .into()
    };
    let card = |id: &str, severity, text: &str, actions: Vec<NotificationAction>| -> Contribution {
        Notification {
            id: id.into(),
            severity,
            text_key: text.into(),
            actions,
        }
        .into()
    };
    let action = |title: &str, command: &str| NotificationAction {
        title_key: title.into(),
        command: command.into(),
    };
    let command = |id: &str, title: &str| -> Contribution {
        Command {
            id: id.into(),
            title_key: title.into(),
            condition: None,
            parameters: Vec::new(),
        }
        .into()
    };
    let parameter = |name: &str, kind, required| Parameter {
        name: name.into(),
        kind,
        required,
    };
    let of_a_row = |id: &str, title: &str| -> Contribution {
        Command {
            id: id.into(),
            title_key: title.into(),
            condition: None,
            parameters: vec![parameter(ELEMENT, ValueKind::Text, false)],
        }
        .into()
    };
    let keys = |command: &str, (macos, others): (&str, &str), context: &str| {
        let of = |keys: &str, platforms: Vec<Platform>| -> Contribution {
            KeyBinding {
                command: command.into(),
                keys: keys.into(),
                platforms,
                context: Some(context.into()),
            }
            .into()
        };
        let others = of(others, vec![Platform::Windows, Platform::Linux]);
        [of(macos, vec![Platform::Macos]), others]
    };
    let mut contributions = vec![
        // No keys by default: a person finds it in Find Action.
        Command {
            id: START.into(),
            title_key: "commands.start".into(),
            condition: None,
            parameters: vec![Parameter {
                name: PROMPT.into(),
                kind: ValueKind::Text,
                required: false,
            }],
        }
        .into(),
        setting(
            CLAUDE_PATH,
            ValueKind::Text,
            Value::Text(CLAUDE.into()),
            "settings.claude-path",
        ),
        setting(
            CLAUDE_ARGUMENTS,
            ValueKind::Texts,
            Value::Texts(Vec::new()),
            "settings.claude-arguments",
        ),
        BackgroundTask {
            id: WATCH.into(),
            at_start: false,
        }
        .into(),
        BackgroundTask {
            id: STARTING.into(),
            at_start: false,
        }
        .into(),
        BackgroundTask {
            id: BEGIN.into(),
            at_start: true,
        }
        .into(),
        // Of the trust that the person gives.
        ProjectListener {
            file_changes: false,
        }
        .into(),
        card(
            UNTRUSTED,
            Severity::Warning,
            "notifications.untrusted",
            // SEC-2: the one thing that makes it start.
            vec![action("notifications.trust", TRUST)],
        ),
        card(
            NO_TERMINAL,
            Severity::Error,
            "notifications.no-terminal",
            Vec::new(),
        ),
        card(
            CONTROL_API_OFF,
            Severity::Error,
            "notifications.control-api-off",
            vec![action("notifications.settings", OPEN_SETTINGS)],
        ),
        card(
            SAFE_MODE,
            Severity::Warning,
            "notifications.safe-mode",
            Vec::new(),
        ),
        card(
            NOT_WRITTEN,
            Severity::Error,
            "notifications.not-written",
            Vec::new(),
        ),
        card(
            NOT_FOUND,
            Severity::Error,
            "notifications.not-found",
            vec![action("notifications.settings", OPEN_SETTINGS)],
        ),
        card(ENDED, Severity::Warning, "notifications.ended", Vec::new()),
        // L10 (docs/decisions/0212).
        command(OPEN, "commands.open"),
        command(REFERENCE, "commands.insert-reference"),
        Setting {
            key: SHARE_SELECTION.into(),
            kind: ValueKind::Boolean,
            default: Value::Boolean(true),
            description_key: "settings.share-selection".into(),
            choices: Vec::new(),
            program: false,
        }
        .into(),
        // L11 (docs/decisions/0212).
        Setting {
            key: REVIEW_EDITS.into(),
            kind: ValueKind::Boolean,
            default: Value::Boolean(false),
            description_key: "settings.review-edits".into(),
            choices: Vec::new(),
            program: false,
        }
        .into(),
        // L39 (docs/decisions/0212).
        command(AGENTS, "commands.agents"),
        PickList {
            id: AGENTS.into(),
            title_key: "agents.title".into(),
            placeholder_key: None,
        }
        .into(),
        Command {
            id: START_OTHER.into(),
            title_key: "commands.start-other".into(),
            condition: None,
            parameters: vec![Parameter {
                name: NAME.into(),
                kind: ValueKind::Text,
                required: true,
            }],
        }
        .into(),
        Process {
            id: others::PROCESS.into(),
        }
        .into(),
        // L38 (docs/decisions/0212).
        command(TOGGLE_SESSIONS, "sessions.title"),
        command(START_IN_WORKTREE, "commands.start-in-worktree"),
        Command {
            id: BEGIN_IN.into(),
            title_key: "commands.begin-in-directory".into(),
            condition: None,
            parameters: vec![parameter(DIRECTORY, ValueKind::Text, true)],
        }
        .into(),
        of_a_row(OPEN_SESSION, "commands.open-session"),
        of_a_row(FORGET_SESSION, "commands.forget-session"),
        Command {
            id: SESSION_EVENT.into(),
            title_key: "commands.session-event".into(),
            condition: None,
            parameters: vec![
                parameter(EVENT, ValueKind::Text, true),
                parameter(SESSION, ValueKind::Text, true),
                parameter(WORDS, ValueKind::Text, false),
                parameter(TAB_NUMBER, ValueKind::Integer, false),
            ],
        }
        .into(),
        ToolWindow {
            id: SESSIONS.into(),
            title_key: "sessions.title".into(),
            location: Dock::Right,
            icon: Some(Icon::Action(ActionIcon::Run)),
            toggle_command: TOGGLE_SESSIONS.into(),
            content: ContentKind::List,
            open_at_start: false,
            actions: vec![
                WindowAction {
                    command: START.into(),
                    icon: Icon::Action(ActionIcon::Add),
                },
                WindowAction {
                    command: START_IN_WORKTREE.into(),
                    icon: Icon::Action(ActionIcon::Branch),
                },
                WindowAction {
                    command: FORGET_SESSION.into(),
                    icon: Icon::Action(ActionIcon::Close),
                },
            ],
        }
        .into(),
        MenuItem {
            command: OPEN_SESSION.into(),
            menu: Menu::ToolWindow(SESSIONS.into()),
            group: 10,
            order: 10,
        }
        .into(),
        MenuItem {
            command: FORGET_SESSION.into(),
            menu: Menu::ToolWindow(SESSIONS.into()),
            group: 20,
            order: 10,
        }
        .into(),
        // L35 (docs/decisions/0212).
        command(ACTIONS, "commands.actions"),
        PickList {
            id: ACTIONS.into(),
            title_key: "requests.title".into(),
            placeholder_key: None,
        }
        .into(),
        Command {
            id: ASK.into(),
            title_key: "commands.ask".into(),
            condition: None,
            // The answer of the field comes as `text`.
            parameters: vec![
                parameter(REQUEST, ValueKind::Text, false),
                parameter(TEXT, ValueKind::Text, false),
            ],
        }
        .into(),
        Command {
            id: EXPLAIN_OUTPUT.into(),
            title_key: "commands.explain-output".into(),
            condition: None,
            parameters: vec![parameter(TEXT, ValueKind::Text, true)],
        }
        .into(),
        card(
            ASK_AGAIN,
            Severity::Information,
            "notifications.ask-again",
            Vec::new(),
        ),
        Command {
            id: TELL.into(),
            title_key: "commands.tell".into(),
            condition: None,
            parameters: vec![parameter(TEXT, ValueKind::Text, true)],
        }
        .into(),
        TextPrompt {
            id: ASK_WORDS.into(),
            title_key: "requests.ask-title".into(),
            placeholder_key: Some("requests.ask-placeholder".into()),
            command: ASK.into(),
        }
        .into(),
        Command {
            id: FIX_PROBLEM.into(),
            title_key: "commands.fix-problem".into(),
            condition: None,
            parameters: vec![
                Parameter {
                    name: PROBLEM.into(),
                    kind: ValueKind::Text,
                    required: true,
                },
                Parameter {
                    name: LINE.into(),
                    kind: ValueKind::Integer,
                    required: true,
                },
            ],
        }
        .into(),
        MenuItem {
            command: ACTIONS.into(),
            menu: Menu::Editor,
            group: 5,
            order: 10,
        }
        .into(),
        Setting {
            key: REQUESTS.into(),
            kind: ValueKind::Texts,
            default: Value::Texts(Vec::new()),
            description_key: "settings.requests".into(),
            choices: Vec::new(),
            program: false,
        }
        .into(),
        StatusItem {
            id: BUTTON.into(),
            side: Side::Right,
            order: 95,
            initial: Some(button(false)),
        }
        .into(),
    ];
    contributions.extend(keys(OPEN, OPEN_KEYS, "main-window && !terminal"));
    // From the terminal the same keys go back.
    contributions.extend(keys(FOCUS_EDITOR, OPEN_KEYS, "terminal"));
    contributions.extend(keys(REFERENCE, REFERENCE_KEYS, "editor && !terminal"));
    // L34 (docs/decisions/0212).
    contributions.extend(inline::contributions());
    contributions.extend(keys(inline::EDIT_HERE, EDIT_KEYS, "editor && !terminal"));
    contributions
}

struct Agent {
    host: Host,
    watch: Watch,
    /// The arguments of the next start before the ones of the person: the first message of the session, or which session goes
    /// on.
    first: Mutex<Vec<String>>,
    sessions: Sessions,
    /// The selected row of the window of the sessions.
    selected: Mutex<Option<String>>,
    /// The code that the person asked to change (L34).
    editing: Mutex<inline::Editing>,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Agent {
    /// The program and the arguments of the settings: an empty program is the one by default.
    fn settings(&self) -> (String, Vec<String>) {
        let get = |key: &str| self.host.settings.get(key.into()).ok();
        let program = match get(CLAUDE_PATH) {
            Some(Value::Text(text)) if !text.trim().is_empty() => text.trim().to_owned(),
            _ => CLAUDE.to_owned(),
        };
        let arguments = match get(CLAUDE_ARGUMENTS) {
            Some(Value::Texts(arguments)) => arguments,
            _ => Vec::new(),
        };
        (program, arguments)
    }

    /// Starts Claude Code in a new tab; what keeps it from starting is a card, and the command has done its part. The
    /// folder and the run come from a background task: a folder the system refused is written again first
    /// (docs/decisions/0114).
    async fn start(&self, prompt: Option<String>) -> Result<(), ApiError> {
        self.start_with(prompt.into_iter().collect())
    }

    fn start_with(&self, first: Vec<String>) -> Result<(), ApiError> {
        // SEC-2: the core refuses the run too (`terminals.untrusted`); asked first, nothing is written for it.
        if !self.host.project.is_trusted() {
            return self.tell(UNTRUSTED, Vec::new());
        }
        *lock(&self.first) = first;
        self.host.background.start(STARTING.into())
    }

    /// The project has opened: it begins with a session when one was asked for in its directory. Until the person trusts it
    /// the card says why nothing starts, and [`ProjectHandler`] goes on.
    async fn begin(&self) -> Result<(), ApiError> {
        let root = self.host.project.root().await;
        if !elsewhere::is_wanted(&root) {
            self.host.background.sleep(LATE_MILLISECONDS).await;
        }
        match self.host.project.is_trusted() {
            true if elsewhere::take(&root) => self.start_with(Vec::new()),
            false if elsewhere::is_wanted(&root) => self.tell(UNTRUSTED, Vec::new()),
            _ => Ok(()),
        }
    }

    /// Goes to the Claude Code that runs, or starts one.
    async fn open(&self) -> Result<(), ApiError> {
        match self.watch.last() {
            Some(run) => self.show_run(run),
            None => self.start(None).await,
        }
    }

    /// The words go into the prompt of the Claude Code that runs, where the person sends them; without one they are the
    /// first message of a new session.
    async fn say(&self, words: String) -> Result<(), ApiError> {
        let Some(run) = self.watch.last() else {
            return self.start(Some(words)).await;
        };
        let arguments = vec![
            Argument::new(RUN, Value::Integer(run.into())),
            Argument::new(TEXT, words),
        ];
        self.host.commands.execute(TYPE_INTO_RUN.into(), arguments)
    }

    /// Asks about the code at hand; without a file in front the words go as they are.
    async fn ask(&self, words: &str) -> Result<(), ApiError> {
        let code = self
            .host
            .documents
            .active()
            .map(|active| requests::code_at(&active.path, active.selection, active.caret));
        self.say(requests::filled(words, &code.unwrap_or_default()))
            .await
    }

    /// An output may have passwords in it, and other programs see the arguments of a program: it goes only to the session that
    /// runs. Without one it is started, and the person asks again.
    async fn explain(&self, output: &str) -> Result<(), ApiError> {
        if self.watch.last().is_some() {
            return self.say(requests::explain_output(output)).await;
        }
        if self.host.project.is_trusted() {
            self.tell(ASK_AGAIN, Vec::new())?;
        }
        self.start(None).await
    }

    async fn fix(&self, problem: &str, line: u32) -> Result<(), ApiError> {
        let Some(active) = self.host.documents.active() else {
            return Ok(());
        };
        let at = Position::new(line, 0);
        let code = requests::code_at(&active.path, Range::at(at), at);
        self.say(requests::fix(problem, &code)).await
    }

    /// The agents of this computer, Claude Code first, and what connects any other one.
    async fn agents(&self) -> Vec<PickItem> {
        let row = |label: Label, command: &str, agent: Option<&str>| PickItem {
            label,
            detail: None,
            icon: None,
            group_key: None,
            pinned: false,
            command: CommandTarget {
                command: command.into(),
                arguments: agent
                    .into_iter()
                    .map(|agent| Argument::new(NAME, agent))
                    .collect(),
            },
        };
        let mut rows = vec![row(Label::Data(TAB.into()), START, None)];
        let installed = others::installed(&*self.host.processes).await.into_iter();
        rows.extend(
            installed
                .map(|known| row(Label::Data(known.title.into()), START_OTHER, Some(known.id))),
        );
        let copy = Label::Message(Message::new("agents.copy-settings"));
        rows.push(row(copy, COPY_SETTINGS, None));
        rows
    }

    /// Starts an agent in a tab, connected to this WebCyclone when its program takes that for one session. Its tab says how it
    /// ends.
    async fn start_other(&self, name: &str) -> Result<(), ApiError> {
        let Some(known) = others::KNOWN.into_iter().find(|known| known.id == name) else {
            return Ok(());
        };
        if !self.host.project.is_trusted() {
            return self.tell(UNTRUSTED, Vec::new());
        }
        let plugins = &self.host.plugins;
        let command = plugins.agent_session(known.id.into(), known.program.into(), Vec::new());
        let command = match command.await {
            Ok(command) => command,
            Err(error) => return self.refused(error),
        };
        match self.host.terminals.run(known.title.into(), command).await {
            Ok(_) => Ok(()),
            Err(error) => self.refused(error),
        }
    }

    /// The rows of the list: what is there, what the person wrote, the field.
    fn actions(&self) -> Vec<PickItem> {
        let row = |label: Label, words: Option<String>| PickItem {
            label,
            detail: None,
            icon: None,
            group_key: None,
            pinned: false,
            command: CommandTarget {
                command: ASK.into(),
                arguments: words
                    .into_iter()
                    .map(|words| Argument::new(REQUEST, words))
                    .collect(),
            },
        };
        let known = requests::KNOWN.iter().map(|known| {
            let title = Label::Message(Message::new(known.title));
            row(title, Some(known.words.to_owned()))
        });
        let own = match self.host.settings.get(REQUESTS.into()) {
            Ok(Value::Texts(own)) => own,
            _ => Vec::new(),
        };
        let own = own.iter().filter_map(|written| requests::own(written));
        let own = own.map(|(title, words)| row(Label::Data(title), Some(words)));
        let words = row(Label::Message(Message::new("requests.ask")), None);
        known.chain(own).chain([words]).collect()
    }

    /// Writes where the person is into the prompt of the Claude Code that runs. Without one it is started: what is
    /// written before it reads the keys could be lost.
    async fn insert_reference(&self) -> Result<(), ApiError> {
        let Some(run) = self.watch.last() else {
            return self.start(None).await;
        };
        let Some(active) = self.host.documents.active() else {
            return Ok(());
        };
        let arguments = vec![
            Argument::new(RUN, Value::Integer(run.into())),
            Argument::new(TEXT, reference(&active.path, active.selection)),
        ];
        self.host.commands.execute(TYPE_INTO_RUN.into(), arguments)
    }

    /// Writes the folder of the session and runs Claude Code with it in a new tab: the first message of the session,
    /// when the command gave one, before the arguments of the person — right after the folder of the session, where
    /// no option of the person can take it for its value.
    async fn start_now(&self) -> Result<(), ApiError> {
        let (program, person) = self.settings();
        let first = std::mem::take(&mut *lock(&self.first));
        let arguments: Vec<String> = first.into_iter().chain(person).collect();
        let command = self
            .host
            .plugins
            .agent_session(AGENT.into(), program.clone(), arguments)
            .await;
        let mut command = match command {
            Ok(command) => command,
            Err(error) => return self.refused(error),
        };
        // The hooks of the session give it back: so its row knows the way to its tab.
        let tab = self.sessions.new_tab();
        command.environment.push(EnvironmentVariable {
            name: sessions::VARIABLE.into(),
            value: Some(tab.to_string()),
        });
        match self.host.terminals.run(TAB.into(), command).await {
            Ok(run) => {
                self.sessions.runs(tab, run);
                if self.watch.started(run, program) {
                    self.host.background.start(WATCH.into())?;
                }
                Ok(())
            }
            Err(error) => self.refused(error),
        }
    }

    /// The storage of the project knows the sessions of the runs of WebCyclone before.
    fn remember_the_sessions(&self) {
        if !self.sessions.is_new() {
            return;
        }
        let storage = &self.host.storage;
        let keys = storage.keys(Store::Project, sessions::KEPT.into());
        let kept = keys.unwrap_or_default().into_iter().filter_map(|key| {
            let written = storage.get(Store::Project, key.clone()).ok()??;
            Some((key, written))
        });
        self.sessions.remember(kept);
    }

    fn sessions_changed(&self, changes: Vec<sessions::Change>) {
        for (key, value) in changes {
            // Without its storage the list lasts until the project closes.
            let _ = self.host.storage.set(Store::Project, key, value);
        }
        let _ = self.host.tool_windows.refresh(SESSIONS.into(), None);
        let asks = self.sessions.list();
        let asks = asks.iter().any(|one| one.state == Event::Asks);
        let _ = self
            .host
            .status_bar
            .update(BUTTON.into(), Some(button(asks)));
    }

    /// A session that asks something or is done rings in its tab: a person who is in another window hears of it from the
    /// system (U40). By itself Claude Code rings only when its own settings say so.
    fn ring(&self, event: Event, session: &str) {
        let run = self.sessions.get(session).and_then(|session| session.run);
        if let (Event::Asks | Event::Waits, Some(run)) = (event, run) {
            let arguments = vec![
                Argument::new(RUN, Value::Integer(run.into())),
                Argument::new(TEXT, TAB.to_owned()),
            ];
            // Without the terminal there is no tab either.
            let _ = self.host.commands.execute(RING_RUN.into(), arguments);
        }
    }

    /// Goes to the tab of the session, or goes on with one that is over.
    fn open_session(&self, id: &str) -> Result<(), ApiError> {
        match self.sessions.get(id) {
            Some(Session { run: Some(run), .. }) => self.show_run(run),
            // Its id is a UUID ([`sessions::is_an_id`]): no option of Claude Code.
            Some(session) => self.start_with(vec!["--resume".into(), session.id]),
            None => Ok(()),
        }
    }

    fn show_run(&self, run: u32) -> Result<(), ApiError> {
        let arguments = vec![Argument::new(RUN, Value::Integer(run.into()))];
        self.host.commands.execute(SHOW_RUN.into(), arguments)
    }

    /// A refusal of the core, as a card when the person can do something about it.
    fn refused(&self, error: ApiError) -> Result<(), ApiError> {
        match error.code.as_str() {
            "terminals.untrusted" => self.tell(UNTRUSTED, Vec::new()),
            "terminals.no-provider" => self.tell(NO_TERMINAL, Vec::new()),
            "agent.control-api-off" => self.tell(CONTROL_API_OFF, Vec::new()),
            "control.safe-mode" => self.tell(SAFE_MODE, Vec::new()),
            "agent.session-not-written" => self.tell(
                NOT_WRITTEN,
                vec![("message", error.message), ("fix", error.fix)],
            ),
            _ => Err(error),
        }
    }

    fn tell(&self, card: &str, arguments: Vec<(&str, String)>) -> Result<(), ApiError> {
        let arguments = arguments
            .into_iter()
            .map(|(name, value)| MessageArgument {
                name: name.into(),
                value,
            })
            .collect();
        self.host.notifications.show(card.into(), arguments)
    }

    /// A run that ended at once: a card with what to do.
    fn ended(&self, ended: Ended) {
        let told = match ended {
            Ended::NotFound(program) => self.tell(NOT_FOUND, vec![("program", program)]),
            Ended::AtOnce(code) => self.tell(ENDED, vec![("code", code.to_string())]),
        };
        // The card is gone with the project: nothing to tell then.
        let _ = told;
    }
}

impl CommandHandler for Agent {
    fn run(&self, command: String, args: Vec<Argument>) -> BoxFuture<'_, Result<(), ApiError>> {
        Box::pin(async move {
            let text = |name: &str| {
                let argument = args.iter().find(|argument| argument.name == name)?;
                match &argument.value {
                    Value::Text(text) if !text.trim().is_empty() => Some(text.clone()),
                    _ => None,
                }
            };
            let number = |name: &str| {
                args.iter().find_map(|argument| match argument.value {
                    Value::Integer(number) if argument.name == name => u32::try_from(number).ok(),
                    _ => None,
                })
            };
            let line = number(LINE);
            let row = || text(ELEMENT).or_else(|| lock(&self.selected).clone());
            let prompt = text(PROMPT);
            if let Some(done) = self.edit_command(&command, text(TEXT)).await {
                return done;
            }
            match command.as_str() {
                START => self.start(prompt).await,
                OPEN => self.open().await,
                REFERENCE => self.insert_reference().await,
                AGENTS => {
                    let lists = &self.host.pick_lists;
                    lists.show(AGENTS.into(), None, PickAnchor::Center)
                }
                START_OTHER => match text(NAME) {
                    Some(name) => self.start_other(&name).await,
                    None => Ok(()),
                },
                ACTIONS => {
                    let lists = &self.host.pick_lists;
                    lists.show(ACTIONS.into(), None, PickAnchor::Center)
                }
                // The answer of the field comes as `text`.
                ASK => match text(REQUEST).or_else(|| text(TEXT)) {
                    Some(words) => self.ask(&words).await,
                    None if args.iter().any(|argument| argument.name == TEXT) => Ok(()),
                    None => {
                        let dialogs = &self.host.dialogs;
                        dialogs.ask_text(ASK_WORDS.into(), String::new(), None, Vec::new())
                    }
                },
                EXPLAIN_OUTPUT => match text(TEXT) {
                    Some(output) => self.explain(&output).await,
                    None => Ok(()),
                },
                TELL => match text(TEXT) {
                    Some(words) => self.say(words).await,
                    None => Ok(()),
                },
                FIX_PROBLEM => match text(PROBLEM).zip(line) {
                    Some((problem, line)) => self.fix(&problem, line).await,
                    None => Ok(()),
                },
                TOGGLE_SESSIONS => self.host.tool_windows.toggle(SESSIONS.into()),
                START_IN_WORKTREE => {
                    let commands = &self.host.commands;
                    commands.execute(NEW_WORKTREE.into(), Vec::new())
                }
                BEGIN_IN => {
                    if let Some(directory) = text(DIRECTORY) {
                        elsewhere::want(&directory);
                    }
                    Ok(())
                }
                OPEN_SESSION => {
                    self.remember_the_sessions();
                    row().map_or(Ok(()), |id| self.open_session(&id))
                }
                FORGET_SESSION => {
                    self.remember_the_sessions();
                    if let Some(id) = row() {
                        self.sessions_changed(self.sessions.forget(&id));
                    }
                    Ok(())
                }
                SESSION_EVENT => {
                    let event = text(EVENT).and_then(|event| Event::of(&event));
                    if let (Some(event), Some(session)) = (event, text(SESSION)) {
                        self.remember_the_sessions();
                        let words = text(WORDS).unwrap_or_default();
                        let tab = number(TAB_NUMBER);
                        self.sessions_changed(self.sessions.heard(event, &session, tab, &words));
                        self.ring(event, &session);
                    }
                    Ok(())
                }
                _ => Err(unexpected("command", &command)),
            }
        })
    }
}

impl PickListHandler for Agent {
    fn items(
        &self,
        list: String,
        _context: Option<String>,
    ) -> BoxFuture<'_, Result<Vec<PickItem>, ApiError>> {
        Box::pin(async move {
            match list.as_str() {
                ACTIONS => Ok(self.actions()),
                AGENTS => Ok(self.agents().await),
                _ => Err(unexpected("pick list", &list)),
            }
        })
    }
}

/// The button of the status bar says when a session asks the person something.
fn button(asks: bool) -> Status {
    let (text, tooltip, level, command) = match asks {
        true => (
            "status.asks",
            "status.asks-tooltip",
            StatusLevel::Warning,
            TOGGLE_SESSIONS,
        ),
        false => (
            "status.claude",
            "status.claude-tooltip",
            StatusLevel::Normal,
            OPEN,
        ),
    };
    Status {
        text: Message::new(text),
        tooltip: Some(Message::new(tooltip)),
        level,
        command: Some(command.into()),
        icon: None,
    }
}

fn row_of(session: Session) -> ListItem {
    let (words, icon) = match session.state {
        Event::Started => ("sessions.started", ActionIcon::Terminal),
        Event::Works | Event::GoesOn => ("sessions.works", ActionIcon::Run),
        Event::Asks => ("sessions.asks", ActionIcon::Locked),
        Event::Waits => ("sessions.waits", ActionIcon::Terminal),
        // Enter begins it again.
        Event::Ended => ("sessions.ended", ActionIcon::Refresh),
    };
    let title = match session.title.is_empty() {
        true => TAB.to_owned(),
        false => session.title,
    };
    let label = Message::new(words).with("title", title);
    ListItem {
        id: session.id,
        label: Label::Message(label),
        matches: Vec::new(),
        detail: None,
        icon: Some(Icon::Action(icon)),
        check: None,
    }
}

fn no_content(window: &str) -> ApiError {
    unexpected("content of the tool window", window)
}

impl ToolWindowHandler for Agent {
    fn tree_children(
        &self,
        window: String,
        _parent: Option<String>,
    ) -> BoxFuture<'_, Result<Vec<TreeNode>, ApiError>> {
        Box::pin(std::future::ready(Err(no_content(&window))))
    }

    fn list_items(&self, _window: String) -> BoxFuture<'_, Result<Vec<ListItem>, ApiError>> {
        Box::pin(async move {
            self.remember_the_sessions();
            let mut rows: Vec<ListItem> = self.sessions.list().into_iter().map(row_of).collect();
            if rows.is_empty() {
                let label = Label::Message(Message::new("sessions.none"));
                rows.push(ListItem {
                    id: "none".into(),
                    label,
                    matches: Vec::new(),
                    detail: None,
                    icon: None,
                    check: None,
                });
            }
            Ok(rows)
        })
    }

    fn text(&self, window: String) -> BoxFuture<'_, Result<String, ApiError>> {
        Box::pin(std::future::ready(Err(no_content(&window))))
    }

    fn table_rows(
        &self,
        window: String,
        _sort: Option<TableSort>,
        _first: u32,
        _count: u32,
    ) -> BoxFuture<'_, Result<TablePage, ApiError>> {
        Box::pin(std::future::ready(Err(no_content(&window))))
    }

    fn form(&self, window: String) -> BoxFuture<'_, Result<FormContent, ApiError>> {
        Box::pin(std::future::ready(Err(no_content(&window))))
    }

    fn event(&self, _: String, event: ToolWindowEvent) -> BoxFuture<'_, Result<(), ApiError>> {
        Box::pin(async move {
            match event {
                ToolWindowEvent::Selected(id) => {
                    *lock(&self.selected) = Some(id);
                    Ok(())
                }
                ToolWindowEvent::Activated(id) => self.open_session(&id),
                _ => Ok(()),
            }
        })
    }
}

impl ProjectHandler for Agent {
    fn event(&self, event: ProjectEvent) -> BoxFuture<'_, Result<(), ApiError>> {
        Box::pin(async move {
            if event != ProjectEvent::TrustChanged(true) {
                return Ok(());
            }
            let root = self.host.project.root().await;
            match elsewhere::take(&root) {
                true => self.start_with(Vec::new()),
                false => Ok(()),
            }
        })
    }
}

impl BackgroundHandler for Agent {
    fn run(&self, task: String) -> BoxFuture<'_, Result<(), ApiError>> {
        Box::pin(async move {
            match task.as_str() {
                WATCH => {
                    let over = |run| {
                        if self.sessions.is_over(run) {
                            self.sessions_changed(Vec::new());
                        }
                    };
                    let told = |ended| self.ended(ended);
                    self.watch.work(&self.host, over, told).await
                }
                STARTING => self.start_now().await,
                inline::TASK => self.edit_now().await,
                BEGIN => self.begin().await,
                _ => Err(unexpected("background task", &task)),
            }
        })
    }
}

/// The core calls only what the manifest contributes, so this is a defect of the plugin.
fn unexpected(what: &str, id: &str) -> ApiError {
    ApiError {
        code: "agent.unexpected-call".into(),
        place: format!("plugin agent, {what} {id}"),
        message: "the plugin has nothing for this call".into(),
        expected: "a call for a contribution of the manifest".into(),
        fix: "make the manifest and the handlers of the plugin agree".into(),
        source: None,
    }
}

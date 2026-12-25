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
//! - The settings [`CLAUDE_PATH`] and [`CLAUDE_ARGUMENTS`] name a program and its arguments: only a person changes
//!   them (`program`, docs/decisions/0102).
//! - What keeps Claude Code from starting is a card with what to do: a project that is not trusted, the control API
//!   off, `--safe-mode`, a folder the disk refused, a build without the terminal; and, heard from the end of the run,
//!   a program that is not there or that ended at once — an old Claude Code without `--plugin-dir` ([`watch`]).

// AR-3: no `unsafe`, so no `extern "C"`, and no path that crates/builtin/clippy.toml forbids; `forbid`
// cannot be undone by an `allow` below it (crates/app/tests/policy/disk.rs).
#![forbid(unsafe_code, clippy::disallowed_methods, clippy::disallowed_types)]

use std::sync::Arc;

use webcyclone_plugin_api::{
    BoxFuture, Handlers, Host, Plugin,
    background::BackgroundTask,
    background_handler::BackgroundHandler,
    command_handler::CommandHandler,
    commands::{Argument, Command, Parameter},
    diagnostics::Severity,
    errors::ApiError,
    keymap::{KeyBinding, Platform},
    manifest::{Contribution, Manifest, StringResource},
    notifications::{Notification, NotificationAction},
    settings::Setting,
    status_bar::{Side, Status, StatusItem, StatusLevel},
    texts::{Message, MessageArgument},
    values::{Value, ValueKind},
};

mod reference;
mod watch;

use reference::reference;
use watch::{Ended, Watch};

/// Starts Claude Code in a new tab of the terminal of the project.
pub const START: &str = "agent.start-claude-code";
/// The argument of [`START`] with the first message of the session; without it the session begins empty.
pub const PROMPT: &str = "prompt";
/// Goes to the Claude Code that was started last and still runs, or starts one.
pub const OPEN: &str = "agent.open-claude-code";
/// Writes the file in front and its selected lines into the prompt of Claude Code: `@src/auth.ts#L1-99`.
pub const REFERENCE: &str = "agent.insert-reference";
/// Whether Claude Code hears with each message which file the person is at and what is selected there.
pub const SHARE_SELECTION: &str = "agent.share-selection";
/// The button in the status bar.
pub const BUTTON: &str = "agent.claude";
/// The keys of the reference on macOS and elsewhere.
const OPEN_KEYS: (&str, &str) = ("cmd-escape", "ctrl-escape");
const REFERENCE_KEYS: (&str, &str) = ("alt-cmd-k", "ctrl-alt-k");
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
/// Commands of the core the cards offer.
const TRUST: &str = "app.trust-project";
const OPEN_SETTINGS: &str = "ui.open-settings";
const FOCUS_EDITOR: &str = "ui.focus-editor";
/// Commands of the terminal, for the run with this number.
const SHOW_RUN: &str = "terminal.show-run";
const TYPE_INTO_RUN: &str = "terminal.type-into-run";
const RUN: &str = "run";
const TEXT: &str = "text";

pub fn plugin(host: Host) -> Plugin {
    let agent = Arc::new(Agent {
        host,
        watch: Watch::default(),
        prompt: std::sync::Mutex::default(),
    });
    Plugin {
        manifest: manifest(),
        handlers: Handlers {
            command_handler: Some(agent.clone()),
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
        StatusItem {
            id: BUTTON.into(),
            side: Side::Right,
            order: 95,
            initial: Some(Status {
                text: Message::new("status.claude"),
                tooltip: Some(Message::new("status.claude-tooltip")),
                level: StatusLevel::Normal,
                command: Some(OPEN.into()),
                icon: None,
            }),
        }
        .into(),
    ];
    contributions.extend(keys(OPEN, OPEN_KEYS, "main-window && !terminal"));
    // From the terminal the same keys go back.
    contributions.extend(keys(FOCUS_EDITOR, OPEN_KEYS, "terminal"));
    contributions.extend(keys(REFERENCE, REFERENCE_KEYS, "editor && !terminal"));
    contributions
}

struct Agent {
    host: Host,
    watch: Watch,
    /// The first message of the session the next start begins, when its command had one.
    prompt: std::sync::Mutex<Option<String>>,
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
        // SEC-2: the core refuses the run too (`terminals.untrusted`); asked first, nothing is written for it.
        if !self.host.project.is_trusted() {
            return self.tell(UNTRUSTED, Vec::new());
        }
        *self
            .prompt
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = prompt;
        self.host.background.start(STARTING.into())
    }

    /// Goes to the Claude Code that runs, or starts one.
    async fn open(&self) -> Result<(), ApiError> {
        match self.watch.last() {
            Some(run) => self.host.commands.execute(
                SHOW_RUN.into(),
                vec![Argument::new(RUN, Value::Integer(run.into()))],
            ),
            None => self.start(None).await,
        }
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
        let prompt = self
            .prompt
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .take();
        let arguments: Vec<String> = prompt.into_iter().chain(person).collect();
        let command = self
            .host
            .plugins
            .agent_session(AGENT.into(), program.clone(), arguments)
            .await;
        let command = match command {
            Ok(command) => command,
            Err(error) => return self.refused(error),
        };
        match self.host.terminals.run(TAB.into(), command).await {
            Ok(run) => {
                if self.watch.started(run, program) {
                    self.host.background.start(WATCH.into())?;
                }
                Ok(())
            }
            Err(error) => self.refused(error),
        }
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
            let prompt = args.into_iter().find_map(|arg| match arg.value {
                Value::Text(text) if arg.name == PROMPT && !text.trim().is_empty() => Some(text),
                _ => None,
            });
            match command.as_str() {
                START => self.start(prompt).await,
                OPEN => self.open().await,
                REFERENCE => self.insert_reference().await,
                _ => Err(unexpected("command", &command)),
            }
        })
    }
}

impl BackgroundHandler for Agent {
    fn run(&self, task: String) -> BoxFuture<'_, Result<(), ApiError>> {
        Box::pin(async move {
            match task.as_str() {
                WATCH => self.watch.work(&self.host, |ended| self.ended(ended)).await,
                STARTING => self.start_now().await,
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

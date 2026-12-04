//! Three small built-in plugins on the points of the contract 0.3.0: the examples of
//! `crates/plugin_api/GUIDE.md`. A test checks that the code in the guide is the code here.
//!
//! - `minigit`: version control for the core, a view of the log and a tab of a difference that it draws
//!   itself, the list of branches and the field of a new branch;
//! - `miniterm`: the terminal for the other plugins, a window that takes the keys, links;
//! - `mininpm`: runs a script in the terminal of another plugin, through the core.
//!
//! Like a crate in `crates/builtin` each sees nothing but the plugin API (AR-3). The views themselves are
//! Rust code of `webcyclone-view-api`, not of the contract.

use std::sync::{Arc, Mutex};

use webcyclone_plugin_api::{
    BoxFuture, Handlers, Host, Plugin,
    command_handler::CommandHandler,
    commands::{Argument, Command, Parameter},
    dialogs::TextPrompt,
    errors::ApiError,
    icons::{ActionIcon, Icon},
    keymap::KeyBinding,
    manifest::{Contribution, Manifest, StringResource},
    native_views::EditorView,
    pick_list_handler::PickListHandler,
    pick_lists::{PickAnchor, PickItem, PickList},
    processes::{Process, ProcessCommand, TerminalSize},
    search::CommandTarget,
    status_bar::{Side, Status, StatusItem, StatusLevel},
    terminal_handler::TerminalHandler,
    terminals::TerminalProvider,
    text::{Position, Range},
    texts::{Label, Message},
    tool_windows::{ContentKind, Dock, NativeContent, ToolWindow, WindowAction},
    values::{Value, ValueKind},
    vcs::{Annotation, FileBase, FileState, FileStatus, VcsEvent, VcsProvider},
    vcs_handler::VcsHandler,
};

const LOG: &str = "minigit.log";
const TOGGLE_LOG: &str = "minigit.toggle-log";
const REFRESH: &str = "minigit.refresh";
const DIFF: &str = "minigit.diff";
const PROVIDER: &str = "minigit.git";
const SHOW_COMMIT: &str = "minigit.show-commit";
const SHOW_DIFF: &str = "minigit.show-diff";
const BRANCH: &str = "minigit.branch";
const BRANCHES: &str = "minigit.branches";
const SHOW_BRANCHES: &str = "minigit.show-branches";
const BRANCH_ACTIONS: &str = "minigit.branch-actions";
const ASK_NEW_BRANCH: &str = "minigit.ask-new-branch";
const NEW_BRANCH: &str = "minigit.new-branch";
const CREATE_BRANCH: &str = "minigit.create-branch";
const CHECKOUT: &str = "minigit.checkout";

fn strings() -> Vec<StringResource> {
    vec![StringResource {
        locale: "en".into(),
        toml: include_str!("stage3.en.toml").into(),
    }]
}

fn manifest(id: &str, name_key: &str, contributions: Vec<Contribution>) -> Manifest {
    Manifest {
        id: id.into(),
        name_key: name_key.into(),
        version: env!("CARGO_PKG_VERSION").into(),
        api_version: "0.4.0".into(),
        contributions,
        strings: strings(),
        implementation: None,
        main: None,
        activation: Vec::new(),
        permissions: None,
    }
}

fn command(id: &str, title_key: &str, parameters: Vec<Parameter>) -> Contribution {
    Command {
        id: id.into(),
        title_key: title_key.into(),
        condition: None,
        parameters,
    }
    .into()
}

fn parameter(name: &str, kind: ValueKind, required: bool) -> Parameter {
    Parameter {
        name: name.into(),
        kind,
        required,
    }
}

fn text(arguments: &[Argument], name: &str) -> Option<String> {
    let argument = arguments.iter().find(|argument| argument.name == name)?;
    match &argument.value {
        Value::Text(text) => Some(text.clone()),
        _ => None,
    }
}

fn unexpected(call: &str) -> ApiError {
    ApiError {
        code: "sample.unexpected-call".into(),
        place: format!("call {call}"),
        message: "the plugin has nothing for this call".into(),
        expected: "a call for a contribution of the manifest".into(),
        fix: "make the manifest and the handlers of the plugin agree".into(),
        source: None,
    }
}

/// The version control of a repository in memory: the branch, the statuses, the bases.
pub fn git(host: Host) -> Plugin {
    let git = Arc::new(MiniGit {
        host,
        branches: Mutex::new(vec!["main".into(), "feature".into()]),
    });
    Plugin {
        manifest: manifest("minigit", "plugin.name", git_contributions()),
        handlers: Handlers {
            command_handler: Some(git.clone()),
            vcs_handler: Some(git.clone()),
            pick_list_handler: Some(git),
            ..Handlers::default()
        },
    }
}

fn git_contributions() -> Vec<Contribution> {
    let text = |name| parameter(name, ValueKind::Text, true);
    vec![
        command(TOGGLE_LOG, "commands.toggle-log", Vec::new()),
        command(REFRESH, "commands.refresh", Vec::new()),
        ToolWindow {
            id: LOG.into(),
            title_key: "tool_windows.log".into(),
            location: Dock::Bottom,
            icon: Some(Icon::Action(ActionIcon::Branch)),
            toggle_command: TOGGLE_LOG.into(),
            // The plugin draws it: the view of the log comes from `webcyclone-view-api`.
            content: ContentKind::Native(NativeContent { key_context: None }),
            open_at_start: false,
            actions: vec![WindowAction {
                command: REFRESH.into(),
                icon: Icon::Action(ActionIcon::Refresh),
            }],
        }
        .into(),
        EditorView { id: DIFF.into() }.into(),
        VcsProvider {
            id: PROVIDER.into(),
            annotation_command: Some(SHOW_COMMIT.into()),
            diff_command: Some(SHOW_DIFF.into()),
            ignored: [
                "*.lock",
                "objects/",
                "!objects/info/commit-graph",
                "!objects/info/commit-graphs/",
                "logs/",
                "!logs/refs/stash",
            ]
            .map(String::from)
            .into(),
        }
        .into(),
        command(
            SHOW_COMMIT,
            "commands.show-commit",
            vec![text("path"), text("revision")],
        ),
        command(
            SHOW_DIFF,
            "commands.show-diff",
            vec![text("path"), parameter("line", ValueKind::Integer, true)],
        ),
        StatusItem {
            id: BRANCH.into(),
            side: Side::Right,
            order: 5,
            initial: None,
        }
        .into(),
        PickList {
            id: BRANCHES.into(),
            title_key: "branches.title".into(),
            placeholder_key: Some("branches.filter".into()),
        }
        .into(),
        command(SHOW_BRANCHES, "commands.show-branches", Vec::new()),
        command(
            BRANCH_ACTIONS,
            "commands.branch-actions",
            vec![text("branch")],
        ),
        command(ASK_NEW_BRANCH, "commands.ask-new-branch", Vec::new()),
        TextPrompt {
            id: NEW_BRANCH.into(),
            title_key: "branches.new-title".into(),
            placeholder_key: Some("branches.new-name".into()),
            command: CREATE_BRANCH.into(),
        }
        .into(),
        command(
            CREATE_BRANCH,
            "commands.create-branch",
            vec![text("text"), parameter("from", ValueKind::Text, false)],
        ),
        command(CHECKOUT, "commands.checkout", vec![text("branch")]),
    ]
}

struct MiniGit {
    host: Host,
    branches: Mutex<Vec<String>>,
}

impl MiniGit {
    /// What a background task does after it read the repository on a thread of its own.
    fn refresh(&self) -> Result<(), ApiError> {
        self.host.vcs.watch(PROVIDER.into(), vec![".git".into()])?;
        let statuses = vec![
            FileStatus {
                path: "src/a.ts".into(),
                state: FileState::Modified,
            },
            FileStatus {
                path: "node_modules".into(),
                state: FileState::Ignored,
            },
        ];
        self.host.vcs.set_statuses(PROVIDER.into(), statuses)?;
        self.show_branch("main")
    }

    fn show_branch(&self, branch: &str) -> Result<(), ApiError> {
        let status = Status {
            text: Message::new("branches.current").with("branch", branch),
            tooltip: None,
            level: StatusLevel::Normal,
            command: Some(SHOW_BRANCHES.into()),
            icon: Some(Icon::Action(ActionIcon::Branch)),
        };
        self.host.status_bar.update(BRANCH.into(), Some(status))
    }

    fn create_branch(&self, arguments: &[Argument]) -> Result<(), ApiError> {
        let name = text(arguments, "text").unwrap_or_default();
        if name.trim().is_empty() {
            // Asked again, with what was typed and why it was not taken.
            let error = Some(Message::new("branches.empty"));
            return self
                .host
                .dialogs
                .ask_text(NEW_BRANCH.into(), name, error, arguments.to_vec());
        }
        self.branches.lock().unwrap().push(name.clone());
        self.show_branch(&name)
    }
}

impl CommandHandler for MiniGit {
    fn run(&self, command: String, args: Vec<Argument>) -> BoxFuture<'_, Result<(), ApiError>> {
        Box::pin(async move {
            let path = text(&args, "path").unwrap_or_default();
            match command.as_str() {
                TOGGLE_LOG => self.host.tool_windows.toggle(LOG.into()),
                REFRESH => self.refresh(),
                // The tab of a difference is one for a file and what it is compared with.
                SHOW_DIFF => {
                    self.host
                        .native_views
                        .open(DIFF.into(), format!("working:{path}"), true)
                }
                SHOW_COMMIT => {
                    let revision = text(&args, "revision").unwrap_or_default();
                    let key = format!("{revision}:{path}");
                    self.host.native_views.open(DIFF.into(), key, true)
                }
                SHOW_BRANCHES => self.host.pick_lists.show(
                    BRANCHES.into(),
                    None,
                    PickAnchor::StatusItem(BRANCH.into()),
                ),
                BRANCH_ACTIONS => self.host.pick_lists.show(
                    BRANCHES.into(),
                    text(&args, "branch"),
                    PickAnchor::StatusItem(BRANCH.into()),
                ),
                ASK_NEW_BRANCH => {
                    let prompt = NEW_BRANCH.into();
                    self.host
                        .dialogs
                        .ask_text(prompt, String::new(), None, Vec::new())
                }
                CREATE_BRANCH => self.create_branch(&args),
                CHECKOUT => self.show_branch(&text(&args, "branch").unwrap_or_default()),
                _ => Err(unexpected(&command)),
            }
        })
    }
}

impl VcsHandler for MiniGit {
    fn base(
        &self,
        _provider: String,
        path: String,
    ) -> BoxFuture<'_, Result<Option<FileBase>, ApiError>> {
        Box::pin(async move {
            // The text of the file in HEAD, in the form of the working tree.
            Ok(match path.as_str() {
                "src/a.ts" => Some(FileBase {
                    content: b"export const a = 1;\r\n".to_vec(),
                    revision: "a1b2c3d".into(),
                }),
                // New: every line is added.
                "src/new.ts" => Some(FileBase {
                    content: Vec::new(),
                    revision: "a1b2c3d".into(),
                }),
                _ => None,
            })
        })
    }

    fn annotations(
        &self,
        _provider: String,
        _path: String,
    ) -> BoxFuture<'_, Result<Vec<Annotation>, ApiError>> {
        Box::pin(async move {
            Ok(vec![Annotation {
                // The first line of the base, whole.
                lines: Range::new(Position::new(0, 0), Position::new(1, 0)),
                revision: "a1b2c3d4e5f6".into(),
                author: "Ольга".into(),
                time: 1_764_460_800,
                summary: "Add a".into(),
            }])
        })
    }

    fn event(&self, _provider: String, event: VcsEvent) -> BoxFuture<'_, Result<(), ApiError>> {
        Box::pin(async move {
            let state_changed = match event {
                VcsEvent::Changed(changes) => changes.iter().any(|change| {
                    let paths = change.paths.iter();
                    paths
                        .into_iter()
                        .any(|path| path == "HEAD" || path == "index")
                }),
                VcsEvent::Rescan(_) => true,
            };
            if state_changed {
                // The limit is 50 ms: the bases are asked again by the core, the statuses come from a task.
                self.host.vcs.bases_changed(PROVIDER.into(), None)?;
            }
            Ok(())
        })
    }
}

impl PickListHandler for MiniGit {
    fn items(
        &self,
        _list: String,
        context: Option<String>,
    ) -> BoxFuture<'_, Result<Vec<PickItem>, ApiError>> {
        Box::pin(async move {
            let run = |command: &str, arguments| CommandTarget {
                command: command.into(),
                arguments,
            };
            // The actions of a branch: the same list, with the branch as its context.
            if let Some(branch) = context {
                let checkout = vec![Argument::new("branch", branch)];
                return Ok(vec![PickItem {
                    label: Label::Message(Message::new("branches.checkout")),
                    detail: None,
                    icon: None,
                    group_key: None,
                    pinned: false,
                    command: run(CHECKOUT, checkout),
                }]);
            }
            let new_branch = PickItem {
                label: Label::Message(Message::new("branches.new")),
                detail: None,
                icon: None,
                group_key: None,
                pinned: true,
                command: run(ASK_NEW_BRANCH, Vec::new()),
            };
            let branches = self.branches.lock().unwrap().clone();
            let branches = branches.into_iter().map(|branch| PickItem {
                label: Label::Data(branch.clone()),
                detail: Some("origin".into()),
                icon: Some(Icon::Action(ActionIcon::Branch)),
                group_key: Some("branches.local".into()),
                pinned: false,
                command: run(BRANCH_ACTIONS, vec![Argument::new("branch", branch)]),
            });
            Ok(std::iter::once(new_branch).chain(branches).collect())
        })
    }
}

const TERMINAL: &str = "miniterm.terminal";
const TERMINAL_WINDOW: &str = "miniterm.window";
const TOGGLE_TERMINAL: &str = "miniterm.toggle";
const CLEAR: &str = "miniterm.clear";
const OPEN_LINK: &str = "miniterm.open-link";
const SHELL: &str = "miniterm.shell";

/// The terminal: a window that it draws and that takes the keys, the provider of the terminal for the other
/// plugins, links.
pub fn terminal(host: Host) -> Plugin {
    let terminal = Arc::new(MiniTerm { host });
    let contributions = vec![
        command(TOGGLE_TERMINAL, "commands.toggle-terminal", Vec::new()),
        ToolWindow {
            id: TERMINAL_WINDOW.into(),
            title_key: "tool_windows.terminal".into(),
            location: Dock::Bottom,
            icon: None,
            toggle_command: TOGGLE_TERMINAL.into(),
            // The shell gets the keys; the bindings with `terminal` and the ones with Cmd come first.
            content: ContentKind::Native(NativeContent {
                key_context: Some("terminal".into()),
            }),
            open_at_start: false,
            actions: Vec::new(),
        }
        .into(),
        command(CLEAR, "commands.clear", Vec::new()),
        KeyBinding {
            command: CLEAR.into(),
            keys: "cmd-k".into(),
            platforms: Vec::new(),
            context: Some("terminal".into()),
        }
        .into(),
        TerminalProvider {
            id: TERMINAL.into(),
        }
        .into(),
        Process { id: SHELL.into() }.into(),
        command(
            OPEN_LINK,
            "commands.open-link",
            vec![parameter("url", ValueKind::Text, true)],
        ),
    ];
    Plugin {
        manifest: manifest("miniterm", "plugin.terminal", contributions),
        handlers: Handlers {
            command_handler: Some(terminal.clone()),
            terminal_handler: Some(terminal),
            ..Handlers::default()
        },
    }
}

struct MiniTerm {
    host: Host,
}

impl CommandHandler for MiniTerm {
    fn run(&self, command: String, args: Vec<Argument>) -> BoxFuture<'_, Result<(), ApiError>> {
        Box::pin(async move {
            match command.as_str() {
                TOGGLE_TERMINAL => self.host.tool_windows.toggle(TERMINAL_WINDOW.into()),
                CLEAR => Ok(()),
                OPEN_LINK => {
                    let url = text(&args, "url").unwrap_or_default();
                    self.host.system.open_url(url).await
                }
                _ => Err(unexpected(&command)),
            }
        })
    }
}

impl TerminalHandler for MiniTerm {
    fn run(
        &self,
        _provider: String,
        run: u32,
        _title: String,
        command: ProcessCommand,
    ) -> BoxFuture<'_, Result<(), ApiError>> {
        Box::pin(async move {
            // In the pseudoterminal of a new tab, the size of the tab.
            let command = ProcessCommand {
                terminal: Some(TerminalSize {
                    columns: 120,
                    rows: 30,
                }),
                ..command
            };
            let process = self.host.processes.start(SHELL.into(), command).await?;
            // A task of the plugin reads the process and says `ended` when it has exited.
            let _ = (run, process);
            Ok(())
        })
    }

    fn stop(&self, _provider: String, _run: u32) -> BoxFuture<'_, Result<(), ApiError>> {
        Box::pin(async move { Ok(()) })
    }
}

const RUN_SCRIPT: &str = "mininpm.run";

/// Runs a script of `package.json` in a tab of the terminal: a command with the name of the script.
pub fn npm(host: Host) -> Plugin {
    let contributions = vec![command(
        RUN_SCRIPT,
        "commands.run-script",
        vec![parameter("script", ValueKind::Text, true)],
    )];
    Plugin {
        manifest: manifest("mininpm", "plugin.npm", contributions),
        handlers: Handlers {
            command_handler: Some(Arc::new(MiniNpm { host })),
            ..Handlers::default()
        },
    }
}

struct MiniNpm {
    host: Host,
}

impl CommandHandler for MiniNpm {
    fn run(&self, command: String, args: Vec<Argument>) -> BoxFuture<'_, Result<(), ApiError>> {
        Box::pin(async move {
            if command != RUN_SCRIPT {
                return Err(unexpected(&command));
            }
            let script = text(&args, "script").unwrap_or_default();
            let npm = ProcessCommand::new("npm", ["run", script.as_str()]);
            // The core checks the trust and finds the terminal; no terminal is an error.
            let run = self.host.terminals.run(script, npm).await?;
            let _ = run; // a background task of the plugin waits: `terminals.wait(run)`
            Ok(())
        })
    }
}

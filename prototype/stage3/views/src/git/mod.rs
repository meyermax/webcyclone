//! The plugin `git` as the probe imitates it: what would be `crates/builtin/git`.
//!
//! This file is the part without GPUI: the manifest (data, PL-2), the handler of commands and the state the
//! views share with it. [`views`] is the module with GPUI: the only one (variant A of the report).

pub mod changes;
pub mod views;

use std::sync::{Arc, Mutex, PoisonError};

use webcyclone_plugin_api::{
    BoxFuture, Handlers, Plugin,
    command_handler::CommandHandler,
    commands::{Argument, Command},
    errors::ApiError,
    keymap::{KeyBinding, Platform},
    manifest::{Contribution, Manifest, StringResource},
};

use crate::graph::history::Shape;
use crate::view_api::{MainThreadCommands, MainThreadRequests, NativeViews, main_thread_commands};
use changes::Change;

/// The tool windows with native content and the native editor tab: ids of contributions.
pub const LOG: &str = "git.log";
pub const COMMIT: &str = "git.commit";
pub const DIFF: &str = "git.diff";

/// Commands.
pub const TOGGLE_LOG: &str = "git.toggle-log";
pub const TOGGLE_COMMIT: &str = "git.toggle-commit";
pub const DO_COMMIT: &str = "git.commit";
pub const COMMIT_AND_PUSH: &str = "git.commit-and-push";
pub const SHOW_DIFF: &str = "git.show-diff";
pub const NEXT_CHANGE: &str = "git.diff.next-change";

/// The commands that a view does in the main thread. They are contributed like any other; the handler of
/// the plugin passes a call from another thread to the window ([`MainThreadCommands`]).
pub const VIEW_COMMANDS: [&str; 4] = [DO_COMMIT, COMMIT_AND_PUSH, SHOW_DIFF, NEXT_CHANGE];

/// The conditions: the focus in a tool window or in an editor tab of the plugin. `view` is the key the
/// proposal adds for native editor tabs; `tool-window` is there since stage 1.
pub const IN_COMMIT: &str = "tool-window == git.commit";
pub const IN_LOG_OR_COMMIT: &str = "tool-window == git.commit || tool-window == git.log";
pub const IN_DIFF: &str = "view == git.diff";

/// State that the views and the handler share. No GPUI here: the views read it in the main thread, the
/// background writes it, under a lock held for a copy only (AR-4).
pub struct GitState {
    /// What the Commit window committed, newest last: the probe has no git, this is what a test checks.
    pub commits: Mutex<Vec<MadeCommit>>,
    /// The synthetic history of the log.
    pub log_shape: Shape,
    /// The changes of the working tree at the start.
    pub changes: Vec<Change>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MadeCommit {
    pub message: String,
    pub files: Vec<String>,
    pub push: bool,
}

impl GitState {
    pub fn new(log_shape: Shape, changes: Vec<Change>) -> Self {
        Self {
            commits: Mutex::default(),
            log_shape,
            changes,
        }
    }

    pub fn record(&self, commit: MadeCommit) {
        self.commits
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(commit);
    }

    pub fn made(&self) -> Vec<MadeCommit> {
        self.commits
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }
}

/// The plugin, its native views and the requests of its view commands for the window: what the
/// application gets from a built-in plugin with native views (variant A).
pub fn native(state: Arc<GitState>) -> (Plugin, NativeViews, MainThreadRequests) {
    let (main_thread, requests) = main_thread_commands();
    let handler = Arc::new(Handler { main_thread });
    let plugin = Plugin {
        manifest: manifest(),
        handlers: Handlers {
            command_handler: Some(handler),
            ..Handlers::default()
        },
    };
    (plugin, views::views(state), requests)
}

struct Handler {
    main_thread: MainThreadCommands,
}

impl CommandHandler for Handler {
    /// A command that comes from another thread, such as one that another plugin runs: the window does it.
    fn run(&self, command: String, args: Vec<Argument>) -> BoxFuture<'_, Result<(), ApiError>> {
        Box::pin(async move { self.main_thread.run(command, args).await })
    }
}

fn manifest() -> Manifest {
    Manifest {
        id: "git".into(),
        name_key: "plugin.name".into(),
        version: "0.0.0".into(),
        api_version: "0.2.0".into(),
        contributions: contributions(),
        strings: vec![StringResource {
            locale: "en".into(),
            toml: include_str!("../../locales/git.toml").into(),
        }],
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

fn keys(command: &str, keys: &str, context: Option<&str>) -> Contribution {
    KeyBinding {
        command: command.into(),
        keys: keys.into(),
        platforms: vec![Platform::Macos],
        context: context.map(Into::into),
    }
    .into()
}

/// The data half of the views. The tool windows themselves are not here: in 0.2 `content-kind` has no
/// `native`, and a tool window needs a handler of content. The probe host makes their panels as the core
/// would for `content: native` (see the report).
fn contributions() -> Vec<Contribution> {
    vec![
        command(TOGGLE_LOG, "commands.toggle_log", None),
        command(TOGGLE_COMMIT, "commands.toggle_commit", None),
        command(DO_COMMIT, "commands.commit", Some(IN_COMMIT)),
        command(COMMIT_AND_PUSH, "commands.commit_and_push", Some(IN_COMMIT)),
        command(SHOW_DIFF, "commands.show_diff", Some(IN_LOG_OR_COMMIT)),
        command(NEXT_CHANGE, "commands.next_change", Some(IN_DIFF)),
        keys(TOGGLE_LOG, "cmd-9", None),
        keys(TOGGLE_COMMIT, "cmd-0", None),
        keys(DO_COMMIT, "cmd-enter", Some(IN_COMMIT)),
        keys(COMMIT_AND_PUSH, "cmd-alt-k", Some(IN_COMMIT)),
        keys(SHOW_DIFF, "cmd-d", Some(IN_LOG_OR_COMMIT)),
        keys(NEXT_CHANGE, "f7", Some(IN_DIFF)),
    ]
}

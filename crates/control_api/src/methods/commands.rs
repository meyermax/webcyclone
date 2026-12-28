//! `commands.*`: the commands of the registry of a project with their keys (AG-2) and running one (AG-3). What the
//! catalog of the core gives (`core::CommandCatalog`, `core::Keymap`). The commands closed to an agent — the ones
//! only a person runs (`core::PERSON_ONLY_COMMANDS`), the answers of confirmations, the clipboard — are refused by
//! one check of `crate::policy` in step 5; `commands.list` says which they are.

use std::{collections::BTreeMap, time::Duration};

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use webcyclone_core::ErrorCode;

use crate::{
    table::{Effect, Example, KIB, Kind, Limits, MIB, Runs, Scope, Source, methods},
    types::{Value, ValueKind},
};

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CommandsListInput {
    /// Only the commands of this plugin. Without it: every one.
    #[serde(default)]
    pub plugin: Option<String>,
}

/// The commands.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct CommandsListAnswer {
    /// In the order they were registered.
    pub commands: Vec<Command>,
}

/// A command of the registry.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Command {
    /// What `commands.execute` takes: `acme.hello.say-hello`.
    pub id: String,
    /// In the language of the interface.
    pub title: String,
    /// The plugin that has it, or the part of the core.
    pub plugin: String,
    pub parameters: Vec<Parameter>,
    /// When it is available, as `plugin.toml` writes it; absent: always.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub condition: Option<String>,
    /// Its condition holds in the window of the project now, as Find Action shows it.
    pub available: bool,
    /// Find Action shows it and keys run it: it has no required parameter.
    pub action: bool,
    /// The keys that run it now, the strongest first.
    pub keys: Vec<Binding>,
    /// The code `commands.execute` refuses it with: `control.person-only`, `commands.confirmation-only`,
    /// `control.clipboard`, or `dialogs.not-asked` for a window where a person chooses, types or confirms. Absent: an
    /// agent may run it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub closed: Option<String>,
}

/// A parameter of a command.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Parameter {
    pub name: String,
    pub kind: ValueKind,
    pub required: bool,
}

/// Keys bound to a command.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Binding {
    /// As `keymap.toml` writes them: `cmd-shift-a`, `cmd-k cmd-s`.
    pub keys: String,
    /// When the binding works, as it was written; absent: everywhere.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub context: Option<String>,
    pub layer: Layer,
    /// For the layer `plugin`: which.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plugin: Option<String>,
    /// For the layer `user`: the line of `keymap.toml`, from one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line: Option<u32>,
}

/// Where a binding is declared, the weakest first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum Layer {
    /// The default keymap of the platform.
    Default,
    /// A contribution of a plugin.
    Plugin,
    /// `keymap.toml` of the user: what `keymap.bind` writes.
    User,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CommandsExecuteInput {
    /// The id of a command from `commands.list`.
    pub command: String,
    /// Its arguments by the names of its parameters, each of the kind the parameter has.
    #[serde(default)]
    pub arguments: BTreeMap<String, Value>,
}

/// How the command ended.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct CommandsExecuteAnswer {
    pub command: String,
    /// From its start to its end.
    pub milliseconds: u64,
    /// The change of the repository of the configuration, when the command changed the settings or the keymap:
    /// what `changes.rollback` takes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub change: Option<String>,
}

methods! {
    CommandsList(CommandsListInput) -> CommandsListAnswer {
        name: "commands.list",
        summary: "The commands of a project with their parameters, their keys and whether an agent may run them.",
        text: "Every command of the registry: of the core, of the built-in plugins and of the third-party ones. \
               `action` commands are in Find Action and have keys; the others need arguments. `keys` are the \
               bindings that run the command now. A command with `closed` is refused by `commands.execute` with that \
               code: a person runs it in WebCyclone.",
        kind: Kind::Read(&[Source::Registry]),
        scope: Scope::Project,
        runs: Runs::Main,
        limits: Limits { output: 4 * MIB, ..Limits::SMALL },
        example: Example {
            input: r#"{"plugin":"acme.hello"}"#,
            output: r#"{"commands":[{"id":"acme.hello.say-hello","title":"Hello: Say Hello","plugin":"acme.hello","parameters":[],"available":true,"action":true,"keys":[{"keys":"ctrl-alt-g","layer":"plugin","plugin":"acme.hello"}]}]}"#,
        },
        errors: &[],
        since: "0.1.0",
    }

    CommandsExecute(CommandsExecuteInput) -> CommandsExecuteAnswer {
        name: "commands.execute",
        summary: "Runs a command of a project, as Find Action does, and answers when it ends.",
        text: "The command runs in the window of the project with `arguments`, and the answer comes when it ends: \
               its error is the error of this method. Refused before it runs, with what to do instead: the commands \
               only a person runs (`control.person-only`: permissions, trust, turning plugins on and off, rolling \
               back as the person), the answers of confirmations (`commands.confirmation-only`), the clipboard \
               (`control.clipboard`), and with `dialogs.not-asked` the commands that open a window where a person \
               chooses, types or confirms (closing a tab while a document is not saved too) and the ones that would \
               change the text, the files, the branch or the commits of the project or start a program of it without \
               a question: the methods code.rename, code.format, code.check, runs.start and tests.run ask the person. \
               `commands.list` names them in `closed`. A command of a plugin an agent started shows no dialog, does not move the focus and reaches \
               neither the clipboard nor the secrets; what it runs is the agent's as well. A command that changes \
               the settings or the keymap is a change of the configuration: `change` rolls it back. A command of a \
               plugin that is not registered — it waits for the person's answer about its permissions, is turned \
               off, failed to load — is `plugin.not-now` with that state and who acts; an unknown id is \
               `commands.unknown` with the nearest ids; a command not available here is `commands.unavailable` \
               (a command of the editor: open a file with `editor.open-file` first).",
        kind: Kind::Act(&[Effect::Command]),
        scope: Scope::Project,
        runs: Runs::Long,
        limits: Limits { input: 64 * KIB, output: 4 * KIB, time: Duration::from_secs(15) },
        example: Example {
            input: r#"{"command":"acme.hello.say-hello"}"#,
            output: r#"{"command":"acme.hello.say-hello","milliseconds":3}"#,
        },
        errors: &[
            ErrorCode::CommandsUnknown,
            ErrorCode::PluginNotNow,
            ErrorCode::CommandsUnavailable,
            ErrorCode::CommandsInvalidArguments,
            ErrorCode::ControlPersonOnly,
            ErrorCode::CommandsConfirmationOnly,
            ErrorCode::ControlClipboard,
            ErrorCode::DialogsNotAsked,
            ErrorCode::CallTooMany,
        ],
        since: "0.1.0",
    }
}

impl CommandsExecuteInput {
    /// The arguments as the core takes them: an integer where the parameter of that name is a number is that number
    /// (`kind_of` gives the kind of a parameter of the command); the core checks the rest (`commands.invalid-arguments`).
    pub fn arguments(
        &self,
        kind_of: impl Fn(&str) -> Option<webcyclone_core::api::values::ValueKind>,
    ) -> Vec<webcyclone_core::api::commands::Argument> {
        use webcyclone_core::api::values::{Value as Core, ValueKind};
        self.arguments
            .iter()
            .map(|(name, value)| {
                let value = match (value, kind_of(name)) {
                    (Value::Integer(integer), Some(ValueKind::Number)) => {
                        Core::Number(*integer as f64)
                    }
                    (value, _) => value.clone().into(),
                };
                webcyclone_core::api::commands::Argument::new(name, value)
            })
            .collect()
    }
}

/// What the handlers of `commands.*` and of the other methods that act answer when the application cannot do what
/// was asked: the texts for agents are in this crate (QA-4).
pub mod acting {
    use std::path::Path;

    use webcyclone_core::{ErrorCode, api::errors::ApiError};

    /// The project of the call is not open any more.
    pub fn project_closed(root: &Path) -> ApiError {
        ErrorCode::ProjectClosed.error(
            format!("project {}", root.display()),
            "the project closed before the method could do anything",
            "an open project",
            "call app.info for the open projects",
        )
    }

    /// The call ended, by its deadline or a cancellation, before its turn in the queue of the repository of the
    /// configuration: what had not started is not done.
    pub fn not_started(what: &str) -> ApiError {
        ErrorCode::ControlCancelled.error(
            what.to_owned(),
            "the call ended before its turn came: nothing was done",
            "a call that waits for its turn",
            "call again, with nothing else in flight",
        )
    }

    /// `id` — a command or a setting, `what` says which — is a contribution of `plugin` by its id, and the plugin is
    /// not registered now, so the contribution is not there: the refusal names the state of the plugin and who acts —
    /// what it asks the person to allow, that only the person turns it on or trusts the project, where its error is
    /// (AG-6, review B of stage 5). `listed` is the method that lists the registered ones.
    pub fn of_a_plugin_not_registered(
        what: &str,
        id: &str,
        listed: &str,
        plugin: &webcyclone_core::api::plugins::PluginSummary,
    ) -> ApiError {
        use webcyclone_core::api::plugins::PluginState;
        let name = &plugin.id;
        let asked: Vec<&str> = plugin
            .permissions
            .iter()
            .filter(|line| !line.granted)
            .map(|line| line.text.as_str())
            .collect();
        let (why, fix) = match &plugin.state {
            PluginState::WaitsForPermissions => (
                format!(
                    "it waits for the person to answer the question about its permissions: {}",
                    asked.join("; ")
                ),
                format!(
                    "tell the person to allow the plugin {name} in WebCyclone, in the window Plugins: {}; only a \
                     person allows permissions. Call again after that",
                    asked.join("; ")
                ),
            ),
            PluginState::Disabled => (
                "the person turned it off".to_owned(),
                "ask the person to turn it on in the window Plugins: only a person can".to_owned(),
            ),
            PluginState::Failed(error) => (
                format!("it failed to load: {}: {}", error.code, error.message),
                "fix the error in the files of the plugin (`source` says where) and save them; plugins.reload \
                 answers whether it loads now"
                    .to_owned(),
            ),
            PluginState::SafeMode => (
                "WebCyclone runs with --safe-mode, where no third-party plugin is registered".to_owned(),
                "ask the person to start WebCyclone without --safe-mode".to_owned(),
            ),
            PluginState::UntrustedProject => (
                "it is a plugin of the project, and the project is not trusted".to_owned(),
                "ask the person to trust the project: only a person can".to_owned(),
            ),
            PluginState::WaitsForWindow => (
                "the window of its project has not drawn its first frame, and no code of a third-party plugin runs \
                 before it"
                    .to_owned(),
                "call again in a moment; if plugins.list still says `waits-for-window`, ask the person to show the \
                 window of the project"
                    .to_owned(),
            ),
            PluginState::Found | PluginState::Sleeping | PluginState::Running => (
                "it is being read".to_owned(),
                "call again in a moment".to_owned(),
            ),
        };
        let mut error = ErrorCode::PluginNotNow.error(
            format!("{what} {id}"),
            format!("the {what} {id} is of the plugin {name}, which is not registered: {why}"),
            format!("a {what} of a registered plugin, as {listed} lists them"),
            fix,
        );
        if let PluginState::Failed(failed) = &plugin.state {
            error.source = failed.source.clone();
        }
        error
    }

    /// `commands.unavailable` of the core for a command whose `condition` is not true in the window now, with the
    /// fix an agent can follow (AG-6, review B of stage 5): a command of the editor needs an editor with the focus,
    /// which `editor.open-file` gives; the focus elsewhere is the person's to move.
    pub fn unavailable(mut error: ApiError, condition: Option<&str>) -> ApiError {
        let needs_an_editor = condition.is_some_and(|condition| {
            condition
                .split(|c: char| !(c.is_ascii_alphanumeric() || c == '-' || c == '.'))
                .any(|key| key == "editor")
        });
        error.fix = match needs_an_editor {
            true => "open a file with commands.execute of `editor.open-file` and `{\"path\": …}` — its editor gets \
                     the focus — and run the command again"
                .to_owned(),
            false => format!(
                "the command works where `{}` holds: run it when the window is there, or ask the person to move \
                 the focus there",
                condition.unwrap_or_default()
            ),
        };
        error
    }

    /// The window or the application went away while the command ran.
    pub fn gone(what: &str) -> ApiError {
        ErrorCode::ProjectClosed.error(
            what.to_owned(),
            "the window of the project closed while the command was to run",
            "an open project",
            "call app.info for the open projects",
        )
    }
}

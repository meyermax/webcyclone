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
    /// `control.clipboard`. Absent: an agent may run it.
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
            output: r#"{"commands":[{"id":"acme.hello.say-hello","title":"Hello: Say Hello","plugin":"acme.hello","parameters":[],"available":true,"action":true,"keys":[{"keys":"ctrl-alt-h","layer":"plugin","plugin":"acme.hello"}]}]}"#,
        },
        errors: &[],
        since: "0.1.0",
    }

    CommandsExecute(CommandsExecuteInput) -> CommandsExecuteAnswer {
        name: "commands.execute",
        summary: "Runs a command of a project, as Find Action does, and answers when it ends.",
        text: "The command runs in the window of the project with `arguments`, and the answer comes when it ends: \
               its error is the error of this method. Refused: the commands only a person runs \
               (`control.person-only`: permissions, trust, turning plugins on and off), the answers of confirmations \
               (`commands.confirmation-only`) and the clipboard (`control.clipboard`). A command an agent started \
               does not show dialogs or move the focus (`dialogs.not-asked`). A command that changes the settings is \
               a change of the configuration: `change` rolls it back.",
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

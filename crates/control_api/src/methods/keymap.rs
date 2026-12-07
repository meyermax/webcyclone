//! `keymap.*`: the keys of the user (AG-3). The bindings in force are in `commands.list`. These methods write
//! `keymap.toml` of the user in the format the core reads (`core::keymap`: `[[bindings]]` and `[[unbind]]`), in the
//! directory of the settings and so in the repository of the configuration (AG-4). The core reads the file and does
//! not write it yet: step 5 writes it the way `core::SettingsStore` writes its file, keeping the rest.

use std::time::Duration;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use webcyclone_core::ErrorCode;

use crate::{
    methods::commands::Binding,
    table::{Effect, Example, KIB, Kind, Limits, Runs, Scope, methods},
};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct KeymapBindInput {
    /// An action: a command of `commands.list` with `action`.
    pub command: String,
    /// `cmd-shift-a`; a sequence is separated by a space, `cmd-k cmd-s`.
    pub keys: String,
    /// When the binding works, in the syntax of conditions: `editor && !read-only`. Without it: everywhere.
    #[serde(default)]
    pub context: Option<String>,
    /// Where it works. Without it: on every platform.
    #[serde(default)]
    pub platforms: Option<Vec<Platform>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum Platform {
    Macos,
    Linux,
    Windows,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct KeymapUnbindInput {
    /// The command the keys run.
    pub command: String,
    /// The keys, as `commands.list` gives them.
    pub keys: String,
}

/// A command and its keys after the change.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct KeymapAnswer {
    pub command: String,
    /// The keys that run it now, the strongest first.
    pub keys: Vec<Binding>,
    /// What the keymap says about the keys now: another command that the same keys run where both work, keys the
    /// system or typing takes. In English.
    pub notes: Vec<String>,
    /// The change of the repository of the configuration: what `changes.rollback` takes.
    pub change: String,
}

methods! {
    KeymapBind(KeymapBindInput) -> KeymapAnswer {
        name: "keymap.bind",
        summary: "Binds keys to an action in the keymap file of the user.",
        text: "Adds a binding to `keymap.toml` of the user: the strongest layer, so it wins over the default keymap \
               and the plugins. The keys are checked (`keymap.invalid-keys`), the command must be an action \
               (`keymap.not-an-action`), the context must parse (`conditions.syntax`). `notes` names conflicts and \
               keys the system takes: such a binding is written but may not run. `change` rolls it back. Keys for a \
               command closed to an agent (`closed` in `commands.list`) must be free: no binding in force, and none \
               of the default keymap or of a plugin, also one taken away by `keymap.unbind` (closed.md).",
        kind: Kind::Act(&[Effect::KeymapFile]),
        scope: Scope::Project,
        runs: Runs::Long,
        limits: Limits { input: 4 * KIB, output: 64 * KIB, time: Duration::from_secs(15) },
        example: Example {
            input: r#"{"command":"acme.hello.say-hello","keys":"ctrl-alt-h"}"#,
            output: r#"{"command":"acme.hello.say-hello","keys":[{"keys":"ctrl-alt-h","layer":"user","line":4}],"notes":[],"change":"0b7e113"}"#,
        },
        errors: &[
            ErrorCode::CommandsUnknown,
            ErrorCode::KeymapNotAnAction,
            ErrorCode::KeymapInvalidKeys,
            ErrorCode::ConditionsSyntax,
            ErrorCode::KeymapInvalidFile,
            ErrorCode::KeymapUnreadableFile,
            ErrorCode::PathsNoConfigDirectory,
        ],
        since: "0.1.0",
    }

    KeymapUnbind(KeymapUnbindInput) -> KeymapAnswer {
        name: "keymap.unbind",
        summary: "Takes keys away from a command in the keymap file of the user.",
        text: "A binding of the user is removed from `keymap.toml`; a binding of the default keymap or of a plugin is \
               removed by an `[[unbind]]` entry there. Keys that do not run the command are `keymap.invalid-keys`. \
               `change` rolls it back.",
        kind: Kind::Act(&[Effect::KeymapFile]),
        scope: Scope::Project,
        runs: Runs::Long,
        limits: Limits { input: 4 * KIB, output: 64 * KIB, time: Duration::from_secs(15) },
        example: Example {
            input: r#"{"command":"project-tree.toggle","keys":"cmd-1"}"#,
            output: r#"{"command":"project-tree.toggle","keys":[],"notes":[],"change":"41aa0c2"}"#,
        },
        errors: &[
            ErrorCode::CommandsUnknown,
            ErrorCode::KeymapInvalidKeys,
            ErrorCode::KeymapInvalidFile,
            ErrorCode::KeymapUnreadableFile,
            ErrorCode::PathsNoConfigDirectory,
        ],
        since: "0.1.0",
    }
}

/// What the handlers of `keymap.*` refuse with: the texts for agents are in this crate (QA-4).
pub mod refusals {
    use webcyclone_core::{ErrorCode, SyntaxError, api::errors::ApiError};

    /// Keys or a context that do not parse, in the input `part` of `method`.
    pub fn syntax(error: SyntaxError, method: &str, part: &str) -> ApiError {
        error.at(&format!("{method}: {part}"))
    }

    /// No command of this id in the registry of the project; `known` are the ids of the ones that are, of which the
    /// fix names the nearest (AG-6, review B of stage 5).
    pub fn unknown_command<'a>(
        command: &str,
        known: impl IntoIterator<Item = &'a str>,
    ) -> ApiError {
        let near = webcyclone_core::nearest::nearest(command, known, 3);
        ErrorCode::CommandsUnknown.error(
            format!("command {command}"),
            format!("there is no command `{command}` in the project"),
            "the id of a command of commands.list",
            format!(
                "take the id from commands.list; {}",
                webcyclone_core::nearest::the_nearest(&near)
            ),
        )
    }

    /// A command with required parameters: keys have nothing to pass.
    pub fn not_an_action(command: &str) -> ApiError {
        ErrorCode::KeymapNotAnAction.error(
            format!("command {command}"),
            format!("the command {command} has required parameters, keys have nothing to pass"),
            "a command of commands.list with `action`",
            "bind a command without required parameters",
        )
    }

    /// Keys for a command closed to an agent that a person would press for something else.
    pub fn closed_command_keys(command: &str, keys: &str) -> ApiError {
        ErrorCode::KeymapInvalidKeys.error(
            format!("keymap.bind: keys {keys}"),
            format!(
                "the command {command} is closed to an agent, and the person would run it with `{keys}` while meaning \
                 something else: the keys are without Cmd or Ctrl, run another command — or did, by the default \
                 keymap or a plugin, before the keymap file of the user took them away —, or are a shortcut of the \
                 system"
            ),
            "keys with Cmd or Ctrl in every keystroke that nothing else uses",
            "choose such keys, or leave the binding of this command to the person",
        )
    }
}

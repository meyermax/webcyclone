//! `settings.*`: the settings of a project with their values (what AG-3 needs to change them) and changing the ones
//! of the user (AG-3). What the store of the core gives and checks (`core::SettingsStore`: the kind of a value, its
//! choices, the file that keeps comments). Only `settings.toml` of the user, in the directory of the settings and so
//! in the repository of the configuration (AG-4); the file of a project is in the repository of the project.

use std::time::Duration;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use webcyclone_core::ErrorCode;

use crate::{
    table::{Effect, Example, KIB, Kind, Limits, MIB, Runs, Scope, Source, methods},
    types::{Value, ValueKind},
};

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SettingsListInput {
    /// Only the keys that start with it: `editor.`. Without it: every one.
    #[serde(default)]
    pub prefix: Option<String>,
}

/// The settings.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct SettingsListAnswer {
    /// By key.
    pub settings: Vec<Setting>,
    /// `settings.toml` of the user, absolute: what `settings.set` writes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file: Option<String>,
}

/// A setting a plugin or the core contributes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Setting {
    /// Also the place in the file: `themes.current` is `current` in the table `[themes]`.
    pub key: String,
    pub kind: ValueKind,
    pub default: Value,
    /// In force now.
    pub value: Value,
    /// Which layer gives `value`.
    pub origin: SettingOrigin,
    /// In the language of the interface.
    pub description: String,
    /// The values it may have; empty: any of its kind.
    pub choices: Vec<Choice>,
    /// The plugin that contributes it.
    pub plugin: String,
    /// The code `settings.set` and `settings.reset` refuse it with: `control.person-only`, only a person changes it.
    /// Absent: an agent may change it (since 0.5.0).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub closed: Option<String>,
}

/// The layer that gives a value, the weakest first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum SettingOrigin {
    Default,
    /// `settings.toml` of the user.
    User,
    /// `.webcyclone/settings.toml` of the project: stronger than the user's.
    Project,
}

/// A value a setting may have.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Choice {
    pub value: Value,
    /// In the language of the interface.
    pub title: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SettingsSetInput {
    /// A key from `settings.list`.
    pub key: String,
    /// Of the kind of the setting, one of its choices when it has them.
    pub value: Value,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SettingsResetInput {
    /// A key from `settings.list`.
    pub key: String,
}

/// A setting after the change.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct SettingsChangeAnswer {
    pub key: String,
    /// In force in the project now: a value of the project's own file wins over the user's.
    pub value: Value,
    pub origin: SettingOrigin,
    /// The change of the repository of the configuration: what `changes.rollback` takes. Absent when the file
    /// already said so.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub change: Option<String>,
}

const CHANGE_ERRORS: [ErrorCode; 6] = [
    ErrorCode::SettingsUnknown,
    ErrorCode::ControlPersonOnly,
    ErrorCode::SettingsNoFile,
    ErrorCode::SettingsUnwritableFile,
    ErrorCode::SettingsInvalidFile,
    ErrorCode::SettingsConflict,
];

methods! {
    SettingsList(SettingsListInput) -> SettingsListAnswer {
        name: "settings.list",
        summary: "The settings of a project: kinds, defaults, values in force, choices, who contributes them.",
        text: "Every setting the core and the plugins of the project contribute, with the value in force and the \
               layer that gives it: the default, `settings.toml` of the user or the file of the project. \
               `settings.set` changes the user's file; a setting with `closed` only a person changes.",
        kind: Kind::Read(&[Source::Registry]),
        scope: Scope::Project,
        runs: Runs::Main,
        limits: Limits { output: 4 * MIB, ..Limits::SMALL },
        example: Example {
            input: r#"{"prefix":"ui.double-tap"}"#,
            output: r#"{"settings":[{"key":"ui.double-tap-interval","kind":"integer","default":500,"value":400,"origin":"user","description":"How fast a modifier has to be pressed twice for a shortcut such as Shift Shift: milliseconds from the first press to the second release, from 100 to 2000","choices":[],"plugin":"ui"}],"file":"/Users/me/Library/Application Support/webcyclone/settings.toml"}"#,
        },
        errors: &[],
        since: "0.1.0",
    }

    SettingsSet(SettingsSetInput) -> SettingsChangeAnswer {
        name: "settings.set",
        summary: "Sets a setting in the settings file of the user; the rest of the file stays as it is.",
        text: "The value is checked first: of the kind of the setting (`settings.wrong-kind`) and one of its choices \
               (`settings.not-a-choice`); an integer is taken where a number is expected. It has an effect at once in \
               every project; a value in the file of a project still wins there (see `origin`). The answer comes when \
               the file is written and committed: `change` rolls it back. Only a person changes `app.control-api`, \
               `terminal.programs-write-the-clipboard` and the settings that name a program WebCyclone or a plugin \
               starts — `git.path`, `terminal.shell-path`, `terminal.shell-arguments`, `lsp.node`: `closed` in \
               `settings.list` (`control.person-only`).",
        kind: Kind::Act(&[Effect::SettingsFile]),
        scope: Scope::Project,
        runs: Runs::Long,
        limits: Limits { input: 64 * KIB, output: 64 * KIB, time: Duration::from_secs(15) },
        example: Example {
            input: r#"{"key":"ui.double-tap-interval","value":400}"#,
            output: r#"{"key":"ui.double-tap-interval","value":400,"origin":"user","change":"9a41be7"}"#,
        },
        errors: &[
            ErrorCode::SettingsUnknown,
            ErrorCode::ControlPersonOnly,
            ErrorCode::SettingsWrongKind,
            ErrorCode::SettingsNotAChoice,
            ErrorCode::SettingsNoFile,
            ErrorCode::SettingsUnwritableFile,
            ErrorCode::SettingsInvalidFile,
            ErrorCode::SettingsConflict,
        ],
        since: "0.1.0",
    }

    SettingsReset(SettingsResetInput) -> SettingsChangeAnswer {
        name: "settings.reset",
        summary: "Removes a setting from the settings file of the user: the default counts again.",
        text: "The line goes from `settings.toml` of the user, the rest of the file stays. A setting the file does \
               not have is not an error and changes nothing (no `change`). The answer gives the value in force now.",
        kind: Kind::Act(&[Effect::SettingsFile]),
        scope: Scope::Project,
        runs: Runs::Long,
        limits: Limits { input: 4 * KIB, output: 64 * KIB, time: Duration::from_secs(15) },
        example: Example {
            input: r#"{"key":"ui.double-tap-interval"}"#,
            output: r#"{"key":"ui.double-tap-interval","value":500,"origin":"default","change":"c3d09e2"}"#,
        },
        errors: &CHANGE_ERRORS,
        since: "0.1.0",
    }
}

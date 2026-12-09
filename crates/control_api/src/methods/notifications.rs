//! `notifications.*`: what the person was shown about the third-party plugins of a project (AG-2, review B of stage 5,
//! findings A3 and B3; decision of the owner 0106, question 5; docs/decisions/0107) — the notifications the plugins
//! showed themselves, and what WebCyclone showed about them: an error of a version or of its files ("does not work as
//! it is set up"), that they ask for permissions, that they are recorded. The history, not only what is on the screen
//! now. Nothing is shown, hidden or pressed.

use std::time::Duration;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use webcyclone_core::ErrorCode;

use crate::table::{Example, KIB, Kind, Limits, MIB, Runs, Scope, Source, methods};

/// The notifications given when `count` is not.
pub const DEFAULT_COUNT: u32 = 50;
/// The most `count` may be: the history keeps 100 of the plugins' and 100 of WebCyclone's.
pub const MOST_COUNT: u32 = 200;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct NotificationsListInput {
    /// The id of a third-party plugin of the project: only what is about it. Without it: about every third-party
    /// plugin of the project.
    #[serde(default)]
    pub plugin: Option<String>,
    /// The latest ones, at most this many, 1 to 200: 50 without it.
    #[serde(default)]
    #[schemars(range(min = 1, max = 200))]
    pub count: Option<u32>,
}

impl NotificationsListInput {
    pub fn count(&self) -> u32 {
        self.count.unwrap_or(DEFAULT_COUNT)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct NotificationsListAnswer {
    /// The latest first.
    pub notifications: Vec<Notification>,
    /// How many older ones were left out by `count`.
    pub truncated: u32,
}

/// A notification as the person saw it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Notification {
    /// The plugins it is about: the one that showed it, or the ones WebCyclone names in it.
    pub plugins: Vec<String>,
    /// `plugin`: the plugin showed it (`notifications.show`); `webcyclone`: WebCyclone showed it about the plugin.
    pub by: By,
    /// The id of the `[[notification]]` of the plugin, or of the notification of WebCyclone; absent for an error
    /// WebCyclone showed in its card of what does not work.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    pub severity: Severity,
    /// The title of the card, when it has one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// The text as the person reads it, with its arguments.
    pub text: String,
    /// When it was shown: UTC, RFC 3339, to the second.
    pub time: String,
    /// It is on the screen now: not closed by the person, not hidden by the plugin, not gone by itself, not taken
    /// back by WebCyclone because a later version loaded without the error.
    pub shown: bool,
    /// The buttons, the main one first: what the person reads, and the command a press runs.
    pub actions: Vec<Action>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum By {
    Plugin,
    Webcyclone,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum Severity {
    Error,
    Warning,
    Information,
    Hint,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Action {
    pub title: String,
    pub command: String,
}

methods! {
    NotificationsList(NotificationsListInput) -> NotificationsListAnswer {
        name: "notifications.list",
        summary: "The notifications the person was shown about the third-party plugins of a project, the latest first.",
        text: "What the plugins showed with `notifications.show`, and what WebCyclone showed about them — that a \
               version of a plugin or its files do not work as they are set up (\"Something does not work as it is \
               set up\", with the place and what to do), that plugins ask for permissions and wait for the person, \
               that a plugin is recorded — each with its text as the person reads it, its severity, the time it was \
               shown, whether it is still on the screen (`shown`), and its buttons by their titles with their \
               commands. The history: also what was closed, hidden, gone by itself or taken back when a later \
               version loaded without the error (100 of the plugins' and 100 of WebCyclone's). Only what is about \
               third-party plugins of the project — a button may run a command only the person runs \
               (`commands.list` says `closed`). The notifications of WebCyclone about anything else — files, \
               version control, the project — are not given, and `plugin` naming a built-in plugin is \
               `plugin.built-in`. Shows, hides and presses nothing.",
        kind: Kind::Read(&[Source::Shown]),
        scope: Scope::Project,
        runs: Runs::Main,
        limits: Limits { input: 4 * KIB, output: MIB, time: Duration::from_secs(2) },
        example: Example {
            input: r#"{"plugin":"acme.word-count"}"#,
            output: r#"{"notifications":[{"plugins":["acme.word-count"],"by":"plugin","id":"acme.word-count.counted","severity":"information","text":"The file has 120 words","time":"2026-12-09T10:15:02Z","shown":false,"actions":[]},{"plugins":["acme.word-count"],"by":"webcyclone","severity":"error","title":"Something does not work as it is set up","text":"plugin acme.word-count, src/main.ts: Expected ';' Correct the syntax at the place.","time":"2026-12-09T10:14:40Z","shown":false,"actions":[]},{"plugins":["acme.word-count"],"by":"webcyclone","id":"app.plugins-ask","severity":"information","text":"Plugins ask for permissions: Word Count (acme.word-count, made by an agent)","time":"2026-12-09T10:14:31Z","shown":true,"actions":[{"title":"Review…","command":"app.plugin-permissions"}]}],"truncated":0}"#,
        },
        errors: &[ErrorCode::PluginNotFound, ErrorCode::PluginBuiltIn],
        since: "0.8.0",
    }
}

/// The refusals of the methods that read what the plugins show — `notifications.list`, `status-bar.items` — about the
/// plugin they name.
pub mod refusals {
    use webcyclone_core::{ErrorCode, api::errors::ApiError};

    /// The plugin is a part of WebCyclone: what it shows is about the person's project, files and version control.
    pub fn built_in(method: &str, plugin: &str) -> ApiError {
        ErrorCode::PluginBuiltIn.error(
            format!("method {method}, plugin {plugin}"),
            format!(
                "`{plugin}` is a part of WebCyclone: what it shows is about the person's project, files and version \
                 control, and the control API reads only what third-party plugins show"
            ),
            "a third-party plugin, `global` or `project` in plugins.list",
            "name a third-party plugin, or leave `plugin` out for every one of the project",
        )
    }
}

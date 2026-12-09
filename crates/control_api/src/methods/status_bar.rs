//! `status-bar.*`: the items of the status bar of the third-party plugins of a project as the person sees them (AG-2,
//! review B of stage 5, finding A3; decision of the owner 0106, question 5; docs/decisions/0107). What the store of
//! the status bar has — what the bar draws —, with the items that show nothing. No code of a plugin runs.

use std::time::Duration;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use webcyclone_core::ErrorCode;

use crate::table::{Example, KIB, Kind, Limits, Runs, Scope, Source, methods};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct StatusBarItemsInput {
    /// The id of a third-party plugin of the project: only its items. Without it: the items of every third-party
    /// plugin of the project.
    #[serde(default)]
    pub plugin: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct StatusBarItemsAnswer {
    /// Of the left side, then of the right one; on a side from the edge of the window.
    pub items: Vec<StatusItem>,
}

/// An item of the status bar.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct StatusItem {
    /// The id of its `[[status-item]]`.
    pub id: String,
    pub plugin: String,
    pub side: Side,
    pub order: i32,
    /// It shows something now: its `initial` status before the plugin said otherwise, or what the plugin gave with
    /// `statusBar.update`. Not visible: the plugin gave nothing, or hid it.
    pub visible: bool,
    /// The text as the person reads it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    /// Shown when the pointer is over the item.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tooltip: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub level: Option<Level>,
    /// What the icon before the text stands for: `file:<name>`, `directory`, `symbol:<kind>`, `severity:<severity>`,
    /// `action:<name>`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    /// What a click runs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub command: Option<ItemCommand>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum Side {
    Left,
    Right,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum Level {
    Normal,
    Busy,
    Warning,
    Error,
}

/// The command of a click: its id and the title Find Action shows for it; no title when no command of that id is
/// registered — the click does nothing then.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ItemCommand {
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
}

methods! {
    StatusBarItems(StatusBarItemsInput) -> StatusBarItemsAnswer {
        name: "status-bar.items",
        summary: "The items of the status bar of the third-party plugins of a project: what each shows and what a click runs.",
        text: "What the status bar of the window of the project draws for the `[[status-item]]` of each third-party \
               plugin: its text, tooltip and level as the person reads them, whether it shows anything now \
               (`visible`) — its `initial` status from plugin.toml until the plugin calls `statusBar.update`, then \
               what it gave; hidden when it gave nothing —, and the command a click runs with its title. The items of \
               WebCyclone and of the built-in plugins — the document, the branch — are not given, and `plugin` naming \
               a built-in plugin is `plugin.built-in`. No code of a plugin runs: an item shows what its plugin gave \
               last. Changes nothing.",
        kind: Kind::Read(&[Source::Shown]),
        scope: Scope::Project,
        runs: Runs::Main,
        limits: Limits { input: 4 * KIB, output: 256 * KIB, time: Duration::from_secs(2) },
        example: Example {
            input: r#"{"plugin":"acme.changed"}"#,
            output: r#"{"items":[{"id":"acme.changed.count","plugin":"acme.changed","side":"right","order":5,"visible":true,"text":"Uncommitted: 2","tooltip":"Files changed since the last commit","level":"normal","command":{"id":"acme.changed.refresh","title":"Changed Files: Count Again"}}]}"#,
        },
        errors: &[ErrorCode::PluginNotFound, ErrorCode::PluginBuiltIn],
        since: "0.8.0",
    }
}

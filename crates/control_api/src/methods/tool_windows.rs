//! `tool-windows.*`: what a tool window of a third-party plugin shows the person (AG-2, review B of stage 5, finding
//! A3; decision of the owner 0106, question 5; docs/decisions/0107). The content is asked of the plugin as the window
//! asks it when it draws — the same calls of `tool-window-handler`, the same limits, the same cuts of long labels, the
//! same numbers in the language of the interface —, also in a window the screen does not draw, where the window asks
//! nothing. The code the read makes run is a call of the agent (docs/decisions/0102). Nothing is shown, focused,
//! selected or scrolled.

use std::time::Duration;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use webcyclone_core::ErrorCode;

use crate::{
    table::{Effect, Example, KIB, Kind, Limits, MIB, Runs, Scope, Source, methods},
    types::Error,
};

/// The rows, items or lines a read gives when `count` is not given: a page of a table as the window asks it.
pub const DEFAULT_COUNT: u32 = 100;
/// The most `count` may be.
pub const MOST_COUNT: u32 = 1000;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ToolWindowsContentInput {
    /// The id of the tool window: `id` of its `[[tool-window]]`, such as `acme.tasks.list`.
    pub window: String,
    /// Of a tree: the id of the node whose children to read; without it, the top level. Only a tree has nodes with
    /// children.
    #[serde(default)]
    pub parent: Option<String>,
    /// The first element, row or line to give, from 0: 0 without it.
    #[serde(default)]
    pub first: Option<u32>,
    /// How many to give from `first` on, 1 to 1000: 100 without it.
    #[serde(default)]
    #[schemars(range(min = 1, max = 1000))]
    pub count: Option<u32>,
    /// Of a table: the rows in the order a click on the title of a sortable column gives. Without it, the order
    /// the window shows now — the one the person chose, or the plugin's own.
    #[serde(default)]
    pub sort: Option<Sort>,
}

impl ToolWindowsContentInput {
    pub fn first(&self) -> u32 {
        self.first.unwrap_or(0)
    }

    pub fn count(&self) -> u32 {
        self.count.unwrap_or(DEFAULT_COUNT)
    }
}

/// The order of the rows of a table.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Sort {
    /// The id of a sortable column.
    pub by: String,
    pub descending: bool,
}

/// What the window shows: one of `elements` (a tree or a list), `lines` (a text), `rows` with `columns` (a table),
/// `form` (a form) — or, when there is nothing or the handler of the plugin failed, `message`, the text the person
/// reads in the window instead, and `plugin_error`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ToolWindowsContentAnswer {
    pub window: String,
    /// The id of the plugin of the window.
    pub plugin: String,
    /// The title of the window, as its title and its button at the edge of the window show it.
    pub title: String,
    pub kind: ContentKind,
    /// Of a tree: the node whose children `elements` are; absent for the top level.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent: Option<String>,
    /// Of a tree or a list: the elements from `first` on, in the order the window shows them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub elements: Option<Vec<Element>>,
    /// Of a text: its lines from `first` on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lines: Option<Vec<String>>,
    /// Of a table: its columns, in their order.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub columns: Option<Vec<Column>>,
    /// Of a table: the order of `rows`; absent: the plugin's own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sort: Option<Sort>,
    /// Of a table: its rows from `first` on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rows: Option<Vec<Row>>,
    /// Of a form: its fields as the plugin gave them, and its button.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub form: Option<Form>,
    /// How many elements of the level or of the list, lines of the text or rows of the table there are in all.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub total: Option<u32>,
    /// The index of the first one given, from 0.
    pub first: u32,
    /// How many after the ones given were left out: past `count`, or past the size of an answer (4 MiB). Read them
    /// with a later `first`.
    pub truncated: u32,
    /// The id of the element or row the person selected, as the window has it; absent when nothing is selected or
    /// the window has not shown its content yet.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub selected: Option<String>,
    /// What the person reads in the window instead of the content: that it is empty, or why it failed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    /// The error the handler of the plugin answered, which the window shows instead of the content; `source` is the
    /// place in the code of the plugin. Not `error`: a refusal of `ctl` is an object with `error`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plugin_error: Option<Error>,
}

/// The `content` of a `[[tool-window]]`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum ContentKind {
    Tree,
    List,
    Text,
    Table,
    Form,
}

/// A tree node or a list item as the window shows it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Element {
    pub id: String,
    /// On one line; of more than 500 UTF-16 code units a part around the first match, the rest `…`.
    pub label: String,
    /// The parts of `label` in bold, in UTF-16 code units of the label as shown.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub matches: Vec<Span>,
    /// The gray text after the label.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
    /// What the icon stands for: `file:<name>`, `directory`, `symbol:<kind>`, `severity:<severity>`, `action:<name>`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    /// A check box before the label, and whether it is checked.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub check: Option<bool>,
    /// A tree node that may have children: read them with `parent`.
    pub expandable: bool,
    /// The node is shown expanded: as the plugin asked, or as the person left it.
    pub expanded: bool,
    /// Something goes on: the window shows a busy mark instead of the icon.
    pub busy: bool,
    /// The file or directory the node stands for.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
}

/// From `start` up to and not including `end`, in UTF-16 code units.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Span {
    pub start: u32,
    pub end: u32,
}

/// A column of a table.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Column {
    pub id: String,
    /// Its title in the language of the interface.
    pub title: String,
    pub kind: CellKind,
    /// A click on its title sorts by it.
    pub sortable: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum CellKind {
    Text,
    Number,
    Check,
    Icon,
}

/// A row of a table: a cell for each column, in the order of the columns.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Row {
    pub id: String,
    pub cells: Vec<Cell>,
}

/// A cell as the window draws it: `text` for a text, a number as the window writes it (`12,345.5`) or the label of an
/// icon; `check` for a check box. A cell of another kind than its column is drawn empty: neither.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Cell {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub check: Option<bool>,
    /// Of a cell of an icon: what the icon stands for, as for an element.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
}

/// A form: the fields with the values the plugin gave — what the person types in the window is not read — and the
/// button.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Form {
    pub fields: Vec<Field>,
    /// The title of the button.
    pub submit: String,
    /// The command the button runs with the fields.
    pub command: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Field {
    /// The name of the argument of the command.
    pub id: String,
    pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    pub required: bool,
    pub kind: FieldKind,
    /// The text of a text field, a number as typed, `true`/`false` of a check box, the value of a choice; absent when
    /// empty.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value: Option<String>,
    /// The text in an empty text field.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub placeholder: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max: Option<f64>,
    /// A number field of whole numbers only.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub integer: bool,
    /// Of a choice: the values and what the person reads for each.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub choices: Vec<Choice>,
    /// Why the plugin did not take the value, under the field.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum FieldKind {
    Text,
    Number,
    Check,
    Choice,
}

/// `tool-windows.event`: what a person does with an element of a tool window, told to its plugin.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ToolWindowsEventInput {
    /// The id of the tool window: `id` of its `[[tool-window]]`, such as `acme.tasks.list`.
    pub window: String,
    /// What the person would do: `activated` — Enter or a double click —, `selected` — the selection moved to it —,
    /// `expanded` — a node of a tree opened —, `checked` — its check box checked or cleared.
    pub event: WindowEvent,
    /// The id of the element, the row or the node, as `tool-windows.content` gives it.
    pub element: String,
    /// Of `checked` in a table: the id of the column of the check box; absent for a tree or a list.
    #[serde(default)]
    pub cell: Option<String>,
    /// Of `checked`, and only of it: whether the box is checked now.
    #[serde(default)]
    pub checked: Option<bool>,
}

/// What a person does with an element of a tool window, as its plugin is told it (`event` of `toolWindowHandler`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum WindowEvent {
    Activated,
    Selected,
    Expanded,
    Checked,
}

/// The plugin was told; what its handler answered.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ToolWindowsEventAnswer {
    pub window: String,
    /// The id of the plugin of the window.
    pub plugin: String,
    pub event: WindowEvent,
    pub element: String,
    /// How long the handler took, from the call to its answer.
    pub milliseconds: u64,
    /// The error the handler of the plugin answered; `source` is the place in its code. The event was told all the
    /// same, and a recording has it. Not `error`: a refusal of `ctl` is an object with `error`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plugin_error: Option<Error>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Choice {
    pub value: String,
    pub label: String,
}

methods! {
    ToolWindowsContent(ToolWindowsContentInput) -> ToolWindowsContentAnswer {
        name: "tool-windows.content",
        summary: "What a tool window of a third-party plugin shows the person: its elements, lines, rows or form.",
        text: "Asks the plugin for the content as the window does when it draws it — `treeChildren`, `listItems`, \
               `text`, `tableRows` or `form` of its `toolWindowHandler`, with the same limits — and answers what the \
               window would show: labels on one line and cut past 500 UTF-16 code units, numbers of a table written as \
               the window writes them, texts of `title-key` and labels of the plugin's strings in English, the \
               selection of the person. Also in a window of a project the screen does not draw, where the window \
               itself asks nothing. A tree is read a level at a time: `parent` names the node; a table, a list, a level \
               and a text are read from `first`, `count` at a time; `truncated` says how many are left. When the \
               window has nothing, `message` is what the person reads (`elements`, `rows` or `lines` empty); when the \
               handler throws, `plugin_error` is its error and `message` what the window says. The window must be open: the \
               window in front of its place (`tool-windows.hidden` names the command that shows it). Only a window of \
               a third-party plugin of the project: the windows of WebCyclone are `plugin.built-in`. The handler \
               runs as your call: it gets neither the clipboard nor the secrets, so a handler that reads them answers \
               you other than it draws for the person. The content is asked anew: a plugin that changed its data \
               without `toolWindows.refresh` answers the new one while the window still shows the old. A plugin \
               that waits for permissions, for the window or loads \
               is refused as its command is (`plugin.not-now`, `plugin.loading`); a handler past its 5 s or that \
               traps is refused with its code. Reading shows, focuses, selects and scrolls nothing.",
        kind: Kind::Read(&[Source::Shown]),
        scope: Scope::Project,
        runs: Runs::Long,
        limits: Limits { input: 4 * KIB, output: 4 * MIB, time: Duration::from_secs(30) },
        example: Example {
            input: r#"{"window":"acme.sizes.table","count":2}"#,
            output: r#"{"window":"acme.sizes.table","plugin":"acme.sizes","title":"Sizes","kind":"table","columns":[{"id":"file","title":"File","kind":"text","sortable":false},{"id":"lines","title":"Lines","kind":"number","sortable":true}],"sort":{"by":"lines","descending":true},"rows":[{"id":"src/cart.ts","cells":[{"text":"src/cart.ts"},{"text":"1,204"}]},{"id":"src/index.ts","cells":[{"text":"src/index.ts"},{"text":"8"}]}],"total":3,"first":0,"truncated":1,"selected":"src/cart.ts"}"#,
        },
        errors: &[
            ErrorCode::ToolWindowsUnknown,
            ErrorCode::ToolWindowsHidden,
            ErrorCode::ToolWindowsWrongContent,
            ErrorCode::PluginBuiltIn,
            ErrorCode::PluginNotNow,
            ErrorCode::PluginLoading,
            ErrorCode::CallTimeout,
            ErrorCode::ControlAnswerTooLarge,
        ],
        since: "0.8.0",
    }
    ToolWindowsEvent(ToolWindowsEventInput) -> ToolWindowsEventAnswer {
        name: "tool-windows.event",
        summary: "Tells the plugin of a tool window what a person does with an element: Enter, a selection, a node opened, a check box.",
        text: "Calls `event` of the `toolWindowHandler` of the plugin as the window calls it when a person acts on an \
               element: `activated` — Enter or a double click —, `selected` — the selection moved to it —, `expanded` \
               — a node of a tree opened —, `checked` — a check box, with `checked` and, in a table, `cell` —, with \
               the limit of an event, 50 ms. `element` is the id of an element, a row or a node as \
               `tool-windows.content` gives it; it is passed as it is. The handler runs as your call, as a command of \
               the plugin you run with `commands.execute`: it gets neither the clipboard nor the secrets, asks the \
               person nothing and opens no file for them — a service that would is refused (`dialogs.not-asked`) — \
               and what it starts is yours too. A recording of the plugin holds the call: this is how a recording \
               reaches the events of a window that otherwise only a person makes. The window must be open, as for \
               `tool-windows.content`; nothing in it is selected, opened or scrolled. When the handler answers an \
               error, `plugin_error` is that error and the event was told all the same; a plugin that waits for \
               permissions, for the window or loads is refused as its command is (`plugin.not-now`, \
               `plugin.loading`), a handler past its limit or that traps with its code.",
        kind: Kind::Act(&[Effect::WindowEvent]),
        scope: Scope::Project,
        runs: Runs::Long,
        limits: Limits { input: 4 * KIB, output: 16 * KIB, time: Duration::from_secs(15) },
        example: Example {
            input: r#"{"window":"acme.sizes.table","event":"activated","element":"src/cart.ts"}"#,
            output: r#"{"window":"acme.sizes.table","plugin":"acme.sizes","event":"activated","element":"src/cart.ts","milliseconds":2}"#,
        },
        errors: &[
            ErrorCode::ToolWindowsUnknown,
            ErrorCode::ToolWindowsHidden,
            ErrorCode::ToolWindowsWrongContent,
            ErrorCode::ControlInvalidParams,
            ErrorCode::PluginBuiltIn,
            ErrorCode::PluginNotNow,
            ErrorCode::PluginLoading,
            ErrorCode::CallTimeout,
        ],
        since: "0.10.0",
    }
}

/// The refusals of `tool-windows.content`, in the words of the control API (QA-4: the texts for agents are here).
pub mod refusals {
    use webcyclone_core::{ErrorCode, api::errors::ApiError};

    /// The window is registered but not the one in front of an open place: the person does not see it.
    pub fn hidden(window: &str, toggle: &str) -> ApiError {
        ErrorCode::ToolWindowsHidden.error(
            format!("tool window {window}"),
            "the window is not open: its place is closed, or another window of its side is in front of it, so the \
             person does not see it and WebCyclone asks it for nothing",
            "a tool window that is open",
            format!(
                "show it with its command: commands.execute with `{toggle}`, then read it again; reading shows nothing \
                 by itself"
            ),
        )
    }

    /// No such window among the windows of the third-party plugins of the project; `known` are theirs.
    pub fn unknown<'a>(window: &str, known: impl IntoIterator<Item = &'a str>) -> ApiError {
        let near = webcyclone_core::nearest::nearest(window, known, 3);
        let fix = match near.is_empty() {
            true => "no third-party plugin of the project has a tool window: add a `[[tool-window]]` to plugin.toml"
                .to_owned(),
            false => format!(
                "take the id from `[[tool-window]]` of plugin.toml; {}",
                webcyclone_core::nearest::the_nearest(&near)
            ),
        };
        ErrorCode::ToolWindowsUnknown.error(
            format!("tool window {window}"),
            format!("no third-party plugin of the project has a tool window `{window}`"),
            "the id of a `[[tool-window]]` of a third-party plugin of the project",
            fix,
        )
    }

    /// The window is one WebCyclone or a built-in plugin has.
    pub fn built_in(window: &str, plugin: &str) -> ApiError {
        ErrorCode::PluginBuiltIn.error(
            format!("tool window {window}"),
            format!(
                "the window is of `{plugin}`, a part of WebCyclone: the control API reads what third-party plugins \
                 show, not the windows of the person's project, files or version control"
            ),
            "a tool window of a third-party plugin, `global` or `project` in plugins.list",
            "read the files, documents and diagnostics of the project with their methods instead",
        )
    }

    /// A parameter that does not fit the content of the window.
    fn wrong_content(window: &str, message: impl Into<String>, expected: &str) -> ApiError {
        ErrorCode::ToolWindowsWrongContent.error(
            format!("method tool-windows.content, window {window}"),
            message,
            expected,
            "leave the parameter out, or name a window whose content takes it",
        )
    }

    /// The window is drawn by WebCyclone itself.
    pub fn native(window: &str) -> ApiError {
        wrong_content(
            window,
            "the window is drawn by WebCyclone itself: it has no content of a plugin to read",
            "a window whose `content` is a tree, a list, a text, a table or a form",
        )
    }

    /// `parent` of a window that is not a tree.
    pub fn not_a_tree(window: &str) -> ApiError {
        wrong_content(
            window,
            "`parent` names a node of a tree, and the window is not a tree",
            "no `parent`, or a window whose `content` is `tree`",
        )
    }

    /// `sort` by what is no sortable column of the window.
    pub fn no_such_order(window: &str, by: &str) -> ApiError {
        wrong_content(
            window,
            format!("`sort.by` is `{by}`: no sortable column of a table of the window has this id"),
            "the id of a column of the table with `sortable = true`",
        )
    }

    /// A call the code of the plugin did not answer — it waits, loads, did not answer in time, trapped —, with the
    /// state of the plugin now, as plugins.list says it (AG-6).
    pub fn with_state(mut error: ApiError, state: &str) -> ApiError {
        error.message = format!(
            "{}; the plugin is `{state}` now (plugins.list)",
            error.message
        );
        error
    }

    /// What does not fit the event of `tool-windows.event`.
    fn wrong_event(
        window: &str,
        message: impl Into<String>,
        expected: &str,
        fix: &str,
    ) -> ApiError {
        ErrorCode::ToolWindowsWrongContent.error(
            format!("method tool-windows.event, window {window}"),
            message,
            expected,
            fix,
        )
    }

    /// A text, a form or a window WebCyclone draws: nothing in it is an element a person acts on.
    pub fn no_elements(window: &str) -> ApiError {
        wrong_event(
            window,
            "the window has no elements: its content is a text, a form or drawn by WebCyclone",
            "a window whose `content` is a tree, a list or a table",
            "a form runs the command of its button: run it with commands.execute; read the window with \
             tool-windows.content",
        )
    }

    /// `expanded` of a window that is not a tree.
    pub fn expanded_not_a_tree(window: &str) -> ApiError {
        wrong_event(
            window,
            "`expanded` opens a node of a tree, and the window is not a tree",
            "`activated`, `selected` or `checked` for a list or a table",
            "send another event, or name a window whose `content` is `tree`",
        )
    }

    /// `checked` without whether the box is checked.
    pub fn checked_without_value(window: &str) -> ApiError {
        ErrorCode::ControlInvalidParams.error(
            format!("method tool-windows.event, window {window}: `checked`"),
            "the event `checked` needs `checked`: whether the box is checked now",
            "`checked`: true or false with the event `checked`",
            "add `\"checked\": true` or `false`, and `cell` for a check box of a table",
        )
    }

    /// `checked` or `cell` with another event.
    pub fn value_without_checked(window: &str) -> ApiError {
        ErrorCode::ControlInvalidParams.error(
            format!("method tool-windows.event, window {window}: `checked`"),
            "`checked` and `cell` belong to the event `checked` only",
            "`checked` and `cell` only with the event `checked`",
            "leave them out, or send the event `checked`",
        )
    }

    /// Even the first element of the answer does not fit into it.
    pub fn too_large(window: &str, bytes: usize, most: usize) -> ApiError {
        ErrorCode::ControlAnswerTooLarge.error(
            format!("tool-windows.content, window {window}"),
            format!("the first element alone makes an answer of {bytes} bytes, more than {most}"),
            format!("an answer of at most {most} bytes"),
            "ask the person to look at the window",
        )
    }
}

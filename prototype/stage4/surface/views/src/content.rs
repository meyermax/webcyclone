//! What a plugin says about a table and a form: the Rust shape of the WIT proposed for 0.4.0
//! (`docs/plans/stage-4/report-step-1-surface.md`, section of the contract). Nothing here is drawn by the
//! plugin: the core draws it (AR-5).

/// A text: from the string resources of the plugin (translated, QA-4) or data shown as it is (a file name).
/// The same as `pick-label` of 0.3, proposed for nodes, items and cells too (question 31 of 0050).
#[derive(Clone, Debug, PartialEq)]
pub enum Label {
    Message { key: String, arguments: Vec<(String, String)> },
    Data(String),
}

impl Label {
    pub fn data(text: impl Into<String>) -> Self {
        Self::Data(text.into())
    }

    pub fn message(key: &str) -> Self {
        Self::Message { key: key.into(), arguments: Vec::new() }
    }
}

/// `tool-windows.content-kind.table(table-content)`: the columns are data of the manifest.
#[derive(Clone, Debug)]
pub struct TableContent {
    pub columns: Vec<TableColumn>,
}

#[derive(Clone, Debug)]
pub struct TableColumn {
    pub id: String,
    /// Key of the title in the string resources.
    pub title_key: String,
    pub kind: ColumnKind,
    /// Logical pixels; absent: the core decides. The user may resize; the core remembers it.
    pub width: Option<u32>,
    /// The core asks the plugin for the rows in this order (`table-sort`).
    pub sortable: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ColumnKind {
    /// Left-aligned text.
    Text,
    /// Right-aligned, written by the core with the separators of the language.
    Number,
    /// A check box; a click is the event `checked`.
    Check,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TableSort {
    pub column: usize,
    pub descending: bool,
}

/// What `tool-window-handler.table-rows(window, sort, offset, count)` returns.
#[derive(Clone, Debug)]
pub struct TablePage {
    /// All rows of the table, so that the scroll bar is right before they are all asked for.
    pub total: u32,
    pub offset: u32,
    pub rows: Vec<TableRow>,
}

#[derive(Clone, Debug)]
pub struct TableRow {
    /// Unique and stable, as `tree-node.id`.
    pub id: String,
    /// One a column, in the order of the columns.
    pub cells: Vec<TableCell>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum TableCell {
    Label(Label),
    Number(f64),
    Check(bool),
}

/// What the user did in a table, for `tool-window-event`.
#[derive(Clone, Debug, PartialEq)]
pub enum TableEvent {
    Selected(String),
    Activated(String),
    /// The row, the column, the new state. The core shows it at once; the plugin refreshes if it disagrees.
    Checked { row: String, column: String, checked: bool },
}

/// `tool-window-handler.form(window) -> form-content`.
#[derive(Clone, Debug)]
pub struct FormContent {
    pub fields: Vec<FormField>,
    /// The button: a command of the plugin with a parameter for each field, named by its id.
    pub submit: Submit,
}

#[derive(Clone, Debug)]
pub struct Submit {
    pub title_key: String,
    pub command: String,
}

#[derive(Clone, Debug)]
pub struct FormField {
    /// The name of the argument of the command.
    pub id: String,
    pub label_key: String,
    pub description_key: Option<String>,
    pub required: bool,
    pub kind: FieldKind,
    /// Why the last value was not taken, from the plugin (as `dialogs.ask-text` has).
    pub error: Option<Label>,
}

#[derive(Clone, Debug)]
pub enum FieldKind {
    Text { value: String, placeholder_key: Option<String> },
    Number { value: Option<f64>, min: Option<f64>, max: Option<f64>, integer: bool },
    Check { value: bool },
    Choice { value: Option<String>, choices: Vec<(String, Label)> },
}

/// `values.value` of the contract.
#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Boolean(bool),
    Integer(i64),
    Number(f64),
    Text(String),
}

/// What the button of a form does: `commands.execute(command, arguments)` with the values.
#[derive(Clone, Debug, PartialEq)]
pub struct Submitted {
    pub command: String,
    pub arguments: Vec<(String, Value)>,
}

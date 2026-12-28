//! What a tool window shows, read for the control API (docs/decisions/0107): the content is asked of the plugin with
//! the calls the panel makes when it draws — `tree-children`, `list-items`, `text`, `table-rows` by pages of
//! [`PAGE`], `form` — and made into what the panel would draw by the code that makes it for the panel
//! ([`Level::of_nodes`], [`Level::of_items`], [`Text::new`], [`Page::of`], [`Form::of`]): one line of a label, its
//! cut past 500 UTF-16 code units, the numbers in the language of the interface, the texts of the resources. The
//! selection and the order of a table are the panel's. Nothing of the panel changes: it shows, focuses, selects,
//! scrolls and asks nothing because of a read, and also works when the window is not drawn, when the panel itself asks
//! nothing.

use std::{future::Future, ops::Range, pin::Pin};

use rust_i18n::t;
use webcyclone_core::api::{
    commands::Command,
    errors::ApiError,
    icons::Icon,
    tool_windows::{CellKind, ContentKind, FormContent, TableSort},
};

use super::{
    super::{
        elements::{Element, Level},
        form::{Form, Input, Kind},
        table::{Cell, PAGE, Page},
        text::SharedString,
    },
    Content, Panel, Requester, Text, failure, texts_of,
};

/// What to read.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ReadRequest {
    /// Of a tree: the node whose children to read; the top level without it.
    pub parent: Option<String>,
    /// The first element, row or line.
    pub first: u32,
    /// How many from `first` on; at least one.
    pub count: u32,
    /// Of a table: the order; `None` — the one the panel shows.
    pub sort: Option<TableSort>,
}

/// Why a read cannot be made: said before the plugin is asked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ReadRefusal {
    /// The window draws itself: it has no content to ask for.
    Native,
    /// `parent` of a window that is not a tree.
    NotATree,
    /// `sort` of a window that is not a table, or by a column that does not sort.
    NoSuchOrder(String),
    /// What the core says when it cannot start the call: the plugin waits, loads, is not registered.
    Call(ApiError),
}

/// The content as the window draws it.
#[derive(Clone, Debug, PartialEq)]
pub enum ReadContent {
    /// A level of a tree or a list: all of its elements, in their order.
    Elements(Vec<ReadElement>),
    /// The lines of a text.
    Lines(Vec<String>),
    Table {
        total: u32,
        /// The index of the first of `rows`: the first row of the page of the first one asked.
        from: u32,
        /// The rows of the pages asked, in their order.
        rows: Vec<ReadRow>,
    },
    Form(ReadForm),
}

/// What the window shows instead of the content, or the content.
#[derive(Clone, Debug, PartialEq)]
pub enum Shown {
    Content(ReadContent),
    /// The handler of the plugin answered an error, or did not answer: the window shows `message`.
    Failed {
        message: String,
        error: ApiError,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReadElement {
    pub id: String,
    pub label: String,
    /// In UTF-16 code units of `label`.
    pub matches: Vec<Range<u32>>,
    pub detail: Option<String>,
    pub icon: Option<String>,
    pub check: Option<bool>,
    pub expandable: bool,
    pub expanded: bool,
    pub busy: bool,
    pub path: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReadColumn {
    pub id: String,
    pub title: String,
    pub kind: CellKind,
    pub sortable: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReadRow {
    pub id: String,
    pub cells: Vec<ReadCell>,
}

/// A cell as it is drawn: a text (a number as written), a check box, an icon with its label; an empty one has none.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ReadCell {
    pub text: Option<String>,
    pub check: Option<bool>,
    pub icon: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ReadForm {
    pub fields: Vec<ReadField>,
    pub submit: String,
    pub command: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ReadField {
    pub id: String,
    pub label: String,
    pub description: Option<String>,
    pub required: bool,
    pub kind: ReadFieldKind,
    /// As the field shows it when it comes: a text, a number as written, `true`/`false`, the value of a choice.
    pub value: Option<String>,
    pub placeholder: Option<String>,
    pub min: Option<f64>,
    pub max: Option<f64>,
    pub integer: bool,
    /// The values of a choice and what each says.
    pub choices: Vec<(String, String)>,
    pub error: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReadFieldKind {
    Text,
    Number,
    Check,
    Choice,
}

/// What the panel has, at the moment of the read, besides the content.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reading {
    pub plugin: String,
    /// In the language of the interface.
    pub title: String,
    pub kind: ContentKind,
    /// Of a table.
    pub columns: Vec<ReadColumn>,
    /// Of a table: the order of the rows.
    pub sort: Option<TableSort>,
    /// The id of the element or the row the person selected.
    pub selected: Option<String>,
}

/// The content on its way from the plugin.
pub type Read = Pin<Box<dyn Future<Output = Shown> + Send>>;

/// What the window reads when it has nothing to show: the text of an empty window.
pub fn empty_text() -> String {
    t!("tool_windows.empty").into_owned()
}

impl Panel {
    /// Starts the read of what the window shows: the calls of the plugin start now, on this thread, as the ones of
    /// the panel do; the future makes what they answer into what the panel draws, wherever it is awaited.
    pub(crate) fn read(
        &self,
        request: &ReadRequest,
        requester: &Requester,
    ) -> Result<(Reading, Read), ReadRefusal> {
        let window = self.entry.value.id.clone();
        let content = self.entry.value.content.clone();
        let calls = &requester.calls;
        let registry = calls.registry().clone();
        let plugin = self.entry.plugin.to_string();
        let texts = texts_of(&registry, &plugin);
        let mut reading = Reading {
            plugin: plugin.clone(),
            title: self.title.to_string(),
            kind: content.clone(),
            columns: Vec::new(),
            sort: None,
            selected: self.selected_element().map(|id| id.to_string()),
        };
        if request.parent.is_some() && content != ContentKind::Tree {
            return Err(ReadRefusal::NotATree);
        }
        let table = match (&self.content, &content) {
            (Content::Table(state), ContentKind::Table(_)) => Some(&state.table),
            _ => None,
        };
        if let Some(sort) = &request.sort {
            let sortable = table.is_some_and(|table| {
                let mut columns = table.columns().iter();
                columns.any(|column| column.id.as_ref() == sort.by && column.sortable)
            });
            if !sortable {
                return Err(ReadRefusal::NoSuchOrder(sort.by.clone()));
            }
        }
        let shown: Read = match &content {
            ContentKind::Native(_) => return Err(ReadRefusal::Native),
            ContentKind::List => {
                let call = calls.list_items(&window).map_err(ReadRefusal::Call)?;
                let expansion = Expansion::None;
                Box::pin(async move {
                    match call.await {
                        Ok(items) => {
                            let level = Level::of_items(items, &texts);
                            Shown::Content(ReadContent::Elements(elements(&level, &expansion)))
                        }
                        Err(error) => failed(error),
                    }
                })
            }
            ContentKind::Tree => {
                let call = calls
                    .tree_children(&window, request.parent.as_deref())
                    .map_err(ReadRefusal::Call)?;
                let expansion = match &self.content {
                    Content::Elements(elements) => Expansion::Of(elements.expansion()),
                    _ => Expansion::None,
                };
                Box::pin(async move {
                    match call.await {
                        Ok(nodes) => {
                            let level = Level::of_nodes(nodes, &texts);
                            Shown::Content(ReadContent::Elements(elements(&level, &expansion)))
                        }
                        Err(error) => failed(error),
                    }
                })
            }
            ContentKind::Text => {
                let call = calls.text(&window).map_err(ReadRefusal::Call)?;
                Box::pin(async move {
                    match call.await {
                        Ok(text) => {
                            let text = Text::new(&text);
                            let lines = text.lines.iter().map(|line| line.to_string());
                            Shown::Content(ReadContent::Lines(lines.collect()))
                        }
                        Err(error) => failed(error),
                    }
                })
            }
            ContentKind::Table(_) => {
                let Some(table) = table else {
                    return Err(ReadRefusal::Native);
                };
                reading.columns = table
                    .columns()
                    .iter()
                    .map(|column| ReadColumn {
                        id: column.id.to_string(),
                        title: column.title.to_string(),
                        kind: column.kind,
                        sortable: column.sortable,
                    })
                    .collect();
                let sort = request.sort.clone().or_else(|| table.sort().cloned());
                reading.sort = sort.clone();
                let kinds = table.kinds();
                // The pages the window asks for the rows from `first` on, all started now, as the ones in sight are.
                let last = request.first.saturating_add(request.count.max(1) - 1);
                let pages = (request.first / PAGE)..=(last / PAGE);
                let mut asked = Vec::new();
                for page in pages {
                    let call = calls
                        .table_rows(&window, sort.clone(), page.saturating_mul(PAGE), PAGE)
                        .map_err(ReadRefusal::Call)?;
                    asked.push(call);
                }
                let from = (request.first / PAGE).saturating_mul(PAGE);
                Box::pin(async move {
                    let mut total = None;
                    let mut rows = Vec::new();
                    for call in asked {
                        let (got, page_rows) = match call.await {
                            Ok(answer) => Page::of(answer, &kinds, &texts).into_parts(),
                            Err(error) => return failed(error),
                        };
                        total.get_or_insert(got);
                        rows.extend(page_rows.into_iter().map(|row| ReadRow {
                            id: row.id.to_string(),
                            cells: row.cells.into_iter().map(cell).collect(),
                        }));
                    }
                    Shown::Content(ReadContent::Table {
                        total: total.unwrap_or(0),
                        from,
                        rows,
                    })
                })
            }
            ContentKind::Form => {
                let call = calls.form(&window).map_err(ReadRefusal::Call)?;
                let locale = rust_i18n::locale().to_string();
                Box::pin(async move {
                    match call.await {
                        Ok(content) => Shown::Content(ReadContent::Form(form(
                            content, registry, plugin, locale, texts,
                        ))),
                        Err(error) => failed(error),
                    }
                })
            }
        };
        Ok((reading, shown))
    }
}

/// What the window shows for an error of the call: its text, and the error.
fn failed(error: ApiError) -> Shown {
    Shown::Failed {
        message: failure(&error).to_string(),
        error,
    }
}

/// How the panel shows the nodes expanded: the ones the person expanded or collapsed, and of the others what the
/// plugin asked.
enum Expansion {
    None,
    Of(super::super::elements::Expanded),
}

fn elements(level: &Level, expansion: &Expansion) -> Vec<ReadElement> {
    level
        .elements()
        .iter()
        .map(|element| element_of(element, expansion))
        .collect()
}

fn element_of(element: &Element, expansion: &Expansion) -> ReadElement {
    let asked = element.starts_expanded && element.expandable;
    let expanded = match expansion {
        Expansion::None => asked,
        Expansion::Of(expanded) => expanded.is_expanded(&element.id, asked),
    };
    ReadElement {
        id: element.id.to_string(),
        label: element.label.to_string(),
        matches: element
            .matches
            .iter()
            .map(|range| utf16(&element.label, range.start)..utf16(&element.label, range.end))
            .collect(),
        detail: element.detail.as_ref().map(SharedString::to_string),
        icon: element.icon.as_ref().map(icon_name),
        check: element.check,
        expandable: element.expandable,
        expanded: element.expandable && expanded,
        busy: element.busy,
        path: element.path.as_ref().map(SharedString::to_string),
    }
}

/// The UTF-16 code units before the byte `at` of `text`.
fn utf16(text: &str, at: usize) -> u32 {
    let before = text.get(..at).unwrap_or(text);
    before.encode_utf16().count() as u32
}

fn cell(cell: Cell) -> ReadCell {
    match cell {
        Cell::Text(text) | Cell::Number(text) => ReadCell {
            text: Some(text.to_string()),
            ..ReadCell::default()
        },
        Cell::Check(checked) => ReadCell {
            check: Some(checked),
            ..ReadCell::default()
        },
        Cell::Icon { icon, label } => ReadCell {
            text: Some(label.to_string()),
            icon: Some(icon_name(&icon)),
            ..ReadCell::default()
        },
        Cell::Empty => ReadCell::default(),
    }
}

/// A form as the panel makes it from the answer, with the values the plugin gave.
fn form(
    content: FormContent,
    registry: webcyclone_core::Registry,
    plugin: String,
    locale: String,
    texts: Box<super::super::elements::Texts>,
) -> ReadForm {
    let command = registry.find::<Command>(&content.submit.command);
    let parameters = command.map(|command| command.value.parameters.clone());
    let keys = move |key: &str| registry.text(&plugin, key, &locale);
    let form = Form::of(content, &parameters.unwrap_or_default(), &keys, &*texts);
    let fields = form.fields.into_iter().map(|field| {
        let (kind, value, placeholder, min, max, integer, choices) =
            match (&field.kind, field.value) {
                (Kind::Text { placeholder }, Input::Text(text)) => (
                    ReadFieldKind::Text,
                    Some(text).filter(|text| !text.is_empty()),
                    placeholder.as_ref().map(SharedString::to_string),
                    None,
                    None,
                    false,
                    Vec::new(),
                ),
                (
                    Kind::Number {
                        min, max, integer, ..
                    },
                    Input::Number(text),
                ) => (
                    ReadFieldKind::Number,
                    Some(text).filter(|text| !text.is_empty()),
                    None,
                    *min,
                    *max,
                    *integer,
                    Vec::new(),
                ),
                (Kind::Check, Input::Check(checked)) => (
                    ReadFieldKind::Check,
                    Some(checked.to_string()),
                    None,
                    None,
                    None,
                    false,
                    Vec::new(),
                ),
                (Kind::Choice(choices), Input::Choice(index)) => (
                    ReadFieldKind::Choice,
                    index
                        .and_then(|index| choices.get(index))
                        .map(|(value, _)| value.clone()),
                    None,
                    None,
                    None,
                    false,
                    choices
                        .iter()
                        .map(|(value, label)| (value.clone(), label.to_string()))
                        .collect(),
                ),
                // The panel makes the kind and the value of a field together.
                (_, _) => (
                    ReadFieldKind::Text,
                    None,
                    None,
                    None,
                    None,
                    false,
                    Vec::new(),
                ),
            };
        ReadField {
            id: field.id.to_string(),
            label: field.label.to_string(),
            description: field.description.as_ref().map(SharedString::to_string),
            required: field.required,
            kind,
            value,
            placeholder,
            min,
            max,
            integer,
            choices,
            error: field.plugin_error.as_ref().map(SharedString::to_string),
        }
    });
    ReadForm {
        fields: fields.collect(),
        submit: form.submit_title.to_string(),
        command: form.command,
    }
}

/// What an icon stands for, in a word: `file:<name>`, `directory`, `symbol:<kind>`, `severity:<severity>`,
/// `action:<name>`, `picture:<path>`.
pub fn icon_name(icon: &Icon) -> String {
    match icon {
        Icon::File(name) => format!("file:{name}"),
        Icon::Directory => "directory".to_owned(),
        Icon::Symbol(kind) => format!("symbol:{}", kebab(&format!("{kind:?}"))),
        Icon::Severity(severity) => format!("severity:{}", kebab(&format!("{severity:?}"))),
        Icon::Action(action) => format!("action:{}", kebab(&format!("{action:?}"))),
        Icon::Picture(path) => format!("picture:{path}"),
    }
}

/// `TypeParameter` is `type-parameter`.
fn kebab(name: &str) -> String {
    let mut written = String::with_capacity(name.len() + 4);
    for (index, character) in name.chars().enumerate() {
        if character.is_uppercase() {
            if index > 0 {
                written.push('-');
            }
            written.extend(character.to_lowercase());
        } else {
            written.push(character);
        }
    }
    written
}

#[cfg(test)]
mod tests {
    use webcyclone_core::api::{icons::ActionIcon, languages::SymbolKind};

    use super::*;

    /// AG-2: an icon is named by what it stands for, in the words of `icons.wit`.
    #[test]
    fn ag2_an_icon_is_named_in_the_words_of_the_contract() {
        assert_eq!(
            icon_name(&Icon::Action(ActionIcon::ExpandAll)),
            "action:expand-all"
        );
        assert_eq!(
            icon_name(&Icon::Symbol(SymbolKind::TypeParameter)),
            "symbol:type-parameter"
        );
        assert_eq!(icon_name(&Icon::File("a.ts".into())), "file:a.ts");
        assert_eq!(icon_name(&Icon::Directory), "directory");
    }

    /// AG-2: the parts of a label that stand out are given in UTF-16 code units of the label as shown.
    #[test]
    fn ag2_the_matches_of_a_label_are_utf16_units() {
        let label = "мир 𝄞 x";
        let byte = label.find('x').unwrap();
        assert_eq!(utf16(label, byte), 7);
        assert_eq!(utf16(label, 0), 0);
    }
}

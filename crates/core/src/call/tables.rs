//! The content of a table and of a form of a tool window (PL-9): the rows by pages and the fields. An
//! answer is checked on the thread of the plugin before it reaches the window, so an answer that cannot be
//! shown ends the call with an error of the plugin, which the window shows, and not with a panic (REL-1).

use std::collections::{BTreeSet, HashSet};

use super::{Call, Calls, Request, running::Handle};
use crate::{
    api::{
        commands::Command,
        errors::ApiError,
        texts::{Label, Message},
        tool_windows::{
            ContentKind, FieldKind, FormContent, FormField, TableCell, TablePage, TableSort,
        },
        values::ValueKind,
    },
    error::ErrorCode,
    labels,
    registry::Registry,
};

impl Calls {
    /// Asks for at most `count` rows of a table from the row `first` on, in the order of `sort`, absent: the
    /// plugin's own (`tool-window-handler.table-rows`). Dropping the request cancels it: the window drops a
    /// page that went out of sight before it came. A page that is not what was asked for ends the request
    /// with `tool-windows.invalid-table`; a text of a cell that is too long is cut (AR-4).
    pub fn table_rows(
        &self,
        window: &str,
        sort: Option<TableSort>,
        first: u32,
        count: u32,
    ) -> Result<Request<TablePage>, ApiError> {
        let (found, place) = self.found_tool_window(window, Some(Kind::Table))?;
        let depth = super::asked_depth(&found.record, window, &place)?;
        let columns = match &found.entry.value.content {
            ContentKind::Table(table) => table.columns.len(),
            _ => 0,
        };
        let window = window.to_owned();
        let checked = place.clone();
        let handle: Handle<TablePage> = Box::new(move |handlers| {
            let rows = handlers.tool_window_handler.as_ref()?;
            let rows = rows.table_rows(window, sort, first, count);
            // Here, on a thread of the plugin: a page may have thousands of cells.
            Some(Box::pin(async move {
                let mut page = rows.await?;
                check_page(&checked, columns, first, count, &mut page)?;
                Ok(page)
            }))
        });
        let limit = Some(self.limits.command);
        let started = self.started_at(found.record, place, limit, handle, depth);
        Ok(started.request())
    }

    /// Asks for the fields of a form (`tool-window-handler.form`). A form that contradicts itself or the
    /// command of its button ends the call with `tool-windows.invalid-form`, a text it names that the plugin
    /// does not have with `strings.missing-text`.
    pub fn form(&self, window: &str) -> Result<Call<FormContent>, ApiError> {
        let (found, place) = self.found_tool_window(window, Some(Kind::Form))?;
        let depth = super::asked_depth(&found.record, window, &place)?;
        let registry = self.registry.clone();
        let plugin = found.entry.plugin.to_string();
        let window = window.to_owned();
        let checked = place.clone();
        let handle: Handle<FormContent> = Box::new(move |handlers| {
            let form = handlers.tool_window_handler.as_ref()?.form(window);
            Some(Box::pin(async move {
                let mut form = form.await?;
                check_form(&registry, &plugin, &checked, &mut form)?;
                Ok(form)
            }))
        });
        Ok(self.start_at(found.record, place, handle, depth))
    }
}

/// The biggest form: its fields, the choices of one, the bytes of the text in one (docs/decisions/0216).
const MAX_FIELDS: usize = 100;
const MAX_CHOICES: usize = 1_000;
const MAX_VALUE: usize = 100_000;

/// What a tool window shows, without its data: the content of a call is compared by it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Kind {
    Tree,
    List,
    Text,
    Table,
    Form,
    Native,
}

impl Kind {
    pub(super) fn of(content: &ContentKind) -> Self {
        match content {
            ContentKind::Tree => Self::Tree,
            ContentKind::List => Self::List,
            ContentKind::Text => Self::Text,
            ContentKind::Table(_) => Self::Table,
            ContentKind::Form => Self::Form,
            ContentKind::Native(_) => Self::Native,
        }
    }
}

/// The rows from `first` on, at most `count` of them, each with a cell for each column and an id of its own.
fn check_page(
    place: &str,
    columns: usize,
    first: u32,
    count: u32,
    page: &mut TablePage,
) -> Result<(), ApiError> {
    let invalid = |message: String| {
        Err(ErrorCode::ToolWindowsInvalidTable.error(
            place,
            message,
            "the rows that were asked for: from `first` on, at most `count` of them, each with a cell for \
             every column and an id of its own",
            "answer `table-rows` with the page that was asked for",
        ))
    };
    if page.first != first {
        return invalid(format!(
            "the page starts at the row {}, the core asked from the row {first}",
            page.first
        ));
    }
    if page.rows.len() > count as usize {
        return invalid(format!(
            "the page has {} rows, the core asked for at most {count}",
            page.rows.len()
        ));
    }
    // Past the end of a table that got shorter there are no rows, and that is no mistake.
    let end = u64::from(first) + page.rows.len() as u64;
    if !page.rows.is_empty() && u64::from(page.total) < end {
        return invalid(format!(
            "the table has {} rows, but the page reaches the row {end}",
            page.total
        ));
    }
    let mut ids = HashSet::with_capacity(page.rows.len());
    for row in &page.rows {
        if row.cells.len() != columns {
            return invalid(format!(
                "the row `{}` has {} cells, the table has {columns} columns",
                row.id,
                row.cells.len()
            ));
        }
        if !ids.insert(row.id.as_str()) {
            return invalid(format!("the row `{}` is in the page twice", row.id));
        }
    }
    // A text of the resources is the plugin's own and short.
    for cell in page.rows.iter_mut().flat_map(|row| &mut row.cells) {
        match cell {
            TableCell::Label(label) => bound(label),
            TableCell::Icon(icon) => bound(&mut icon.label),
            TableCell::Number(_) | TableCell::Check(_) => {}
        }
    }
    Ok(())
}

fn bound(label: &mut Label) {
    if let Label::Data(text) = label {
        labels::bound(text, &mut Vec::new());
    }
}

/// The fields have ids of their own, each the name of a parameter of the command of the button, of its kind;
/// a required parameter has a field that is required too, so the button never runs the command without it; a
/// choice is one of its choices; a number is finite, within its limits and whole where it has to be.
fn check_form(
    registry: &Registry,
    plugin: &str,
    place: &str,
    form: &mut FormContent,
) -> Result<(), ApiError> {
    let invalid = |message: String| {
        Err(ErrorCode::ToolWindowsInvalidForm.error(
            place,
            message,
            "fields with ids of their own, each the name of a parameter of the command of the button of its \
             kind; a field for each required parameter, required too; choices of their own with the value among \
             them; finite numbers, the minimum not above the maximum",
            "correct the answer of `form` or the parameters of the command",
        ))
    };
    // Every field is drawn and looked at with each key: not a table without end (docs/decisions/0216).
    if form.fields.len() > MAX_FIELDS {
        return invalid(format!(
            "the form has {} fields, at most {MAX_FIELDS}",
            form.fields.len()
        ));
    }
    let command = form.submit.command.as_str();
    let Some(command) = registry
        .find::<Command>(command)
        .filter(|entry| entry.plugin.as_str() == plugin)
    else {
        return invalid(format!(
            "the plugin has no command `{command}` for the button"
        ));
    };
    let command = &command.value;
    let mut ids = BTreeSet::new();
    for field in &form.fields {
        let id = field.id.as_str();
        if !ids.insert(id) {
            return invalid(format!("the field `{id}` is listed twice"));
        }
        let parameters = &mut command.parameters.iter();
        let Some(parameter) = parameters.find(|parameter| parameter.name == id) else {
            return invalid(format!(
                "the command `{}` has no parameter `{id}`",
                command.id
            ));
        };
        let fits = match &field.kind {
            FieldKind::Text(_) | FieldKind::Choice(_) => parameter.kind == ValueKind::Text,
            FieldKind::Number(number) => {
                parameter.kind == ValueKind::Number
                    || (parameter.kind == ValueKind::Integer && number.integer)
            }
            FieldKind::Check(_) => parameter.kind == ValueKind::Boolean,
        };
        if !fits {
            return invalid(format!(
                "the field `{id}` is {}, the parameter of the command is of the kind {}",
                describe(field),
                parameter.kind
            ));
        }
        let always_has_a_value = matches!(field.kind, FieldKind::Check(_));
        if parameter.required && !field.required && !always_has_a_value {
            return invalid(format!(
                "the command requires the parameter `{id}`, and its field may be left empty"
            ));
        }
        if let Some(problem) = problem_of(field) {
            return invalid(problem);
        }
    }
    let parameters = &mut command.parameters.iter();
    if let Some(missing) =
        parameters.find(|parameter| parameter.required && !ids.contains(parameter.name.as_str()))
    {
        return invalid(format!(
            "the command requires the parameter `{}`, and no field gives it",
            missing.name
        ));
    }
    check_texts(registry, plugin, place, form)?;
    for field in &mut form.fields {
        if let FieldKind::Choice(choice) = &mut field.kind {
            for choice in &mut choice.choices {
                bound(&mut choice.label);
            }
        }
        if let Some(error) = &mut field.error {
            bound(error);
        }
    }
    Ok(())
}

/// `a text field`
fn describe(field: &FormField) -> &'static str {
    match &field.kind {
        FieldKind::Text(_) => "a text field",
        FieldKind::Number(number) if number.integer => "a field of a whole number",
        FieldKind::Number(_) => "a field of a number",
        FieldKind::Check(_) => "a check box",
        FieldKind::Choice(_) => "a choice",
    }
}

/// What contradicts itself in a field, whatever the command is.
fn problem_of(field: &FormField) -> Option<String> {
    let id = &field.id;
    match &field.kind {
        FieldKind::Number(number) => {
            let values = [number.value, number.min, number.max];
            if let Some(value) = values
                .into_iter()
                .flatten()
                .find(|value| !value.is_finite())
            {
                return Some(format!(
                    "the field `{id}` has {value}, which is not a finite number"
                ));
            }
            if let (Some(min), Some(max)) = (number.min, number.max)
                && min > max
            {
                return Some(format!(
                    "the minimum {min} of the field `{id}` is above its maximum {max}"
                ));
            }
            let value = number.value?;
            (number.integer && value.fract() != 0.0)
                .then(|| format!("the value {value} of the field `{id}` is not a whole number"))
        }
        FieldKind::Choice(choice) => {
            if choice.choices.is_empty() {
                return Some(format!("the choice `{id}` has no choices"));
            }
            if choice.choices.len() > MAX_CHOICES {
                return Some(format!(
                    "the field `{id}` has {} choices, at most {MAX_CHOICES}",
                    choice.choices.len()
                ));
            }
            let mut values = BTreeSet::new();
            if let Some(twice) = choice
                .choices
                .iter()
                .find(|choice| !values.insert(&choice.value))
            {
                return Some(format!(
                    "the choice `{}` is listed twice in the field `{id}`",
                    twice.value
                ));
            }
            let value = choice.value.as_ref()?;
            (!values.contains(value))
                .then(|| format!("`{value}` is not one of the choices of the field `{id}`"))
        }
        FieldKind::Text(text) if text.value.len() > MAX_VALUE => Some(format!(
            "the text of the field `{id}` has {} bytes, at most {MAX_VALUE}",
            text.value.len()
        )),
        FieldKind::Text(_) | FieldKind::Check(_) => None,
    }
}

/// The texts of the resources that the form names are there (QA-4).
fn check_texts(
    registry: &Registry,
    plugin: &str,
    place: &str,
    form: &FormContent,
) -> Result<(), ApiError> {
    let key = |key: &str| Message {
        key: key.to_owned(),
        arguments: Vec::new(),
    };
    let check = |message: &Message| registry.check_message(plugin, message, place);
    check(&key(&form.submit.title_key))?;
    for field in &form.fields {
        let keys = [Some(&field.label_key), field.description_key.as_ref()];
        let placeholder = match &field.kind {
            FieldKind::Text(text) => text.placeholder_key.as_ref(),
            _ => None,
        };
        for text in keys.into_iter().chain([placeholder]).flatten() {
            check(&key(text))?;
        }
        let choices = match &field.kind {
            FieldKind::Choice(choice) => {
                choice.choices.iter().map(|choice| &choice.label).collect()
            }
            _ => Vec::new(),
        };
        for label in choices.into_iter().chain(&field.error) {
            if let Label::Message(message) = label {
                check(message)?;
            }
        }
    }
    Ok(())
}

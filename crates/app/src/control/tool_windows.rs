//! `tool-windows.content` (docs/decisions/0107; review B of stage 5, finding A3): what a tool window of a third-party
//! plugin shows the person, asked of the plugin by the panel of the window the way it asks when it draws
//! (`ToolWindowPanel::read`) — the same calls, limits and preparation —, also when the window of the project is not
//! drawn and the panel asks nothing. On the main thread: the project, the window, whether it is open, the selection and
//! the order of the panel, and the calls started; their answers are made into what the panel draws, and the answer
//! cut to its size, on the thread of the server (AR-4). The calls are the agent's: the server runs the handler of
//! every method in the area of the agent (docs/decisions/0102).

use std::{future::Future, time::Instant};

use gpui_kit::App;
use webcyclone_control_api::{
    Call, Handlers, Pending, json_size,
    table::{MIB, Spec as _},
    tool_windows::{
        Cell, CellKind, Choice, Column, ContentKind, Element, Field, FieldKind, Form, Row, Sort,
        Span, ToolWindowsContent, ToolWindowsContentAnswer, ToolWindowsContentInput,
        ToolWindowsEvent, ToolWindowsEventAnswer, ToolWindowsEventInput, WindowEvent, refusals,
    },
    types::Error,
};
use webcyclone_core::api::{
    errors::ApiError,
    tool_windows::{self as contract, TableSort, ToolWindow},
};
use webcyclone_ui::reading::{
    ReadCell, ReadColumn, ReadContent, ReadElement, ReadField, ReadFieldKind, ReadRefusal,
    ReadRequest, Shown, empty_text,
};

use super::{acting, project, shown};

pub(super) fn register(handlers: &mut Handlers<App>) {
    handlers.long::<ToolWindowsContent>(|cx, call, input| match start(cx, &call, input) {
        Ok(answer) => Pending::new(answer),
        Err(error) => Pending::ready(Err(error)),
    });
    handlers.long::<ToolWindowsEvent>(|cx, call, input| match tell(cx, &call, input) {
        Ok(answer) => Pending::new(answer),
        Err(error) => Pending::ready(Err(error)),
    });
}

/// How much of the answer the elements, rows or lines may take: the limit of the method, less a margin for the rest.
fn budget() -> usize {
    ToolWindowsContent::METHOD.limits.output - MIB / 4
}

fn start(
    cx: &mut App,
    call: &Call,
    input: ToolWindowsContentInput,
) -> Result<impl Future<Output = Result<ToolWindowsContentAnswer, ApiError>> + Send + use<>, ApiError>
{
    let app = project::of_call(cx, call)?;
    let window = input.window.clone();
    let Some(entry) = app.registry.find::<ToolWindow>(&window) else {
        let windows = app.registry.all::<ToolWindow>();
        let theirs = windows
            .iter()
            .filter(|entry| shown::is_theirs(&app, entry.plugin.as_str()));
        let known: Vec<&str> = theirs.map(|entry| entry.value.id.as_str()).collect();
        let unknown = refusals::unknown(&window, known.iter().copied());
        return Err(acting::unless_not_registered(
            &app,
            "tool window",
            &window,
            "plugins.list",
            unknown,
        ));
    };
    let plugin = entry.plugin.to_string();
    if !shown::is_theirs(&app, &plugin) {
        return Err(refusals::built_in(&window, &plugin));
    }
    let main_window = app.main_window.read(cx);
    if main_window.is_tool_window_open(&window, cx) != Some(true) {
        return Err(refusals::hidden(&window, &entry.value.toggle_command));
    }
    let Some(panel) = main_window.tool_window(&window, cx) else {
        return Err(refusals::hidden(&window, &entry.value.toggle_command));
    };
    let (first, count) = (input.first(), input.count());
    let request = ReadRequest {
        parent: input.parent.clone(),
        first,
        count,
        sort: input.sort.as_ref().map(|sort| TableSort {
            by: sort.by.clone(),
            descending: sort.descending,
        }),
    };
    let (reading, content) = panel
        .read(cx)
        .read(&request)
        .map_err(|refusal| match refusal {
            ReadRefusal::Native => refusals::native(&window),
            ReadRefusal::NotATree => refusals::not_a_tree(&window),
            ReadRefusal::NoSuchOrder(by) => refusals::no_such_order(&window, &by),
            ReadRefusal::Call(error) => error,
        })?;
    let kind = match reading.kind {
        contract::ContentKind::Tree => ContentKind::Tree,
        contract::ContentKind::List => ContentKind::List,
        contract::ContentKind::Text => ContentKind::Text,
        contract::ContentKind::Table(_) => ContentKind::Table,
        // `read` refuses a native window.
        contract::ContentKind::Form | contract::ContentKind::Native(_) => ContentKind::Form,
    };
    let plugins = app.plugins_service.clone();
    let parent = input.parent;
    Ok(async move {
        let mut answer = ToolWindowsContentAnswer {
            window: window.clone(),
            plugin: reading.plugin.clone(),
            title: reading.title.clone(),
            kind,
            parent,
            elements: None,
            lines: None,
            columns: None,
            sort: None,
            rows: None,
            form: None,
            total: None,
            first,
            truncated: 0,
            selected: reading.selected.clone(),
            message: None,
            plugin_error: None,
        };
        if kind == ContentKind::Table {
            answer.columns = Some(reading.columns.iter().map(column).collect());
            answer.sort = reading.sort.as_ref().map(|sort| Sort {
                by: sort.by.clone(),
                descending: sort.descending,
            });
        }
        match content.await {
            Shown::Failed { error, .. } if shown::is_unanswered(&error.code) => {
                return Err(shown::with_state(error, &plugins, &reading.plugin));
            }
            Shown::Failed { message, error } => {
                answer.message = Some(message);
                answer.plugin_error = Some(Error::from(error));
            }
            Shown::Content(ReadContent::Elements(elements)) => {
                let total = elements.len() as u32;
                let (given, left) = page(
                    &window,
                    elements,
                    first,
                    count,
                    element,
                    json_size::<Element>,
                )?;
                // The window says it has nothing when the whole of it has nothing; an empty level is just empty.
                if total == 0 && answer.parent.is_none() {
                    answer.message = Some(empty_text());
                }
                answer.elements = Some(given);
                answer.total = Some(total);
                answer.truncated = left;
            }
            Shown::Content(ReadContent::Lines(lines)) => {
                let total = lines.len() as u32;
                let (given, left) = page(
                    &window,
                    lines,
                    first,
                    count,
                    |line| line,
                    json_size::<String>,
                )?;
                if total == 0 {
                    answer.message = Some(empty_text());
                }
                answer.lines = Some(given);
                answer.total = Some(total);
                answer.truncated = left;
            }
            Shown::Content(ReadContent::Table { total, from, rows }) => {
                // The rows before `first` of its page are not given.
                let skipped = first.saturating_sub(from) as usize;
                let rows: Vec<_> = rows.into_iter().skip(skipped).collect();
                let in_table = total.saturating_sub(first);
                let (given, _) =
                    page(&window, rows, 0, count.min(in_table), row, json_size::<Row>)?;
                if total == 0 {
                    answer.message = Some(empty_text());
                }
                // Past `count`, past the size, and the rows a page did not have.
                answer.truncated = in_table.saturating_sub(given.len() as u32);
                answer.rows = Some(given);
                answer.total = Some(total);
            }
            Shown::Content(ReadContent::Form(read)) => {
                answer.form = Some(Form {
                    fields: read.fields.into_iter().map(field).collect(),
                    submit: read.submit,
                    command: read.command,
                });
            }
        }
        Ok(answer)
    })
}

/// The items from `first` on, at most `count` of them, as many as fit in the answer; and how many after them are left
/// out. Not even one fits: refused with its size.
fn page<T, U>(
    window: &str,
    items: Vec<T>,
    first: u32,
    count: u32,
    shown: impl Fn(T) -> U,
    size_of: impl Fn(&U) -> usize,
) -> Result<(Vec<U>, u32), ApiError> {
    let total = items.len();
    let from = (first as usize).min(total);
    let wanted = (count as usize).min(total - from);
    let mut given = Vec::with_capacity(wanted);
    let mut bytes = 0;
    for item in items.into_iter().skip(from).take(wanted) {
        let item = shown(item);
        let size = size_of(&item) + 1;
        if bytes + size > budget() {
            if given.is_empty() {
                return Err(refusals::too_large(window, size, budget()));
            }
            break;
        }
        bytes += size;
        given.push(item);
    }
    let left = (total - from - given.len()) as u32;
    Ok((given, left))
}

fn element(element: ReadElement) -> Element {
    Element {
        id: element.id,
        label: element.label,
        matches: element
            .matches
            .into_iter()
            .map(|range| Span {
                start: range.start,
                end: range.end,
            })
            .collect(),
        detail: element.detail,
        icon: element.icon,
        check: element.check,
        expandable: element.expandable,
        expanded: element.expanded,
        busy: element.busy,
        path: element.path,
    }
}

fn column(column: &ReadColumn) -> Column {
    Column {
        id: column.id.clone(),
        title: column.title.clone(),
        kind: match column.kind {
            contract::CellKind::Text => CellKind::Text,
            contract::CellKind::Number => CellKind::Number,
            contract::CellKind::Check => CellKind::Check,
            contract::CellKind::Icon => CellKind::Icon,
        },
        sortable: column.sortable,
    }
}

fn row(row: webcyclone_ui::reading::ReadRow) -> Row {
    Row {
        id: row.id,
        cells: row.cells.into_iter().map(cell).collect(),
    }
}

fn cell(cell: ReadCell) -> Cell {
    Cell {
        text: cell.text,
        check: cell.check,
        icon: cell.icon,
    }
}

fn field(field: ReadField) -> Field {
    Field {
        id: field.id,
        label: field.label,
        description: field.description,
        required: field.required,
        kind: match field.kind {
            ReadFieldKind::Text => FieldKind::Text,
            ReadFieldKind::Number => FieldKind::Number,
            ReadFieldKind::Check => FieldKind::Check,
            ReadFieldKind::Choice => FieldKind::Choice,
        },
        value: field.value,
        placeholder: field.placeholder,
        min: field.min,
        max: field.max,
        integer: field.integer,
        choices: field
            .choices
            .into_iter()
            .map(|(value, label)| Choice { value, label })
            .collect(),
        error: field.error,
    }
}

/// `tool-windows.event` (review B of stage 6, findings 1 and 12): what a person does with an element of a tool window of
/// a third-party plugin — Enter or a double click, a selection, a node opened, a check box —, told to the plugin as the
/// window tells it (`Calls::tool_window_event`, the event of its `toolWindowHandler`). The call is the agent's: it is
/// made on the main thread in the area of the agent (docs/decisions/0102), and what the plugin starts in it is asked by
/// the rule of the agent, as for `commands.execute`. Nothing of the window changes: no selection, no node opened.
fn tell(
    cx: &mut App,
    call: &Call,
    input: ToolWindowsEventInput,
) -> Result<impl Future<Output = Result<ToolWindowsEventAnswer, ApiError>> + Send + use<>, ApiError>
{
    let app = project::of_call(cx, call)?;
    let window = input.window.clone();
    let Some(entry) = app.registry.find::<ToolWindow>(&window) else {
        let windows = app.registry.all::<ToolWindow>();
        let theirs = windows
            .iter()
            .filter(|entry| shown::is_theirs(&app, entry.plugin.as_str()));
        let known: Vec<&str> = theirs.map(|entry| entry.value.id.as_str()).collect();
        let unknown = refusals::unknown(&window, known.iter().copied());
        return Err(acting::unless_not_registered(
            &app,
            "tool window",
            &window,
            "plugins.list",
            unknown,
        ));
    };
    let plugin = entry.plugin.to_string();
    if !shown::is_theirs(&app, &plugin) {
        return Err(refusals::built_in(&window, &plugin));
    }
    let is_tree = match &entry.value.content {
        contract::ContentKind::Tree => true,
        contract::ContentKind::List | contract::ContentKind::Table(_) => false,
        contract::ContentKind::Text
        | contract::ContentKind::Form
        | contract::ContentKind::Native(_) => {
            return Err(refusals::no_elements(&window));
        }
    };
    let element = input.element.clone();
    if input.event != WindowEvent::Checked && (input.checked.is_some() || input.cell.is_some()) {
        return Err(refusals::value_without_checked(&window));
    }
    let event = match (input.event, input.checked) {
        (WindowEvent::Checked, Some(checked)) => {
            contract::ToolWindowEvent::Checked(contract::CheckChange {
                element: element.clone(),
                cell: input.cell.clone(),
                checked,
            })
        }
        (WindowEvent::Checked, None) => return Err(refusals::checked_without_value(&window)),
        (_, Some(_)) => return Err(refusals::value_without_checked(&window)),
        (WindowEvent::Expanded, None) if !is_tree => {
            return Err(refusals::expanded_not_a_tree(&window));
        }
        (WindowEvent::Expanded, None) => contract::ToolWindowEvent::Expanded(element.clone()),
        (WindowEvent::Activated, None) => contract::ToolWindowEvent::Activated(element.clone()),
        (WindowEvent::Selected, None) => contract::ToolWindowEvent::Selected(element.clone()),
    };
    let main_window = app.main_window.read(cx);
    if main_window.is_tool_window_open(&window, cx) != Some(true) {
        return Err(refusals::hidden(&window, &entry.value.toggle_command));
    }
    // What the plugin starts in this call is the agent's: the core asks the same rule as for commands.execute (AG-5).
    app.registry.set_agent_rule(acting::agent_rule(&app));
    let began = Instant::now();
    let told = main_window.calls().tool_window_event(&window, event);
    let plugins = app.plugins_service.clone();
    let told = told.map_err(|error| shown::with_state(error, &plugins, &plugin))?;
    let kind = input.event;
    Ok(async move {
        let answered = told.await;
        let milliseconds = u64::try_from(began.elapsed().as_millis()).unwrap_or(u64::MAX);
        let plugin_error = match answered {
            Ok(()) => None,
            Err(error) if shown::is_unanswered(&error.code) => {
                return Err(shown::with_state(error, &plugins, &plugin));
            }
            Err(error) => Some(Error::from(error)),
        };
        Ok(ToolWindowsEventAnswer {
            window,
            plugin,
            event: kind,
            element,
            milliseconds,
            plugin_error,
        })
    })
}

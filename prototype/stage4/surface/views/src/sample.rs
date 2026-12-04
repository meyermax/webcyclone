//! Synthetic data of a plugin: a table of 10 000 rows, a form, the window Plugins. The strings stand for the
//! string resources of the plugin that the registry looks up.

use std::sync::{Arc, Mutex};

use crate::{
    content::{
        ColumnKind, FieldKind, FormContent, FormField, Label, Submit, TableCell, TableColumn, TableContent, TablePage,
        TableRow, TableSort,
    },
    dialogs::plugins_state_text,
    table::RowSource,
};

/// The texts of the sample plugin, as `strings/en.toml` would give them.
pub fn resolve() -> Arc<dyn Fn(&str) -> String + Send + Sync> {
    Arc::new(|key| {
        let text = match key {
            "columns.file" => "File",
            "columns.line" => "Line",
            "columns.severity" => "Severity",
            "columns.text" => "Text",
            "columns.done" => "Done",
            "severity.error" => "Error",
            "severity.warning" => "Warning",
            "severity.todo" => "To do",
            "form.pattern" => "Pattern",
            "form.pattern.description" => "A regular expression that starts a comment to list",
            "form.pattern.placeholder" => "TODO|FIXME",
            "form.limit" => "Most results",
            "form.tests" => "Include tests",
            "form.severity" => "Show as",
            "form.save" => "Save",
            "plugins.name" | "plugins.version" | "plugins.place" | "plugins.state" | "plugins.calls"
            | "plugins.errors" | "plugins.time" | "plugins.memory" | "plugins.permissions" => {
                return plugins_state_text(key.trim_start_matches("plugins."));
            }
            other => other,
        };
        text.to_owned()
    })
}

const SEVERITIES: [&str; 3] = ["severity.error", "severity.warning", "severity.todo"];

struct Row {
    file: String,
    line: u32,
    severity: usize,
    text: String,
    done: bool,
}

/// 10 000 TODO comments in 400 files; the plugin sorts them when the core asks for another order.
pub fn big_table(rows: usize) -> (TableContent, RowSource) {
    let content = TableContent {
        columns: vec![
            TableColumn { id: "file".into(), title_key: "columns.file".into(), kind: ColumnKind::Text, width: Some(280), sortable: true },
            TableColumn { id: "line".into(), title_key: "columns.line".into(), kind: ColumnKind::Number, width: Some(70), sortable: true },
            TableColumn { id: "severity".into(), title_key: "columns.severity".into(), kind: ColumnKind::Text, width: Some(90), sortable: true },
            TableColumn { id: "text".into(), title_key: "columns.text".into(), kind: ColumnKind::Text, width: Some(420), sortable: false },
            TableColumn { id: "done".into(), title_key: "columns.done".into(), kind: ColumnKind::Check, width: Some(60), sortable: false },
        ],
    };
    let data: Arc<Vec<Row>> = Arc::new(
        (0..rows)
            .map(|n| Row {
                file: format!("src/module-{:03}/component-{}.tsx", n % 400, (n * 7919) % 97),
                line: ((n * 131) % 2400) as u32 + 1,
                severity: (n * 17) % 3,
                text: format!("TODO handle the case {n} when the list is empty and the user presses Enter twice"),
                done: n % 11 == 0,
            })
            .collect(),
    );
    let orders: Arc<Mutex<Vec<(Option<TableSort>, Arc<Vec<usize>>)>>> = Arc::default();
    let source: RowSource = Arc::new(move |sort, offset, count| {
        let order = {
            let mut orders = orders.lock().unwrap();
            match orders.iter().find(|(known, _)| *known == sort) {
                Some((_, order)) => order.clone(),
                None => {
                    let mut order: Vec<usize> = (0..data.len()).collect();
                    if let Some(sort) = sort {
                        order.sort_by(|&a, &b| {
                            let (a, b) = (&data[a], &data[b]);
                            let ordering = match sort.column {
                                0 => a.file.cmp(&b.file).then(a.line.cmp(&b.line)),
                                1 => a.line.cmp(&b.line),
                                _ => a.severity.cmp(&b.severity),
                            };
                            if sort.descending { ordering.reverse() } else { ordering }
                        });
                    }
                    let order = Arc::new(order);
                    orders.push((sort, order.clone()));
                    order
                }
            }
        };
        let end = (offset + count).min(order.len());
        let rows = order[offset.min(end)..end]
            .iter()
            .map(|&index| {
                let row = &data[index];
                TableRow {
                    id: format!("todo-{index}"),
                    cells: vec![
                        TableCell::Label(Label::data(&row.file)),
                        TableCell::Number(row.line as f64),
                        TableCell::Label(Label::message(SEVERITIES[row.severity])),
                        TableCell::Label(Label::data(&row.text)),
                        TableCell::Check(row.done),
                    ],
                }
            })
            .collect();
        TablePage { total: order.len() as u32, offset: offset as u32, rows }
    });
    (content, source)
}

pub fn form() -> FormContent {
    FormContent {
        fields: vec![
            FormField {
                id: "pattern".into(),
                label_key: "form.pattern".into(),
                description_key: Some("form.pattern.description".into()),
                required: true,
                kind: FieldKind::Text { value: "TODO|FIXME".into(), placeholder_key: Some("form.pattern.placeholder".into()) },
                error: None,
            },
            FormField {
                id: "limit".into(),
                label_key: "form.limit".into(),
                description_key: None,
                required: false,
                kind: FieldKind::Number { value: Some(1000.0), min: Some(1.0), max: Some(100_000.0), integer: true },
                error: None,
            },
            FormField {
                id: "tests".into(),
                label_key: "form.tests".into(),
                description_key: None,
                required: false,
                kind: FieldKind::Check { value: true },
                error: None,
            },
            FormField {
                id: "severity".into(),
                label_key: "form.severity".into(),
                description_key: None,
                required: true,
                kind: FieldKind::Choice {
                    value: Some("warning".into()),
                    choices: vec![
                        ("warning".into(), Label::message("severity.warning")),
                        ("error".into(), Label::message("severity.error")),
                    ],
                },
                error: None,
            },
        ],
        submit: Submit { title_key: "form.save".into(), command: "acme.todo.configure".into() },
    }
}

/// The window Plugins as a table of the core (PL-18): what the registry and the host know of each plugin.
pub fn plugins_table() -> (TableContent, RowSource) {
    let column = |id: &str, kind, width| TableColumn { id: id.into(), title_key: format!("plugins.{id}"), kind, width: Some(width), sortable: true };
    let content = TableContent {
        columns: vec![
            column("name", ColumnKind::Text, 170),
            column("version", ColumnKind::Text, 70),
            column("place", ColumnKind::Text, 70),
            column("state", ColumnKind::Text, 200),
            column("calls", ColumnKind::Number, 60),
            column("errors", ColumnKind::Number, 60),
            column("time", ColumnKind::Number, 70),
            column("memory", ColumnKind::Number, 90),
            column("permissions", ColumnKind::Text, 240),
        ],
    };
    let rows: Arc<Vec<TableRow>> = Arc::new(
        [
            ("acme.hello", "0.1.0", "global", "inactive", 0.0, 0.0, 0.0, 0.0, "—"),
            ("acme.todo", "0.2.0", "global", "active", 412.0, 0.0, 96.4, 3.1, "files.read: project"),
            ("acme.no-console", "1.0.0", "project", "frozen", 9_811.0, 2.0, 1_204.7, 2.4, "files: project"),
            ("acme.deploy", "0.3.1", "global", "waiting", 0.0, 0.0, 0.0, 0.0, "processes: node (new)"),
            ("acme.lint-rules", "2.0.0", "project", "untrusted", 0.0, 0.0, 0.0, 0.0, "files.read: project"),
            ("acme.loop", "0.0.1", "global", "crashed", 3.0, 3.0, 15_000.0, 64.0, "—"),
            ("acme.notes", "1.4.0", "global", "disabled", 0.0, 0.0, 0.0, 0.0, "files: ~/notes"),
        ]
        .iter()
        .map(|&(id, version, place, state, calls, errors, time, memory, permissions)| TableRow {
            id: id.into(),
            cells: vec![
                TableCell::Label(Label::data(id)),
                TableCell::Label(Label::data(version)),
                TableCell::Label(Label::Data(plugins_state_text(place))),
                TableCell::Label(Label::Data(plugins_state_text(state))),
                TableCell::Number(calls),
                TableCell::Number(errors),
                TableCell::Number(time),
                TableCell::Number(memory),
                TableCell::Label(Label::data(permissions)),
            ],
        })
        .collect(),
    );
    let source: RowSource = Arc::new(move |_, offset, count| {
        let end = (offset + count).min(rows.len());
        TablePage { total: rows.len() as u32, offset: offset as u32, rows: rows[offset.min(end)..end].to_vec() }
    });
    (content, source)
}

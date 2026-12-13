//! The table of the window Plugins (PL-18): a row for each plugin of the project, made from what the service
//! `plugins` says now, sorted by the column the person chose.
//!
//! A plugin that the application made for another one (the client of a language server that a plugin describes)
//! is not a row: its account is added to the one of its owner, and the details of the owner list it
//! (docs/decisions/0081).

use std::cmp::Ordering;

use webcyclone_plugin_api::{
    icons::{ActionIcon, Icon},
    plugins::{PluginAccount, PluginOrigin, PluginState, PluginSummary, PortState},
    texts::{Label, Message},
    tool_windows::{CellIcon, CellKind, TableCell, TableColumn, TableContent, TableRow, TableSort},
};

use crate::texts::{message, text};

/// The columns, in their order: id, key of the title, kind, width, sortable.
const COLUMNS: [(&str, &str, CellKind, Option<u32>, bool); 13] = [
    ("state", "columns.state", CellKind::Icon, Some(44), true),
    ("name", "columns.name", CellKind::Text, None, true),
    ("id", "columns.id", CellKind::Text, None, true),
    (
        "version",
        "columns.version",
        CellKind::Text,
        Some(72),
        false,
    ),
    ("origin", "columns.origin", CellKind::Text, Some(76), true),
    ("code", "columns.code", CellKind::Icon, Some(44), true),
    ("status", "columns.status", CellKind::Text, None, false),
    ("calls", "columns.calls", CellKind::Number, Some(64), true),
    ("errors", "columns.errors", CellKind::Number, Some(60), true),
    ("time", "columns.time", CellKind::Number, Some(80), true),
    ("worst", "columns.worst", CellKind::Number, Some(84), true),
    ("memory", "columns.memory", CellKind::Number, Some(96), true),
    (
        "reloads",
        "columns.reloads",
        CellKind::Number,
        Some(68),
        true,
    ),
];

/// The id of a row of a plugin that has the id of a global one in the project: the global one is the row with
/// the id (PL-20).
const SHADOWED: &str = "#project";

/// The columns of the table.
pub fn content() -> TableContent {
    let columns = COLUMNS.map(|(id, title_key, kind, width, sortable)| TableColumn {
        id: id.into(),
        title_key: title_key.into(),
        kind,
        width,
        sortable,
    });
    TableContent {
        columns: columns.into(),
    }
}

/// A plugin as the table and the details show it: its account with the ones of the plugins made for it.
#[derive(Clone, Debug, PartialEq)]
pub struct Shown {
    pub summary: PluginSummary,
    /// The plugins the application made for it, such as the clients of the language servers it describes.
    pub servers: Vec<PluginSummary>,
    /// Its account and theirs.
    pub account: PluginAccount,
    /// The id of its row: its id, or with [`SHADOWED`] for the plugin of the project that a global one shadows.
    pub row: String,
}

/// The plugins as rows: the third-party ones first, then the built-in ones, each by id; a plugin made for another
/// one goes under it.
pub fn shown(summaries: Vec<PluginSummary>) -> Vec<Shown> {
    let (made, own): (Vec<_>, Vec<_>) = summaries
        .into_iter()
        .partition(|summary| summary.owner.is_some());
    let mut rows: Vec<Shown> = Vec::new();
    for summary in own {
        let taken = rows.iter().any(|row| row.summary.id == summary.id);
        let row = match taken {
            true => format!("{}{SHADOWED}", summary.id),
            false => summary.id.clone(),
        };
        rows.push(Shown {
            account: summary.account.clone(),
            servers: Vec::new(),
            summary,
            row,
        });
    }
    for server in made {
        let owner = server.owner.clone().unwrap_or_default();
        // Its owner gone meanwhile: it goes with it.
        if let Some(row) = rows.iter_mut().find(|row| row.summary.id == owner) {
            row.account = together(&row.account, &server.account);
            row.servers.push(server);
        }
    }
    rows.sort_by(|a, b| {
        let built_in = |shown: &Shown| shown.summary.origin == PluginOrigin::BuiltIn;
        (built_in(a), &a.summary.id, a.summary.origin).cmp(&(
            built_in(b),
            &b.summary.id,
            b.summary.origin,
        ))
    });
    rows
}

/// The plugin a row or a node names: the part of its id before `#`.
pub fn plugin_of(element: &str) -> &str {
    element.split('#').next().unwrap_or(element)
}

fn together(a: &PluginAccount, b: &PluginAccount) -> PluginAccount {
    PluginAccount {
        calls: a.calls + b.calls,
        errors: a.errors + b.errors,
        total_microseconds: a.total_microseconds + b.total_microseconds,
        worst_microseconds: a.worst_microseconds.max(b.worst_microseconds),
        memory_bytes: a.memory_bytes,
        reloads: a.reloads,
        last_error: a.last_error.clone().or_else(|| b.last_error.clone()),
        // The code of a plugin made for it is the application's: the time of its own code is its own.
        code_microseconds: a.code_microseconds,
        busiest_code_microseconds: a.busiest_code_microseconds,
    }
}

/// The rows in the order of `sort`; without it, the order of [`shown`].
pub fn sorted(mut rows: Vec<Shown>, sort: Option<&TableSort>) -> Vec<Shown> {
    let Some(sort) = sort else {
        return rows;
    };
    rows.sort_by(|a, b| {
        let order = compare(a, b, &sort.by);
        let order = match sort.descending {
            true => order.reverse(),
            false => order,
        };
        // The same value: the order of the plugins stays.
        order.then_with(|| a.summary.id.cmp(&b.summary.id))
    });
    rows
}

fn compare(a: &Shown, b: &Shown, by: &str) -> Ordering {
    let (x, y) = (&a.account, &b.account);
    match by {
        "state" => state_rank(&a.summary).cmp(&state_rank(&b.summary)),
        "name" => a
            .summary
            .name
            .to_lowercase()
            .cmp(&b.summary.name.to_lowercase()),
        "id" => a.summary.id.cmp(&b.summary.id),
        "origin" => a.summary.origin.cmp(&b.summary.origin),
        "code" => code_rank(&a.summary).cmp(&code_rank(&b.summary)),
        "calls" => x.calls.cmp(&y.calls),
        "errors" => x.errors.cmp(&y.errors),
        "time" => x.total_microseconds.cmp(&y.total_microseconds),
        "worst" => x.worst_microseconds.cmp(&y.worst_microseconds),
        "memory" => x.memory_bytes.cmp(&y.memory_bytes),
        "reloads" => x.reloads.cmp(&y.reloads),
        _ => Ordering::Equal,
    }
}

/// What needs a look first: errors, then what waits for a person; the built-in plugins, a part of the application,
/// last.
fn state_rank(summary: &PluginSummary) -> u8 {
    if summary.origin == PluginOrigin::BuiltIn {
        return 9;
    }
    match summary.state {
        PluginState::Failed(_) => 0,
        PluginState::WaitsForPermissions => 1,
        PluginState::Running if !summary.problems.is_empty() => 2,
        PluginState::Running => 3,
        PluginState::Sleeping | PluginState::WaitsForWindow => 4,
        PluginState::Found => 5,
        PluginState::Disabled => 6,
        PluginState::UntrustedProject => 7,
        PluginState::SafeMode => 8,
    }
}

fn code_rank(summary: &PluginSummary) -> u8 {
    match (summary.origin, summary.frozen, summary.draft_differs) {
        (PluginOrigin::BuiltIn, _, _) => 3,
        (_, false, _) => 0,
        (_, true, true) => 1,
        (_, true, false) => 2,
    }
}

/// The icon of the state of a plugin and what it says.
pub fn state_icon(summary: &PluginSummary) -> CellIcon {
    let icon = match summary.state {
        PluginState::Found => Icon::Action(ActionIcon::Refresh),
        PluginState::Sleeping | PluginState::WaitsForWindow => Icon::Action(ActionIcon::Sleeping),
        PluginState::Running if !summary.problems.is_empty() => {
            Icon::Severity(webcyclone_plugin_api::diagnostics::Severity::Warning)
        }
        PluginState::Running if summary.origin == PluginOrigin::BuiltIn => {
            Icon::Action(ActionIcon::Plugin)
        }
        PluginState::Running => Icon::Action(ActionIcon::Run),
        PluginState::WaitsForPermissions => {
            Icon::Severity(webcyclone_plugin_api::diagnostics::Severity::Warning)
        }
        PluginState::Failed(_) => {
            Icon::Severity(webcyclone_plugin_api::diagnostics::Severity::Error)
        }
        PluginState::Disabled => Icon::Action(ActionIcon::Disabled),
        PluginState::SafeMode => {
            Icon::Severity(webcyclone_plugin_api::diagnostics::Severity::Information)
        }
        PluginState::UntrustedProject => Icon::Action(ActionIcon::Locked),
    };
    CellIcon {
        icon,
        label: Label::Data(state_text(summary)),
    }
}

/// The state of a plugin in words.
pub fn state_text(summary: &PluginSummary) -> String {
    let state = match &summary.state {
        PluginState::Found => text("state.found"),
        PluginState::Sleeping => text("state.sleeping"),
        PluginState::WaitsForWindow => text("state.waits-for-window"),
        PluginState::Running => text("state.running"),
        PluginState::WaitsForPermissions => text("state.waits"),
        PluginState::Failed(error) => message("state.failed", &[("message", &error.message)]),
        PluginState::Disabled => text("state.disabled"),
        PluginState::SafeMode => text("state.safe-mode"),
        PluginState::UntrustedProject => text("state.untrusted"),
    };
    let state = match summary.problems.len() {
        0 => state,
        count => message(
            "state.problems",
            &[("state", &state), ("count", &count.to_string())],
        ),
    };
    let state = match summary.asking && summary.state != PluginState::WaitsForPermissions {
        true => message("state.asking", &[("state", &state)]),
        false => state,
    };
    // Its calls are being recorded: what it reads from the project goes into its folder (AG-9).
    let state = match &summary.recording {
        Some(name) => message("state.recording", &[("state", &state), ("name", name)]),
        None => state,
    };
    // What became of its version in Rust (stage 6).
    match port_text(summary) {
        Some(port) => message("state.port", &[("state", &state), ("port", &port)]),
        None => state,
    }
}

/// What became of the version in Rust of a plugin, in words; nothing without a port.
pub fn port_text(summary: &PluginSummary) -> Option<String> {
    Some(match &summary.port {
        PortState::None => return None,
        PortState::Suggested => text("port.suggested"),
        PortState::Project => text("port.project"),
        PortState::Active => text("port.active"),
        PortState::Stale(error) => message("port.stale", &[("message", &error.message)]),
        PortState::FellBack(error) => message("port.fell-back", &[("message", &error.message)]),
    })
}

/// The icon of what the code of a plugin is made of; none for a plugin of a state that reads nothing.
pub fn code_icon(summary: &PluginSummary) -> Option<CellIcon> {
    let (icon, key) = match (summary.origin, summary.frozen, summary.draft_differs) {
        (PluginOrigin::BuiltIn, _, _) => (ActionIcon::Plugin, "code.built-in"),
        _ if matches!(
            summary.state,
            PluginState::SafeMode | PluginState::UntrustedProject
        ) =>
        {
            return None;
        }
        // Its version in Rust runs in place of the snapshot.
        (_, true, _) if summary.port == PortState::Active => (ActionIcon::Frozen, "code.rust"),
        (_, false, _) => (ActionIcon::Draft, "code.draft"),
        (_, true, false) => (ActionIcon::Frozen, "code.frozen"),
        (_, true, true) => (ActionIcon::Frozen, "code.draft-differs"),
    };
    Some(CellIcon {
        icon: Icon::Action(icon),
        label: Label::Data(text(key)),
    })
}

/// Where a plugin comes from, in words.
pub fn origin_text(origin: PluginOrigin) -> String {
    text(match origin {
        PluginOrigin::BuiltIn => "origin.built-in",
        PluginOrigin::Global => "origin.global",
        PluginOrigin::Project => "origin.project",
    })
}

/// The cells of a row, in the order of the columns.
pub fn row(shown: &Shown) -> TableRow {
    let summary = &shown.summary;
    let account = &shown.account;
    let data = |text: String| TableCell::Label(Label::Data(text));
    let empty = || TableCell::Label(Label::Data(String::new()));
    let milliseconds = |microseconds: u64| TableCell::Number(milliseconds(microseconds));
    let count = |count: u64| TableCell::Number(count as f64);
    let memory = match account.memory_bytes {
        Some(bytes) => TableCell::Number(mebibytes(bytes)),
        None => empty(),
    };
    TableRow {
        id: shown.row.clone(),
        cells: vec![
            TableCell::Icon(state_icon(summary)),
            data(summary.name.clone()),
            data(summary.id.clone()),
            data(summary.version.clone().unwrap_or_default()),
            TableCell::Label(Label::Message(Message::new(match summary.origin {
                PluginOrigin::BuiltIn => "origin.built-in",
                PluginOrigin::Global => "origin.global",
                PluginOrigin::Project => "origin.project",
            }))),
            code_icon(summary).map_or_else(empty, TableCell::Icon),
            data(state_text(summary)),
            count(account.calls),
            count(account.errors),
            milliseconds(account.total_microseconds),
            milliseconds(account.worst_microseconds),
            memory,
            match summary.origin {
                PluginOrigin::BuiltIn => empty(),
                _ => count(account.reloads),
            },
        ],
    }
}

/// Microseconds in milliseconds, to a tenth.
pub fn milliseconds(microseconds: u64) -> f64 {
    (microseconds as f64 / 100.0).round() / 10.0
}

/// Bytes in MiB, to a tenth.
pub fn mebibytes(bytes: u64) -> f64 {
    (bytes as f64 / (1024.0 * 1024.0) * 10.0).round() / 10.0
}

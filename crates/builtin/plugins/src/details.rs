//! The window Plugin: the details of the plugin selected in the window Plugins (PL-18) — who it is and where its
//! folder is, its last error and its problems with their places in its files (Enter opens the file there), what it
//! asks for and what a person allowed in the words of the question of permissions, the last lines of its
//! `console`, its account, the language servers made for it.
//!
//! The id of a node is the id of the plugin, `#` and the part: the commands of the windows find the plugin in it.

use webcyclone_plugin_api::{
    commands::Argument,
    diagnostics::Severity,
    errors::ApiError,
    icons::{ActionIcon, Icon},
    plugins::{ConsoleEntry, ConsoleLevel, PluginOrigin, PluginState, PluginSummary, PortState},
    texts::{Label, Message},
    tool_windows::TreeNode,
};

use crate::{
    table::{Shown, mebibytes, milliseconds, origin_text, port_text, state_text},
    texts::{message, text},
};

/// How many lines of `console` the details show.
pub const CONSOLE_LINES: u32 = 50;

/// The parts of the details, as the ids of their nodes end.
pub const SUMMARY: &str = "summary";
pub const AUTHOR: &str = "author";
pub const FOLDER: &str = "folder";
pub const ERROR: &str = "error";
pub const PROBLEMS: &str = "problems";
pub const PERMISSIONS: &str = "permissions";
pub const CONSOLE: &str = "console";
pub const ACCOUNT: &str = "account";
pub const SERVERS: &str = "servers";
/// Its version in Rust, with why it is out of date or fell back: Enter opens the place of the reason.
pub const PORT: &str = "port";

/// The id of a node of a part of a plugin.
pub fn node_id(plugin: &str, part: &str) -> String {
    format!("{plugin}#{part}")
}

/// The part a node is: what is after the first `#`, up to the next one.
pub fn part_of(node: &str) -> &str {
    node.split('#').nth(1).unwrap_or_default()
}

/// The top of the details: nothing selected, a plugin that is gone, or the parts of the plugin.
pub fn top(shown: Option<&Shown>, chosen: Option<&str>) -> Vec<TreeNode> {
    let Some(shown) = shown else {
        let key = match chosen {
            Some(_) => "details.gone",
            None => "details.none",
        };
        return vec![TreeNode::new("none", Message::new(key))];
    };
    let summary = &shown.summary;
    let id = &summary.id;
    let mut nodes = Vec::new();
    let who = message(
        "details.summary",
        &[
            ("name", &summary.name),
            ("id", id),
            ("version", summary.version.as_deref().unwrap_or_default()),
        ],
    );
    let mut head = TreeNode::new(node_id(id, SUMMARY), who);
    head.detail = Some(message(
        "details.where-state",
        &[
            ("origin", &origin_text(summary.origin)),
            ("state", &state_text(summary)),
        ],
    ));
    head.icon = Some(Icon::Action(ActionIcon::Plugin));
    nodes.push(head);
    // Why nothing of it runs, in a sentence.
    let why = match summary.state {
        PluginState::SafeMode => Some("details.safe-mode"),
        PluginState::UntrustedProject => Some("details.untrusted"),
        _ if summary.origin == PluginOrigin::BuiltIn => Some("details.built-in"),
        _ => None,
    };
    if let Some(why) = why {
        let mut node = TreeNode::new(node_id(id, "why"), Message::new(why));
        node.icon = Some(Icon::Severity(Severity::Information));
        nodes.push(node);
    }
    if let Some(author) = &summary.author {
        let author = message("details.author", &[("author", author)]);
        nodes.push(TreeNode::new(node_id(id, AUTHOR), author));
    }
    if let Some(folder) = &summary.folder {
        let mut node = TreeNode::new(node_id(id, FOLDER), Message::new("details.folder"));
        node.detail = Some(folder.clone());
        node.icon = Some(Icon::Directory);
        nodes.push(node);
    }
    let failed = match &summary.state {
        PluginState::Failed(error) => Some(error),
        _ => None,
    };
    if let Some(error) = failed.or(shown.account.last_error.as_ref()) {
        let mut node = error_node(&node_id(id, ERROR), error);
        node.label = Label::Data(format!("{}: {}", text("details.error"), error.message));
        nodes.push(node);
    }
    if let Some(port) = port_text(summary) {
        let mut node = TreeNode::new(
            node_id(id, PORT),
            message("details.port", &[("port", &port)]),
        );
        let (icon, reason) = match &summary.port {
            PortState::Stale(error) => (Icon::Severity(Severity::Warning), Some(error)),
            PortState::FellBack(error) => (Icon::Severity(Severity::Error), Some(error)),
            _ => (Icon::Severity(Severity::Information), None),
        };
        node.icon = Some(icon);
        node.detail = reason.map(|error| match &error.source {
            Some(source) => format!("{} · {source}", error.code),
            None => error.code.clone(),
        });
        nodes.push(node);
    }
    if !problems(summary).is_empty() {
        nodes.push(group(id, PROBLEMS, "details.problems"));
    }
    if summary.origin != PluginOrigin::BuiltIn
        && !matches!(
            summary.state,
            PluginState::SafeMode | PluginState::UntrustedProject
        )
    {
        nodes.push(group(id, PERMISSIONS, "details.permissions"));
        nodes.push(group(id, CONSOLE, "details.console"));
    }
    if !shown.servers.is_empty() {
        nodes.push(group(id, SERVERS, "details.servers"));
    }
    nodes.push(group(id, ACCOUNT, "details.account"));
    nodes
}

/// A part with children, shown expanded.
fn group(id: &str, part: &str, key: &str) -> TreeNode {
    let mut node = TreeNode::new(node_id(id, part), Message::new(key));
    node.expandable = true;
    node.expanded = true;
    node
}

/// An error with its place in the files of the plugin: Enter opens it.
fn error_node(node: &str, error: &ApiError) -> TreeNode {
    let mut made = TreeNode::new(node, error.message.clone());
    made.detail = Some(match &error.source {
        Some(source) => format!("{} · {source}", error.code),
        None => error.code.clone(),
    });
    made.icon = Some(Icon::Severity(Severity::Error));
    made
}

/// What is wrong while it works on, without the error it failed with: that one is the last error.
fn problems(summary: &PluginSummary) -> Vec<&ApiError> {
    let failed = match &summary.state {
        PluginState::Failed(error) => Some(error),
        _ => None,
    };
    let problems = summary.problems.iter();
    problems
        .filter(|problem| Some(*problem) != failed)
        .collect()
}

/// The children of a part.
pub fn children(shown: &Shown, part: &str, console: &[ConsoleEntry]) -> Vec<TreeNode> {
    let summary = &shown.summary;
    let id = &summary.id;
    match part {
        PROBLEMS => problems(summary)
            .into_iter()
            .enumerate()
            .map(|(number, problem)| error_node(&format!("{id}#problem#{number}"), problem))
            .collect(),
        PERMISSIONS if summary.permissions.is_empty() => vec![TreeNode::new(
            format!("{id}#permission#none"),
            Message::new("details.no-permissions"),
        )],
        PERMISSIONS => summary
            .permissions
            .iter()
            .enumerate()
            .map(|(number, line)| {
                let mut node =
                    TreeNode::new(format!("{id}#permission#{number}"), line.text.clone());
                let mut said = vec![text(match (line.granted, line.new) {
                    (true, _) => "details.allowed",
                    (false, true) => "details.new",
                    (false, false) => "details.not-allowed",
                })];
                if line.dangerous {
                    said.push(text("details.caution"));
                }
                node.detail = Some(said.join(" · "));
                if line.dangerous {
                    node.icon = Some(Icon::Severity(Severity::Warning));
                }
                node
            })
            .collect(),
        CONSOLE if console.is_empty() => vec![TreeNode::new(
            format!("{id}#line#none"),
            Message::new("details.no-console"),
        )],
        CONSOLE => console
            .iter()
            .enumerate()
            .map(|(number, line)| {
                let mut node = TreeNode::new(format!("{id}#line#{number}"), line.text.clone());
                node.icon = match line.level {
                    ConsoleLevel::Error => Some(Icon::Severity(Severity::Error)),
                    ConsoleLevel::Warn => Some(Icon::Severity(Severity::Warning)),
                    ConsoleLevel::Info | ConsoleLevel::Debug => None,
                };
                node
            })
            .collect(),
        SERVERS => shown
            .servers
            .iter()
            .map(|server| {
                let mut node =
                    TreeNode::new(format!("{id}#server#{}", server.id), server.name.clone());
                node.detail = Some(message(
                    "details.calls",
                    &[
                        ("calls", &server.account.calls.to_string()),
                        ("errors", &server.account.errors.to_string()),
                    ],
                ));
                node
            })
            .collect(),
        ACCOUNT => {
            let account = &shown.account;
            let mut lines = vec![
                message(
                    "details.calls",
                    &[
                        ("calls", &account.calls.to_string()),
                        ("errors", &account.errors.to_string()),
                    ],
                ),
                message(
                    "details.time",
                    &[
                        (
                            "total",
                            &milliseconds(account.total_microseconds).to_string(),
                        ),
                        (
                            "worst",
                            &milliseconds(account.worst_microseconds).to_string(),
                        ),
                    ],
                ),
            ];
            if let Some(code) = account.code_microseconds {
                lines.push(message(
                    "details.code-time",
                    &[("code", &milliseconds(code).to_string())],
                ));
            }
            // The measure of the threshold of a suggested port (docs/decisions/0128, 0129).
            if let Some(busiest) = account.busiest_code_microseconds {
                lines.push(message(
                    "details.busiest-code-time",
                    &[("busiest", &milliseconds(busiest).to_string())],
                ));
            }
            if summary.origin != PluginOrigin::BuiltIn {
                lines.push(match account.memory_bytes {
                    Some(bytes) => message(
                        "details.memory",
                        &[("memory", &mebibytes(bytes).to_string())],
                    ),
                    None => text("details.no-memory"),
                });
                lines.push(message(
                    "details.reloads",
                    &[("count", &account.reloads.to_string())],
                ));
            }
            lines
                .into_iter()
                .enumerate()
                .map(|(number, line)| TreeNode::new(format!("{id}#account#{number}"), line))
                .collect()
        }
        _ => Vec::new(),
    }
}

/// Where Enter on a node of an error leads: the file of the plugin at the place of the error, as `editor.open-file`
/// takes it; `None` for an error without a place.
pub fn open_arguments(shown: &Shown, node: &str) -> Option<Vec<Argument>> {
    let summary = &shown.summary;
    let error = match part_of(node) {
        ERROR => match &summary.state {
            PluginState::Failed(error) => Some(error),
            _ => shown.account.last_error.as_ref(),
        },
        "problem" => {
            let number: usize = node.rsplit('#').next()?.parse().ok()?;
            problems(summary).get(number).copied()
        }
        PORT => match &summary.port {
            PortState::Stale(error) | PortState::FellBack(error) => Some(error),
            _ => None,
        },
        _ => None,
    }?;
    let source = error.source.as_ref()?;
    let folder = summary.folder.as_ref()?;
    let path = format!("{}/{}", folder.trim_end_matches('/'), source.path);
    Some(vec![
        Argument::new("path", path),
        Argument::new("line", i64::from(source.position.line)),
        Argument::new("character", i64::from(source.position.character)),
    ])
}

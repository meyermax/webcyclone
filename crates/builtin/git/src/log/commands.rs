//! The tool window Git and its commands (GIT-6, UI-2): the window at the bottom with the log, Refresh, the
//! filters by branch and by author as lists of the core, and the command of a click on an annotation of the
//! editor, which shows its commit in the log. No GPUI: the commands tell the view through [`LogState`].
//!
//! [`LogState`]: super::LogState

use webcyclone_plugin_api::{
    commands::{Argument, Command, Parameter},
    errors::ApiError,
    icons::{ActionIcon, Icon},
    manifest::Contribution,
    pick_lists::{PickItem, PickLabel, PickList},
    search::CommandTarget,
    texts::Message,
    tool_windows::{ContentKind, Location, NativeContent, ToolWindow, WindowAction},
    values::{Value, ValueKind},
};

use crate::{
    Git,
    branches::{LOCAL, REMOTE},
};

/// The tool window and the id of the factory of its view.
pub const WINDOW: &str = "git.log";
/// Actions: commands without required parameters.
pub const TOGGLE: &str = "git.toggle-log";
pub const REFRESH: &str = "git.refresh-log";
/// The `annotation-command` of the provider: the commit of an annotation in the log.
pub const SHOW_COMMIT: &str = "git.show-commit";
/// The commands of the lists of the filters, with what was chosen; an empty text is "all".
pub const FILTER_BRANCH: &str = "git.log-branch";
pub const FILTER_AUTHOR: &str = "git.log-author";
/// The lists of the filters.
pub const LOG_BRANCHES: &str = "git.log-branches";
pub const LOG_AUTHORS: &str = "git.log-authors";

/// The contributions of the window Git, a block of their own in the manifest.
pub(crate) fn contributions() -> Vec<Contribution> {
    let command = |id: &str, title: &str, parameters: &[&str]| -> Contribution {
        Command {
            id: id.into(),
            title_key: title.into(),
            condition: None,
            parameters: parameters
                .iter()
                .map(|name| Parameter {
                    name: (*name).into(),
                    kind: ValueKind::Text,
                    required: true,
                })
                .collect(),
        }
        .into()
    };
    vec![
        ToolWindow {
            id: WINDOW.into(),
            title_key: "tool_windows.git".into(),
            location: Location::Bottom,
            // Its own picture (step 11 of stage 3): the branch is the one of the status item and the lists.
            icon: Some(Icon::Action(ActionIcon::History)),
            toggle_command: TOGGLE.into(),
            // The plugin draws it; the keys of the lists are the ones of every tool window.
            content: ContentKind::Native(NativeContent { key_context: None }),
            open_at_start: false,
            actions: vec![WindowAction {
                command: REFRESH.into(),
                icon: Icon::Action(ActionIcon::Refresh),
            }],
        }
        .into(),
        command(TOGGLE, "commands.toggle-log", &[]),
        command(REFRESH, "commands.refresh-log", &[]),
        command(SHOW_COMMIT, "commands.show-commit", &["path", "revision"]),
        command(FILTER_BRANCH, "commands.log-branch", &["branch"]),
        command(FILTER_AUTHOR, "commands.log-author", &["author"]),
        PickList {
            id: LOG_BRANCHES.into(),
            title_key: "log.filter.branch-title".into(),
            placeholder_key: Some("log.filter.branch-placeholder".into()),
        }
        .into(),
        PickList {
            id: LOG_AUTHORS.into(),
            title_key: "log.filter.author-title".into(),
            placeholder_key: Some("log.filter.author-placeholder".into()),
        }
        .into(),
    ]
}

fn text(arguments: &[Argument], name: &str) -> Option<String> {
    let argument = arguments.iter().find(|argument| argument.name == name)?;
    match &argument.value {
        Value::Text(text) => Some(text.clone()),
        _ => None,
    }
}

fn item(label: PickLabel, command: &str, argument: (&str, String)) -> PickItem {
    PickItem {
        label,
        detail: None,
        icon: None,
        group_key: None,
        pinned: false,
        command: CommandTarget {
            command: command.into(),
            arguments: vec![Argument::new(argument.0, argument.1)],
        },
    }
}

impl Git {
    /// Runs a command of the window Git; `None` when it is not one.
    pub(crate) async fn log_command(
        &self,
        command: &str,
        arguments: &[Argument],
    ) -> Option<Result<(), ApiError>> {
        let windows = &self.host.tool_windows;
        Some(match command {
            TOGGLE => windows.toggle(WINDOW.into()),
            REFRESH => {
                self.log.reload();
                windows.show(WINDOW.into(), false)
            }
            SHOW_COMMIT => {
                let revision = text(arguments, "revision").unwrap_or_default();
                self.log.select(revision);
                windows.show(WINDOW.into(), true)
            }
            FILTER_BRANCH => {
                let branch = text(arguments, "branch").filter(|branch| !branch.is_empty());
                self.log.set_branch(branch);
                Ok(())
            }
            FILTER_AUTHOR => {
                let author = text(arguments, "author").filter(|author| !author.is_empty());
                self.log.set_author(author);
                Ok(())
            }
            _ => return None,
        })
    }

    /// The items of a list of a filter; `None` when it is not one.
    pub(crate) async fn log_items(&self, list: &str) -> Option<Result<Vec<PickItem>, ApiError>> {
        let filter = self.log.filter();
        // "All" is the first item, found by typing as the others.
        let all = |key: &str, command: &str, argument: &str| PickItem {
            pinned: false,
            ..item(
                PickLabel::Message(Message::new(key)),
                command,
                (argument, String::new()),
            )
        };
        Some(Ok(match list {
            LOG_BRANCHES => {
                let mut items = vec![all("log.filter.all-branches", FILTER_BRANCH, "branch")];
                // Without a repository the list has "all" only.
                if let Ok(branches) = self.read_branches().await {
                    let chosen = filter.branch.as_deref();
                    let local = branches.local.iter().map(|branch| {
                        (
                            format!("{LOCAL}{}", branch.name),
                            branch.name.clone(),
                            "branches.local",
                        )
                    });
                    let remote = branches.remote.iter().map(|branch| {
                        let full = format!("{REMOTE}{}", branch.name);
                        (full, branch.name.clone(), "branches.remote")
                    });
                    for (full, name, group) in local.chain(remote) {
                        let label = match chosen == Some(full.as_str()) {
                            true => PickLabel::Message(
                                Message::new("log.filter.chosen").with("name", name),
                            ),
                            false => PickLabel::Data(name),
                        };
                        items.push(PickItem {
                            icon: Some(Icon::Action(ActionIcon::Branch)),
                            group_key: Some(group.into()),
                            ..item(label, FILTER_BRANCH, ("branch", full))
                        });
                    }
                }
                items
            }
            LOG_AUTHORS => {
                let mut items = vec![all("log.filter.all-authors", FILTER_AUTHOR, "author")];
                for author in self.log.authors() {
                    let label = match filter.author.as_deref() == Some(author.as_str()) {
                        true => PickLabel::Message(
                            Message::new("log.filter.chosen").with("name", author.clone()),
                        ),
                        false => PickLabel::Data(author.clone()),
                    };
                    items.push(item(label, FILTER_AUTHOR, ("author", author)));
                }
                items
            }
            _ => return None,
        }))
    }
}

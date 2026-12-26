//! The actions of the tree of the branches of the window Git (UI-24, step 6b, docs/decisions/0149), without GPUI: the
//! commands of its column of buttons and of its menu, the menu of a row by what the row is, the question of a new
//! name, the list of the files that differ from the working tree.
//!
//! Every action of a branch is a command of the registry with the parameter `element`: the full name of the branch the
//! tree has selected (`refs/heads/a`, `refs/remotes/origin/a`, `refs/tags/v1`) or `HEAD`, which the core gives it from
//! the key context of the tree — from the menu, by its keys, from Find Action — as it gives a node of a tree of its own
//! (`menus.wit`). Its condition is the focus in the tree, so Find Action offers them there. An agent gives the branch
//! itself; without one the action says that no branch is selected. What changes the repository goes through the
//! queue of the operations (`crate::operations`), with its refusals and notifications; what asks a person something —
//! the name of a new branch, a new name, a file to compare — opens the field or the list of the core.

use webcyclone_plugin_api::{
    commands::{Argument, Command, Parameter},
    diagnostics::Severity,
    dialogs::TextPrompt,
    errors::ApiError,
    manifest::Contribution,
    notifications::Notification,
    pick_lists::{PickAnchor, PickItem, PickList},
    search::CommandTarget,
    texts::{Label, Message},
    values::{Value, ValueKind},
};

use crate::{
    Git,
    against::FILES_DIFF,
    branch_tree::{HEAD, TAG},
    branches::{self, LOCAL, NameProblem, REMOTE},
    branches_together,
    diff::DiffKey,
    log::{TreeRequest, commands::WINDOW},
    operations::Operation,
    run::{Access, GitRun},
    ways::Way,
};

/// The actions of a selected branch: commands with the parameter `element`.
pub const CHECKOUT: &str = "git.branch-checkout";
pub const NEW: &str = "git.branch-new";
pub const CHECKOUT_REBASE: &str = "git.branch-checkout-rebase";
pub const CHECKOUT_UPDATE: &str = "git.branch-checkout-update";
pub const COMPARE: &str = "git.branch-compare";
pub const DIFF: &str = "git.branch-diff";
pub const REBASE: &str = "git.branch-rebase";
pub const MERGE: &str = "git.branch-merge";
pub const UPDATE: &str = "git.branch-update";
pub const PUSH: &str = "git.branch-push";
pub const RENAME: &str = "git.branch-rename";
pub const DELETE: &str = "git.branch-delete";
pub const COPY_NAME: &str = "git.branch-copy-name";
pub const TRACKED: &str = "git.branch-tracked";
pub const FAVORITE: &str = "git.branch-favorite";
/// A branch of a remote is fetched and comes into the current one (G33); the local one becomes what it tracks.
pub const PULL_REBASE: &str = "git.branch-pull-rebase";
pub const PULL_MERGE: &str = "git.branch-pull-merge";
pub const RESET_TO_TRACKED: &str = "git.branch-reset-to-tracked";
/// A working tree with the branch (G26).
pub const NEW_TREE: &str = "git.branch-new-worktree";
/// A tag goes to a server, or is deleted there (G46). Push of a branch only shows the window Push.
pub const PUSH_TAG: &str = "git.branch-push-tag";
pub const DELETE_TAG_THERE: &str = "git.branch-delete-tag-on-server";

/// The actions of the tree itself.
pub const EXPAND_ALL: &str = "git.branches-expand-all";
pub const COLLAPSE_ALL: &str = "git.branches-collapse-all";
pub const TOGGLE: &str = "git.branches-toggle";

/// The commands of the field of a new name and of the list of files, with what they were asked about.
pub const RENAME_TO: &str = "git.rename-branch";
pub const DIFF_FILE: &str = "git.branch-file-diff";
/// The field of a new name and the list of the files that differ.
pub const RENAME_PROMPT: &str = "git.rename-branch-name";
pub const DIFF_FILES: &str = "git.branch-diff-files";

/// Every action of a branch, in the order of its menu.
pub const BRANCH_ACTIONS: [&str; 22] = [
    CHECKOUT,
    NEW,
    CHECKOUT_REBASE,
    CHECKOUT_UPDATE,
    COMPARE,
    DIFF,
    REBASE,
    MERGE,
    UPDATE,
    PUSH,
    TRACKED,
    RENAME,
    DELETE,
    COPY_NAME,
    FAVORITE,
    PULL_REBASE,
    PULL_MERGE,
    RESET_TO_TRACKED,
    FILES_DIFF,
    PUSH_TAG,
    DELETE_TAG_THERE,
    NEW_TREE,
];

/// Where the actions of a branch work: the focus in the tree of the window Git, whose key context names it
/// (`views::branches::KEY`).
pub const IN_THE_TREE: &str = "tool-window == git.log && git-branches";
/// The keys of the actions of a branch: in the tree, and not in an editor or a tab of a view, which no tree is in, so that
/// the check of the keymap sees no dispute with the keys of the editor (docs/decisions/0140, 0147).
pub const KEYS_IN_THE_TREE: &str = "tool-window == git.log && git-branches && !editor && !view";
/// The same for the keys that the console of the window has too: only its tab of the log has the tree.
pub const KEYS_IN_THE_LOG: &str =
    "tool-window == git.log && tool-window-tab == log && git-branches && !editor && !view";
/// Where the actions of the tree work: anywhere in the window Git.
pub const IN_THE_WINDOW: &str = "tool-window == git.log";

/// The parameter of the actions of a branch.
const ELEMENT: &str = "element";

/// The title of [`FAVORITE`] in a menu, and the one for a branch that is a favorite one already.
pub const FAVORITE_KEY: &str = "branches-panel.menu.favorite";
pub const NO_FAVORITE_KEY: &str = "branches-panel.menu.no-favorite";

/// What the menu of a row is about.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MenuOf {
    /// A local branch that is not the current one.
    Local,
    /// The current branch, or HEAD on it.
    Current,
    Remote,
    Tag,
    /// HEAD on a commit.
    Detached,
}

/// A line of the menu of a row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Line {
    Separator,
    Item {
        command: &'static str,
        /// The title with the names of the branches: `Merge 'a' into 'main'`.
        message: Message,
        available: bool,
    },
}

/// The menu of a row, in the order and the groups of the reference (decision 44 of docs/plans/stage-6b.md): the
/// checkouts, the comparisons, rebase and merge, update and push, rename and delete. A local branch that is not the
/// current one has all; the current one none that is about itself — no Checkout, no Compare, no Rebase or Merge with
/// itself — and Delete gray; a branch of a remote checks out a local branch, has no Update, Push, Rename, and its Delete
/// is of the server (G3); a tag the same, with Push, Delete and Delete on Server (G46); HEAD on a commit a new branch
/// and the difference with the working tree. Without a current branch nothing is merged into it.
pub fn menu(of: MenuOf, name: &str, current: &str) -> Vec<Line> {
    let item = |command: &'static str, key: &str| Line::Item {
        command,
        message: Message::new(key)
            .with("branch", name)
            .with("current", current),
        available: true,
    };
    let has_current = current != HEAD;
    let groups: Vec<Vec<Line>> = match of {
        MenuOf::Local => vec![
            vec![
                item(CHECKOUT, "branches-panel.menu.checkout"),
                item(NEW, "branches-panel.menu.new-from"),
                item(NEW_TREE, "worktrees.new-from"),
            ]
            .into_iter()
            .chain(
                has_current.then(|| item(CHECKOUT_REBASE, "branches-panel.menu.checkout-rebase")),
            )
            .chain([item(CHECKOUT_UPDATE, "branches-panel.menu.checkout-update")])
            .collect(),
            has_current
                .then(|| {
                    [
                        item(COMPARE, "branches-panel.menu.compare"),
                        item(FILES_DIFF, "branches-panel.menu.files-diff"),
                    ]
                })
                .into_iter()
                .flatten()
                .chain([item(DIFF, "branches-panel.menu.diff")])
                .collect(),
            match has_current {
                true => vec![
                    item(REBASE, "branches-panel.menu.rebase"),
                    item(MERGE, "branches-panel.menu.merge"),
                ],
                false => Vec::new(),
            },
            vec![
                item(UPDATE, "branches-panel.menu.update"),
                item(PUSH, "branches-panel.menu.push"),
                item(TRACKED, "branches-panel.menu.tracked"),
                item(RESET_TO_TRACKED, "branches-panel.menu.reset-to-tracked"),
            ],
            vec![
                item(RENAME, "branches-panel.menu.rename"),
                item(DELETE, "branches-panel.menu.delete"),
            ],
        ],
        MenuOf::Current => vec![
            vec![
                item(NEW, "branches-panel.menu.new-from"),
                item(NEW_TREE, "worktrees.new-from"),
            ],
            vec![item(DIFF, "branches-panel.menu.diff")],
            vec![
                item(UPDATE, "branches-panel.menu.update"),
                item(PUSH, "branches-panel.menu.push"),
                item(TRACKED, "branches-panel.menu.tracked"),
                item(RESET_TO_TRACKED, "branches-panel.menu.reset-to-tracked"),
            ],
            vec![
                item(RENAME, "branches-panel.menu.rename"),
                match item(DELETE, "branches-panel.menu.delete") {
                    Line::Item {
                        command, message, ..
                    } => Line::Item {
                        command,
                        message,
                        available: false,
                    },
                    separator => separator,
                },
            ],
        ],
        MenuOf::Remote | MenuOf::Tag => vec![
            vec![
                item(CHECKOUT, "branches-panel.menu.checkout"),
                item(NEW, "branches-panel.menu.new-from"),
                item(NEW_TREE, "worktrees.new-from"),
            ],
            has_current
                .then(|| {
                    [
                        item(COMPARE, "branches-panel.menu.compare"),
                        item(FILES_DIFF, "branches-panel.menu.files-diff"),
                    ]
                })
                .into_iter()
                .flatten()
                .chain([item(DIFF, "branches-panel.menu.diff")])
                .collect(),
            match has_current {
                true => vec![
                    item(REBASE, "branches-panel.menu.rebase"),
                    item(MERGE, "branches-panel.menu.merge"),
                ],
                false => Vec::new(),
            },
            match has_current && of == MenuOf::Remote {
                true => vec![
                    item(PULL_REBASE, "branches-panel.menu.pull-rebase"),
                    item(PULL_MERGE, "branches-panel.menu.pull-merge"),
                ],
                false => Vec::new(),
            },
            match of {
                MenuOf::Remote => vec![item(DELETE, "branches-panel.menu.delete-on-server")],
                _ => vec![
                    item(PUSH_TAG, "tags.push"),
                    item(DELETE, "branches-panel.menu.delete"),
                    item(DELETE_TAG_THERE, "tags.delete-there"),
                ],
            },
        ],
        MenuOf::Detached => vec![
            vec![item(NEW, "branches-panel.menu.new-from")],
            vec![item(DIFF, "branches-panel.menu.diff")],
        ],
    };
    let of_every_name = match of {
        MenuOf::Detached => Vec::new(),
        _ => vec![
            item(FAVORITE, FAVORITE_KEY),
            item(COPY_NAME, "branches-panel.menu.copy-name"),
        ],
    };
    let groups = groups.into_iter().chain([of_every_name]);
    let mut lines = Vec::new();
    for group in groups.filter(|group| !group.is_empty()) {
        if !lines.is_empty() {
            lines.push(Line::Separator);
        }
        lines.extend(group);
    }
    lines
}

/// The contributions: the commands, the field, the list, the notifications.
pub(crate) fn contributions() -> Vec<Contribution> {
    let command = |id: &str, title: &str, condition: Option<&str>, parameters: Vec<Parameter>| {
        Contribution::from(Command {
            id: id.into(),
            title_key: title.into(),
            condition: condition.map(str::to_owned),
            parameters,
        })
    };
    let text = |name: &str, required: bool| Parameter {
        name: name.into(),
        kind: ValueKind::Text,
        required,
    };
    let titles = [
        (CHECKOUT, "commands.branch-checkout"),
        (NEW, "commands.branch-new"),
        (CHECKOUT_REBASE, "commands.branch-checkout-rebase"),
        (CHECKOUT_UPDATE, "commands.branch-checkout-update"),
        (COMPARE, "commands.branch-compare"),
        (DIFF, "commands.branch-diff"),
        (REBASE, "commands.branch-rebase"),
        (MERGE, "commands.branch-merge"),
        (UPDATE, "commands.branch-update"),
        (PUSH, "commands.branch-push"),
        (RENAME, "commands.branch-rename"),
        (DELETE, "commands.branch-delete"),
        (COPY_NAME, "commands.branch-copy-name"),
        (TRACKED, "commands.branch-tracked"),
        (FAVORITE, "commands.branch-favorite"),
        (PULL_REBASE, "commands.branch-pull-rebase"),
        (PULL_MERGE, "commands.branch-pull-merge"),
        (RESET_TO_TRACKED, "commands.branch-reset-to-tracked"),
        (FILES_DIFF, "commands.branch-files-diff"),
        (NEW_TREE, "commands.branch-new-worktree"),
        (PUSH_TAG, "commands.branch-push-tag"),
        (DELETE_TAG_THERE, "commands.branch-delete-tag-on-server"),
    ];
    let mut contributions: Vec<Contribution> = titles
        .into_iter()
        .map(|(id, title)| {
            let mut parameters = vec![text(ELEMENT, false)];
            if branches_together::OF_SEVERAL.contains(&id) {
                parameters.push(Parameter {
                    name: branches_together::ELEMENTS.into(),
                    kind: ValueKind::Texts,
                    required: false,
                });
            }
            command(id, title, Some(IN_THE_TREE), parameters)
        })
        .collect();
    for (id, title) in [
        (EXPAND_ALL, "commands.branches-expand-all"),
        (COLLAPSE_ALL, "commands.branches-collapse-all"),
        (TOGGLE, "commands.branches-toggle"),
    ] {
        contributions.push(command(id, title, Some(IN_THE_WINDOW), Vec::new()));
    }
    contributions.push(command(
        RENAME_TO,
        "commands.rename-branch",
        None,
        vec![text("branch", true), text("text", true)],
    ));
    contributions.push(command(
        DIFF_FILE,
        "commands.branch-file-diff",
        None,
        vec![text("branch", true), text("path", true)],
    ));
    contributions.push(
        TextPrompt {
            id: RENAME_PROMPT.into(),
            title_key: "branches-panel.rename-title".into(),
            placeholder_key: Some("branches-panel.rename-placeholder".into()),
            command: RENAME_TO.into(),
        }
        .into(),
    );
    contributions.push(
        PickList {
            id: DIFF_FILES.into(),
            title_key: "branches-panel.diff-title".into(),
            placeholder_key: Some("branches-panel.diff-placeholder".into()),
        }
        .into(),
    );
    for (id, text_key, severity) in NOTIFICATIONS {
        contributions.push(
            Notification {
                id: id.into(),
                severity,
                text_key: text_key.into(),
                actions: Vec::new(),
            }
            .into(),
        );
    }
    contributions
}

/// The notifications of the actions of the tree.
pub(crate) const NOTIFICATIONS: [(&str, &str, Severity); 12] = [
    ("git.not-a-tag", "tags.not-a-tag", Severity::Warning),
    (
        "git.no-branch-selected",
        "outcomes.no-branch-selected",
        Severity::Warning,
    ),
    (
        "git.not-a-local-branch",
        "outcomes.not-a-local-branch",
        Severity::Warning,
    ),
    (
        "git.no-current-branch",
        "outcomes.no-current-branch",
        Severity::Warning,
    ),
    (
        "git.same-as-current",
        "outcomes.same-as-current",
        Severity::Warning,
    ),
    (
        "git.not-a-remote-branch",
        "outcomes.not-a-remote-branch",
        Severity::Warning,
    ),
    ("git.renamed", "outcomes.renamed", Severity::Information),
    (
        "git.branch-updated",
        "outcomes.branch-updated",
        Severity::Information,
    ),
    (
        "git.branch-up-to-date",
        "outcomes.branch-up-to-date",
        Severity::Information,
    ),
    (
        "git.failed.update-diverged",
        "failed.update-diverged",
        Severity::Error,
    ),
    (
        "git.no-differences",
        "outcomes.no-differences",
        Severity::Information,
    ),
    ("git.failed.no-branch", "failed.no-branch", Severity::Error),
];

fn text(arguments: &[Argument], name: &str) -> Option<String> {
    let argument = arguments.iter().find(|argument| argument.name == name)?;
    match &argument.value {
        Value::Text(text) => Some(text.clone()),
        _ => None,
    }
}

/// What a selected element is.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Chosen {
    Local {
        name: String,
        current: bool,
    },
    Remote(String),
    Tag(String),
    /// HEAD on a commit.
    Detached,
}

impl Chosen {
    /// The full name to give an operation; `HEAD` for HEAD on a commit.
    fn full(&self) -> String {
        match self {
            Self::Local { name, .. } => format!("{LOCAL}{name}"),
            Self::Remote(name) => format!("{REMOTE}{name}"),
            Self::Tag(name) => format!("{TAG}{name}"),
            Self::Detached => HEAD.into(),
        }
    }

    fn local(&self) -> Option<(&str, bool)> {
        match self {
            Self::Local { name, current } => Some((name, *current)),
            _ => None,
        }
    }
}

impl Git {
    /// The current branch, short; `None` when HEAD is on a commit or there is no repository.
    pub(crate) fn current_branch(&self) -> Option<String> {
        use crate::repository::Head;
        match self.snapshot().map(|snapshot| snapshot.head) {
            Some(Head::Branch { name, .. } | Head::Unborn { name }) => Some(name),
            _ => None,
        }
    }

    /// What the element of an action names; `None` without one or with one that is not a reference.
    fn chosen(&self, arguments: &[Argument]) -> Option<Chosen> {
        let element = text(arguments, ELEMENT).filter(|element| !element.is_empty())?;
        let current = self.current_branch();
        if element == HEAD {
            return Some(match current {
                Some(name) => Chosen::Local {
                    name,
                    current: true,
                },
                None => Chosen::Detached,
            });
        }
        if let Some(name) = element.strip_prefix(LOCAL) {
            let is_current = current.as_deref() == Some(name);
            return Some(Chosen::Local {
                name: name.to_owned(),
                current: is_current,
            });
        }
        if let Some(name) = element.strip_prefix(REMOTE) {
            return Some(Chosen::Remote(name.to_owned()));
        }
        element
            .strip_prefix(TAG)
            .map(|name| Chosen::Tag(name.to_owned()))
    }

    /// Runs a command of the tree of the branches; `None` when it is not one.
    pub(crate) async fn branch_tree_command(
        &self,
        command: &str,
        arguments: &[Argument],
    ) -> Option<Result<(), ApiError>> {
        let tree = |request| {
            self.log.tree(request);
            Ok(())
        };
        match command {
            EXPAND_ALL => return Some(tree(TreeRequest::ExpandAll)),
            COLLAPSE_ALL => return Some(tree(TreeRequest::CollapseAll)),
            TOGGLE => return Some(tree(TreeRequest::Toggle)),
            RENAME_TO => return Some(self.rename_to(arguments).await),
            DIFF_FILE => return Some(self.open_branch_file_diff(arguments).await),
            command if BRANCH_ACTIONS.contains(&command) => {}
            _ => return None,
        }
        if !self.repository_now().await {
            return Some(self.say("git.no-repository-branches"));
        }
        let several = branches_together::several(arguments);
        if !several.is_empty() && branches_together::OF_SEVERAL.contains(&command) {
            return Some(self.act_on_several(command, several).await);
        }
        let Some(chosen) = self.chosen(arguments) else {
            return Some(self.say("git.no-branch-selected"));
        };
        let current = self.current_branch();
        Some(self.branch_action(command, chosen, current).await)
    }

    async fn branch_action(
        &self,
        command: &str,
        chosen: Chosen,
        current: Option<String>,
    ) -> Result<(), ApiError> {
        let full = chosen.full();
        let is_current = chosen.local().is_some_and(|(_, current)| current);
        // What needs a current branch other than the chosen one.
        let against_current = || -> Result<String, &'static str> {
            match &current {
                None => Err("git.no-current-branch"),
                Some(_) if is_current => Err("git.same-as-current"),
                Some(current) => Ok(current.clone()),
            }
        };
        match command {
            CHECKOUT => match &chosen {
                Chosen::Local { current: true, .. } => self.say("git.same-as-current"),
                Chosen::Local { .. } | Chosen::Remote(_) | Chosen::Tag(_) => {
                    self.checkout_or_ask(full).await
                }
                Chosen::Detached => self.say("git.not-a-local-branch"),
            },
            NEW => {
                let from = match &chosen {
                    Chosen::Detached => None,
                    _ if is_current => None,
                    _ => Some(full.clone()),
                };
                // From a branch of a remote: the name of its branch there.
                let initial = match &chosen {
                    Chosen::Remote(name) => name
                        .split_once('/')
                        .map_or(String::new(), |(_, branch)| branch.to_owned()),
                    _ => String::new(),
                };
                self.ask_new_branch_name(from, initial)
            }
            CHECKOUT_REBASE => match (chosen.local(), against_current()) {
                (None, _) => self.say("git.not-a-local-branch"),
                (_, Err(why)) => self.say(why),
                (Some((name, _)), Ok(onto)) => self.enqueue(Operation::CheckoutAndRebase {
                    branch: format!("{LOCAL}{name}"),
                    onto,
                }),
            },
            CHECKOUT_UPDATE => match chosen.local() {
                None => self.say("git.not-a-local-branch"),
                Some((_, true)) => self.update_project(),
                Some((name, false)) => self.enqueue(Operation::CheckoutAndUpdate {
                    branch: format!("{LOCAL}{name}"),
                }),
            },
            COMPARE => match against_current() {
                Err(why) => self.say(why),
                Ok(current) => {
                    // The commits of either that the other does not have (decision 46): `git log a...b`.
                    let compared = format!("{full}...{LOCAL}{current}");
                    self.log.set_branch(Some(compared));
                    self.host.tool_windows.show(WINDOW.into(), false)
                }
            },
            FILES_DIFF => match against_current() {
                Err(why) => self.say(why),
                Ok(_) => self.show_files_diff(&full).await,
            },
            DIFF => self.show_branch_diff_files(&full),
            REBASE => match against_current() {
                Err(why) => self.say(why),
                Ok(_) => self.enqueue(Operation::Rebase { branch: full }),
            },
            MERGE => match against_current() {
                Err(why) => self.say(why),
                Ok(_) => self.enqueue(Operation::Merge { branch: full }),
            },
            UPDATE => match chosen.local() {
                None => self.say("git.not-a-local-branch"),
                Some((_, true)) => self.update_project(),
                Some((name, false)) => self.enqueue(Operation::UpdateBranch {
                    branch: format!("{LOCAL}{name}"),
                }),
            },
            PUSH_TAG | DELETE_TAG_THERE => {
                let what = match command {
                    PUSH_TAG => crate::tags::PUSH,
                    _ => crate::tags::DELETE_THERE,
                };
                match &chosen {
                    Chosen::Tag(name) => self.with_a_remote(what, name.clone(), None).await,
                    _ => self.say("git.not-a-tag"),
                }
            }
            PUSH => match chosen.local() {
                None => self.say("git.not-a-local-branch"),
                Some((_, true)) => self.show_push(None),
                Some((name, false)) => self.show_push(Some(name)),
            },
            RENAME => match chosen.local() {
                None => self.say("git.not-a-local-branch"),
                Some((name, _)) => self.ask_new_name(name, name.to_owned(), None),
            },
            COPY_NAME => self.copy_the_name(&full).await,
            PULL_REBASE | PULL_MERGE => match (&chosen, &current) {
                (Chosen::Remote(_), Some(_)) => {
                    let way = match command {
                        PULL_REBASE => Way::Rebase,
                        _ => Way::Merge,
                    };
                    self.join(full, way, true)
                }
                (_, None) => self.say("git.no-current-branch"),
                _ => self.say("git.not-a-remote-branch"),
            },
            RESET_TO_TRACKED => match chosen.local() {
                None => self.say("git.not-a-local-branch"),
                Some((name, _)) => self.reset_to_tracked(name).await,
            },
            NEW_TREE => match &chosen {
                Chosen::Detached => self.ask_for_a_tree(None),
                // The branch of this window is taken: the new one starts at it.
                Chosen::Local { current: true, .. } => {
                    self.ask_for_the_branch(String::new(), None, Some(full))
                }
                _ => self.ask_for_a_tree(Some(full)),
            },
            FAVORITE if matches!(chosen, Chosen::Detached) => self.say("git.no-branch-selected"),
            FAVORITE => self.toggle_favorite(&full),
            TRACKED => match chosen.local() {
                None => self.say("git.not-a-local-branch"),
                Some((name, _)) => self.ask_what_to_track(name),
            },
            DELETE => match &chosen {
                Chosen::Local { .. } | Chosen::Remote(_) => {
                    self.enqueue(Operation::Delete { branch: full })
                }
                Chosen::Tag(name) => self.delete_tag(name),
                Chosen::Detached => self.say("git.not-a-local-branch"),
            },
            _ => Ok(()),
        }
    }

    /// The field of the name of a new branch from `from` (or from HEAD), as New Branch… asks it.
    pub(crate) fn ask_new_branch_name(
        &self,
        from: Option<String>,
        initial: String,
    ) -> Result<(), ApiError> {
        let arguments = from
            .into_iter()
            .map(|from| Argument::new("from", from))
            .collect();
        self.host.dialogs.ask_text(
            crate::actions::NEW_BRANCH_NAME.into(),
            initial,
            None,
            arguments,
        )
    }

    /// The field of a new name of the local branch `branch` (short).
    fn ask_new_name(
        &self,
        branch: &str,
        typed: String,
        error: Option<Message>,
    ) -> Result<(), ApiError> {
        let arguments = vec![Argument::new("branch", branch)];
        self.host
            .dialogs
            .ask_text(RENAME_PROMPT.into(), typed, error, arguments)
    }

    /// The answer of the field of a new name: checked as a new branch is — the rules of git, a name that is not taken by
    /// another branch —, asked again with the reason under the field, else renamed through the queue.
    async fn rename_to(&self, arguments: &[Argument]) -> Result<(), ApiError> {
        let branch = text(arguments, "branch").unwrap_or_default();
        let typed = text(arguments, "text").unwrap_or_default();
        if !self.repository_now().await {
            return self.say("git.no-repository-branches");
        }
        let name = typed.trim().to_owned();
        if name == branch {
            return Ok(()); // The same name: nothing to do.
        }
        let mut branches = match self.read_branches().await {
            Ok(branches) => branches,
            Err(failure) => {
                let told = self.failed(&failure, &Operation::Fetch);
                self.tell(told);
                return Ok(());
            }
        };
        if branches.local(&branch).is_none() {
            return self.say("git.failed.no-branch");
        }
        // The branch itself does not take the name away: `a` may become `a/b`.
        branches.local.retain(|local| local.name != branch);
        let problem = branches::check_name(&name, &branches).err();
        let cleaned = branches::cleaned(&name);
        if problem == Some(NameProblem::Invalid)
            && branches::check_name(&cleaned, &branches).is_ok()
        {
            let error = Message::new("branches.errors.cleaned").with("name", name);
            return self.ask_new_name(&branch, cleaned, Some(error));
        }
        let error = problem.map(|problem| match problem {
            NameProblem::Empty => Message::new("branches.errors.empty"),
            NameProblem::Invalid => {
                Message::new("branches.errors.invalid").with("name", name.clone())
            }
            NameProblem::Taken => Message::new("branches.errors.taken").with("name", name.clone()),
        });
        if let Some(error) = error {
            return self.ask_new_name(&branch, typed, Some(error));
        }
        self.enqueue(Operation::Rename {
            branch: format!("{LOCAL}{branch}"),
            name,
        })
    }

    /// Show Diff with Working Tree (decision 46): the list of the files that differ between the branch and the working
    /// tree; a file opens their difference.
    fn show_branch_diff_files(&self, full: &str) -> Result<(), ApiError> {
        self.host
            .pick_lists
            .show(DIFF_FILES.into(), Some(full.to_owned()), PickAnchor::Center)
    }

    /// The items of the list of the files that differ from the working tree; `None` when it is not this list.
    pub(crate) async fn branch_tree_items(
        &self,
        list: &str,
        context: Option<String>,
    ) -> Option<Result<Vec<PickItem>, ApiError>> {
        if list != DIFF_FILES {
            return None;
        }
        let branch = context.unwrap_or_default();
        Some(self.differing_files(&branch).await.map(|files| {
            files
                .into_iter()
                .map(|(kind, path)| PickItem {
                    label: Label::Data(path.clone()),
                    detail: None,
                    icon: Some(webcyclone_plugin_api::icons::Icon::File(path.clone())),
                    group_key: Some(kind.into()),
                    pinned: false,
                    command: CommandTarget {
                        command: DIFF_FILE.into(),
                        arguments: vec![
                            Argument::new("branch", branch.clone()),
                            Argument::new("path", path),
                        ],
                    },
                })
                .collect()
        }))
    }

    /// The files of the project that differ between `branch` and the working tree, as `git diff <branch>` names
    /// them, with the group of their kind: (`branches-panel.diff-modified`, `src/a.ts`).
    async fn differing_files(&self, branch: &str) -> Result<Vec<(&'static str, String)>, ApiError> {
        let files = self.files_differing_from(branch).await?;
        if files.is_empty() {
            let _ = self.say("git.no-differences");
        }
        Ok(files)
    }

    /// The same without a word when there are none: also the list of a difference of the working tree against a
    /// revision, which goes from file to file (UI-28, docs/decisions/0154).
    pub(crate) async fn files_differing_from(
        &self,
        branch: &str,
    ) -> Result<Vec<(&'static str, String)>, ApiError> {
        let unreadable = |message: String| ApiError {
            code: "git.unreadable".into(),
            place: "plugin git, the files that differ from the working tree".into(),
            message,
            expected: "a repository that git can read".into(),
            fix: "check the repository with `git status` in a terminal".into(),
            source: None,
        };
        let Some(target) = self.target() else {
            return Err(unreadable("the project is not in a repository".into()));
        };
        let Some(location) = self.location() else {
            return Err(unreadable("the project is not in a repository".into()));
        };
        let run = GitRun::new(
            Access::Read,
            [
                "diff",
                "--no-color",
                "--no-ext-diff",
                "--name-status",
                "-z",
                branch,
                "--",
            ],
        );
        let output = self
            .queue
            .run(&target, run)
            .await
            .map_err(|failure| unreadable(failure.text))?;
        let mut files = Vec::new();
        let mut fields = output
            .stdout
            .split(|byte| *byte == 0)
            .filter(|field| !field.is_empty());
        while let Some(status) = fields.next() {
            let status = String::from_utf8_lossy(status);
            let kind = match status.chars().next() {
                Some('A') => "branches-panel.diff-added",
                Some('D') => "branches-panel.diff-deleted",
                Some('R') => "branches-panel.diff-renamed",
                Some('C') => "branches-panel.diff-added",
                _ => "branches-panel.diff-modified",
            };
            // A rename and a copy name the old path first.
            if matches!(status.chars().next(), Some('R' | 'C')) {
                let _ = fields.next();
            }
            let Some(path) = fields.next() else { break };
            let path = String::from_utf8_lossy(path).into_owned();
            if let Some(path) = location.in_project(&path) {
                files.push((kind, path));
            }
        }
        Ok(files)
    }

    /// Opens the difference of a file of the project between a branch and the working tree, with the focus.
    async fn open_branch_file_diff(&self, arguments: &[Argument]) -> Result<(), ApiError> {
        let branch = text(arguments, "branch").unwrap_or_default();
        let path = text(arguments, "path").unwrap_or_default();
        let Some(opened) = self.state().repository.clone() else {
            return self.say("git.no-repository-branches");
        };
        let resolved = branch.clone();
        let id = self
            .read
            .run(move |_| {
                let repository = opened.repository.to_thread_local();
                let id = repository.rev_parse_single(resolved.as_str()).ok()?;
                let commit = id.object().ok()?.peel_to_commit().ok()?;
                Some(commit.id.to_string())
            })
            .await
            .ok()
            .flatten();
        let Some(id) = id else {
            return self.say("git.failed.no-branch");
        };
        let key = DiffKey::against_working(&id, path);
        self.open_diff(&key, true)
    }
}

/// Whether a full name is the one of a branch or a tag the tree names: for the tests of the policy.
pub fn is_reference(full: &str) -> bool {
    full == HEAD
        || [LOCAL, REMOTE, TAG]
            .iter()
            .any(|prefix| full.starts_with(prefix))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shown(lines: &[Line]) -> Vec<String> {
        lines
            .iter()
            .map(|line| match line {
                Line::Separator => "—".to_owned(),
                Line::Item {
                    command,
                    message,
                    available,
                } => {
                    let gray = if *available { "" } else { " (gray)" };
                    format!(
                        "{} {command}{gray}",
                        message.key.trim_start_matches("branches-panel.menu.")
                    )
                }
            })
            .collect()
    }

    /// UI-24: the menu of a local branch that is not the current one has every action in the order of the reference;
    /// the current one has none about itself and Delete gray.
    #[test]
    fn ui24_the_menu_of_a_local_branch_and_of_the_current_one() {
        assert_eq!(
            shown(&menu(MenuOf::Local, "feature", "main")),
            [
                "checkout git.branch-checkout",
                "new-from git.branch-new",
                "worktrees.new-from git.branch-new-worktree",
                "checkout-rebase git.branch-checkout-rebase",
                "checkout-update git.branch-checkout-update",
                "—",
                "compare git.branch-compare",
                "files-diff git.branch-files-diff",
                "diff git.branch-diff",
                "—",
                "rebase git.branch-rebase",
                "merge git.branch-merge",
                "—",
                "update git.branch-update",
                "push git.branch-push",
                "tracked git.branch-tracked",
                "reset-to-tracked git.branch-reset-to-tracked",
                "—",
                "rename git.branch-rename",
                "delete git.branch-delete",
                "—",
                "favorite git.branch-favorite",
                "copy-name git.branch-copy-name",
            ]
        );
        assert_eq!(
            shown(&menu(MenuOf::Current, "main", "main")),
            [
                "new-from git.branch-new",
                "worktrees.new-from git.branch-new-worktree",
                "—",
                "diff git.branch-diff",
                "—",
                "update git.branch-update",
                "push git.branch-push",
                "tracked git.branch-tracked",
                "reset-to-tracked git.branch-reset-to-tracked",
                "—",
                "rename git.branch-rename",
                "delete git.branch-delete (gray)",
                "—",
                "favorite git.branch-favorite",
                "copy-name git.branch-copy-name",
            ]
        );
        let Line::Item { message, .. } = &menu(MenuOf::Local, "feature", "main")[10] else {
            panic!("an item");
        };
        let names: Vec<(&str, &str)> = message
            .arguments
            .iter()
            .map(|argument| (argument.name.as_str(), argument.value.as_str()))
            .collect();
        assert_eq!(names, [("branch", "feature"), ("current", "main")]);
    }

    /// UI-24: a branch of a remote checks out, makes a new branch, compares, rebases and merges; a tag the same without
    /// Checkout; HEAD on a commit a new branch and the difference; without a current branch nothing is about it.
    #[test]
    fn ui24_the_menu_of_a_remote_branch_a_tag_and_a_detached_head() {
        assert_eq!(
            shown(&menu(MenuOf::Remote, "origin/feature", "main")),
            [
                "checkout git.branch-checkout",
                "new-from git.branch-new",
                "worktrees.new-from git.branch-new-worktree",
                "—",
                "compare git.branch-compare",
                "files-diff git.branch-files-diff",
                "diff git.branch-diff",
                "—",
                "rebase git.branch-rebase",
                "merge git.branch-merge",
                "—",
                "pull-rebase git.branch-pull-rebase",
                "pull-merge git.branch-pull-merge",
                "—",
                "delete-on-server git.branch-delete",
                "—",
                "favorite git.branch-favorite",
                "copy-name git.branch-copy-name",
            ]
        );
        let tag = shown(&menu(MenuOf::Tag, "v1.0", "main"));
        assert_eq!(
            tag[..2],
            ["checkout git.branch-checkout", "new-from git.branch-new"]
        );
        let own = [
            "tags.push git.branch-push-tag",
            "delete git.branch-delete",
            "tags.delete-there git.branch-delete-tag-on-server",
        ];
        assert_eq!(tag[tag.len() - 6..tag.len() - 3], own, "G46: {tag:?}");
        assert_eq!(tag.len(), 17, "{tag:?}");
        assert_eq!(
            shown(&menu(MenuOf::Detached, "HEAD", "HEAD")),
            ["new-from git.branch-new", "—", "diff git.branch-diff"]
        );
        let detached = shown(&menu(MenuOf::Local, "feature", "HEAD"));
        assert!(
            !detached
                .iter()
                .any(|line| line.contains("compare") || line.contains("merge")),
            "{detached:?}"
        );
    }

    /// QA-4: the notifications of the tree have their texts.
    #[test]
    fn qa4_the_texts_of_the_tree_of_the_branches_are_in_the_resources() {
        let resources = include_str!("../locales/en.toml");
        for (_, key, _) in NOTIFICATIONS {
            let (table, name) = key.split_once('.').unwrap();
            let table = resources
                .split(&format!("\n[{table}]\n"))
                .nth(1)
                .unwrap_or_default();
            let table = table.split("\n[").next().unwrap_or_default();
            assert!(table.contains(&format!("\n{name} = ")), "{key}");
        }
        assert!(is_reference("refs/tags/v1") && !is_reference("group:local"));
    }
}

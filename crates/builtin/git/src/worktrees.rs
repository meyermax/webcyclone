//! Working trees (G26, GT-175…GT-178, docs/decisions/0195): other directories of the repository, each on a branch of its
//! own.
//!
//! - Worktrees… lists them; one of them is opened as a project, locked, unlocked or deleted, the lost ones are forgotten.
//! - New Worktree… asks for the branch and the directory, makes the tree, copies into it the files that git does not track
//!   and a project does not work without, and opens it. Which files: the patterns of `.worktreeinclude` in the root, as the
//!   ones of `.gitignore`; without that file every `.env` and `.env.*` outside of `node_modules`.
//! - The setting `git.worktree-setup` is a script, such as `npm ci`: it runs in the new tree while the person works, and may
//!   be stopped.
//! - Delete always asks: git keeps a tree with changes, but throws the ignored files away without a word.
//! - A branch that another working tree has: the notification of the checkout opens that tree or checks the branch out all
//!   the same, and Update moves the branch where it is checked out.

use std::{
    path::{Path, PathBuf},
    sync::{Arc, MutexGuard, PoisonError},
};

use webcyclone_plugin_api::{
    background::BackgroundTask,
    commands::{Argument, Command, Parameter},
    diagnostics::Severity,
    dialogs::{Confirmation, TextPrompt},
    errors::ApiError,
    manifest::Contribution,
    notifications::{Notification, NotificationAction},
    pick_lists::{PickAnchor, PickItem, PickList},
    processes::{ProcessCommand, ProcessOutput, Processes},
    search::CommandTarget,
    settings::Setting,
    status_bar::ProgressReport,
    texts::{Label, Message, MessageArgument},
    values::{Value, ValueKind},
};

use crate::{
    Git,
    actions::text,
    branches::{Branches, LOCAL, REMOTE, check_name, cleaned},
    failure::{Failure, Reason},
    operations::{Operation, Told, short},
    run::{Access, GitRun, PROCESS, Target},
};

/// The list, and what is done with one of the trees: `path`.
pub const SHOW: &str = "git.worktrees";
pub const ACTIONS: &str = "git.worktree-actions";
pub const OPEN: &str = "git.open-worktree";
pub const LOCK: &str = "git.lock-worktree";
pub const UNLOCK: &str = "git.unlock-worktree";
pub const DELETE: &str = "git.delete-worktree";
pub const DELETE_CONFIRMED: &str = "git.delete-worktree-confirmed";
pub const PRUNE: &str = "git.prune-worktrees";
/// New Worktree…, the answer of its first field, and the one that makes the tree: `branch`, `from` and `text`, the
/// directory.
pub const NEW: &str = "git.new-worktree";
pub const NAMED: &str = "git.new-worktree-named";
/// The same for a session of the plugin `agent` (L38, docs/decisions/0212), and its command that takes the directory.
pub const NEW_FOR_AN_AGENT: &str = "git.new-worktree-for-an-agent";
const BEGIN_IN: &str = "agent.begin-in-directory";
const DIRECTORY_OF_THE_SESSION: &str = "directory";
pub const MAKE: &str = "git.make-worktree";
/// The buttons of a checkout that another working tree kept from happening, and the one after a deletion.
pub const OPEN_TAKEN: &str = "git.open-worktree-of-branch";
pub const CHECKOUT_ANYWAY: &str = "git.checkout-anyway";
pub const DELETE_BRANCH: &str = "git.delete-branch-of-worktree";

/// The script of a new tree.
pub const SETUP: &str = "git.worktree-setup";
pub const SETUP_TASK: &str = "git.set-up-worktree";

/// The lists, the fields, the question.
pub const TREES: &str = "git.worktree-list";
pub const TREE_ACTIONS: &str = "git.worktree-action-list";
pub const BRANCH_NAME: &str = "git.worktree-branch";
pub const DIRECTORY: &str = "git.worktree-directory";
pub const CONFIRM: &str = "git.confirm-delete-worktree";

/// The command of the program that opens a directory as a project.
const OPEN_DIRECTORY: &str = "app.open-directory";

const PATH: &str = "path";
const BRANCH: &str = "branch";
const FROM: &str = "from";
const TEXT: &str = "text";

/// Of the files that a deletion loses the question names so many.
const NAMED_FILES: usize = 5;
/// So much of what the script said last is told when it fails.
const LAST_WORDS: usize = 600;

/// A working tree as `git worktree list` has it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Tree {
    pub path: String,
    /// The full id; empty without commits.
    pub head: String,
    /// Full: `refs/heads/main`; `None` on a commit.
    pub branch: Option<String>,
    pub is_locked: bool,
    /// Its directory is gone.
    pub is_lost: bool,
    pub is_bare: bool,
}

impl Tree {
    fn name(&self) -> String {
        match &self.branch {
            Some(branch) => short(branch).to_owned(),
            None => self.head.chars().take(8).collect(),
        }
    }
}

/// The trees of `git worktree list --porcelain -z`, the main one first.
pub fn parse(output: &[u8]) -> Vec<Tree> {
    let output = String::from_utf8_lossy(output);
    let mut trees: Vec<Tree> = Vec::new();
    for line in output.split('\0') {
        let (key, value) = line.split_once(' ').unwrap_or((line, ""));
        if key == "worktree" {
            trees.push(Tree {
                path: value.to_owned(),
                ..Tree::default()
            });
            continue;
        }
        let Some(tree) = trees.last_mut() else {
            continue;
        };
        match key {
            "HEAD" if value.bytes().any(|byte| byte != b'0') => tree.head = value.to_owned(),
            "branch" => tree.branch = Some(value.to_owned()),
            "locked" => tree.is_locked = true,
            "prunable" => tree.is_lost = true,
            "bare" => tree.is_bare = true,
            _ => {}
        }
    }
    trees
}

/// The directory for a new tree: `shop.worktrees/feature-x` beside the main one, `shop`.
pub fn place_for(main: &Path, branch: &str) -> Option<PathBuf> {
    let name = main.file_name()?.to_str()?;
    let beside = main.parent()?.join(format!("{name}.worktrees"));
    Some(beside.join(branch.replace('/', "-")))
}

/// The working tree that keeps a branch from being fetched into, from the words of git.
pub(crate) fn that_has_the_branch(said: &str) -> Option<PathBuf> {
    let (_, rest) = said.split_once("refusing to fetch into branch '")?;
    let (_, rest) = rest.split_once("' checked out at '")?;
    let (path, _) = rest.split_once('\'')?;
    Some(path.into())
}

/// An operation of this module.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Step {
    Make {
        /// Short.
        branch: String,
        /// The branch is made for the tree, from this commit or branch.
        from: Option<String>,
        directory: String,
    },
    Delete {
        path: String,
        branch: Option<String>,
    },
    Lock {
        path: String,
        locks: bool,
    },
    Prune,
    /// The branch, full, is checked out here though another tree has it.
    CheckoutAnyway {
        branch: String,
    },
}

impl Step {
    pub(crate) fn message(&self) -> Message {
        match self {
            Self::Make { branch, .. } => {
                Message::new("worktrees.progress.make").with("branch", branch.as_str())
            }
            Self::Delete { .. } => Message::new("worktrees.progress.delete"),
            Self::Lock { .. } | Self::Prune => Message::new("worktrees.progress.change"),
            Self::CheckoutAnyway { branch } => {
                Message::new("progress.checkout").with("branch", short(branch))
            }
        }
    }

    pub(crate) fn changes_the_work_tree(&self) -> bool {
        matches!(self, Self::CheckoutAnyway { .. })
    }
}

/// What the buttons and the task need.
#[derive(Default)]
pub(crate) struct Known {
    /// The branch of the last operation that another tree kept from happening, the tree, and whether it was a checkout.
    taken: Option<(String, String, bool)>,
    /// The branch of the tree that was deleted last.
    left: Option<String>,
    /// The new trees whose script did not run yet.
    to_set_up: Vec<PathBuf>,
    /// The tree that is asked about now is for a session of an agent.
    for_an_agent: bool,
}

pub(crate) fn contributions() -> Vec<Contribution> {
    let given = |name: &str, required| Parameter {
        name: name.into(),
        kind: ValueKind::Text,
        required,
    };
    let command = |id: &str, title: &str, parameters: Vec<Parameter>| -> Contribution {
        Command {
            id: id.into(),
            title_key: title.into(),
            condition: None,
            parameters,
        }
        .into()
    };
    let list = |id: &str, title: &str, filter: Option<&str>| -> Contribution {
        PickList {
            id: id.into(),
            title_key: title.into(),
            placeholder_key: filter.map(str::to_owned),
        }
        .into()
    };
    let field = |id: &str, title: &str, placeholder: &str, command: &str| -> Contribution {
        TextPrompt {
            id: id.into(),
            title_key: title.into(),
            placeholder_key: Some(placeholder.into()),
            command: command.into(),
        }
        .into()
    };
    let notification = |id: &str, severity, text: &str, actions| -> Contribution {
        Notification {
            id: id.into(),
            severity,
            text_key: text.into(),
            actions,
        }
        .into()
    };
    let path = || vec![given(PATH, true)];
    let informs = Severity::Information;
    vec![
        command(SHOW, "commands.worktrees", Vec::new()),
        command(ACTIONS, "commands.worktree-actions", path()),
        command(OPEN, "commands.open-worktree", path()),
        command(LOCK, "commands.lock-worktree", path()),
        command(UNLOCK, "commands.unlock-worktree", path()),
        command(DELETE, "commands.delete-worktree", path()),
        command(
            DELETE_CONFIRMED,
            "commands.delete-worktree-confirmed",
            vec![given(PATH, true), given(BRANCH, false)],
        ),
        command(PRUNE, "commands.prune-worktrees", Vec::new()),
        command(NEW, "commands.new-worktree", vec![given(BRANCH, false)]),
        command(
            NEW_FOR_AN_AGENT,
            "commands.new-worktree-for-an-agent",
            Vec::new(),
        ),
        command(
            NAMED,
            "commands.new-worktree-named",
            vec![given(TEXT, true), given(FROM, false)],
        ),
        command(
            MAKE,
            "commands.make-worktree",
            vec![given(TEXT, true), given(BRANCH, true), given(FROM, false)],
        ),
        command(OPEN_TAKEN, "commands.open-worktree-of-branch", Vec::new()),
        command(CHECKOUT_ANYWAY, "commands.checkout-anyway", Vec::new()),
        command(
            DELETE_BRANCH,
            "commands.delete-branch-of-worktree",
            Vec::new(),
        ),
        list(TREES, "worktrees.title", Some("worktrees.filter")),
        list(TREE_ACTIONS, "worktrees.actions", None),
        field(
            BRANCH_NAME,
            "worktrees.branch",
            "worktrees.branch-placeholder",
            NAMED,
        ),
        field(
            DIRECTORY,
            "worktrees.directory",
            "worktrees.directory-placeholder",
            MAKE,
        ),
        Confirmation {
            id: CONFIRM.into(),
            title_key: "worktrees.delete-title".into(),
            text_key: "worktrees.delete-question".into(),
            confirm_key: "delete.button".into(),
            command: DELETE_CONFIRMED.into(),
        }
        .into(),
        Setting {
            key: SETUP.into(),
            kind: ValueKind::Text,
            default: Value::Text(String::new()),
            description_key: "settings.worktree-setup".into(),
            choices: Vec::new(),
            // It runs: a project that is not trusted does not say what.
            program: true,
        }
        .into(),
        BackgroundTask {
            id: SETUP_TASK.into(),
            at_start: false,
        }
        .into(),
        notification("git.worktree-made", informs, "worktrees.made", Vec::new()),
        notification(
            "git.worktree-deleted",
            informs,
            "worktrees.deleted",
            vec![action("worktrees.delete-branch", DELETE_BRANCH)],
        ),
        notification(
            "git.worktree-deleted-without-branch",
            informs,
            "worktrees.deleted",
            Vec::new(),
        ),
        notification(
            "git.worktree-changed",
            informs,
            "worktrees.changed",
            Vec::new(),
        ),
        notification(
            "git.worktrees-pruned",
            informs,
            "worktrees.pruned",
            Vec::new(),
        ),
        notification("git.worktree-ready", informs, "worktrees.ready", Vec::new()),
        notification(
            "git.worktree-not-set-up",
            Severity::Error,
            "worktrees.not-set-up",
            Vec::new(),
        ),
        notification(
            "git.worktree-not-copied",
            Severity::Warning,
            "worktrees.not-copied",
            Vec::new(),
        ),
        notification(
            "git.no-taken-branch",
            informs,
            "worktrees.nothing-taken",
            Vec::new(),
        ),
    ]
}

fn action(title: &str, command: &str) -> NotificationAction {
    NotificationAction {
        title_key: title.into(),
        command: command.into(),
    }
}

/// The buttons of a branch that another working tree has.
pub(crate) fn of_a_taken_branch() -> Vec<NotificationAction> {
    vec![
        action("worktrees.open", OPEN_TAKEN),
        action("worktrees.checkout-anyway", CHECKOUT_ANYWAY),
    ]
}

fn item(label: Label, command: &str, arguments: Vec<Argument>) -> PickItem {
    PickItem {
        label,
        detail: None,
        icon: None,
        group_key: None,
        pinned: false,
        command: CommandTarget {
            command: command.into(),
            arguments,
        },
    }
}

fn plain(key: &str) -> Label {
    Label::Message(Message::new(key))
}

/// `~/shop` for a directory of the home of the person, and back.
fn shown(path: &str, home: Option<&str>) -> String {
    let rest = home.and_then(|home| path.strip_prefix(home)?.strip_prefix('/'));
    rest.map_or_else(|| path.to_owned(), |rest| format!("~/{rest}"))
}

fn meant(typed: &str, home: Option<&str>) -> String {
    match (typed.strip_prefix("~/"), home) {
        (Some(rest), Some(home)) => format!("{home}/{rest}"),
        _ => typed.to_owned(),
    }
}

fn home() -> Option<String> {
    std::env::var("HOME").ok().filter(|home| !home.is_empty())
}

/// The rows: what is done with the list, this tree, the others, the locked ones, the lost ones.
fn rows(trees: &[Tree], here: &str, home: Option<&str>) -> Vec<PickItem> {
    let pinned = |key: &str, command: &str| PickItem {
        pinned: true,
        ..item(plain(key), command, Vec::new())
    };
    let mut items = vec![pinned("worktrees.new", NEW)];
    if trees.iter().any(|tree| tree.is_lost) {
        items.push(pinned("worktrees.prune", PRUNE));
    }
    let group = |tree: &Tree| match tree {
        _ if tree.path == here => "worktrees.this",
        _ if tree.is_lost => "worktrees.lost",
        _ if tree.is_locked => "worktrees.locked",
        _ => "worktrees.others",
    };
    for wanted in [
        "worktrees.this",
        "worktrees.others",
        "worktrees.locked",
        "worktrees.lost",
    ] {
        let of_the_group = trees
            .iter()
            .filter(|tree| !tree.is_bare && group(tree) == wanted);
        items.extend(of_the_group.map(|tree| {
            // The window of this tree is here already.
            let command = match wanted {
                "worktrees.this" => OPEN,
                _ => ACTIONS,
            };
            let arguments = vec![Argument::new(PATH, tree.path.as_str())];
            PickItem {
                detail: Some(shown(&tree.path, home)),
                group_key: Some(wanted.to_owned()),
                ..item(Label::Data(tree.name()), command, arguments)
            }
        }));
    }
    items
}

/// What is done with a tree. The main one is neither locked nor deleted.
fn actions_of(tree: &Tree, is_main: bool) -> Vec<PickItem> {
    let of = |key: &str, command: &str| {
        let arguments = vec![Argument::new(PATH, tree.path.as_str())];
        item(plain(key), command, arguments)
    };
    let mut items = Vec::new();
    if !tree.is_lost {
        items.push(of("worktrees.open", OPEN));
    }
    if !is_main {
        items.push(match tree.is_locked {
            true => of("worktrees.unlock", UNLOCK),
            false => of("worktrees.lock", LOCK),
        });
        items.push(of("worktrees.delete", DELETE));
    }
    items
}

impl Git {
    fn worktrees(&self) -> MutexGuard<'_, Known> {
        self.trees.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn tree_step(&self, step: Step) -> Result<(), ApiError> {
        self.enqueue(Operation::Worktree(Box::new(step)))
    }

    async fn read_trees(&self) -> Vec<Tree> {
        let Some(target) = self.target() else {
            return Vec::new();
        };
        let run = GitRun::new(Access::Read, ["worktree", "list", "--porcelain", "-z"]);
        let output = self.queue.run(&target, run.silently()).await;
        output.map_or_else(|_| Vec::new(), |output| parse(&output.stdout))
    }

    fn open_directory(&self, path: &str) -> Result<(), ApiError> {
        let arguments = vec![Argument::new(PATH, path)];
        self.host.commands.execute(OPEN_DIRECTORY.into(), arguments)
    }

    /// Another working tree has the branch: what the buttons of the notification will need.
    pub(crate) fn remember_the_tree(&self, failure: &Failure, operation: &Operation) {
        if let Reason::BranchInWorktree { branch, worktree } = &failure.reason {
            let is_checkout = matches!(operation, Operation::Checkout { .. });
            self.worktrees().taken = Some((branch.clone(), worktree.clone(), is_checkout));
        }
    }

    /// Runs a command of the module; `None` for another one.
    pub(crate) async fn worktrees_command(
        &self,
        command: &str,
        arguments: &[Argument],
    ) -> Option<Result<(), ApiError>> {
        if ![
            SHOW,
            ACTIONS,
            OPEN,
            LOCK,
            UNLOCK,
            DELETE,
            DELETE_CONFIRMED,
            PRUNE,
            NEW,
            NEW_FOR_AN_AGENT,
            NAMED,
            MAKE,
            OPEN_TAKEN,
            CHECKOUT_ANYWAY,
            DELETE_BRANCH,
        ]
        .contains(&command)
        {
            return None;
        }
        if !self.repository_now().await {
            return Some(self.say("git.no-repository-branches"));
        }
        let given = |name: &str| text(arguments, name).filter(|text| !text.trim().is_empty());
        let path = given(PATH).unwrap_or_default();
        let lists = &self.host.pick_lists;
        Some(match command {
            SHOW => lists.show(TREES.into(), None, PickAnchor::Center),
            ACTIONS => lists.show(TREE_ACTIONS.into(), Some(path), PickAnchor::Center),
            OPEN => self.open_directory(&path),
            LOCK | UNLOCK => {
                let locks = command == LOCK;
                self.tree_step(Step::Lock { path, locks })
            }
            DELETE => self.ask_to_delete_a_tree(&path).await,
            DELETE_CONFIRMED => {
                let branch = given(BRANCH);
                self.tree_step(Step::Delete { path, branch })
            }
            PRUNE => self.tree_step(Step::Prune),
            NEW => self.ask_for_a_tree(given(BRANCH)),
            NEW_FOR_AN_AGENT => {
                let asked = self.ask_for_a_tree(None);
                self.worktrees().for_an_agent = true;
                asked
            }
            NAMED => {
                let typed = given(TEXT).unwrap_or_default();
                self.tree_is_named(typed.trim(), given(FROM)).await
            }
            MAKE => {
                let typed = given(TEXT).unwrap_or_default();
                let directory = meant(typed.trim(), home().as_deref());
                let (branch, from) = (given(BRANCH).unwrap_or_default(), given(FROM));
                match Path::new(&directory).is_absolute() {
                    true => self.tree_step(Step::Make {
                        branch,
                        from,
                        directory,
                    }),
                    false => {
                        let error = Message::new("worktrees.not-absolute");
                        self.ask_for_the_directory(typed, Some(error), &branch, from)
                    }
                }
            }
            DELETE_BRANCH => {
                let left = self.worktrees().left.take();
                match left {
                    Some(branch) => self.enqueue(Operation::Delete { branch }),
                    None => self.say("git.nothing-deleted"),
                }
            }
            _ => {
                let taken = self.worktrees().taken.clone();
                match (command, taken) {
                    (OPEN_TAKEN, Some((_, worktree, _))) => self.open_directory(&worktree),
                    (CHECKOUT_ANYWAY, Some((branch, _, true))) => {
                        let branch = format!("{LOCAL}{}", short(&branch));
                        self.tree_step(Step::CheckoutAnyway { branch })
                    }
                    _ => self.say("git.no-taken-branch"),
                }
            }
        })
    }

    /// The items of the lists of the module; `None`: another list.
    pub(crate) async fn worktree_items(
        &self,
        list: &str,
        context: Option<&str>,
    ) -> Option<Vec<PickItem>> {
        if ![TREES, TREE_ACTIONS].contains(&list) {
            return None;
        }
        let trees = self.read_trees().await;
        if list == TREES {
            let here = self.location().map(|location| location.workdir);
            let here = here.unwrap_or_default();
            return Some(rows(&trees, &here.to_string_lossy(), home().as_deref()));
        }
        let at = trees
            .iter()
            .position(|tree| Some(tree.path.as_str()) == context);
        Some(at.map_or_else(Vec::new, |at| actions_of(&trees[at], at == 0)))
    }

    /// The field of the branch: of a branch of a server its name here.
    pub(crate) fn ask_for_a_tree(&self, branch: Option<String>) -> Result<(), ApiError> {
        // One that was asked about before and never made was.
        self.worktrees().for_an_agent = false;
        let initial = match branch.as_deref() {
            None => String::new(),
            Some(branch) => match branch.strip_prefix(REMOTE) {
                Some(there) => there
                    .split_once('/')
                    .map_or(there, |(_, name)| name)
                    .to_owned(),
                None => short(branch).to_owned(),
            },
        };
        self.ask_for_the_branch(initial, None, branch)
    }

    pub(crate) fn ask_for_the_branch(
        &self,
        typed: String,
        error: Option<Message>,
        from: Option<String>,
    ) -> Result<(), ApiError> {
        let from = from.map(|from| Argument::new(FROM, from));
        let dialogs = &self.host.dialogs;
        dialogs.ask_text(BRANCH_NAME.into(), typed, error, from.into_iter().collect())
    }

    fn ask_for_the_directory(
        &self,
        typed: String,
        error: Option<Message>,
        branch: &str,
        from: Option<String>,
    ) -> Result<(), ApiError> {
        let branch = [Argument::new(BRANCH, branch)].into_iter();
        let given = branch.chain(from.map(|from| Argument::new(FROM, from)));
        let dialogs = &self.host.dialogs;
        dialogs.ask_text(DIRECTORY.into(), typed, error, given.collect())
    }

    /// The branch was typed: one that is there is checked out in the new tree, another one is made.
    async fn tree_is_named(&self, name: &str, from: Option<String>) -> Result<(), ApiError> {
        if check_name(name, &Branches::default()).is_err() {
            let better = cleaned(name);
            let error = match better.is_empty() {
                true => Message::new("branches.errors.empty"),
                false => Message::new("branches.errors.cleaned").with("name", name),
            };
            return self.ask_for_the_branch(better, Some(error), from);
        }
        let trees = self.read_trees().await;
        let full = format!("{LOCAL}{name}");
        let has_it = |tree: &&Tree| tree.branch.as_ref() == Some(&full);
        if let Some(tree) = trees.iter().find(has_it) {
            let error = Message::new("worktrees.is-taken").with("branch", name);
            let error = error.with("path", shown(&tree.path, home().as_deref()));
            return self.ask_for_the_branch(name.to_owned(), Some(error), from);
        }
        let branches = self.read_branches().await.unwrap_or_default();
        let is_there = branches.local.iter().any(|branch| branch.name == name);
        // A branch of a server that has the name is what a person means by it.
        let of_a_server = || {
            let mut remotes = branches.remotes.iter();
            let there = remotes.find_map(|remote| {
                let there = format!("{remote}/{name}");
                branches.remote(&there).map(|_| format!("{REMOTE}{there}"))
            });
            there.unwrap_or_else(|| "HEAD".to_owned())
        };
        let from = match is_there {
            true => None,
            false => Some(from.unwrap_or_else(of_a_server)),
        };
        let place = trees
            .first()
            .and_then(|main| place_for(Path::new(&main.path), name));
        let place = place.map(|place| place.to_string_lossy().into_owned());
        let place = shown(&place.unwrap_or_default(), home().as_deref());
        self.ask_for_the_directory(place, None, name, from)
    }

    /// Asks before the deletion, with the files that have changes there.
    async fn ask_to_delete_a_tree(&self, path: &str) -> Result<(), ApiError> {
        let trees = self.read_trees().await;
        let Some(tree) = trees.iter().find(|tree| tree.path == path) else {
            return self.say("git.nothing-deleted");
        };
        let mut changed: Vec<String> = Vec::new();
        if let Some(target) = self.target_at(path) {
            let run = GitRun::new(Access::Read, ["status", "--porcelain"]);
            if let Ok(output) = self.queue.run(&target, run.silently()).await {
                let lines = String::from_utf8_lossy(&output.stdout).into_owned();
                let files = lines.lines().filter_map(|line| line.get(3..));
                changed.extend(files.map(str::to_owned));
            }
        }
        let count = changed.len();
        changed.truncate(NAMED_FILES);
        let texts = [
            ("path", shown(path, home().as_deref())),
            ("count", count.to_string()),
            ("files", changed.join("\n")),
        ];
        let texts = texts.map(|(name, value)| MessageArgument {
            name: name.into(),
            value,
        });
        let branch = tree.branch.as_deref();
        let arguments = [Argument::new(PATH, path)].into_iter();
        let arguments = arguments.chain(branch.map(|branch| Argument::new(BRANCH, branch)));
        let dialogs = &self.host.dialogs;
        dialogs.confirm(CONFIRM.into(), texts.into(), arguments.collect())
    }

    /// Runs of git in another working tree of the repository.
    pub(crate) fn target_at(&self, path: impl Into<PathBuf>) -> Option<Target> {
        let here = self.target()?;
        Some(Target {
            directory: path.into(),
            ..here
        })
    }

    /// Runs a step of the queue.
    pub(crate) async fn worktree_step(&self, operation: &Operation, step: &Step) -> Option<Told> {
        let words = |words: &[&str]| -> Vec<String> {
            words.iter().map(|word| (*word).to_owned()).collect()
        };
        let run = |arguments: Vec<String>| self.run_git(operation, Access::Write, arguments);
        let done = match step {
            Step::Make {
                branch,
                from,
                directory,
            } => {
                let made = match from {
                    Some(from) => words(&["worktree", "add", "-b", branch, directory, from]),
                    None => words(&["worktree", "add", directory, branch]),
                };
                run(made).await.map(|_| ())
            }
            Step::Delete { path, .. } => run(words(&["worktree", "remove", "--force", path]))
                .await
                .map(|_| ()),
            Step::Lock { path, locks } => {
                let how = if *locks { "lock" } else { "unlock" };
                run(words(&["worktree", how, path])).await.map(|_| ())
            }
            Step::Prune => run(words(&["worktree", "prune"])).await.map(|_| ()),
            Step::CheckoutAnyway { branch } => {
                let there = ["switch", "--ignore-other-worktrees", short(branch)];
                return match run(words(&there)).await {
                    Ok(_) => None,
                    Err(failure) => Some(self.failed(&failure, operation)),
                };
            }
        };
        if let Err(failure) = done {
            if let Step::Make {
                branch,
                from,
                directory,
            } = step
                && failure.reason == Reason::AlreadyExists
            {
                let typed = shown(directory, home().as_deref());
                let error = Message::new("worktrees.is-there");
                let _ = self.ask_for_the_directory(typed, Some(error), branch, from.clone());
                return None;
            }
            return Some(self.failed(&failure, operation));
        }
        Some(match step {
            Step::Make {
                branch, directory, ..
            } => self.tree_is_made(branch, directory).await,
            Step::Delete { path, branch } => {
                self.worktrees().left.clone_from(branch);
                let id = match branch {
                    Some(_) => "git.worktree-deleted",
                    None => "git.worktree-deleted-without-branch",
                };
                Told::new(id).with("path", shown(path, home().as_deref()))
            }
            Step::Lock { path, .. } => {
                Told::new("git.worktree-changed").with("path", shown(path, home().as_deref()))
            }
            Step::Prune | Step::CheckoutAnyway { .. } => Told::new("git.worktrees-pruned"),
        })
    }

    /// The tree is there: the files that git does not have are copied, it opens, and its script starts.
    async fn tree_is_made(&self, branch: &str, directory: &str) -> Told {
        let copied = self.copy_into(directory).await;
        let for_an_agent = std::mem::take(&mut self.worktrees().for_an_agent);
        if for_an_agent {
            self.a_session_begins_in(branch, directory).await;
        }
        let _ = self.open_directory(directory);
        if !self.setup_script().is_empty() {
            self.worktrees().to_set_up.push(directory.into());
            let _ = self.host.background.start(SETUP_TASK.into());
        }
        let place = shown(directory, home().as_deref());
        let made = match copied {
            Ok(count) => Told::new("git.worktree-made").with("count", count.to_string()),
            Err(why) => Told::new("git.worktree-not-copied").with("why", why),
        };
        made.with("branch", branch).with("path", place)
    }

    /// The project of the new tree begins with a session: its plugin of the agents waits for the directory as git names it,
    /// without symbolic links.
    async fn a_session_begins_in(&self, branch: &str, directory: &str) {
        let trees = self.read_trees().await;
        let full = format!("{LOCAL}{branch}");
        let tree = trees
            .iter()
            .find(|tree| tree.branch.as_ref() == Some(&full));
        let place = tree.map_or(directory, |tree| tree.path.as_str());
        let arguments = vec![Argument::new(DIRECTORY_OF_THE_SESSION, place)];
        // Without that plugin the tree is there all the same.
        let _ = self.host.commands.execute(BEGIN_IN.into(), arguments);
    }

    /// Copies the files that git does not track and the new tree needs; how many.
    async fn copy_into(&self, directory: &str) -> Result<usize, String> {
        let Some(target) = self.target() else {
            return Ok(0);
        };
        let list = |patterns: &[&str]| {
            let list = ["ls-files", "-z", "--others", "--ignored"].iter();
            let run = GitRun::new(Access::Read, list.chain(patterns).copied());
            self.queue.run(&target, run.silently())
        };
        // Without the file git refuses.
        let names = match list(&["--exclude-from=.worktreeinclude"]).await {
            Ok(output) => output.stdout,
            Err(_) => {
                let output = list(&["--exclude=.env", "--exclude=.env.*"]).await;
                let output = output.map_err(|failure| failure.text)?.stdout;
                let of_a_package = |name: &[u8]| {
                    let mut parts = name.split(|byte| *byte == b'/');
                    parts.any(|part| part == b"node_modules")
                };
                let names = output.split(|byte| *byte == 0);
                let names = names.filter(|name| !name.is_empty() && !of_a_package(name));
                names
                    .flat_map(|name| [name, b"\0".as_slice()].concat())
                    .collect()
            }
        };
        let count = names.iter().filter(|byte| **byte == 0).count();
        if count == 0 {
            return Ok(0);
        }
        let copy = ProcessCommand {
            directory: Some(target.directory.to_string_lossy().into_owned()),
            ..ProcessCommand::new(
                "/usr/bin/cpio".to_owned(),
                ["-0pdm", directory].map(str::to_owned).to_vec(),
            )
        };
        let ran = run_program(&self.host.processes, copy, names).await;
        ran.map(|()| count)
    }

    fn setup_script(&self) -> String {
        match self.host.settings.get(SETUP.into()) {
            Ok(Value::Text(script)) => script.trim().to_owned(),
            _ => String::new(),
        }
    }

    /// The task: runs the script in the trees that were made, one after another.
    pub(crate) async fn set_up_the_trees(&self) {
        loop {
            let next = {
                let mut known = self.worktrees();
                (!known.to_set_up.is_empty()).then(|| known.to_set_up.remove(0))
            };
            let Some(directory) = next else {
                return;
            };
            let script = self.setup_script();
            if script.is_empty() || !self.host.project.is_trusted() {
                continue;
            }
            let place = shown(&directory.to_string_lossy(), home().as_deref());
            let title = Message::new("worktrees.progress.set-up").with("path", place.as_str());
            let _ = self.host.status_bar.progress(Some(ProgressReport {
                title: Some(Label::Message(title)),
                detail: Some(Label::Data(script.clone())),
                fraction: None,
                stoppable: true,
            }));
            let command = ProcessCommand {
                directory: Some(directory.to_string_lossy().into_owned()),
                ..ProcessCommand::new(
                    "/bin/sh".to_owned(),
                    ["-c", script.as_str()].map(str::to_owned).to_vec(),
                )
            };
            let ran = run_program(&self.host.processes, command, Vec::new()).await;
            let _ = self.host.status_bar.progress(None);
            let outcome = match ran {
                Ok(()) => Told::new("git.worktree-ready"),
                Err(why) => Told::new("git.worktree-not-set-up").with("why", why),
            };
            self.tell(outcome.with("path", place).with("script", script));
        }
    }
}

/// Runs a program to its end; else the last of what it said. Nobody waits any more: it is ended.
async fn run_program(
    processes: &Arc<dyn Processes>,
    command: ProcessCommand,
    input: Vec<u8>,
) -> Result<(), String> {
    let number = processes.start(PROCESS.into(), command).await;
    let number = number.map_err(|error| error.message)?;
    let mut running = Running {
        processes,
        number,
        has_ended: false,
    };
    if !input.is_empty() {
        let written = processes.write(number, input);
        written.map_err(|error| error.message)?;
    }
    let _ = processes.close_input(number);
    let mut said: Vec<u8> = Vec::new();
    let code = loop {
        let output = processes.read(number).await;
        match output.map_err(|error| error.message)? {
            ProcessOutput::Standard(bytes) | ProcessOutput::Error(bytes) => said.extend(bytes),
            ProcessOutput::Exited(code) => break code,
        }
        said.drain(..said.len().saturating_sub(LAST_WORDS));
    };
    running.has_ended = true;
    match code {
        Some(0) => Ok(()),
        _ => Err(String::from_utf8_lossy(&said).trim().to_owned()),
    }
}

struct Running<'a> {
    processes: &'a Arc<dyn Processes>,
    number: u32,
    has_ended: bool,
}

impl Drop for Running<'_> {
    fn drop(&mut self) {
        if !self.has_ended {
            let _ = self.processes.kill(self.number);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LISTED: &str = "worktree /w/shop\0HEAD 1111111111111111111111111111111111111111\0\
                          branch refs/heads/main\0\0\
                          worktree /w/shop.worktrees/a b\0HEAD 2222222222222222222222222222222222222222\0\
                          branch refs/heads/feature/x\0locked on a disk\0\0\
                          worktree /w/gone\0HEAD 3333333333333333333333333333333333333333\0detached\0\
                          prunable gitdir file points to non-existent location\0\0";

    fn row(item: &PickItem) -> String {
        let label = match &item.label {
            Label::Message(message) => format!("!{}", message.key),
            Label::Data(data) => data.clone(),
        };
        let group = item.group_key.clone().unwrap_or_default();
        let detail = item.detail.clone().unwrap_or_default();
        format!("{group} {label} {detail} -> {}", item.command.command)
    }

    /// G26, GT-175: the trees of git, in groups: this one, the locked and the lost ones; the main one is not deleted.
    #[test]
    fn g26_gt175_the_list_of_the_trees() {
        let trees = parse(LISTED.as_bytes());
        assert_eq!(trees.len(), 3);
        assert_eq!(trees[1].path, "/w/shop.worktrees/a b");
        assert!(trees[1].is_locked && !trees[1].is_lost && trees[2].is_lost);
        let shown: Vec<String> = rows(&trees, "/w/shop", Some("/w"))
            .iter()
            .map(row)
            .collect();
        assert_eq!(
            shown,
            [
                " !worktrees.new  -> git.new-worktree",
                " !worktrees.prune  -> git.prune-worktrees",
                "worktrees.this main ~/shop -> git.open-worktree",
                "worktrees.locked feature/x ~/shop.worktrees/a b -> git.worktree-actions",
                "worktrees.lost 33333333 ~/gone -> git.worktree-actions",
            ]
        );
        let actions = |at: usize| {
            let items = actions_of(&trees[at], at == 0);
            items.iter().map(row).collect::<Vec<_>>()
        };
        assert_eq!(actions(0), [" !worktrees.open  -> git.open-worktree"]);
        assert_eq!(
            actions(1),
            [
                " !worktrees.open  -> git.open-worktree",
                " !worktrees.unlock  -> git.unlock-worktree",
                " !worktrees.delete  -> git.delete-worktree",
            ]
        );
        assert_eq!(actions(2).len(), 2, "a lost one is not opened");
    }

    /// G26, GT-176: the directory of a new tree is beside the main one, a word for a branch with `/`.
    #[test]
    fn g26_gt176_the_place_of_a_new_tree() {
        let place = place_for(Path::new("/w/shop"), "feature/x");
        assert_eq!(place, Some("/w/shop.worktrees/feature-x".into()));
        assert_eq!(place_for(Path::new("/"), "main"), None);
        assert_eq!(meant("~/a", Some("/home/me")), "/home/me/a");
        assert_eq!(meant("/b", Some("/home/me")), "/b");
        assert_eq!(shown("/home/me2/a", Some("/home/me")), "/home/me2/a");
    }

    /// G26, GT-178: where the branch is, from the refusal of a fetch.
    #[test]
    fn g26_gt178_the_tree_that_has_the_branch() {
        let said = "fatal: refusing to fetch into branch 'refs/heads/x' checked out at '/w/x y'";
        assert_eq!(that_has_the_branch(said), Some("/w/x y".into()));
        assert_eq!(that_has_the_branch("fatal: no"), None);
    }
}

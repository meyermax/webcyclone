//! The list Branches (G1, docs/decisions/0195): what is above the branches, the recent ones, the ones here and on the
//! remotes, the tags; and Checkout Tag or Revision…, which goes to whatever git calls a commit.
//!
//! - Above, whatever is typed: Update Project, Commit…, Push, New Branch…, Checkout Tag or Revision…, Fetch.
//! - Recent: the branches the person was on, the last one first, as the log of HEAD has them; not the current one and not
//!   the ones that are gone.
//! - In every group the branches of a folder (`feature/a`, `feature/b`) stand together, the folders before the branches
//!   without one, as in the tree of the window Git ([`crate::branch_tree`]). The tags are the newest version first. The
//!   favorite ones of a group come before the others and have a star (G32).
//! - A tag and a commit are checked out without a branch; a name of a branch is checked out as the branch.

use std::cmp::{Ordering, Reverse};

use gix::bstr::ByteSlice as _;
use webcyclone_plugin_api::{
    commands::{Argument, Command, Parameter},
    dialogs::TextPrompt,
    errors::ApiError,
    icons::{ActionIcon, Icon},
    manifest::Contribution,
    pick_lists::PickItem,
    search::CommandTarget,
    texts::{Label, Message},
    values::ValueKind,
};

use crate::{
    Git,
    actions::{BRANCH_ACTIONS, FETCH, NEW_BRANCH, PULL, PUSH, upstream_detail},
    branch_tree::{Listing, TAG},
    branches::{LOCAL, Local, REMOTE},
    commit::commands::WINDOW as COMMIT_WINDOW,
    operations::Operation,
    repository::{Read, ReadError},
};

/// Shows the window Commit and commits nothing.
pub const SHOW_COMMIT: &str = "git.show-commit-window";
/// Asks for a tag, a branch or a hash, and goes there.
pub const CHECKOUT_REVISION: &str = "git.checkout-revision";
/// The command of the field, with what was typed.
pub const CHECKOUT_REVISION_NAMED: &str = "git.checkout-revision-named";
/// The field.
pub const REVISION_PROMPT: &str = "git.checkout-revision-name";

/// The mark of a favorite branch.
pub(crate) const STAR: &str = "★";
/// How many branches Recent has.
const RECENT: usize = 5;
/// How far back the log of HEAD is read for them.
const RECENT_LINES: usize = 1_000;

/// What the list shows.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Shown {
    pub(crate) refs: Listing,
    /// Short names, the last one first.
    pub(crate) recent: Vec<String>,
}

pub(crate) fn read(repository: &gix::Repository) -> Read<Shown> {
    let refs = crate::branch_tree::read(repository)?;
    let recent = left_branches(repository)?;
    let current = refs.current.branch();
    let is_there = |name: &String| refs.local.iter().any(|branch| branch.name == *name);
    let mut kept: Vec<String> = Vec::new();
    for name in recent {
        if Some(name.as_str()) != current && is_there(&name) && !kept.contains(&name) {
            kept.push(name);
        }
        if kept.len() == RECENT {
            break;
        }
    }
    Ok(Shown { refs, recent: kept })
}

/// The names the log of HEAD says a checkout left or came to, the newest first, with repeats.
fn left_branches(repository: &gix::Repository) -> Read<Vec<String>> {
    let head = repository.head().map_err(ReadError::of)?;
    let mut platform = head.log_iter();
    let Some(lines) = platform.rev().map_err(ReadError::of)? else {
        return Ok(Vec::new());
    };
    let mut names = Vec::new();
    for line in lines.take(RECENT_LINES) {
        // A line that is cut or damaged says nothing; the others do.
        let Ok(line) = line else { continue };
        let Ok(message) = line.message.to_str() else {
            continue;
        };
        if let Some((from, to)) = moved(message) {
            names.extend([to.to_owned(), from.to_owned()]);
        }
    }
    Ok(names)
}

/// `a` and `b` of `checkout: moving from a to b`, which git writes for a checkout and a switch.
fn moved(message: &str) -> Option<(&str, &str)> {
    // No name of a branch has a space.
    let (from, to) = message
        .strip_prefix("checkout: moving from ")?
        .split_once(" to ")?;
    Some((from, to.trim_end()))
}

/// The order of names in a group: a folder before what is beside it, each by its name.
fn by_folders(a: &str, b: &str) -> Ordering {
    let (mut a, mut b) = (a.split('/').peekable(), b.split('/').peekable());
    loop {
        let (Some(one), Some(other)) = (a.next(), b.next()) else {
            return Ordering::Equal;
        };
        let are_folders = (a.peek().is_some(), b.peek().is_some());
        let order = Reverse(are_folders.0).cmp(&Reverse(are_folders.1));
        let order = order.then_with(|| one.cmp(other));
        if order != Ordering::Equal || are_folders == (false, false) {
            return order;
        }
    }
}

/// The parts of a name that compare as a person reads versions: `v1.10` is after `v1.9`.
fn version(name: &str) -> Vec<(bool, u64, &str)> {
    let mut parts = Vec::new();
    let mut rest = name;
    while let Some(first) = rest.chars().next() {
        let is_number = first.is_ascii_digit();
        let end = rest.find(|sign: char| sign.is_ascii_digit() != is_number);
        let (part, after) = rest.split_at(end.unwrap_or(rest.len()));
        // A number too long for the count compares as a text.
        let number = part.parse().unwrap_or(0);
        parts.push((is_number, number, part));
        rest = after;
    }
    parts
}

/// The items of the list; `actions` are of an operation that waits after a conflict, above everything.
pub(crate) fn items(shown: &Shown, actions: Vec<PickItem>) -> Vec<PickItem> {
    let action = |key: &str, command: &str| PickItem {
        label: Label::Message(Message::new(key)),
        detail: None,
        icon: None,
        group_key: None,
        pinned: true,
        command: target(command, Vec::new()),
    };
    let mut items = actions;
    items.extend([
        action("branches.pull", PULL),
        action("branches.commit", SHOW_COMMIT),
        action("branches.push", PUSH),
        action("branches.new", NEW_BRANCH),
        action("branches.checkout-revision", CHECKOUT_REVISION),
        action("branches.fetch", FETCH),
    ]);
    let refs = &shown.refs;
    let current = refs.current.branch();
    let item = |full: String, label: Label, detail: Option<String>, group: &str| PickItem {
        label,
        detail,
        icon: Some(Icon::Action(ActionIcon::Branch)),
        group_key: Some(group.into()),
        pinned: false,
        command: target(BRANCH_ACTIONS, vec![Argument::new("branch", full)]),
    };
    let is_favorite = |full: &str| refs.favorites.contains(full);
    // The contract has no picture of a star.
    let starred = |full: &str, detail: Option<String>| match (is_favorite(full), detail) {
        (true, Some(detail)) => Some(format!("{STAR} {detail}")),
        (true, None) => Some(STAR.to_owned()),
        (false, detail) => detail,
    };
    let detail_of = |branch: &Local| {
        let detail = upstream_detail(branch.upstream.as_deref(), branch.ahead_behind);
        starred(&format!("{LOCAL}{}", branch.name), detail)
    };
    for name in &shown.recent {
        let branch = refs.local.iter().find(|branch| branch.name == *name);
        let label = Label::Data(name.clone());
        items.push(item(
            format!("{LOCAL}{name}"),
            label,
            branch.and_then(detail_of),
            "branches.recent",
        ));
    }
    let mut local: Vec<&Local> = refs.local.iter().collect();
    // The current one first.
    local.sort_by(|a, b| {
        let place = |branch: &Local| {
            let is_current = Some(branch.name.as_str()) == current;
            (
                !is_current,
                !is_favorite(&format!("{LOCAL}{}", branch.name)),
            )
        };
        let order = place(a).cmp(&place(b));
        order.then_with(|| by_folders(&a.name, &b.name))
    });
    for branch in local {
        let name = &branch.name;
        let label = match Some(name.as_str()) == current {
            true => Label::Message(Message::new("branches.current").with("branch", name.as_str())),
            false => Label::Data(name.clone()),
        };
        let full = format!("{LOCAL}{name}");
        items.push(item(full, label, detail_of(branch), "branches.local"));
    }
    let mut remote: Vec<&str> = refs
        .remote
        .iter()
        .map(|branch| branch.name.as_str())
        .collect();
    remote.sort_by(|a, b| by_folders(a, b));
    // Stable: in each half they stay in that order.
    remote.sort_by_cached_key(|name| !is_favorite(&format!("{REMOTE}{name}")));
    for name in remote {
        let (label, full) = (Label::Data(name.to_owned()), format!("{REMOTE}{name}"));
        let star = starred(&full, None);
        items.push(item(full, label, star, "branches.remote"));
    }
    let mut tags: Vec<&str> = refs.tags.iter().map(String::as_str).collect();
    tags.sort_by_cached_key(|name| Reverse(version(name)));
    tags.sort_by_cached_key(|name| !is_favorite(&format!("{TAG}{name}")));
    for name in tags {
        let (label, full) = (Label::Data(name.to_owned()), format!("{TAG}{name}"));
        let star = starred(&full, None);
        items.push(item(full, label, star, "branches.tags"));
    }
    items
}

fn target(command: &str, arguments: Vec<Argument>) -> CommandTarget {
    CommandTarget {
        command: command.into(),
        arguments,
    }
}

/// The commands and the field, a block of their own in the manifest.
pub(crate) fn contributions() -> Vec<Contribution> {
    let command = |id: &str, title: &str, parameters: Vec<Parameter>| -> Contribution {
        Command {
            id: id.into(),
            title_key: title.into(),
            condition: None,
            parameters,
        }
        .into()
    };
    let typed = Parameter {
        name: "text".into(),
        kind: ValueKind::Text,
        required: true,
    };
    vec![
        command(SHOW_COMMIT, "commands.show-commit-window", Vec::new()),
        command(CHECKOUT_REVISION, "commands.checkout-revision", Vec::new()),
        command(
            CHECKOUT_REVISION_NAMED,
            "commands.checkout-revision-named",
            vec![typed],
        ),
        TextPrompt {
            id: REVISION_PROMPT.into(),
            title_key: "branches.revision-title".into(),
            placeholder_key: Some("branches.revision-placeholder".into()),
            command: CHECKOUT_REVISION_NAMED.into(),
        }
        .into(),
    ]
}

/// What a name that a person typed is in the repository: the one of a branch before a tag, as the reference has it.
fn named(refs: &Listing, typed: &str) -> Option<String> {
    let has = |full: &str| match full {
        full if full.starts_with(LOCAL) => {
            let name = &full[LOCAL.len()..];
            refs.local.iter().any(|branch| branch.name == name)
        }
        full if full.starts_with(REMOTE) => {
            let name = &full[REMOTE.len()..];
            refs.remote.iter().any(|branch| branch.name == name)
        }
        full => {
            let name = full.strip_prefix(TAG);
            name.is_some_and(|name| refs.tags.iter().any(|tag| tag == name))
        }
    };
    let short = [LOCAL, REMOTE, TAG].map(|prefix| format!("{prefix}{typed}"));
    let mut names = std::iter::once(typed.to_owned()).chain(short);
    names.find(|full| has(full))
}

/// The full id of the commit that `typed` names, as git understands it: a hash or a part of one, `HEAD~2`, `v1^`.
fn commit_of(repository: &gix::Repository, typed: &str) -> Option<String> {
    let commit = format!("{typed}^{{commit}}");
    let id = repository.rev_parse_single(commit.as_str()).ok()?;
    Some(id.to_string())
}

impl Git {
    /// What the list shows now, read on the thread of the plugin; the error says why it cannot be read.
    pub(crate) async fn read_branch_list(&self) -> Result<Shown, String> {
        let Some(opened) = self.state().repository.clone() else {
            return Err("the project is not in a repository".into());
        };
        let read = self
            .read
            .run(move |_| read(&opened.repository.to_thread_local()));
        match read.await {
            Ok(Ok(Shown { refs, recent })) => Ok(Shown {
                refs: self.with_favorites(refs),
                recent,
            }),
            Ok(Err(error)) => Err(error.0),
            Err(crate::worker::Gone) => Err("reading the branches panicked".into()),
        }
    }

    /// The commands of this list; `None`: the command is another one's.
    pub(crate) async fn branch_list_command(
        &self,
        command: &str,
        arguments: &[Argument],
    ) -> Option<Result<(), ApiError>> {
        match command {
            SHOW_COMMIT => Some(self.host.tool_windows.show(COMMIT_WINDOW.into(), true)),
            CHECKOUT_REVISION | CHECKOUT_REVISION_NAMED if !self.repository_now().await => {
                Some(self.say("git.no-repository-branches"))
            }
            CHECKOUT_REVISION => Some(self.ask_revision(String::new(), None)),
            CHECKOUT_REVISION_NAMED => {
                let typed = crate::actions::text(arguments, "text").unwrap_or_default();
                Some(self.checkout_revision(typed).await)
            }
            _ => None,
        }
    }

    fn ask_revision(&self, initial: String, error: Option<Message>) -> Result<(), ApiError> {
        let dialogs = &self.host.dialogs;
        dialogs.ask_text(REVISION_PROMPT.into(), initial, error, Vec::new())
    }

    /// Goes to a branch, a tag or a commit; what is none of them is asked for again with the reason.
    async fn checkout_revision(&self, typed: String) -> Result<(), ApiError> {
        let name = typed.trim().to_owned();
        if name.is_empty() {
            let error = Message::new("branches.errors.no-revision-typed");
            return self.ask_revision(typed, Some(error));
        }
        let known = self.read_branch_list().await.ok();
        let known = known.and_then(|shown| named(&shown.refs, &name));
        let found = match known {
            Some(full) => Some(full),
            None => self.read_commit(name.clone()).await,
        };
        match found {
            Some(branch) => self.enqueue(Operation::Checkout { branch }),
            None => {
                let error = Message::new("branches.errors.no-revision").with("name", name);
                self.ask_revision(typed, Some(error))
            }
        }
    }

    async fn read_commit(&self, typed: String) -> Option<String> {
        let opened = self.state().repository.clone()?;
        let read = self
            .read
            .run(move |_| commit_of(&opened.repository.to_thread_local(), &typed));
        read.await.ok()?
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{branch_tree::Current, branches::Remote};

    fn sorted(mut names: Vec<&str>, order: impl Fn(&str, &str) -> Ordering) -> Vec<&str> {
        names.sort_by(|a, b| order(a, b));
        names
    }

    fn shown() -> Shown {
        let local = |name: &str, upstream: Option<&str>| Local {
            name: name.into(),
            upstream: upstream.map(str::to_owned),
            ahead_behind: upstream.map(|_| (2, 1)),
        };
        let remote = |branch: &str| Remote {
            name: format!("origin/{branch}"),
            remote: "origin".into(),
            branch: branch.into(),
        };
        Shown {
            refs: Listing {
                current: Current::Branch("main".into()),
                local: vec![
                    local("alpha", None),
                    local("feature/login", Some("origin/feature/login")),
                    local("main", Some("origin/main")),
                    local("zeta", None),
                ],
                remote: vec![remote("alpha"), remote("feature/login")],
                remotes: vec!["origin".into()],
                tags: vec!["v1.10".into(), "v1.9".into()],
                favorites: [
                    "refs/heads/zeta",
                    "refs/remotes/origin/alpha",
                    "refs/tags/v1.9",
                ]
                .map(str::to_owned)
                .into(),
            },
            recent: vec!["zeta".into(), "feature/login".into()],
        }
    }

    /// G1, G32: the actions first; then the groups, each branch with its upstream; the tags at the end. The favorite ones
    /// are the first of their groups, after the current branch.
    #[test]
    fn g1_the_list_has_the_actions_the_recent_branches_all_of_them_and_the_tags() {
        let items = items(&shown(), Vec::new());
        let lines = items.iter().map(|item| {
            let label = match &item.label {
                Label::Message(message) => message.key.clone(),
                Label::Data(data) => data.clone(),
            };
            let group = item.group_key.as_deref().unwrap_or("!");
            let to = item.command.arguments.first();
            let to = to.map_or(item.command.command.clone(), |to| match &to.value {
                webcyclone_plugin_api::values::Value::Text(full) => full.clone(),
                other => format!("{other:?}"),
            });
            let detail = item.detail.clone().unwrap_or_default();
            format!("{group} {label} {detail} -> {to}")
        });
        assert_eq!(
            lines.collect::<Vec<_>>(),
            [
                "! branches.pull  -> git.pull",
                "! branches.commit  -> git.show-commit-window",
                "! branches.push  -> git.push",
                "! branches.new  -> git.new-branch",
                "! branches.checkout-revision  -> git.checkout-revision",
                "! branches.fetch  -> git.fetch",
                "branches.recent zeta ★ -> refs/heads/zeta",
                "branches.recent feature/login origin/feature/login ↑2 ↓1 -> refs/heads/feature/login",
                "branches.local branches.current origin/main ↑2 ↓1 -> refs/heads/main",
                "branches.local zeta ★ -> refs/heads/zeta",
                "branches.local feature/login origin/feature/login ↑2 ↓1 -> refs/heads/feature/login",
                "branches.local alpha  -> refs/heads/alpha",
                "branches.remote origin/alpha ★ -> refs/remotes/origin/alpha",
                "branches.remote origin/feature/login  -> refs/remotes/origin/feature/login",
                "branches.tags v1.9 ★ -> refs/tags/v1.9",
                "branches.tags v1.10  -> refs/tags/v1.10",
            ]
        );
    }

    /// G1: the branches of a folder stand together, and the folders before what is beside them, at every depth.
    #[test]
    fn g1_the_branches_of_a_folder_stand_together() {
        let names = vec![
            "b",
            "fix/z",
            "a",
            "fix/deep/one",
            "feature/x",
            "fix/a",
            "fix",
        ];
        assert_eq!(
            sorted(names, by_folders),
            [
                "feature/x",
                "fix/deep/one",
                "fix/a",
                "fix/z",
                "a",
                "b",
                "fix"
            ]
        );
    }

    /// G1: the numbers of a version compare as numbers.
    #[test]
    fn g1_versions_are_compared_by_their_numbers() {
        let names = vec!["v1.10.0", "v1.9.3", "release", "v1.9", "v2", "v10"];
        assert_eq!(
            sorted(names, |a, b| version(a).cmp(&version(b))),
            ["release", "v1.9", "v1.9.3", "v1.10.0", "v2", "v10"]
        );
    }

    /// G1: what the log of HEAD says of a checkout; the other lines say nothing of a branch.
    #[test]
    fn g1_the_log_of_head_tells_the_checkouts() {
        let line = "checkout: moving from main to feature/a";
        assert_eq!(moved(line), Some(("main", "feature/a")));
        assert_eq!(moved("commit: moving from main to feature/a"), None);
        assert_eq!(moved("rebase (finish): returning to refs/heads/a"), None);
    }

    /// G1: a name is the one of a branch here, then of one of a remote, then of a tag; a full name is taken as it is.
    #[test]
    fn g1_a_typed_name_is_a_branch_before_a_tag() {
        let mut refs = shown().refs;
        refs.tags.push("alpha".into());
        let named = |typed: &str| named(&refs, typed);
        assert_eq!(named("alpha").as_deref(), Some("refs/heads/alpha"));
        let full = "refs/tags/alpha";
        assert_eq!(named(full).as_deref(), Some(full));
        let remote = "refs/remotes/origin/alpha";
        assert_eq!(named("origin/alpha").as_deref(), Some(remote));
        assert_eq!(named("v1.9").as_deref(), Some("refs/tags/v1.9"));
        assert_eq!(named("v3"), None);
    }
}

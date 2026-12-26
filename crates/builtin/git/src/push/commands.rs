//! The commands of the window Push Commits (G24, docs/decisions/0199).
//!
//! - `git.push` (Push…, ⇧⌘K) shows the window for the current branch, `git.branch-push` of the tree of the branches for
//!   the selected one; `git.push-now` sends the current branch without the window, as Push did before it.
//! - In the window: `git.push-commits` sends, `git.push-edit-target` changes the name of the branch of the remote in
//!   place, `git.push-choose-target` shows the branches of the remotes, `git.push-show-diff` the difference of the
//!   selected file, `git.push-cancel` closes it.
//! - `git.push-force` of the window is Force Push ([`super::force`]).
//! - Commit and Push shows the window too, as two settings say (GT-168): always, or only when the push goes to a
//!   protected branch.

use std::sync::Arc;

use webcyclone_plugin_api::{
    commands::{Argument, Command, Parameter},
    errors::ApiError,
    icons::{ActionIcon, Icon},
    manifest::Contribution,
    native_views::EditorView,
    pick_lists::{PickAnchor, PickItem, PickList},
    search::CommandTarget,
    settings::Setting,
    texts::Label,
    values::{Value, ValueKind},
};

use super::{About, Order, force::FORCE, source::current};
use crate::{
    Git,
    branches::{self, Branches, LOCAL},
    diff::commands::no_views,
    operations::short,
    repository::{Opened, Read},
};

/// The tab of the window: the `editor-view` and its factory. The key of a tab is what it is about ([`About`]).
pub const WINDOW: &str = "git.push-window";
/// Sends the current branch without the window.
pub const PUSH_NOW: &str = "git.push-now";
pub const PUSH_COMMITS: &str = "git.push-commits";
pub const EDIT_TARGET: &str = "git.push-edit-target";
pub const CHOOSE_TARGET: &str = "git.push-choose-target";
/// What a row of [`TARGETS`] runs: the push of the window in front goes to the branch of the remote.
pub const PUSH_TO: &str = "git.push-to";
pub const SHOW_DIFF: &str = "git.push-show-diff";
pub const CANCEL: &str = "git.push-cancel";
/// The branches of the remotes.
pub const TARGETS: &str = "git.push-targets";

/// The parameters of [`PUSH_TO`].
pub const TO_REMOTE: &str = "remote";
pub const TO_BRANCH: &str = "branch";

/// Whether Commit and Push shows the window, and whether only for a protected branch (GT-168).
pub const ASK: &str = "git.push-window-after-commit";
pub const ASK_FOR_PROTECTED: &str = "git.push-window-only-for-protected";
/// The branches of the servers that others rely on, as patterns: `*` is any text.
pub const PROTECTED: &str = "git.protected-branches";
const PROTECTED_BY_ITSELF: [&str; 3] = ["main", "master", "release/*"];

/// The key context of the field of the name of the target: Escape leaves the name there, not the window.
pub const NAMING: &str = "git-push-naming";

/// The condition of the commands of the window.
const IN_THE_WINDOW: &str = "view == git.push-window";

/// What the view does itself, on the main thread.
const OF_THE_VIEW: [&str; 6] = [PUSH_COMMITS, EDIT_TARGET, PUSH_TO, SHOW_DIFF, CANCEL, FORCE];

pub(crate) fn contributions() -> Vec<Contribution> {
    let command = |id: &str, title: &str, condition: Option<&str>| Command {
        id: id.into(),
        title_key: title.into(),
        condition: condition.map(str::to_owned),
        parameters: Vec::new(),
    };
    let there = Some(IN_THE_WINDOW);
    let setting = |key: &str, kind, default, description: &str| Setting {
        key: key.into(),
        kind,
        default,
        description_key: description.into(),
        choices: Vec::new(),
        program: false,
    };
    vec![
        EditorView { id: WINDOW.into() }.into(),
        PickList {
            id: TARGETS.into(),
            title_key: "push.targets".into(),
            placeholder_key: Some("push.targets-filter".into()),
        }
        .into(),
        command(PUSH_NOW, "commands.push-now", None).into(),
        command(PUSH_COMMITS, "commands.push-commits", there).into(),
        command(EDIT_TARGET, "commands.push-edit-target", there).into(),
        command(CHOOSE_TARGET, "commands.push-choose-target", there).into(),
        command(SHOW_DIFF, "commands.push-show-diff", there).into(),
        command(CANCEL, "commands.push-cancel", there).into(),
        command(FORCE, "commands.push-force", there).into(),
        Command {
            parameters: [TO_REMOTE, TO_BRANCH]
                .map(|name| Parameter {
                    name: name.into(),
                    kind: ValueKind::Text,
                    required: true,
                })
                .into(),
            ..command(PUSH_TO, "commands.push-to", None)
        }
        .into(),
        setting(
            ASK,
            ValueKind::Boolean,
            Value::Boolean(true),
            "settings.push-window-after-commit",
        )
        .into(),
        setting(
            ASK_FOR_PROTECTED,
            ValueKind::Boolean,
            Value::Boolean(false),
            "settings.push-window-only-for-protected",
        )
        .into(),
        setting(
            PROTECTED,
            ValueKind::Texts,
            Value::Texts(PROTECTED_BY_ITSELF.map(str::to_owned).into()),
            "settings.protected-branches",
        )
        .into(),
    ]
}

/// Whether a pattern of [`PROTECTED`] is of the branch: `*` in it is any text, `/` too.
pub fn is_of(pattern: &str, branch: &str) -> bool {
    let mut parts = pattern.trim().split('*');
    let first = parts.next().unwrap_or_default();
    let Some(mut rest) = branch.strip_prefix(first) else {
        return false;
    };
    let mut parts: Vec<&str> = parts.collect();
    let Some(last) = parts.pop() else {
        // Without a star the pattern is the name.
        return rest.is_empty() && !first.is_empty();
    };
    for part in parts {
        let Some(at) = rest.find(part) else {
            return false;
        };
        rest = &rest[at + part.len()..];
    }
    rest.ends_with(last)
}

/// The text of an argument.
pub(super) fn text(arguments: &[Argument], name: &str) -> Option<String> {
    let argument = arguments.iter().find(|argument| argument.name == name)?;
    match &argument.value {
        Value::Text(text) => Some(text.clone()),
        _ => None,
    }
}

impl Git {
    /// Runs a command of the pushes; `None` when it is not one of them.
    pub(crate) async fn push_command(
        &self,
        command: &str,
        arguments: &[Argument],
    ) -> Option<Result<(), ApiError>> {
        if let Some(done) = self.force_command(command, arguments) {
            return Some(done);
        }
        if let Some(done) = self.rejected_command(command) {
            return Some(done);
        }
        Some(match command {
            CHOOSE_TARGET => {
                let lists = &self.host.pick_lists;
                lists.show(TARGETS.into(), None, PickAnchor::Center)
            }
            command if OF_THE_VIEW.contains(&command) => match &self.main_thread {
                Some(main_thread) => {
                    let ran = main_thread.run(command.to_owned(), arguments.to_vec());
                    ran.await
                }
                None => Err(no_views(command)),
            },
            _ => return None,
        })
    }

    /// Shows the window for a local branch (short), or for the current one.
    pub(crate) fn show_push(&self, branch: Option<&str>) -> Result<(), ApiError> {
        if branch.is_none() && self.current_branch().is_none() {
            return self.say("git.detached");
        }
        let branch = branch.unwrap_or_default().to_owned();
        self.show_push_of(&About {
            branch,
            up_to: None,
        })
    }

    pub(crate) fn show_push_of(&self, about: &About) -> Result<(), ApiError> {
        let views = &self.host.native_views;
        views.open(WINDOW.into(), about.key(), true)
    }

    /// Whether Commit and Push shows the window before it sends the current branch, as the settings say (GT-168).
    pub async fn asks_before_push(&self) -> bool {
        self.asks_before_push_of(&[]).await
    }

    /// The same when the push is about other repositories too (G51).
    pub(crate) async fn asks_before_push_of(&self, others: &[Arc<Opened>]) -> bool {
        if !self.switched(ASK, true) {
            return false;
        }
        if !self.switched(ASK_FOR_PROTECTED, false) {
            return true;
        }
        let goes_to = match self.current_branch() {
            Some(branch) => self.goes_to(branch).await,
            None => None,
        };
        // Of a target that git itself finds nothing is known: the person looks.
        if goes_to.is_none_or(|branch| self.is_protected(&branch)) {
            return true;
        }
        for other in others {
            let order = self.order_of(other).await;
            if order.is_some_and(|order| self.is_protected(short(&order.target.branch))) {
                return true;
            }
        }
        false
    }

    /// Where Push sends the current branch of a repository by itself; `None` when it is on no branch or has no remote.
    pub(crate) async fn order_of(&self, opened: &Arc<Opened>) -> Option<Order> {
        let there = opened.clone();
        let read = self.read.run(move |_| -> Read<_> {
            let repository = there.repository.to_thread_local();
            let branch = current(&repository)?;
            let target = branches::push_target(&repository, &branch)?;
            Ok(target.map(|target| (branch, target)))
        });
        let (branch, target) = read.await.ok()?.ok()??;
        Some(Order {
            repository: Some(opened.location.workdir.clone()),
            branch,
            target,
            up_to: None,
        })
    }

    /// The branch of the remote, short, where Push sends a local one; `None` when only git knows it.
    async fn goes_to(&self, branch: String) -> Option<String> {
        let (opened, _) = self.known_repository().await?;
        let read = self.read.run(move |_| {
            let repository = opened.repository.to_thread_local();
            branches::push_target(&repository, &branch)
        });
        let target = read.await.ok()?.ok()??;
        Some(target.branch.strip_prefix(LOCAL)?.to_owned())
    }

    /// The patterns of the protected branches (GT-166).
    pub(crate) fn protected_patterns(&self) -> Vec<String> {
        match self.host.settings.get(PROTECTED.into()) {
            Ok(Value::Texts(patterns)) => patterns,
            _ => PROTECTED_BY_ITSELF.map(str::to_owned).into(),
        }
    }

    /// Whether a branch of a remote, short, is one of the protected.
    pub(crate) fn is_protected(&self, branch: &str) -> bool {
        let patterns = self.protected_patterns();
        patterns.iter().any(|pattern| is_of(pattern, branch))
    }

    fn switched(&self, key: &str, by_itself: bool) -> bool {
        match self.host.settings.get(key.into()) {
            Ok(Value::Boolean(on)) => on,
            _ => by_itself,
        }
    }

    /// The branches of the remotes to push to; `None` for another list.
    pub(crate) async fn push_items(&self, list: &str) -> Option<Result<Vec<PickItem>, ApiError>> {
        if list != TARGETS {
            return None;
        }
        let Some((opened, _)) = self.known_repository().await else {
            return Some(Ok(Vec::new()));
        };
        let read = self
            .read
            .run(move |_| branches::read(&opened.repository.to_thread_local()));
        let branches = read.await.ok()?.unwrap_or_default();
        Some(Ok(items(&branches)))
    }
}

/// The rows of [`TARGETS`]: every branch of every remote, `origin/feature`.
fn items(branches: &Branches) -> Vec<PickItem> {
    let there = branches.remote.iter();
    let items = there.map(|there| PickItem {
        label: Label::Data(there.name.clone()),
        detail: None,
        icon: Some(Icon::Action(ActionIcon::Branch)),
        group_key: None,
        pinned: false,
        command: CommandTarget {
            command: PUSH_TO.into(),
            arguments: vec![
                Argument::new(TO_REMOTE, there.remote.as_str()),
                Argument::new(TO_BRANCH, there.branch.as_str()),
            ],
        },
    });
    items.collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::branches::Remote;

    /// GT-168, GT-166: a pattern without a star is the name of a branch, a star is any text.
    #[test]
    fn g24_gt168_the_patterns_of_the_protected_branches() {
        for (pattern, branch) in [
            ("main", "main"),
            (" main ", "main"),
            ("release/*", "release/1.2"),
            ("release/*", "release/1/hot"),
            ("*", "any"),
            ("*-stable", "v1-stable"),
            ("v*-*-x", "v1-2-x"),
            ("a*a", "aa"),
        ] {
            assert!(is_of(pattern, branch), "{pattern} is of {branch}");
        }
        for (pattern, branch) in [
            ("main", "maintenance"),
            ("main", "my/main"),
            ("release/*", "releases"),
            ("*-stable", "v1-stable-2"),
            ("v*-*-x", "v1-x"),
            ("a*a", "a"),
            ("", "main"),
            ("", ""),
        ] {
            assert!(!is_of(pattern, branch), "{pattern} is not of {branch}");
        }
    }

    /// GT-164: a row of the list sends to the branch of its remote, also when the name of the remote has `/` in it.
    #[test]
    fn g24_gt164_the_branches_to_push_to() {
        let there = |remote: &str, branch: &str| Remote {
            name: format!("{remote}/{branch}"),
            remote: remote.into(),
            branch: branch.into(),
        };
        let branches = Branches {
            remote: vec![there("origin", "feature/a"), there("team/fork", "main")],
            ..Branches::default()
        };
        let items = items(&branches);
        let shown: Vec<_> = items
            .iter()
            .map(|item| (item.label.clone(), &item.command))
            .collect();
        let to = |remote: &str, branch: &str| CommandTarget {
            command: PUSH_TO.into(),
            arguments: vec![
                Argument::new(TO_REMOTE, remote),
                Argument::new(TO_BRANCH, branch),
            ],
        };
        assert_eq!(
            shown,
            [
                (
                    Label::Data("origin/feature/a".into()),
                    &to("origin", "feature/a")
                ),
                (
                    Label::Data("team/fork/main".into()),
                    &to("team/fork", "main")
                ),
            ]
        );
    }
}

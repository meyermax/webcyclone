//! The message of the next commit beside what the person types (G7, docs/decisions/0196):
//!
//! - `git.show-commit-window`, Commit…, brings the person into the field of the message with what is chosen as it is; the same
//!   keys commit from there (GT-40);
//! - `git.message-history` lists the messages of the commits made here before, the latest first, and one that is chosen
//!   goes into the field with `git.use-message` (GT-41). What was typed there is not lost: it is in the list then;
//! - while a merge, a cherry-pick or a revert waits, the field has the message that git wrote for it (GT-46);
//! - `git.reformat-message` puts the form of the message right ([`super::form`], GT-43);
//! - `git.toggle-hooks` leaves out the hooks that can refuse a commit, until it is turned on again (GT-50).

use webcyclone_plugin_api::{
    commands::{Argument, Command, Parameter},
    errors::ApiError,
    manifest::Contribution,
    pick_lists::{PickAnchor, PickItem, PickList},
    search::CommandTarget,
    storage::Store,
    texts::Label,
    values::ValueKind,
};

use super::{
    Commit, WINDOW, WindowTab,
    commands::{IN_THE_COMMIT_TAB, text},
    form::REFORMAT,
};
use crate::{Git, repository::Opened};

/// `git.show-commit` is of the log: it selects a commit there.
pub const SHOW: &str = "git.show-commit-window";
pub const HISTORY: &str = "git.message-history";
pub const USE: &str = "git.use-message";
pub const TOGGLE_HOOKS: &str = "git.toggle-hooks";
/// Edit Commit Message: of the last commit, and nothing else of it (G38, GT-57).
pub const EDIT_LAST: &str = "git.edit-last-message";
const LIST: &str = "git.messages";
const TEXT: &str = "text";

/// The keys of the store of the plugin (the project).
const KEPT: &str = "commit.messages";
const HOOKS_KEPT: &str = "commit.without-hooks";
/// Between two messages there: nobody types it.
const BETWEEN: char = '\u{1e}';
/// How many messages are kept, and how long one of them is at most, in bytes.
const MOST: usize = 25;
const LONGEST: usize = 20_000;
/// How much of what comes after the first line is shown beside it, in characters.
const DETAIL: usize = 80;

/// What git wrote for the commit that ends a merge, and what was in the field before it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct OfGit {
    before: String,
    put: String,
}

pub(crate) fn contributions() -> Vec<Contribution> {
    let command = |id: &str, title_key: &str, condition: Option<&str>| Command {
        id: id.into(),
        title_key: title_key.into(),
        condition: condition.map(str::to_owned),
        parameters: Vec::new(),
    };
    vec![
        command(SHOW, "commands.show-commit-window", None).into(),
        command(EDIT_LAST, "commands.edit-last-message", None).into(),
        command(HISTORY, "commands.message-history", Some(IN_THE_COMMIT_TAB)).into(),
        command(
            TOGGLE_HOOKS,
            "commands.toggle-hooks",
            Some(IN_THE_COMMIT_TAB),
        )
        .into(),
        command(
            REFORMAT,
            "commands.reformat-message",
            Some(IN_THE_COMMIT_TAB),
        )
        .into(),
        Command {
            parameters: vec![Parameter {
                name: TEXT.into(),
                kind: ValueKind::Text,
                required: true,
            }],
            ..command(USE, "commands.use-message", None)
        }
        .into(),
        PickList {
            id: LIST.into(),
            title_key: "commit.messages.title".into(),
            placeholder_key: Some("commit.messages.placeholder".into()),
        }
        .into(),
    ]
}

/// The messages with another one at their head, once each.
fn with(message: &str, mut messages: Vec<String>) -> Vec<String> {
    let message = message.trim().replace(BETWEEN, " ");
    if message.is_empty() || message.len() > LONGEST {
        return messages;
    }
    messages.retain(|other| *other != message);
    messages.insert(0, message);
    messages.truncate(MOST);
    messages
}

/// What the comments of git begin with.
const COMMENT: &str = "#";

/// What the comments of a repository begin with: `core.commentString`, or the older `core.commentChar`. With `auto` git
/// chooses another sign only for the text it opens itself.
fn sign_of_comments(opened: &Opened) -> String {
    let repository = opened.repository.to_thread_local();
    let config = repository.config_snapshot();
    let mut signs = ["core.commentString", "core.commentChar"]
        .into_iter()
        .filter_map(|key| config.string(key))
        .map(|sign| sign.to_string());
    let sign = signs.find(|sign| !sign.is_empty() && sign != "auto");
    sign.unwrap_or_else(|| COMMENT.to_owned())
}

/// The message of `MERGE_MSG` without what git says there to the person: its comments, which begin with `sign`.
fn without_comments(text: &str, sign: &str) -> String {
    let lines: Vec<&str> = text
        .lines()
        .filter(|line| !line.starts_with(sign))
        .collect();
    lines.join("\n").trim().to_owned()
}

/// The first line that is not empty, and the beginning of the rest in one line.
fn shown(message: &str) -> (String, Option<String>) {
    let mut lines = message
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty());
    let first = lines.next().unwrap_or_default().to_owned();
    let rest = lines.collect::<Vec<_>>().join(" ");
    let mut detail: String = rest.chars().take(DETAIL).collect();
    if detail.len() < rest.len() {
        detail.push('…');
    }
    (first, (!detail.is_empty()).then_some(detail))
}

impl Commit {
    /// Asks the view for the tab Commit with the focus in the message: now, or when it is made.
    pub fn ask_for_the_message(&self) {
        let mut state = self.lock();
        state.tab_request = Some(WindowTab::Commit);
        state.message_request = true;
        self.changed(state);
    }

    pub fn take_message_request(&self) -> bool {
        std::mem::take(&mut self.lock().message_request)
    }

    /// Another message in the field.
    pub fn replace_message(&self, message: String) {
        let mut state = self.lock();
        state.message = message;
        state.message_caret = None;
        state.message_version += 1;
        self.changed(state);
    }

    /// The message git wrote for the commit that ends what waits, for a field where the person typed nothing; `None` when
    /// nothing waits any more: a message that is still the one of git goes, and the one before it comes back.
    pub fn set_message_of_git(&self, message: Option<String>) {
        let mut state = self.lock();
        let earlier = state.of_git.take();
        let is_untouched = earlier.as_ref().is_some_and(|of| of.put == state.message);
        let (next, of_git) = match (earlier, message) {
            // The person has seen it, and may have changed it since.
            (Some(earlier), Some(message)) if earlier.put == message => {
                state.of_git = Some(earlier);
                return;
            }
            (Some(earlier), None) if is_untouched => (earlier.before, None),
            (Some(earlier), Some(put)) if is_untouched => {
                let before = earlier.before;
                (put.clone(), Some(OfGit { before, put }))
            }
            (_, Some(put)) if state.is_blank() => {
                let before = state.message.clone();
                (put.clone(), Some(OfGit { before, put }))
            }
            _ => return,
        };
        state.of_git = of_git;
        state.message = next;
        state.message_caret = None;
        state.message_version += 1;
        self.changed(state);
    }

    pub fn set_without_hooks(&self, without: bool) {
        let mut state = self.lock();
        if state.without_hooks != without {
            state.without_hooks = without;
            self.changed(state);
        }
    }
}

impl Git {
    /// Does a command of the message; `None` for another command.
    pub(super) fn message_command(
        &self,
        command: &str,
        args: &[Argument],
    ) -> Option<Result<(), ApiError>> {
        Some(match command {
            SHOW => {
                self.commit.ask_for_the_message();
                self.host.tool_windows.show(WINDOW.into(), true)
            }
            EDIT_LAST => match self.commit.edit_the_last_message() {
                true => {
                    self.commit.ask_for_the_message();
                    self.host.tool_windows.show(WINDOW.into(), true)
                }
                false => self.say("git.amend-no-commit"),
            },
            HISTORY => self
                .host
                .pick_lists
                .show(LIST.into(), None, PickAnchor::Center),
            USE => {
                let typed = {
                    let state = self.commit.lock();
                    (!state.is_blank()).then(|| state.message.clone())
                };
                if let Some(typed) = typed {
                    self.remember_message(&typed);
                }
                self.commit
                    .replace_message(text(args, TEXT).unwrap_or_default());
                self.commit.ask_for_the_message();
                self.host.tool_windows.show(WINDOW.into(), true)
            }
            REFORMAT => {
                self.commit.reformat(self.limits());
                Ok(())
            }
            TOGGLE_HOOKS => {
                let without = !self.commit.lock().without_hooks;
                self.commit.set_without_hooks(without);
                let value = without.then(|| "true".to_owned());
                // A store that cannot keep it leaves it to this run.
                let storage = &self.host.storage;
                let _ = storage.set(Store::Project, HOOKS_KEPT.into(), value);
                Ok(())
            }
            _ => return None,
        })
    }

    pub(crate) fn read_without_hooks(&self) {
        let kept = self.host.storage.get(Store::Project, HOOKS_KEPT.into());
        let without = matches!(kept, Ok(Some(value)) if value == "true");
        self.commit.set_without_hooks(without);
    }

    fn messages(&self) -> Vec<String> {
        let kept = self.host.storage.get(Store::Project, KEPT.into());
        let kept = kept.ok().flatten().unwrap_or_default();
        let messages = kept.split(BETWEEN).filter(|message| !message.is_empty());
        messages.map(str::to_owned).collect()
    }

    /// A message for the history: of a commit that was made, or one that another takes the place of.
    pub(super) fn remember_message(&self, message: &str) {
        let before = self.messages();
        let messages = with(message, before.clone());
        if messages != before {
            let kept = messages.join(&BETWEEN.to_string());
            let storage = &self.host.storage;
            let _ = storage.set(Store::Project, KEPT.into(), Some(kept));
        }
    }

    /// The items of the history; `None` for another list. The message of the last commit is there too, though it was made
    /// in a terminal.
    pub(crate) fn message_items(&self, list: &str) -> Option<Vec<PickItem>> {
        if list != LIST {
            return None;
        }
        let mut messages = self.messages();
        let last = self.commit.lock().last_commit.clone();
        if let Some(last) = last.map(|last| last.message.trim().to_owned())
            && !last.is_empty()
            && !messages.contains(&last)
        {
            messages.push(last);
        }
        let items = messages.into_iter().map(|message| {
            let (first, detail) = shown(&message);
            PickItem {
                label: Label::Data(first),
                detail,
                icon: None,
                group_key: None,
                pinned: false,
                command: CommandTarget {
                    command: USE.into(),
                    arguments: vec![Argument::new(TEXT, message)],
                },
            }
        });
        Some(items.collect())
    }

    /// What the comments of the repository begin with ([`sign_of_comments`]).
    async fn sign_of_comments(&self) -> String {
        let opened = self.state().repository.clone();
        let read = match opened {
            Some(opened) => self.read.run(move |_| sign_of_comments(&opened)).await.ok(),
            None => None,
        };
        read.unwrap_or_else(|| COMMENT.to_owned())
    }

    /// The message git wrote for what waits in the repository; without an operation the field has its own again.
    pub(crate) async fn read_message_of_git(&self) {
        let waits = self.commit.lock().operation.is_some();
        let Some(location) = self.location().filter(|_| waits) else {
            return self.commit.set_message_of_git(None);
        };
        let file = location.git_dir.join("MERGE_MSG");
        let file = file.to_string_lossy().into_owned();
        // An operation without one, such as a rebase that stopped to edit, leaves the field as it is.
        if let Ok(text) = self.host.documents.read(file).await {
            let message = without_comments(&text, &self.sign_of_comments().await);
            if !message.is_empty() {
                self.commit.set_message_of_git(Some(message));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn message(commit: &Commit) -> String {
        commit.lock().message.clone()
    }

    /// G7, GT-46: the message of git stands in an empty field while the operation waits, once; what the person typed or
    /// changed stays, before it and after it.
    #[test]
    fn g7_gt46_the_message_of_git_comes_and_goes() {
        let of_git = |text: &str| Some(text.to_owned());
        let commit = Commit::new();
        commit.set_message_of_git(of_git("Merge a"));
        assert_eq!(message(&commit), "Merge a");
        // Every status says it again: the field and the caret in it are left alone.
        let version = commit.lock().message_version;
        commit.set_message_of_git(of_git("Merge a"));
        assert_eq!(commit.lock().message_version, version);
        commit.set_message_of_git(of_git("Merge b"));
        assert_eq!(message(&commit), "Merge b", "another one waits now");
        commit.set_message_of_git(None);
        assert_eq!(message(&commit), "");

        commit.set_message_of_git(of_git("Merge a"));
        commit.set_message(String::new());
        commit.set_message_of_git(of_git("Merge a"));
        assert_eq!(message(&commit), "", "the person took it away");
        commit.set_message_of_git(None);

        commit.set_message_of_git(of_git("Merge a"));
        let version = commit.lock().message_version;
        commit.set_message("Merge a, with care".into());
        commit.set_message_of_git(of_git("Merge a"));
        assert_eq!(message(&commit), "Merge a, with care");
        assert_eq!(commit.lock().message_version, version);
        commit.set_message_of_git(None);
        assert_eq!(message(&commit), "Merge a, with care", "of the person now");

        commit.set_message_of_git(of_git("Merge a"));
        assert_eq!(message(&commit), "Merge a, with care", "nor is it replaced");
        commit.set_message(" ".into());
        commit.set_message_of_git(None);
        commit.set_message_of_git(of_git("Merge a"));
        commit.set_message_of_git(None);
        assert_eq!(message(&commit), " ", "as it was before");
    }

    /// G7: what git says in `MERGE_MSG` to the person is no part of the message.
    #[test]
    fn g7_the_comments_of_git_are_left_out() {
        let text = "Merge branch 'a'\n\nWhy\n\n# Conflicts:\n#\ta.txt\n";
        assert_eq!(without_comments(text, "#"), "Merge branch 'a'\n\nWhy");
        assert_eq!(without_comments("# nothing\n", "#"), "");
        // Of a repository with another sign.
        assert_eq!(without_comments("#7: a\n; b\n", ";"), "#7: a");
    }

    /// G7, GT-41: the latest message is the first, each is there once, and the oldest go.
    #[test]
    fn g7_gt41_the_latest_messages_are_kept() {
        let messages = with("b\n", with("a", Vec::new()));
        assert_eq!(messages, ["b", "a"]);
        assert_eq!(with(" a ", messages.clone()), ["a", "b"]);
        assert_eq!(with("  \n", messages.clone()), messages);
        assert_eq!(with(&"x".repeat(LONGEST + 1), messages.clone()), messages);
        let many = (0..MOST + 5).fold(Vec::new(), |all, number| with(&number.to_string(), all));
        assert_eq!((many.len(), many[0].as_str()), (MOST, "29"));
    }

    #[test]
    fn g7_a_message_is_shown_by_its_first_line() {
        let of = |message: &str| shown(message);
        assert_eq!(of("\nFix it\n"), ("Fix it".into(), None));
        let (first, detail) = of("Fix it\n\nIt was\nbroken\n");
        assert_eq!(
            (first.as_str(), detail.as_deref()),
            ("Fix it", Some("It was broken"))
        );
        let (_, detail) = of(&format!("Fix it\n{}", "д".repeat(DETAIL + 1)));
        assert_eq!(detail, Some(format!("{}…", "д".repeat(DETAIL))));
    }
}

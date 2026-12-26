//! The contributions of the window Commit and its commands (GIT-2, UI-1, UI-4): actions of the registry, in
//! Find Action, which work without the window too. Without a repository each says so in its own words.
//!
//! - `git.toggle-commit-window` shows and hides the window;
//! - `git.commit` and `git.commit-and-push` check what they can at once — the trust, the message, that something
//!   is chosen — and put the commit into the queue of the operations of the plugin (step 7): a hook that takes a
//!   minute does not end in the limit of a command, and nothing waits for git (AR-4). Why a commit did not
//!   happen is said in the window, next to its buttons, the window shown;
//! - `git.include-all-in-commit`, `git.exclude-all-from-commit` check or uncheck every change, and show the
//!   window;
//! - `git.show-commit-diff` opens the difference of the change the user is on in the window, with the flags of
//!   its groups.
//!
//! The tabs Commit and Shelf, the strip of buttons, the list, Amend (UI-27, step 6b, docs/decisions/0153): every
//! button and every item of a menu of the window is a command of the registry here; the ones of the window work where
//! the focus is in it (their conditions), the keys from the keymap data where it has them (`crate::keys`).
//!
//! - `git.show-shelf` shows the window with the focus in its tab Shelf;
//! - `git.refresh-commit-window` reads the changes and the stash again;
//! - `git.rollback` asks the person to confirm, then `git.rollback-confirmed` takes the changes under the selected row
//!   back to HEAD (`super::rollback`): what rewrites the files is a person's to confirm;
//! - `git.shelve` puts the checked files into the stash with the message of the commit, or asks for one;
//! - `git.group-changes-by-directory` shows the files under their directories or in a list, kept for the next start;
//! - `git.show-ignored-files` shows what the repository ignores in a section of its own (`super::ignored`);
//! - `git.show-commit-window`, `git.message-history`, `git.use-message` and `git.toggle-hooks` are about the message and the hooks
//!   (`super::message`);
//! - `git.show-commit-checks`, the flags `git.check-…` and `git.commit-anyway` are about what is looked at before a commit
//!   (`super::checks`);
//! - `git.select-opened-file-in-changes`, `git.expand-all-in-commit-window`, `git.collapse-all-in-commit-window`,
//!   `git.jump-to-change-source`, `git.toggle-amend`;
//! - the actions of a shelved entry or file of the tab Shelf are in `crate::shelf`.

use webcyclone_plugin_api::{
    commands::{Argument, Command, Parameter},
    diagnostics::Severity,
    dialogs::{Confirmation, TextPrompt},
    errors::ApiError,
    icons::{ActionIcon, Icon},
    manifest::Contribution,
    notifications::Notification,
    storage::Store,
    texts::MessageArgument,
    tool_windows::{ContentKind, Dock, NativeContent, ToolWindow},
    values::{Value, ValueKind},
};

use super::{
    Change, Kind, NoAmend, Plan, SHOW_IGNORED, ShelfRequest, WindowTab,
    by_an_agent::WRITE_MESSAGE,
    choosing::{CANCEL_ROLLBACK, Choosing, ROLL_BACK_CHOSEN},
    write::Committed,
};
use crate::{
    Git,
    diff::DiffKey,
    failure::{Failure, Reason},
    operations::{Operation, Told},
    stash::StashOperation,
};

/// The tool window, and the id of the factory of its view.
pub const WINDOW: &str = "git.commit-window";
pub const TOGGLE_WINDOW: &str = "git.toggle-commit-window";
pub const COMMIT: &str = "git.commit";
pub const COMMIT_AND_PUSH: &str = "git.commit-and-push";
pub const INCLUDE_ALL: &str = "git.include-all-in-commit";
pub const EXCLUDE_ALL: &str = "git.exclude-all-from-commit";
pub const SHOW_COMMIT_DIFF: &str = "git.show-commit-diff";

// The tabs, the strip of buttons, the list and Amend (UI-27, docs/decisions/0153).
/// The ids of the tabs of the window: the conditions see them as `tool-window-tab`; GPUI cannot parse a dot there.
pub const COMMIT_TAB: &str = "commit";
pub const SHELF_TAB: &str = "shelf";
pub const SHOW_SHELF: &str = "git.show-shelf";
pub const REFRESH: &str = "git.refresh-commit-window";
pub const ROLLBACK: &str = "git.rollback";
pub const ROLLBACK_CONFIRMED: &str = "git.rollback-confirmed";
pub const SHELVE: &str = "git.shelve";
pub const SHELVE_WITH_MESSAGE: &str = "git.shelve-with-message";
pub const GROUP_BY_DIRECTORY: &str = "git.group-changes-by-directory";
pub const SELECT_OPENED_FILE: &str = "git.select-opened-file-in-changes";
pub const EXPAND_ALL: &str = "git.expand-all-in-commit-window";
pub const COLLAPSE_ALL: &str = "git.collapse-all-in-commit-window";
pub const JUMP_TO_SOURCE: &str = "git.jump-to-change-source";
pub const TOGGLE_AMEND: &str = "git.toggle-amend";
/// The actions of a shelved entry, or of a file of one, with the parameter `element` (`crate::shelf`).
pub const UNSHELVE: &str = "git.unshelve";
pub const UNSHELVE_AND_DROP: &str = "git.unshelve-and-drop";
pub const DROP_SHELVED: &str = "git.drop-shelved";
pub const SHOW_SHELVED_DIFF: &str = "git.show-shelved-diff";
/// The field of the message of Shelve and the question before a rollback.
pub const SHELVE_MESSAGE: &str = "git.shelve-message";
pub const CONFIRM_ROLLBACK: &str = "git.confirm-rollback";
/// The key of the store of the plugin (the project) where the grouping by directory is kept: `true` when grouped.
pub const GROUPED_KEY: &str = "commit.grouped";

/// Where the commands of the window work: the focus in it.
pub const IN_THE_WINDOW: &str = "tool-window == git.commit-window";
/// The tab Commit in front.
pub const IN_THE_COMMIT_TAB: &str = "tool-window == git.commit-window && tool-window-tab == commit";
/// The tab Shelf in front.
pub const IN_THE_SHELF_TAB: &str = "tool-window == git.commit-window && tool-window-tab == shelf";
/// The keys of the context of the list of the changes and of the shelf: the keys of their rows work there only, not in
/// the field of the message.
pub const CHANGES_KEY: &str = "git-changes";
pub const SHELF_KEY: &str = "git-shelf";

/// The paths of a command, one a line: the files of a rollback or of a shelve, as the question or the field gave them.
const PATHS: &str = "paths";
/// `true` when a shelve takes untracked files too.
const UNTRACKED: &str = "untracked";

/// The notifications of a commit: what was made, and what each action says without a repository.
const NOTIFICATIONS: [(&str, &str, Severity); 25] = [
    (
        "git.joins-earlier",
        "commit.outcomes.joins-earlier",
        Severity::Information,
    ),
    (
        "git.added-not-deleted",
        "commit.outcomes.added-not-deleted",
        Severity::Error,
    ),
    (
        "git.committed",
        "commit.outcomes.committed",
        Severity::Information,
    ),
    (
        "git.committed-pushing",
        "commit.outcomes.committed-pushing",
        Severity::Information,
    ),
    (
        "git.commit-index-not-updated",
        "commit.outcomes.index-not-updated",
        Severity::Warning,
    ),
    (
        "git.commit-over-another",
        "commit.outcomes.over-another",
        Severity::Warning,
    ),
    (
        "git.no-repository-commit",
        "commit.outcomes.no-repository-commit",
        Severity::Warning,
    ),
    (
        "git.no-repository-commit-and-push",
        "commit.outcomes.no-repository-commit-and-push",
        Severity::Warning,
    ),
    (
        "git.no-repository-include-all",
        "commit.outcomes.no-repository-include-all",
        Severity::Warning,
    ),
    (
        "git.no-repository-exclude-all",
        "commit.outcomes.no-repository-exclude-all",
        Severity::Warning,
    ),
    (
        "git.no-repository-commit-diff",
        "commit.outcomes.no-repository-commit-diff",
        Severity::Warning,
    ),
    (
        "git.no-change-to-diff",
        "commit.outcomes.no-change-to-diff",
        Severity::Information,
    ),
    // UI-27 (docs/decisions/0153).
    (
        "git.no-repository-commit-window",
        "commit.outcomes.no-repository-commit-window",
        Severity::Warning,
    ),
    (
        "git.nothing-to-roll-back",
        "commit.outcomes.nothing-to-roll-back",
        Severity::Information,
    ),
    (
        "git.not-during-operation",
        "commit.outcomes.not-during-operation",
        Severity::Warning,
    ),
    (
        "git.rolled-back",
        "commit.outcomes.rolled-back",
        Severity::Information,
    ),
    (
        "git.nothing-to-shelve",
        "commit.outcomes.nothing-to-shelve",
        Severity::Information,
    ),
    (
        "git.opened-file-not-changed",
        "commit.outcomes.opened-file-not-changed",
        Severity::Information,
    ),
    (
        "git.no-source",
        "commit.outcomes.no-source",
        Severity::Information,
    ),
    (
        "git.amend-no-commit",
        "commit.outcomes.amend-no-commit",
        Severity::Information,
    ),
    (
        "git.amend-during-operation",
        "commit.outcomes.amend-during-operation",
        Severity::Information,
    ),
    (
        "git.amended",
        "commit.outcomes.amended",
        Severity::Information,
    ),
    (
        "git.no-shelved-selected",
        "commit.outcomes.no-shelved-selected",
        Severity::Information,
    ),
    (
        "git.no-shelved-file-selected",
        "commit.outcomes.no-shelved-file-selected",
        Severity::Information,
    ),
    (
        "git.amended-pushing",
        "commit.outcomes.amended-pushing",
        Severity::Information,
    ),
];

/// The contributions of the window Commit: a block of their own after the ones of the other steps.
pub(crate) fn contributions() -> Vec<Contribution> {
    let command = |id: &str, title_key: &str| -> Contribution {
        Command {
            id: id.into(),
            title_key: title_key.into(),
            condition: None,
            parameters: Vec::new(),
        }
        .into()
    };
    let text = |name: &str, required: bool| Parameter {
        name: name.into(),
        kind: ValueKind::Text,
        required,
    };
    let of_the_window = |id: &str, title_key: &str, condition: &str, parameters: Vec<Parameter>| {
        Contribution::from(Command {
            id: id.into(),
            title_key: title_key.into(),
            condition: Some(condition.into()),
            parameters,
        })
    };
    let mut contributions = vec![
        ToolWindow {
            id: WINDOW.into(),
            title_key: "commit.title".into(),
            location: Dock::Left,
            icon: Some(Icon::Action(ActionIcon::Commit)),
            toggle_command: TOGGLE_WINDOW.into(),
            // Drawn by the plugin; the keys go to the bindings first, as in any tool window.
            content: ContentKind::Native(NativeContent { key_context: None }),
            open_at_start: false,
            actions: Vec::new(),
        }
        .into(),
        command(TOGGLE_WINDOW, "commands.toggle-commit-window"),
        command(COMMIT, "commands.commit"),
        command(COMMIT_AND_PUSH, "commands.commit-and-push"),
        command(INCLUDE_ALL, "commands.include-all"),
        command(EXCLUDE_ALL, "commands.exclude-all"),
        command(SHOW_COMMIT_DIFF, "commands.show-commit-diff"),
        // UI-27 (docs/decisions/0153).
        command(SHOW_SHELF, "commands.show-shelf"),
        of_the_window(
            REFRESH,
            "commands.refresh-commit-window",
            IN_THE_WINDOW,
            Vec::new(),
        ),
        of_the_window(ROLLBACK, "commands.rollback", IN_THE_COMMIT_TAB, Vec::new()),
        of_the_window(SHELVE, "commands.shelve", IN_THE_COMMIT_TAB, Vec::new()),
        of_the_window(
            GROUP_BY_DIRECTORY,
            "commands.group-changes-by-directory",
            IN_THE_COMMIT_TAB,
            Vec::new(),
        ),
        of_the_window(
            SHOW_IGNORED,
            "commands.show-ignored-files",
            IN_THE_COMMIT_TAB,
            Vec::new(),
        ),
        of_the_window(
            SELECT_OPENED_FILE,
            "commands.select-opened-file-in-changes",
            IN_THE_COMMIT_TAB,
            Vec::new(),
        ),
        of_the_window(
            EXPAND_ALL,
            "commands.expand-all-in-commit-window",
            IN_THE_WINDOW,
            Vec::new(),
        ),
        of_the_window(
            COLLAPSE_ALL,
            "commands.collapse-all-in-commit-window",
            IN_THE_WINDOW,
            Vec::new(),
        ),
        of_the_window(
            JUMP_TO_SOURCE,
            "commands.jump-to-change-source",
            IN_THE_COMMIT_TAB,
            Vec::new(),
        ),
        of_the_window(
            TOGGLE_AMEND,
            "commands.toggle-amend",
            IN_THE_COMMIT_TAB,
            Vec::new(),
        ),
        of_the_window(
            UNSHELVE,
            "commands.unshelve",
            IN_THE_SHELF_TAB,
            vec![text("element", false)],
        ),
        of_the_window(
            UNSHELVE_AND_DROP,
            "commands.unshelve-and-drop",
            IN_THE_SHELF_TAB,
            vec![text("element", false)],
        ),
        of_the_window(
            DROP_SHELVED,
            "commands.drop-shelved",
            IN_THE_SHELF_TAB,
            vec![text("element", false)],
        ),
        of_the_window(
            SHOW_SHELVED_DIFF,
            "commands.show-shelved-diff",
            IN_THE_SHELF_TAB,
            vec![text("element", false)],
        ),
        of_the_window(
            ROLL_BACK_CHOSEN,
            "commands.rollback-chosen",
            IN_THE_COMMIT_TAB,
            Vec::new(),
        ),
        of_the_window(
            CANCEL_ROLLBACK,
            "commands.cancel-rollback",
            IN_THE_COMMIT_TAB,
            Vec::new(),
        ),
        // The answers of the question and of the field: with what they were asked about.
        Command {
            id: ROLLBACK_CONFIRMED.into(),
            title_key: "commands.rollback-confirmed".into(),
            condition: None,
            parameters: vec![text(PATHS, true)],
        }
        .into(),
        Command {
            id: SHELVE_WITH_MESSAGE.into(),
            title_key: "commands.shelve-with-message".into(),
            condition: None,
            parameters: vec![
                text("text", true),
                text(PATHS, false),
                text(UNTRACKED, false),
            ],
        }
        .into(),
        TextPrompt {
            id: SHELVE_MESSAGE.into(),
            title_key: "commit.shelve-title".into(),
            placeholder_key: Some("commit.shelve-placeholder".into()),
            command: SHELVE_WITH_MESSAGE.into(),
        }
        .into(),
        Confirmation {
            id: CONFIRM_ROLLBACK.into(),
            title_key: "commit.rollback-title".into(),
            text_key: "commit.rollback-question".into(),
            confirm_key: "commit.rollback-button".into(),
            command: ROLLBACK_CONFIRMED.into(),
        }
        .into(),
    ];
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
    contributions.extend(super::message::contributions());
    contributions.extend(super::selected::contributions());
    contributions.extend(super::amended::contributions());
    contributions.extend(super::start::settings());
    contributions.extend(super::form::settings());
    contributions.extend(super::checks::contributions());
    contributions.extend(super::lists::contributions());
    contributions
}

impl Git {
    /// Does a command of the window Commit; `None` for another command. The plugin has one handler of
    /// commands (`actions.rs`, step 7), which asks this.
    pub(crate) async fn commit_command(
        &self,
        command: &str,
        _args: Vec<Argument>,
    ) -> Option<Result<(), ApiError>> {
        if command == super::message::EDIT_LAST && self.keeps_the_last_commit().await {
            return Some(Ok(()));
        }
        if let Some(done) = self.message_command(command, &_args) {
            return Some(done);
        }
        if let Some(done) = self.amend_command(command, &_args).await {
            return Some(done);
        }
        if let Some(done) = self.lists_command(command, &_args) {
            return Some(done);
        }
        if let Some(done) = self.checks_command(command, &_args) {
            return Some(done);
        }
        if let Some(done) = self.choosing_command(command) {
            return Some(done);
        }
        if let Some(done) = self.selected_command(command).await {
            return Some(done);
        }
        let without = match command {
            TOGGLE_WINDOW => return Some(self.host.tool_windows.toggle(WINDOW.into())),
            // The message by an agent (L36, docs/decisions/0212).
            WRITE_MESSAGE => {
                let _ = self.host.tool_windows.show(WINDOW.into(), false);
                return Some(self.write_the_message());
            }
            SHOW_SHELF => {
                // Shown also without a repository: the tab says there is none.
                self.commit.ask_to_show(WindowTab::Shelf);
                return Some(self.host.tool_windows.show(WINDOW.into(), true));
            }
            ROLLBACK_CONFIRMED => {
                let paths = lines(&_args, PATHS);
                return Some(self.enqueue(Operation::Rollback {
                    paths,
                    deletes_added: false,
                }));
            }
            SHELVE_WITH_MESSAGE => {
                let message = text(&_args, "text").unwrap_or_default().trim().to_owned();
                let paths = lines(&_args, PATHS);
                let untracked = text(&_args, UNTRACKED).is_some_and(|value| value == "true");
                let push = StashOperation::Push {
                    message,
                    paths,
                    untracked,
                    keep_index: false,
                };
                return Some(self.enqueue(Operation::Stash(push)));
            }
            GROUP_BY_DIRECTORY => return Some(self.toggle_grouping()),
            SHOW_IGNORED => return Some(self.toggle_ignored()),
            EXPAND_ALL | COLLAPSE_ALL => {
                let expanded = command == EXPAND_ALL;
                let tab = self.commit.lock().tab;
                match tab {
                    WindowTab::Commit => self.commit.set_all_expanded(expanded),
                    WindowTab::Shelf => self.commit.ask_the_shelf(match expanded {
                        true => ShelfRequest::ExpandAll,
                        false => ShelfRequest::CollapseAll,
                    }),
                }
                return Some(Ok(()));
            }
            REFRESH | ROLLBACK | SHELVE | SELECT_OPENED_FILE | JUMP_TO_SOURCE | TOGGLE_AMEND => {
                "git.no-repository-commit-window"
            }
            COMMIT => "git.no-repository-commit",
            COMMIT_AND_PUSH => "git.no-repository-commit-and-push",
            INCLUDE_ALL => "git.no-repository-include-all",
            EXCLUDE_ALL => "git.no-repository-exclude-all",
            SHOW_COMMIT_DIFF => "git.no-repository-commit-diff",
            _ => return None,
        };
        if !self.repository_now().await {
            return Some(self.say(without));
        }
        Some(match command {
            COMMIT => self.ask_to_commit(false, false),
            COMMIT_AND_PUSH => self.ask_to_commit(true, false),
            REFRESH => {
                self.commit.shelf_changed();
                self.want(crate::Wanted::SNAPSHOT.with(crate::Wanted::STATUSES))
            }
            ROLLBACK => {
                let changes = self.commit.lock().changes_at_cursor();
                self.ask_to_roll_back(changes)
            }
            SHELVE => self.shelve(),
            SELECT_OPENED_FILE => {
                let active = self.host.documents.active().map(|active| active.path);
                match active.is_some_and(|path| self.commit.reveal(&path)) {
                    true => Ok(()),
                    false => self.say("git.opened-file-not-changed"),
                }
            }
            JUMP_TO_SOURCE => self.jump_to_the_source_of_the_change().await,
            TOGGLE_AMEND => {
                let (on, why, earlier) = {
                    let state = self.commit.lock();
                    (state.amend, state.no_amend(), state.amend_of.is_some())
                };
                if earlier {
                    self.commit.amend_earlier(None);
                    return Some(Ok(()));
                }
                if !on && why.is_none() && self.keeps_the_last_commit().await {
                    return Some(Ok(()));
                }
                match (on, why) {
                    (false, Some(NoAmend::NoCommit)) => self.say("git.amend-no-commit"),
                    (false, Some(NoAmend::Operation)) => self.say("git.amend-during-operation"),
                    _ => {
                        self.commit.set_amend(!on);
                        Ok(())
                    }
                }
            }
            INCLUDE_ALL | EXCLUDE_ALL => {
                self.commit.set_all(command == INCLUDE_ALL);
                self.show_window();
                Ok(())
            }
            _ => self.show_commit_diff(),
        })
    }

    /// What a protected branch of a server has is not changed (GT-166, docs/decisions/0199): whether the last commit is such
    /// a one, which is said then.
    pub(super) async fn keeps_the_last_commit(&self) -> bool {
        let last = self
            .snapshot()
            .and_then(|now| Some(now.head.commit()?.to_owned()));
        let protected = match last {
            Some(last) => self.protected_with(&last).await,
            None => None,
        };
        let Some(target) = protected else {
            return false;
        };
        self.tell(Told::new("git.amend-protected").with("target", target));
        true
    }

    /// Group by Directory: the files under their directories, or in a list again; kept in the store of the project for
    /// the next start (UI-27, decision 58). A store that cannot keep it leaves it to this run.
    fn toggle_grouping(&self) -> Result<(), ApiError> {
        let grouped = !self.commit.lock().grouped;
        self.commit.set_grouped(grouped);
        let value = grouped.then(|| "true".to_owned());
        let _ = self
            .host
            .storage
            .set(Store::Project, GROUPED_KEY.into(), value);
        Ok(())
    }

    /// The grouping kept from the last run, read once the repository is looked for.
    pub(crate) fn read_grouping(&self) {
        let kept = self.host.storage.get(Store::Project, GROUPED_KEY.into());
        let grouped = matches!(kept, Ok(Some(value)) if value == "true");
        self.commit.set_grouped(grouped);
    }

    /// Rollback…: the tracked ones of these changes — under the selected row, or of the files of a menu —, after the person
    /// confirmed (UI-27). A file the reference
    /// would delete — an added one, the new name of a rename — is only taken out of git and stays on the disk.
    pub(crate) fn ask_to_roll_back(&self, changes: Vec<Change>) -> Result<(), ApiError> {
        if self.commit.lock().is_locked() {
            return self.say("git.not-during-operation");
        }
        let changes: Vec<Change> = changes
            .into_iter()
            .filter(|change| change.kind != Kind::Untracked)
            .collect();
        if changes.is_empty() {
            return self.say("git.nothing-to-roll-back");
        }
        if !Choosing::is_simple(&changes) {
            return self.choose_what_to_roll_back(changes);
        }
        let paths: Vec<String> = changes
            .iter()
            .map(|change| change.in_project.clone())
            .collect();
        let texts = vec![
            MessageArgument {
                name: "count".into(),
                value: paths.len().to_string(),
            },
            MessageArgument {
                name: "files".into(),
                value: shown_files(&paths),
            },
        ];
        let arguments = vec![Argument::new(PATHS, paths.join("\n"))];
        self.host
            .dialogs
            .confirm(CONFIRM_ROLLBACK.into(), texts, arguments)
    }

    /// Shelve Changes… (UI-27, decision 57): the checked files, untracked ones too; without a checked file every
    /// change of the tracked files, as Stash Changes…. The message is the one of the commit when there is one, else
    /// the field asks for it.
    fn shelve(&self) -> Result<(), ApiError> {
        let (chosen, all, locked, message) = {
            let state = self.commit.lock();
            let all = state.tree.as_ref().is_some_and(|tree| {
                tree.changes()
                    .iter()
                    .any(|change| change.kind != Kind::Untracked)
            });
            (
                state.chosen_changes(),
                all,
                state.is_locked(),
                match state.is_blank() {
                    true => String::new(),
                    false => state.start.without_hints(&state.message).trim().to_owned(),
                },
            )
        };
        if locked {
            return self.say("git.not-during-operation");
        }
        if chosen.is_empty() && !all {
            return self.say("git.nothing-to-shelve");
        }
        let untracked = chosen.iter().any(|change| change.kind == Kind::Untracked);
        let paths: Vec<String> = chosen.iter().flat_map(Change::paths).collect();
        if !message.is_empty() {
            let push = StashOperation::Push {
                message,
                paths,
                untracked,
                keep_index: false,
            };
            return self.enqueue(Operation::Stash(push));
        }
        let arguments = vec![
            Argument::new(PATHS, paths.join("\n")),
            Argument::new(UNTRACKED, untracked.to_string()),
        ];
        self.host
            .dialogs
            .ask_text(SHELVE_MESSAGE.into(), String::new(), None, arguments)
    }

    /// Jump to Source of the window: the file of the selected row in the editor, at its first line, as Jump to Source of
    /// a difference opens it (`diff::files`, UI-28); a deleted one is not there.
    async fn jump_to_the_source_of_the_change(&self) -> Result<(), ApiError> {
        let change = self.commit.lock().change_at_cursor();
        let change = change
            .filter(|change| !change.in_project.ends_with('/') && change.kind != Kind::Deleted);
        match change {
            Some(change) => {
                let line = self.commit.take_the_line(&change.in_project);
                let key = DiffKey::for_commit(change.in_project);
                self.jump_to_source(&key, line).await
            }
            None => self.say("git.no-source"),
        }
    }

    /// Checks what can be checked at once, has the core do the steps before a commit where some are on (G40), and puts the
    /// commit into the queue of the operations. `anyway`: whatever the checks would find.
    pub(super) fn ask_to_commit(&self, push: bool, anyway: bool) -> Result<(), ApiError> {
        {
            let state = self.commit.lock();
            // The one that runs says how it went; the person who chooses files for something else does not mean a commit.
            if state.busy || state.is_choosing() {
                return Ok(());
            }
        }
        // SEC-2: the hooks are programs of the repository.
        let planned = match self.host.project.is_trusted() {
            true => self.commit.plan(push),
            false => Err(Failure::untrusted()),
        };
        let planned = planned.map(|plan| Plan { anyway, ..plan });
        let asked = match &planned {
            Ok(plan) if !anyway => self.commit.to_prepare(plan),
            _ => None,
        };
        match asked {
            Some(asked) => {
                self.commit.set_busy(true);
                self.prepare(asked)
                    .inspect_err(|_| self.commit.set_busy(false))
            }
            None => self.begin_the_commit(planned),
        }
    }

    /// Puts a commit into the queue, or says in the window why there is none.
    pub(super) fn begin_the_commit(&self, planned: Result<Plan, Failure>) -> Result<(), ApiError> {
        match planned {
            Ok(plan) => {
                self.commit.set_busy(true);
                self.enqueue(Operation::Commit(Box::new(plan)))
                    .inspect_err(|_| self.commit.set_busy(false))
            }
            Err(failure) => {
                self.commit.set_busy(false);
                self.commit_refused(failure);
                Ok(())
            }
        }
    }

    /// Why the commit did not happen, in the window, shown; where the groups of a file are to be chosen again, its
    /// difference with the flags of the groups opens too (review C, finding 9).
    pub(super) fn commit_refused(&self, failure: Failure) {
        let first = match &failure.reason {
            Reason::GroupsChanged { files } => files.first().cloned(),
            _ => None,
        };
        self.commit.refused(failure);
        self.show_window();
        if let Some(file) = first {
            let _ = self.open_diff(&DiffKey::for_commit(file), true);
        }
    }

    /// Shows the window without the focus, so that the user sees what an action did or why not. A core without
    /// windows, as in the tests of the plugin, is no error.
    fn show_window(&self) {
        let _ = self.host.tool_windows.show(WINDOW.into(), false);
    }

    fn show_commit_diff(&self) -> Result<(), ApiError> {
        let change = self.commit.lock().change_at_cursor();
        let change = change.filter(|change| !change.in_project.ends_with('/'));
        match change {
            Some(change) => self.open_diff(&DiffKey::for_commit(change.in_project), true),
            None => self.say("git.no-change-to-diff"),
        }
    }

    /// The commit, as an operation of the queue: the window says why not; what was made is told.
    pub(crate) async fn commit_operation(&self, plan: &Plan) -> Option<Told> {
        if !plan.others.is_empty() {
            return self.commit_in_each(plan).await;
        }
        let committed = self.commit_plan(plan).await;
        // Also when the commit is stopped and this is never reached: `Git::operation_over`.
        self.commit.set_busy(false);
        let committed = match committed {
            Ok(committed) => committed,
            Err(failure) => {
                self.commit_refused(failure);
                return None;
            }
        };
        self.remember_message(&plan.message);
        self.commit.committed(
            plan,
            committed.commit.clone(),
            committed.subject.clone(),
            &committed.left,
        );
        self.tell_about(plan, &committed);
        if let (Some(earlier), false) = (&plan.joins, plan.push) {
            return Some(
                Told::new("git.joins-earlier")
                    .with("commit", committed.commit)
                    .with("earlier", earlier.short.clone())
                    .with("subject", earlier.subject.clone()),
            );
        }
        let notification = match (plan.push, plan.amend.is_some()) {
            // A push that fails does not take the commit back: its own notification says why. After an amend the
            // remote that has the commit before it refuses, said in its own words with Force Push beside them (G25).
            // First the window Push Commits, as the settings say (GT-168, docs/decisions/0199).
            // A build without views has none.
            (true, amended) if self.main_thread.is_some() && self.asks_before_push().await => {
                let _ = self.show_push(None);
                match amended {
                    true => "git.amended",
                    false => "git.committed",
                }
            }
            (true, false) => {
                let _ = self.enqueue(Operation::Push);
                "git.committed-pushing"
            }
            (true, true) => {
                let _ = self.enqueue(Operation::PushAmended);
                "git.amended-pushing"
            }
            (false, false) => "git.committed",
            (false, true) => "git.amended",
        };
        Some(
            Told::new(notification)
                .with("commit", committed.commit)
                .with("count", plan.files.len().to_string())
                .with("subject", committed.subject),
        )
    }
}

impl Git {
    /// What the person has to know of a commit that was made.
    pub(super) fn tell_about(&self, plan: &Plan, committed: &Committed) {
        if let Some(failure) = &committed.index_not_updated {
            let files = plan
                .files
                .iter()
                .map(|planned| planned.change.path.as_str());
            self.tell(
                Told::new("git.commit-index-not-updated")
                    .with("commit", committed.commit.clone())
                    .with("files", files.collect::<Vec<_>>().join(", "))
                    .with("git", failure.text.trim()),
            );
        }
        if let Some(other) = &committed.over_another {
            // The commit came after the last check of HEAD and before git read it (review A, finding 8).
            self.tell(
                Told::new("git.commit-over-another")
                    .with("commit", committed.commit.clone())
                    .with("other", other.clone()),
            );
        }
    }
}

pub(crate) fn text(arguments: &[Argument], name: &str) -> Option<String> {
    let argument = arguments.iter().find(|argument| argument.name == name)?;
    match &argument.value {
        Value::Text(text) => Some(text.clone()),
        _ => None,
    }
}

/// The paths of an argument, one a line; none without it.
pub(crate) fn lines(arguments: &[Argument], name: &str) -> Vec<String> {
    let text = text(arguments, name).unwrap_or_default();
    text.lines()
        .filter(|line| !line.is_empty())
        .map(str::to_owned)
        .collect()
}

/// The files a question names: the first few, and how many more.
pub(crate) fn shown_files(paths: &[String]) -> String {
    const SHOWN: usize = 5;
    let mut shown = paths
        .iter()
        .take(SHOWN)
        .cloned()
        .collect::<Vec<_>>()
        .join(", ");
    if paths.len() > SHOWN {
        shown.push_str(&format!(" and {} more", paths.len() - SHOWN));
    }
    shown
}

#[cfg(test)]
mod tests {
    use super::*;

    /// QA-4: every notification and every title of the window Commit has a text in the resources.
    #[test]
    fn qa4_the_texts_of_the_window_commit_are_in_the_resources() {
        let resources = include_str!("../../locales/en.toml");
        let mut table = String::new();
        let mut keys = Vec::new();
        for line in resources.lines().map(str::trim) {
            if let Some(name) = line
                .strip_prefix('[')
                .and_then(|line| line.strip_suffix(']'))
            {
                table = name.to_owned();
            } else if let Some((key, _)) = line.split_once(" = ") {
                keys.push(format!("{table}.{key}"));
            }
        }
        let mut needed: Vec<String> = NOTIFICATIONS
            .iter()
            .map(|(_, key, _)| (*key).to_owned())
            .collect();
        for contribution in contributions() {
            match contribution {
                Contribution::Command(command) => needed.push(command.title_key),
                Contribution::ToolWindow(window) => needed.push(window.title_key),
                Contribution::TextPrompt(prompt) => {
                    needed.push(prompt.title_key);
                    needed.extend(prompt.placeholder_key);
                }
                Contribution::Confirmation(confirmation) => {
                    needed.extend([
                        confirmation.title_key,
                        confirmation.text_key,
                        confirmation.confirm_key,
                    ]);
                }
                _ => {}
            }
        }
        for key in needed {
            assert!(keys.contains(&key), "{key} in locales/en.toml");
        }
    }
}

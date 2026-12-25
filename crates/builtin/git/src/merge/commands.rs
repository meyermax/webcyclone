//! The commands of the conflicts (G20, G21, docs/decisions/0198): Resolve Conflicts… opens the window with the files, the
//! others are of that window and of the merge of a file. The window opens by itself when an operation stops with
//! conflicts.

use std::sync::Arc;

use webcyclone_plugin_api::{
    commands::{Argument, Command, Parameter},
    diagnostics::Severity,
    errors::ApiError,
    manifest::Contribution,
    native_views::EditorView,
    notifications::{Notification, NotificationAction},
    settings::Setting,
    values::{Value, ValueKind},
};

use crate::{
    Git,
    conflicts::CONTINUE,
    diff::{DiffKey, commands::no_views, texts::Given},
    operations::Told,
};

/// The window with the files, and the merge of one of them: the key of its tab is the path in the repository.
pub const CONFLICTS_VIEW: &str = "git.conflicts";
pub const MERGE_VIEW: &str = "git.merge-of-file";
/// The only tab of the window.
const KEY: &str = "conflicts";

pub const RESOLVE: &str = "git.resolve-conflicts";
/// Opens the merge of a file that is in conflict, by its path: `webcyclone merge` of a terminal, for `git mergetool` (U49).
pub const MERGE_OF_PATH: &str = "git.merge-of-path";
const PATH: &str = "path";

/// Of the window with the files.
pub const ACCEPT_YOURS: &str = "git.conflicts-accept-yours";
pub const ACCEPT_THEIRS: &str = "git.conflicts-accept-theirs";
pub const MERGE_FILE: &str = "git.conflicts-merge";
pub const GROUP: &str = "git.conflicts-group";

/// Of the merge of a file.
pub const NEXT: &str = "git.merge-next";
pub const PREVIOUS: &str = "git.merge-previous";
pub const TAKE_CHANGES: &str = "git.merge-take-changes";
pub const TAKE_YOURS: &str = "git.merge-take-changes-of-yours";
pub const TAKE_THEIRS: &str = "git.merge-take-changes-of-theirs";
pub const RESOLVE_SIMPLE: &str = "git.merge-resolve-simple";
pub const USE_YOURS: &str = "git.merge-use-yours";
pub const USE_THEIRS: &str = "git.merge-use-theirs";
pub const EDIT: &str = "git.merge-edit";
pub const UNDO: &str = "git.merge-undo";
pub const REDO: &str = "git.merge-redo";
pub const COMPARE: &str = "git.merge-compare";
/// The commits of both sides that changed the file (GT-153).
pub const SHOW_DETAILS: &str = "git.merge-show-details";
pub const APPLY: &str = "git.merge-apply";
pub const CANCEL: &str = "git.merge-cancel";
pub const WHOLE_YOURS: &str = "git.merge-accept-yours";
pub const WHOLE_THEIRS: &str = "git.merge-accept-theirs";
/// The key context of a merge whose result nobody types: the keys of Undo are the ones of the chunks.
pub const IN_THE_CHUNKS: &str = "git-merge-chunks";
/// The pairs of the list Compare Contents (GT-153).
pub const COMPARES: [(&str, &str); 5] = [
    (
        "git.merge-compare-yours-result",
        "merge.compare.yours-result",
    ),
    (
        "git.merge-compare-result-theirs",
        "merge.compare.result-theirs",
    ),
    (
        "git.merge-compare-yours-theirs",
        "merge.compare.yours-theirs",
    ),
    ("git.merge-compare-base-yours", "merge.compare.base-yours"),
    ("git.merge-compare-base-theirs", "merge.compare.base-theirs"),
];

pub const TAKES_CHANGES: &str = "git.merge-takes-changes";
pub const RESOLVES_IMPORTS: &str = "git.merge-resolves-imports";

pub(crate) const ALL_RESOLVED: &str = "git.all-resolved";
pub(crate) const RESOLVED: &str = "git.resolved";
pub(crate) const NOT_RESOLVED: &str = "git.not-resolved";
const NO_CONFLICTS: &str = "git.no-conflicts";

const IN_THE_WINDOW: &str = "view == git.conflicts";
const IN_A_MERGE: &str = "view == git.merge-of-file";

const OF_THE_WINDOW: [(&str, &str); 4] = [
    (ACCEPT_YOURS, "commands.conflicts-accept-yours"),
    (ACCEPT_THEIRS, "commands.conflicts-accept-theirs"),
    (MERGE_FILE, "commands.conflicts-merge"),
    (GROUP, "commands.conflicts-group"),
];

const OF_A_MERGE: [(&str, &str); 17] = [
    (NEXT, "commands.merge-next"),
    (PREVIOUS, "commands.merge-previous"),
    (TAKE_CHANGES, "commands.merge-take-changes"),
    (TAKE_YOURS, "commands.merge-take-changes-of-yours"),
    (TAKE_THEIRS, "commands.merge-take-changes-of-theirs"),
    (RESOLVE_SIMPLE, "commands.merge-resolve-simple"),
    (USE_YOURS, "commands.merge-use-yours"),
    (USE_THEIRS, "commands.merge-use-theirs"),
    (EDIT, "commands.merge-edit"),
    (UNDO, "commands.merge-undo"),
    (REDO, "commands.merge-redo"),
    (COMPARE, "commands.merge-compare"),
    (SHOW_DETAILS, "commands.merge-show-details"),
    (APPLY, "commands.merge-apply"),
    (CANCEL, "commands.merge-cancel"),
    (WHOLE_YOURS, "commands.merge-accept-yours"),
    (WHOLE_THEIRS, "commands.merge-accept-theirs"),
];

/// Whether the window of a view does a command.
fn is_of_a_view(command: &str) -> bool {
    let mut of_views = OF_THE_WINDOW.iter().chain(&OF_A_MERGE).chain(&COMPARES);
    of_views.any(|(id, _)| *id == command)
}

pub(crate) fn contributions() -> Vec<Contribution> {
    let command = |id: &str, title: &str, condition: Option<&str>| -> Contribution {
        Command {
            id: id.into(),
            title_key: title.into(),
            condition: condition.map(str::to_owned),
            parameters: Vec::new(),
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
    let switch = |key: &str, default: bool, description: &str| -> Contribution {
        Setting {
            key: key.into(),
            kind: ValueKind::Boolean,
            default: Value::Boolean(default),
            description_key: description.into(),
            choices: Vec::new(),
            program: false,
        }
        .into()
    };
    let go_on = NotificationAction {
        title_key: "commands.continue".into(),
        command: CONTINUE.into(),
    };
    let mut contributions = vec![
        EditorView {
            id: CONFLICTS_VIEW.into(),
        }
        .into(),
        EditorView {
            id: MERGE_VIEW.into(),
        }
        .into(),
        command(RESOLVE, "commands.resolve-conflicts", None),
        // Only the command of a terminal gives the path.
        Command {
            id: MERGE_OF_PATH.into(),
            title_key: "commands.conflicts-merge".into(),
            condition: None,
            parameters: vec![Parameter {
                name: PATH.into(),
                kind: ValueKind::Text,
                required: true,
            }],
        }
        .into(),
        switch(TAKES_CHANGES, false, "settings.merge-takes-changes"),
        switch(RESOLVES_IMPORTS, true, "settings.merge-resolves-imports"),
        notification(
            ALL_RESOLVED,
            Severity::Information,
            "outcomes.all-resolved",
            vec![go_on],
        ),
        notification(
            RESOLVED,
            Severity::Information,
            "outcomes.resolved",
            Vec::new(),
        ),
        notification(
            NOT_RESOLVED,
            Severity::Error,
            "outcomes.not-resolved",
            Vec::new(),
        ),
        notification(
            NO_CONFLICTS,
            Severity::Information,
            "outcomes.no-conflicts",
            Vec::new(),
        ),
    ];
    for &(id, title) in &OF_THE_WINDOW {
        contributions.push(command(id, title, Some(IN_THE_WINDOW)));
    }
    for &(id, title) in OF_A_MERGE.iter().chain(&COMPARES) {
        contributions.push(command(id, title, Some(IN_A_MERGE)));
    }
    contributions
}

impl Git {
    /// Runs a command of the conflicts; `None` when it is not one.
    pub(crate) async fn merge_command(
        &self,
        command: &str,
        args: &[Argument],
    ) -> Option<Result<(), ApiError>> {
        if command == RESOLVE {
            let has_any = self
                .conflicts()
                .await
                .is_ok_and(|now| !now.files.is_empty());
            return Some(match has_any {
                true => self.open_conflicts(true),
                false => self.say(NO_CONFLICTS),
            });
        }
        if command == MERGE_OF_PATH {
            return Some(self.merge_of_path(args).await);
        }
        if !is_of_a_view(command) {
            return None;
        }
        Some(match &self.main_thread {
            Some(main_thread) => main_thread.run(command.to_owned(), args.to_vec()).await,
            None => Err(no_views(command)),
        })
    }

    async fn merge_of_path(&self, args: &[Argument]) -> Result<(), ApiError> {
        let path = args.iter().find(|argument| argument.name == PATH);
        let path = path.and_then(|argument| match &argument.value {
            Value::Text(path) => Some(path.as_str()),
            _ => None,
        });
        let path = path.unwrap_or_default();
        // The tab is named by the path in the repository, whose root may be above the one of the project.
        let in_project = self.in_project(path).await;
        let known = self.known_repository().await;
        let name =
            known.and_then(|(opened, root)| opened.location.in_repository(&in_project, &root));
        let name = name.unwrap_or(in_project);
        let now = self.conflicts().await;
        let is_in_conflict = now.is_ok_and(|now| now.files.iter().any(|it| it.path == name));
        if !is_in_conflict {
            return Err(ApiError {
                code: "git.no-conflict".into(),
                place: path.to_owned(),
                message: "git has no conflict of the file".into(),
                expected: "a file of the repository of the project that a merge left in conflict"
                    .into(),
                fix: "open the file itself: the marks of a conflict are in its text".into(),
                source: None,
            });
        }
        let views = &self.host.native_views;
        views.open(MERGE_VIEW.into(), name, true)
    }

    fn open_conflicts(&self, focus: bool) -> Result<(), ApiError> {
        let views = &self.host.native_views;
        views.open(CONFLICTS_VIEW.into(), KEY.into(), focus)
    }

    pub(crate) fn close_conflicts(&self) -> Result<(), ApiError> {
        self.host
            .native_views
            .close(CONFLICTS_VIEW.into(), KEY.into())
    }

    /// An operation is over: the window with the conflicts opens by itself when it left some.
    pub(crate) fn after_an_operation(&self, told: &Told) {
        const WITH_CONFLICTS: [&str; 7] = [
            "git.failed.conflict-merge",
            "git.failed.conflict-rebase",
            "git.failed.conflict-cherry-pick",
            "git.failed.conflict-revert",
            "git.stash-conflict",
            "git.stash-conflict-kept",
            crate::smart::CAME_BACK,
        ];
        if WITH_CONFLICTS.contains(&told.notification) && self.main_thread.is_some() {
            // A build without its views has no window to open.
            let _ = self.open_conflicts(false);
        }
    }

    /// A tab of a difference of two texts, each with its title.
    pub(crate) fn compare_two_texts(
        &self,
        old: (String, String),
        new: (String, String),
        language: &str,
    ) -> Result<(), ApiError> {
        let key = DiffKey::texts(&old.0, &new.0);
        let texts = Given {
            old: Some(Arc::from(old.1)),
            new: Some(Arc::from(new.1)),
            language: language.into(),
        };
        self.texts.keep(key.clone(), texts, &self.diff_tabs);
        self.changes.file(&key.path);
        self.open_diff(&key, true)
    }
}

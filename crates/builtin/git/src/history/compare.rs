//! Two versions of the project side by side (G10, docs/decisions/0197): Compare Versions of two selected commits, and
//! Compare with Local of one. Both show the list of the files that differ; a file opens its difference, which goes on to
//! the next file of the list. Nothing is changed, so a project that is not trusted may compare too.

use webcyclone_plugin_api::{
    commands::Argument,
    diagnostics::Severity,
    errors::ApiError,
    icons::Icon,
    manifest::Contribution,
    pick_lists::{PickAnchor, PickItem, PickList},
    search::CommandTarget,
    texts::Label,
};

use super::{ELEMENT, ON_A_COMMIT, ON_ONE_COMMIT, command, pick, text};
use crate::{
    Git,
    branch_actions::DIFF_FILES,
    diff::DiffKey,
    log::{ChangeKind, ChangedFile, details::changed_files},
    worker,
};

/// Two selected commits.
pub const COMPARE_VERSIONS: &str = "git.log-compare-versions";
/// A commit and the working tree.
pub const COMPARE_LOCAL: &str = "git.log-compare-local";
/// The list of the files that differ in two commits, `<old> <new>`, and what it runs.
pub const COMPARED_FILES: &str = "git.compared-files";
pub const VERSIONS_DIFF: &str = "git.versions-diff";

const OLD: &str = "old";
const NEW: &str = "new";
const PATH: &str = "path";
const OLD_PATH: &str = "old-path";

pub(super) fn contributions() -> Vec<Contribution> {
    let on_two = format!("{ON_A_COMMIT} && several-elements");
    vec![
        command(
            COMPARE_VERSIONS,
            "commands.log-compare-versions",
            Some(&on_two),
            &[(ELEMENT, false), (pick::ELEMENTS, false)],
        ),
        command(
            COMPARE_LOCAL,
            "commands.log-compare-local",
            Some(ON_ONE_COMMIT),
            &[(ELEMENT, false)],
        ),
        command(
            VERSIONS_DIFF,
            "commands.versions-diff",
            None,
            &[(OLD, true), (NEW, true), (PATH, true), (OLD_PATH, false)],
        ),
        PickList {
            id: COMPARED_FILES.into(),
            title_key: "history.compare.title".into(),
            placeholder_key: Some("branches-panel.diff-placeholder".into()),
        }
        .into(),
    ]
}

pub(super) const NOTIFICATIONS: [(&str, &str, Severity); 2] = [
    ("git.compare-two", "outcomes.compare-two", Severity::Warning),
    (
        "git.versions-are-same",
        "outcomes.versions-are-same",
        Severity::Information,
    ),
];

fn group_of(kind: ChangeKind) -> &'static str {
    match kind {
        ChangeKind::Modified => "branches-panel.diff-modified",
        ChangeKind::Added | ChangeKind::Copied => "branches-panel.diff-added",
        ChangeKind::Deleted => "branches-panel.diff-deleted",
        ChangeKind::Renamed => "branches-panel.diff-renamed",
    }
}

fn item(old: &str, new: &str, file: ChangedFile) -> PickItem {
    let mut arguments = vec![
        Argument::new(OLD, old),
        Argument::new(NEW, new),
        Argument::new(PATH, file.path.as_str()),
    ];
    if let Some(old_path) = &file.old_path {
        arguments.push(Argument::new(OLD_PATH, old_path.as_str()));
    }
    PickItem {
        label: Label::Data(file.path.clone()),
        // A path says for itself what it was.
        detail: file.old_path,
        icon: Some(Icon::File(file.path)),
        group_key: Some(group_of(file.kind).into()),
        pinned: false,
        command: CommandTarget {
            command: VERSIONS_DIFF.into(),
            arguments,
        },
    }
}

fn unreadable(message: String) -> ApiError {
    ApiError {
        code: "git.unreadable".into(),
        place: "plugin git, the files that differ in two commits".into(),
        message,
        expected: "a repository that git can read".into(),
        fix: "check the repository with `git status` in a terminal".into(),
        source: None,
    }
}

impl Git {
    /// Runs a comparison; `None` when the command is not one.
    pub(super) async fn versions_command(
        &self,
        command: &str,
        arguments: &[Argument],
    ) -> Option<Result<(), ApiError>> {
        Some(match command {
            COMPARE_VERSIONS => self.compare_versions(arguments).await,
            COMPARE_LOCAL => {
                let named = match text(arguments, ELEMENT) {
                    Some(name) => self.commit_named(name).await,
                    None => None,
                };
                let Some(commit) = named else {
                    return Some(self.say("git.no-commit-selected"));
                };
                let lists = &self.host.pick_lists;
                lists.show(DIFF_FILES.into(), Some(commit), PickAnchor::Center)
            }
            VERSIONS_DIFF => {
                let named = |name| text(arguments, name).unwrap_or_default();
                let old = self.commit_named(named(OLD)).await;
                let Some((old, new)) = old.zip(self.commit_named(named(NEW)).await) else {
                    return Some(self.say("git.no-commit-selected"));
                };
                let old_path = text(arguments, OLD_PATH);
                self.open_diff(
                    &DiffKey::of_versions(&old, &new, named(PATH), old_path),
                    true,
                )
            }
            _ => return None,
        })
    }

    /// The commits come as the log has them, so the last one is the old side.
    async fn compare_versions(&self, arguments: &[Argument]) -> Result<(), ApiError> {
        let commits = pick::commits_of(arguments);
        let [new, old] = commits.as_slice() else {
            return self.say("git.compare-two");
        };
        let old = self.commit_named(old.clone()).await;
        let Some((old, new)) = old.zip(self.commit_named(new.clone()).await) else {
            return self.say("git.no-commit-selected");
        };
        if self.files_between(&old, &new).await?.is_empty() {
            return self.say("git.versions-are-same");
        }
        let lists = &self.host.pick_lists;
        lists.show(
            COMPARED_FILES.into(),
            Some(format!("{old} {new}")),
            PickAnchor::Center,
        )
    }

    /// The items of the list of the files that differ in two commits; `None` when it is not this list.
    pub(crate) async fn compared_items(
        &self,
        list: &str,
        context: Option<&str>,
    ) -> Option<Result<Vec<PickItem>, ApiError>> {
        if list != COMPARED_FILES {
            return None;
        }
        let (old, new) = context.and_then(|context| context.split_once(' '))?;
        let files = self.files_between(old, new).await;
        Some(files.map(|files| {
            let files = files.into_iter();
            files.map(|file| item(old, new, file)).collect()
        }))
    }

    /// The files that differ in two commits, by their full ids.
    pub(crate) async fn files_between(
        &self,
        old: &str,
        new: &str,
    ) -> Result<Vec<ChangedFile>, ApiError> {
        let Some((opened, _)) = self.known_repository().await else {
            return Err(unreadable("the project is not in a repository".into()));
        };
        let id = |text: &str| {
            let id = gix::ObjectId::from_hex(text.as_bytes());
            id.map_err(|error| unreadable(error.to_string()))
        };
        let (old, new) = (id(old)?, id(new)?);
        let read = self.read.run(move |_| {
            let repository = opened.repository.to_thread_local();
            let commit = repository.find_commit(new);
            let commit = commit.map_err(crate::repository::ReadError::of)?;
            changed_files(&repository, &commit, Some(old))
        });
        match read.await {
            Ok(Ok(files)) => Ok(files),
            Ok(Err(error)) => Err(unreadable(error.0)),
            Err(worker::Gone) => Err(unreadable("reading the commits panicked".into())),
        }
    }
}

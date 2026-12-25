//! A file or a folder against another branch, a tag or an earlier version of itself (G34, GT-16, GT-124, GT-125,
//! docs/decisions/0195), and a file taken from a branch. The parts are there already: the difference of a commit and the
//! working file ([`DiffKey::against_working`]), the file of a commit that becomes the working one
//! ([`crate::history::file`]), the files that differ from a branch ([`crate::branch_actions`]). Here is what a person
//! chooses first.
//!
//! Two branches are compared by their commits in the log; Show Files Diff with Current of the tree of the branches
//! ([`FILES_DIFF`], GT-15) has the files that differ between their last commits.

use webcyclone_plugin_api::{
    commands::{Argument, Command, Parameter},
    diagnostics::Severity,
    errors::ApiError,
    icons::{ActionIcon, Icon},
    manifest::Contribution,
    menus::{Menu, MenuItem},
    notifications::Notification,
    pick_lists::{PickAnchor, PickItem, PickList},
    search::CommandTarget,
    texts::Label,
    values::ValueKind,
};

use crate::{
    Git,
    actions::text,
    branch_actions::DIFF_FILE,
    branch_tree::TAG,
    branches::{LOCAL, REMOTE},
    diff::DiffKey,
    files::{ELEMENT, HISTORY, ON_FILES, PATH, PROJECT},
    history::compare::COMPARED_FILES,
    operations::{Told, short},
};

/// The actions of a file, under the ids that its menus wait for (`ui::editor::menu::git`).
pub const WITH_REVISION: &str = "git.compare-with-revision";
pub const WITH_BRANCH: &str = "git.compare-with-branch";
pub const GET_FROM: &str = "git.get-from-branch";
pub const CURRENT: &str = "git.show-current-revision";
/// What the rows of the lists run: the file against a commit by any name git knows, and the file of it.
pub const AGAINST: &str = "git.compare-file-against";
pub const TAKE: &str = "git.take-file-from";
/// The files that differ between the current branch and another one.
pub const FILES_DIFF: &str = "git.branch-files-diff";
/// The lists: the commits that changed a file; the branches and the tags, for a command and a file; the files of a folder
/// that differ from a commit.
pub const REVISIONS: &str = "git.revisions-of-file";
pub const REFS: &str = "git.branches-for-file";
pub const FOLDER: &str = "git.folder-differences";

const REVISION: &str = "revision";
/// How many versions of a file the list has.
const VERSIONS: &str = "--max-count=500";

pub(crate) fn contributions() -> Vec<Contribution> {
    let given = |name: &str, required| Parameter {
        name: name.into(),
        kind: ValueKind::Text,
        required,
    };
    let of_a_file = [
        (WITH_REVISION, "commands.compare-with-revision", 30),
        (WITH_BRANCH, "commands.compare-with-branch", 40),
        (GET_FROM, "commands.get-from-branch", 45),
        (CURRENT, "commands.show-current-revision", 60),
    ];
    let commands = of_a_file.map(|(id, title, _)| -> Contribution {
        Command {
            id: id.into(),
            title_key: title.into(),
            condition: Some(ON_FILES.into()),
            parameters: vec![given(ELEMENT, false), given(PATH, false)],
        }
        .into()
    });
    let menus = [Menu::Editor, Menu::ToolWindow(PROJECT.into())];
    let items = menus.into_iter().flat_map(|menu| {
        of_a_file.map(|(command, _, order)| -> Contribution {
            MenuItem {
                command: command.into(),
                menu: menu.clone(),
                group: HISTORY,
                order,
            }
            .into()
        })
    });
    let answers = [
        (AGAINST, "commands.compare-file-against"),
        (TAKE, "commands.take-file-from"),
    ];
    let answers = answers.map(|(id, title)| -> Contribution {
        Command {
            id: id.into(),
            title_key: title.into(),
            condition: None,
            parameters: vec![given(REVISION, true), given(PATH, true)],
        }
        .into()
    });
    let lists = [
        (REVISIONS, "against.revisions", "against.filter-revisions"),
        (REFS, "against.branches", "branches.filter"),
        (FOLDER, "against.folder", "branches-panel.diff-placeholder"),
    ];
    let lists = lists.map(|(id, title, filter)| -> Contribution {
        PickList {
            id: id.into(),
            title_key: title.into(),
            placeholder_key: Some(filter.into()),
        }
        .into()
    });
    let notifications = [
        ("git.no-file-to-compare", "against.no-file"),
        ("git.no-revisions", "against.no-revisions"),
        ("git.file-is-not-there", "against.not-there"),
    ];
    let notifications = notifications.map(|(id, text)| -> Contribution {
        Notification {
            id: id.into(),
            severity: Severity::Information,
            text_key: text.into(),
            actions: Vec::new(),
        }
        .into()
    });
    let all = commands.into_iter().chain(answers).chain(lists);
    all.chain(items).chain(notifications).collect()
}

fn row(label: String, command: &str, revision: &str, path: &str) -> PickItem {
    PickItem {
        label: Label::Data(label),
        detail: None,
        icon: Some(Icon::Action(ActionIcon::Branch)),
        group_key: None,
        pinned: false,
        command: CommandTarget {
            command: command.into(),
            arguments: vec![Argument::new(REVISION, revision), Argument::new(PATH, path)],
        },
    }
}

/// The versions of a file, as `git log --format=%H%x00%ad%x00%an%x00%s` names them.
fn versions(log: &str, path: &str) -> Vec<PickItem> {
    let rows = log.lines().filter_map(|line| {
        let mut fields = line.splitn(4, '\0');
        let (commit, day) = (fields.next()?, fields.next()?);
        let (author, subject) = (fields.next()?, fields.next()?);
        Some(PickItem {
            detail: Some(format!("{} {day} {author}", &commit.get(..8)?)),
            icon: Some(Icon::Action(ActionIcon::Commit)),
            ..row(subject.to_owned(), AGAINST, commit, path)
        })
    });
    rows.collect()
}

fn unreadable(message: String) -> ApiError {
    ApiError {
        code: "git.unreadable".into(),
        place: "plugin git, the versions of a file".into(),
        message,
        expected: "a repository that git can read".into(),
        fix: "check the repository with `git log` in a terminal".into(),
        source: None,
    }
}

impl Git {
    /// Runs a command of the module; `None` for another one.
    pub(crate) async fn against_command(
        &self,
        command: &str,
        arguments: &[Argument],
    ) -> Option<Result<(), ApiError>> {
        if ![WITH_REVISION, WITH_BRANCH, GET_FROM, CURRENT, AGAINST, TAKE].contains(&command) {
            return None;
        }
        if !self.repository_now().await {
            return Some(self.say("git.no-repository-branches"));
        }
        let Some(path) = self.asked_about(arguments).await.into_iter().next() else {
            return Some(self.say("git.no-file-to-compare"));
        };
        let lists = &self.host.pick_lists;
        let show = |list: &str, context: String| {
            lists.show(list.into(), Some(context), PickAnchor::Center)
        };
        let revision = match command {
            WITH_REVISION => return Some(show(REVISIONS, path)),
            WITH_BRANCH => return Some(show(REFS, format!("{AGAINST} {path}"))),
            GET_FROM => return Some(show(REFS, format!("{TAKE} {path}"))),
            CURRENT => crate::branch_tree::HEAD.to_owned(),
            _ => text(arguments, REVISION).unwrap_or_default(),
        };
        let Some(commit) = self.commit_named(revision.clone()).await else {
            return Some(self.say("git.failed.no-branch"));
        };
        // The folder of the project itself is the repository from its root, or a part of it.
        let there = self.in_repository(&path).await.unwrap_or_default();
        let object = format!("{commit}:{there}");
        let kind = self.read_git(&["cat-file", "-t", &object]).await;
        let is_a_file = matches!(&kind, Ok(kind) if kind.starts_with(b"blob"));
        let is_a_folder = matches!(&kind, Ok(kind) if kind.starts_with(b"tree"));
        Some(match command {
            AGAINST if is_a_folder => show(FOLDER, format!("{commit} {path}")),
            // A file that is new since then is compared with nothing.
            AGAINST => self.open_diff(&DiffKey::against_working(&commit, path), true),
            CURRENT if is_a_file => self.open_diff(&DiffKey::at(&commit, there), true),
            TAKE if is_a_file => self.ask_to_get(commit, there).await,
            _ => {
                let told = Told::new("git.file-is-not-there").with(PATH, path);
                self.tell(told.with(REVISION, short(&revision)));
                Ok(())
            }
        })
    }

    async fn in_repository(&self, path: &str) -> Option<String> {
        let (opened, root) = self.known_repository().await?;
        opened.location.in_repository(path, &root)
    }

    /// The items of a list of the module; `None` for another one.
    pub(crate) async fn against_items(
        &self,
        list: &str,
        context: Option<&str>,
    ) -> Option<Result<Vec<PickItem>, ApiError>> {
        let context = context.unwrap_or_default();
        Some(match list {
            REVISIONS => {
                let there = self.in_repository(context).await.unwrap_or_default();
                let format = "--format=%H%x00%ad%x00%an%x00%s";
                let arguments = ["log", VERSIONS, "--date=short", format, "--", &there];
                match self.read_git(&arguments).await {
                    Ok(log) => {
                        let rows = versions(&String::from_utf8_lossy(&log), context);
                        if rows.is_empty() {
                            let _ = self.say("git.no-revisions");
                        }
                        Ok(rows)
                    }
                    Err(failure) => Err(unreadable(failure.text)),
                }
            }
            REFS => {
                let Some((command, path)) = context.split_once(' ') else {
                    return Some(Ok(Vec::new()));
                };
                let refs = self.read_now(crate::branch_tree::read).await;
                let refs = match refs {
                    Ok(refs) => self.with_favorites(refs),
                    Err(failure) => return Some(Err(unreadable(failure.text))),
                };
                let local = refs.local.iter().map(|it| format!("{LOCAL}{}", it.name));
                let remote = refs.remote.iter().map(|it| format!("{REMOTE}{}", it.name));
                let tags = refs.tags.iter().map(|tag| format!("{TAG}{tag}"));
                let groups = [
                    ("branches.local", local.collect::<Vec<_>>()),
                    ("branches.remote", remote.collect()),
                    ("branches.tags", tags.collect()),
                ];
                let rows = groups.into_iter().flat_map(|(group, mut names)| {
                    // Stable: in each half they stay by their names.
                    names.sort_by_key(|full| !refs.favorites.contains(full));
                    let rows = names.into_iter().map(move |full| PickItem {
                        group_key: Some(group.into()),
                        ..row(short(&full).to_owned(), command, &full, path)
                    });
                    rows.collect::<Vec<_>>()
                });
                Ok(rows.collect())
            }
            FOLDER => {
                let (commit, folder) = context.split_once(' ')?;
                let inside = format!("{folder}/");
                let files = self.files_differing_from(commit).await;
                files.map(|files| {
                    let files = files.into_iter();
                    let files =
                        files.filter(|(_, path)| folder.is_empty() || path.starts_with(&inside));
                    let rows = files.map(|(kind, path)| PickItem {
                        icon: Some(Icon::File(path.clone())),
                        group_key: Some(kind.into()),
                        command: CommandTarget {
                            command: DIFF_FILE.into(),
                            arguments: vec![
                                Argument::new("branch", commit),
                                Argument::new(PATH, path.as_str()),
                            ],
                        },
                        ..row(path.clone(), DIFF_FILE, commit, &path)
                    });
                    rows.collect()
                })
            }
            _ => return None,
        })
    }

    /// The files that differ between the last commits of the current branch and of another one.
    pub(crate) async fn show_files_diff(&self, other: &str) -> Result<(), ApiError> {
        let ours = self.commit_named(crate::branch_tree::HEAD.to_owned()).await;
        let Some((ours, theirs)) = ours.zip(self.commit_named(other.to_owned()).await) else {
            return self.say("git.failed.no-branch");
        };
        if self.files_between(&ours, &theirs).await?.is_empty() {
            return self.say("git.versions-are-same");
        }
        let lists = &self.host.pick_lists;
        let context = Some(format!("{ours} {theirs}"));
        lists.show(COMPARED_FILES.into(), context, PickAnchor::Center)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// G34, GT-124: a version of a file is called by the subject of its commit, which may have anything in it.
    #[test]
    fn g34_gt124_the_versions_of_a_file() {
        let commit = "0123456789abcdef0123456789abcdef01234567";
        let log = format!("{commit}\x002026-12-25\0Tester\0Fix\0 it\nbroken\n");
        let rows = versions(&log, "src/a.ts");
        let [row] = rows.as_slice() else {
            panic!("{rows:?}");
        };
        assert_eq!(row.label, Label::Data("Fix\0 it".into()));
        assert_eq!(row.detail.as_deref(), Some("01234567 2026-12-25 Tester"));
        let arguments = [
            Argument::new(REVISION, commit),
            Argument::new(PATH, "src/a.ts"),
        ];
        assert_eq!(row.command.arguments, arguments);
    }
}

//! The pages of the repository on GitLab and GitHub (G31, GT-191, GT-102, GT-197, docs/decisions/0199): of the file and
//! the selected lines of the editor, of a file or a directory of the window Project, of a commit of the log. A page is
//! opened in the browser, or its address goes on the clipboard. Nobody logs in and nothing is asked over the network: the
//! address is made of the address of the remote ([`webcyclone_plugin_api::hosting`]).
//!
//! A file is shown in the commit of HEAD. While that one is not on the remote yet, the last commit that is there will do
//! if the file is the same in it; else the person is told that the page is not there until the next Push.

use gix::{ObjectId, bstr::ByteSlice as _, remote::Direction};
use webcyclone_plugin_api::{
    commands::{Argument, Command, Parameter},
    diagnostics::Severity,
    documents::ActiveEditor,
    errors::ApiError,
    hosting::Hosting,
    manifest::Contribution,
    menus::{Menu, MenuItem},
    notifications::{Notification, NotificationAction},
    values::{Value, ValueKind},
};

use crate::{
    Git, actions,
    log::commands::IN_THE_LOG,
    operations::Told,
    repository::{Read, ReadError},
};

/// The page of the file in front, or of the row of the window Project.
pub const OPEN: &str = "git.open-on-hosting";
pub const COPY: &str = "git.copy-hosting-link";
/// The page of the selected commit of the log.
pub const OPEN_COMMIT: &str = "git.log-view-in-browser";
pub const COPY_COMMIT: &str = "git.log-copy-link";

const PROJECT: &str = "project-tree.project";
/// Where the page of a file or a directory is there to be shown.
const ON_A_PLACE: &str = "editor || (tool-window == project-tree.project && (project-element == file || project-element == directory || project-element == root))";

/// The parameter a menu and the keys of a window give the row or the commit in.
const ELEMENT: &str = "element";

const NO_REPOSITORY: &str = "git.no-repository-page";
const NO_HOSTING: &str = "git.page-of-no-hosting";
const ANOTHER_HOSTING: &str = "git.page-of-another-hosting";
const NOT_COMMITTED: &str = "git.page-not-committed";
const NOT_PUSHED: &str = "git.page-not-pushed";
const COPIED_NOT_PUSHED: &str = "git.link-not-pushed";
const NOTIFICATIONS: [(&str, &str, Severity); 6] = [
    (NO_REPOSITORY, "pages.no-repository", Severity::Warning),
    (NO_HOSTING, "pages.no-hosting", Severity::Warning),
    (ANOTHER_HOSTING, "pages.another-hosting", Severity::Warning),
    (NOT_COMMITTED, "pages.not-committed", Severity::Warning),
    (NOT_PUSHED, "pages.not-pushed", Severity::Warning),
    (
        COPIED_NOT_PUSHED,
        "pages.copied-not-pushed",
        Severity::Information,
    ),
];

pub(crate) fn contributions() -> Vec<Contribution> {
    let command = |(id, title, condition): (&str, &str, &str)| -> Contribution {
        Command {
            id: id.into(),
            title_key: title.into(),
            condition: Some(condition.into()),
            parameters: vec![Parameter {
                name: ELEMENT.into(),
                kind: ValueKind::Text,
                required: false,
            }],
        }
        .into()
    };
    let commands = [
        (OPEN, "commands.open-on-hosting", ON_A_PLACE),
        (COPY, "commands.copy-hosting-link", ON_A_PLACE),
        (OPEN_COMMIT, "commands.log-view-in-browser", IN_THE_LOG),
        (COPY_COMMIT, "commands.log-copy-link", IN_THE_LOG),
    ];
    let project = || Menu::ToolWindow(PROJECT.into());
    // The text has Copy Link in its Copy Path/Reference… (docs/decisions/0177). In the window Project they stand by the
    // copies of a path and by the other programs that open it (crates/builtin/project_tree/src/menu.rs).
    let items = [
        (OPEN, Menu::Editor, 60, 20),
        (COPY, project(), 20, 3),
        (OPEN, project(), 60, 10),
    ];
    let items = items.map(|(command, menu, group, order)| -> Contribution {
        MenuItem {
            command: command.into(),
            menu,
            group,
            order,
        }
        .into()
    });
    let notifications = NOTIFICATIONS.map(|(id, text_key, severity)| -> Contribution {
        let actions = match id {
            NOT_PUSHED | COPIED_NOT_PUSHED => vec![NotificationAction {
                title_key: "commands.push".into(),
                command: actions::PUSH.into(),
            }],
            _ => Vec::new(),
        };
        Notification {
            id: id.into(),
            severity,
            text_key: text_key.into(),
            actions,
        }
        .into()
    });
    let commands = commands.into_iter().map(command);
    commands.chain(items).chain(notifications).collect()
}

/// What a page is of.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Subject {
    /// A file or a directory by its path in the repository, empty for the root, and the first and the last line of a
    /// file, from one.
    Path {
        path: String,
        lines: Option<(usize, usize)>,
    },
    /// The id of a commit, or the name of a branch.
    Commit(String),
}

/// A page and what the person has to know of it.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Page {
    address: String,
    /// The commit that the remote has not yet, and the remote: until then the page is not there.
    missing: Option<(String, String)>,
}

/// Why there is no page.
#[derive(Clone, Debug, PartialEq, Eq)]
enum NoPage {
    /// The repository has no remote on a hosting.
    NoHosting,
    /// The host has other pages.
    Another(String),
    /// The last commit has no such file.
    NotCommitted,
}

impl Git {
    /// Runs a command of the pages; `None`: it is not one of them.
    pub(crate) async fn hosting_command(
        &self,
        command: &str,
        arguments: &[Argument],
    ) -> Option<Result<(), ApiError>> {
        let element = arguments.iter().find(|argument| argument.name == ELEMENT);
        let element = element.and_then(|argument| match &argument.value {
            Value::Text(element) => Some(element.clone()),
            _ => None,
        });
        let (path, lines, commit) = match command {
            OPEN | COPY => match element {
                Some(path) => (path, None, None),
                None => {
                    let active = self.host.documents.active()?;
                    let lines = lines_of(&active);
                    (active.path, Some(lines), None)
                }
            },
            // Without a commit in the log there is nothing to show.
            OPEN_COMMIT | COPY_COMMIT => match element {
                Some(commit) => (String::new(), None, Some(commit)),
                None => return Some(Ok(())),
            },
            _ => return None,
        };
        let is_copied = matches!(command, COPY | COPY_COMMIT);
        Some(self.page(path, lines, commit, is_copied).await)
    }

    async fn page(
        &self,
        path: String,
        lines: Option<(usize, usize)>,
        commit: Option<String>,
        is_copied: bool,
    ) -> Result<(), ApiError> {
        let Some((opened, root)) = self.known_repository().await else {
            return self.say(NO_REPOSITORY);
        };
        let subject = match commit {
            Some(commit) => Subject::Commit(commit),
            None => {
                let in_repository = match path.is_empty() {
                    true => Some(opened.location.prefix.clone()),
                    false => opened.location.in_repository(&path, &root),
                };
                let Some(in_repository) = in_repository else {
                    self.tell(Told::new(NOT_COMMITTED).with("path", path));
                    return Ok(());
                };
                Subject::Path {
                    path: in_repository,
                    lines,
                }
            }
        };
        let read = self.read.run(move |_| {
            let repository = opened.repository.to_thread_local();
            page(&repository, subject)
        });
        let page = match read.await {
            Ok(Ok(Ok(page))) => page,
            Ok(Ok(Err(reason))) => {
                self.tell(match reason {
                    NoPage::NoHosting => Told::new(NO_HOSTING),
                    NoPage::Another(host) => Told::new(ANOTHER_HOSTING).with("host", host),
                    NoPage::NotCommitted => Told::new(NOT_COMMITTED).with("path", path),
                });
                return Ok(());
            }
            Ok(Err(ReadError(reason))) => return Err(unreadable(&reason)),
            Err(crate::worker::Gone) => return Err(unreadable("reading the repository panicked")),
        };
        if is_copied {
            self.host.clipboard.write_text(page.address.clone()).await?;
        }
        match page.missing {
            Some((commit, remote)) => {
                let told = Told::new(match is_copied {
                    true => COPIED_NOT_PUSHED,
                    false => NOT_PUSHED,
                });
                self.tell(told.with("commit", commit).with("remote", remote));
                Ok(())
            }
            None if is_copied => Ok(()),
            None => self.host.system.open_url(page.address).await,
        }
    }
}

fn unreadable(reason: &str) -> ApiError {
    ApiError {
        code: "git.unreadable".into(),
        place: "plugin git, the page of a place on the hosting".into(),
        message: reason.into(),
        expected: "a repository that git reads".into(),
        fix: "check the repository with git status in a terminal".into(),
        source: None,
    }
}

/// The first and the last line of the selection, or the line of the caret, from one.
fn lines_of(active: &ActiveEditor) -> (usize, usize) {
    let (start, end) = (active.selection.start, active.selection.end);
    // A selection of whole lines ends at the start of the next one, which is not in it.
    let is_whole = end.line > start.line && end.character == 0;
    let last = end.line - u32::from(is_whole);
    (start.line as usize + 1, last as usize + 1)
}

/// The page of a place or of a commit, as far as the repository knows it.
fn page(repository: &gix::Repository, subject: Subject) -> Read<Result<Page, NoPage>> {
    let Some((remote, address)) = remote_of(repository) else {
        return Ok(Err(NoPage::NoHosting));
    };
    let hosting = match Hosting::guessed(&address) {
        Ok(hosting) => hosting,
        Err(None) => return Ok(Err(NoPage::NoHosting)),
        Err(Some(host)) => return Ok(Err(NoPage::Another(host))),
    };
    let there = tips_of(repository, &remote)?;
    let missing = |commit: ObjectId| {
        let short = commit.to_hex_with_len(8).to_string();
        Some((short, remote.clone()))
    };
    let (path, lines) = match subject {
        Subject::Commit(name) => {
            let id = repository
                .rev_parse_single(name.as_str())
                .map_err(ReadError::of)?
                .detach();
            let is_there = last_there(repository, id, &there) == Some(id);
            return Ok(Ok(Page {
                address: hosting.commit(&id.to_string()),
                missing: missing(id).filter(|_| !is_there),
            }));
        }
        Subject::Path { path, lines } => (path, lines),
    };
    let head = match repository.head_commit() {
        Ok(commit) => commit.id,
        // Before the first commit.
        Err(_) if repository.head().is_ok_and(|head| head.is_unborn()) => {
            return Ok(Err(NoPage::NotCommitted));
        }
        Err(error) => return Err(ReadError::of(error)),
    };
    let Some((content, is_directory)) = content(repository, head, &path)? else {
        return Ok(Err(NoPage::NotCommitted));
    };
    let last = last_there(repository, head, &there);
    let same = match last {
        Some(last) if last != head => self::content(repository, last, &path)?
            .filter(|(there, _)| *there == content)
            .map(|_| last),
        last => last,
    };
    let shown = same.unwrap_or(head);
    let revision = shown.to_string();
    Ok(Ok(Page {
        address: match lines {
            _ if is_directory => hosting.directory(&revision, &path),
            Some((first, last)) => hosting.link(&revision, &path, first, last),
            None => hosting.file(&revision, &path),
        },
        missing: missing(shown).filter(|_| same.is_none()),
    }))
}

/// The name of a remote and its address: the one the branch is updated from, `origin`, or the first one.
fn remote_of(repository: &gix::Repository) -> Option<(String, String)> {
    let head = repository.head_name().ok().flatten();
    let own = head.and_then(|head| {
        let name = repository.branch_remote_name(head.shorten(), Direction::Fetch)?;
        Some(name.as_bstr().to_string())
    });
    let names = repository.remote_names();
    let mut names = names.into_iter().filter_map(|name| name.to_str().ok());
    let first = names.next().map(str::to_owned);
    [own, Some("origin".to_owned()), first]
        .into_iter()
        .flatten()
        .find_map(|name| {
            let remote = repository.find_remote(name.as_str()).ok()?;
            let address = remote.url(Direction::Fetch)?.to_bstring().to_string();
            Some((name, address))
        })
}

/// The commits of the branches of a remote, as the last fetch or push left them.
pub(crate) fn tips_of(repository: &gix::Repository, remote: &str) -> Read<Vec<ObjectId>> {
    let references = repository.references().map_err(ReadError::of)?;
    let own = format!("refs/remotes/{remote}/");
    let own = references.prefixed(own.as_str()).map_err(ReadError::of)?;
    let tips = own.filter_map(|reference| Some(reference.ok()?.peel_to_id().ok()?.detach()));
    Ok(tips.collect())
}

/// The last commit that the remote has of a commit and what is before it: the commit itself when it is there. Nothing is
/// known of a remote that was never fetched: then it has everything.
fn last_there(
    repository: &gix::Repository,
    commit: ObjectId,
    there: &[ObjectId],
) -> Option<ObjectId> {
    if there.is_empty() || there.contains(&commit) {
        return Some(commit);
    }
    let bases = repository.merge_bases_many(commit, there).ok()?;
    bases.first().map(|base| base.detach())
}

/// What a commit has at a path — the same id is the same content —, and whether that is a directory.
fn content(
    repository: &gix::Repository,
    commit: ObjectId,
    path: &str,
) -> Read<Option<(ObjectId, bool)>> {
    let commit = repository.find_commit(commit).map_err(ReadError::of)?;
    let tree = commit.tree().map_err(ReadError::of)?;
    if path.is_empty() {
        return Ok(Some((tree.id, true)));
    }
    let name = crate::names::in_index(repository, path);
    let entry = tree.lookup_entry_by_path(name).map_err(ReadError::of)?;
    Ok(entry.map(|entry| (entry.object_id(), entry.mode().is_tree())))
}

#[cfg(test)]
mod tests {
    use webcyclone_plugin_api::text::{Position, Range};

    use super::*;

    /// G31, GT-191: the lines of a page are the ones of the selection, or the one of the caret; a line whose start the
    /// selection only reaches is not among them.
    #[test]
    fn g31_gt191_the_lines_of_the_selection() {
        let lines = |start: (u32, u32), end: (u32, u32)| {
            let [start, end] = [start, end].map(|(line, at)| Position::new(line, at));
            lines_of(&ActiveEditor {
                path: "a.ts".into(),
                version: 1,
                selection: Range::new(start, end),
                caret: end,
            })
        };
        assert_eq!(lines((4, 2), (4, 2)), (5, 5));
        assert_eq!(lines((4, 0), (4, 0)), (5, 5));
        assert_eq!(lines((4, 2), (6, 1)), (5, 7));
        assert_eq!(lines((4, 0), (6, 0)), (5, 6));
    }
}

//! What is done with a file of a selected commit (G14, docs/decisions/0197): it is compared with the working file, opened
//! as it was then, and taken back into the working tree. The last one is an operation of the queue; it asks first when
//! the working file has something that git does not have.

use webcyclone_plugin_api::{
    commands::Argument, diagnostics::Severity, errors::ApiError, manifest::Contribution,
    texts::Message,
};

use super::{COMMIT, Step, command, confirmation, shown, text, words};
use crate::{
    Git,
    diff::DiffKey,
    failure::Failure,
    log::{
        AskedFile, ChangeKind, ChangedFile, Combined,
        commands::{ON_A_FILE, WINDOW},
    },
    operations::{Operation, Told},
    run::{Access, GitRun},
};

/// The file of the commit, and the one before it, against the working file.
pub const COMPARE_WITH_LOCAL: &str = "git.log-file-compare-local";
pub const COMPARE_BEFORE: &str = "git.log-file-compare-before-local";
/// The file of the commit in a tab that is only read.
pub const OPEN_REVISION: &str = "git.log-file-open-revision";
/// The working file becomes the one of the commit.
pub const GET: &str = "git.log-file-get";
/// The history of the file from the commit down (G15).
pub const HISTORY: &str = "git.log-file-history";
/// The commands of the selected file: the view gives them the file.
pub const OF_A_FILE: [&str; 5] = [
    COMPARE_WITH_LOCAL,
    COMPARE_BEFORE,
    OPEN_REVISION,
    GET,
    HISTORY,
];

/// The question before changes of the working file are lost, and its command.
pub const CONFIRM_GET: &str = "git.confirm-get-file";
pub const GET_CONFIRMED: &str = "git.get-file-confirmed";

const PATH: &str = "path";

/// Whether the commits leave a file for the command: a deleted file is not in its commit, an added one not before it.
pub fn can_run(command: &str, file: &ChangedFile) -> bool {
    match command {
        COMPARE_BEFORE => !matches!(file.kind, ChangeKind::Added | ChangeKind::Copied),
        HISTORY => true,
        _ => file.kind != ChangeKind::Deleted,
    }
}

pub(super) fn contributions() -> Vec<Contribution> {
    let action = |id: &str, title: &str| command(id, title, Some(ON_A_FILE), &[]);
    vec![
        action(COMPARE_WITH_LOCAL, "commands.log-file-compare-local"),
        action(COMPARE_BEFORE, "commands.log-file-compare-before-local"),
        action(OPEN_REVISION, "commands.log-file-open-revision"),
        action(GET, "commands.log-file-get"),
        action(HISTORY, "commands.log-file-history"),
        command(
            GET_CONFIRMED,
            "commands.get-file-confirmed",
            None,
            &[(COMMIT, true), (PATH, true)],
        ),
        confirmation(
            CONFIRM_GET,
            "history.get-file.title",
            "history.get-file.question",
            "history.get-file.button",
            GET_CONFIRMED,
        ),
    ]
}

pub(super) const NOTIFICATIONS: [(&str, &str, Severity); 2] = [
    ("git.got-file", "outcomes.got-file", Severity::Information),
    (
        "git.file-outside",
        "outcomes.file-outside",
        Severity::Warning,
    ),
];

/// Whether `git status --porcelain -z` of a file says that the working file has something of its own: it differs from the
/// index, or git does not know it, also when the index has the file deleted and says so before. A file that is gone has
/// nothing to lose.
fn has_changes(status: &[u8]) -> bool {
    let mut entries = status.split(|byte| *byte == 0);
    while let Some(entry) = entries.next() {
        let [index, file, b' ', ..] = entry else {
            continue;
        };
        if !matches!(file, b' ' | b'D') {
            return true;
        }
        // The name before a rename is a field of its own.
        if matches!(index, b'R' | b'C') {
            entries.next();
        }
    }
    false
}

impl Git {
    /// Runs a command of [`OF_A_FILE`] with the file that the view has selected.
    pub(crate) async fn run_on_file(&self, command: &str, combined: Combined) {
        let Combined {
            file,
            oldest,
            newest,
            ..
        } = combined;
        if !can_run(command, &file) {
            return;
        }
        let (commit, newest) = (newest, newest.to_string());
        // The question is answered, and the history is read, in the repository that the window works with (G51).
        if matches!(command, GET | HISTORY)
            && !matches!(
                self.work_with_the_one_with(std::slice::from_ref(&newest))
                    .await,
                Ok(true)
            )
        {
            return;
        }
        let done = match command {
            OPEN_REVISION => self.open_diff(&DiffKey::at(&newest, file.path), true),
            GET => self.ask_to_get(newest, file.path).await,
            HISTORY => {
                self.log.ask_file(AskedFile {
                    path: file.path,
                    from: Some(commit),
                });
                self.host.tool_windows.show(WINDOW.into(), true)
            }
            _ => {
                let known = self.known_repository_with(Some(&newest)).await;
                let location = known.map(|(opened, _)| opened.location.clone());
                let in_project = |path: &str| location.as_ref()?.in_project(path);
                let Some(path) = in_project(&file.path) else {
                    self.tell(Told::new("git.file-outside").with(PATH, file.path));
                    return;
                };
                let key = match command {
                    COMPARE_BEFORE => {
                        let old_path = file.old_path.as_deref().and_then(in_project);
                        DiffKey::before_against_working(&oldest.to_string(), path, old_path)
                    }
                    _ => DiffKey::against_working(&newest, path),
                };
                self.open_diff(&key, true)
            }
        };
        // The window is asked to open a tab or a question: it says itself when it cannot.
        let _ = done;
    }

    /// The answer to the question; `None` for another command.
    pub(super) fn get_command(
        &self,
        command: &str,
        commit: &str,
        arguments: &[Argument],
    ) -> Option<Result<(), ApiError>> {
        let step = |path| Step::Get {
            commit: commit.to_owned(),
            path,
        };
        (command == GET_CONFIRMED)
            .then(|| self.step(step(text(arguments, PATH).unwrap_or_default())))
    }

    /// The working file is asked about when something of it is lost.
    pub(crate) async fn ask_to_get(&self, commit: String, path: String) -> Result<(), ApiError> {
        let step = Step::Get {
            commit: commit.clone(),
            path: path.clone(),
        };
        let operation = Operation::History(step.clone());
        if !self.host.project.is_trusted() {
            self.tell(self.failed(&Failure::untrusted(), &operation));
            return Ok(());
        }
        // What the editor has and the disk has not is lost too. A document that cannot be written stops the operation.
        let in_project = self.location().and_then(|it| it.in_project(&path));
        let open = self.host.documents.open_documents();
        if let Some(path) = in_project
            && open.iter().any(|document| document.path == path)
        {
            let _ = self.host.documents.save(vec![path]).await;
        }
        let status = [
            "status",
            "--porcelain",
            "-z",
            "--untracked-files=all",
            "--ignored",
            "--",
            path.as_str(),
        ];
        match self.read_git(&status).await {
            Ok(status) if has_changes(&status) => {
                let texts = words(&[(PATH, &path), (COMMIT, shown(&commit))]);
                let arguments = vec![Argument::new(COMMIT, commit), Argument::new(PATH, path)];
                let dialogs = &self.host.dialogs;
                dialogs.confirm(CONFIRM_GET.into(), texts, arguments)
            }
            Ok(_) => self.step(step),
            Err(failure) => {
                self.tell(self.failed(&failure, &operation));
                Ok(())
            }
        }
    }

    /// The working file becomes the one of the commit; the index stays as it is, so the change is seen as any other.
    pub(super) async fn get_file(
        &self,
        operation: &Operation,
        commit: &str,
        path: &str,
    ) -> Result<Told, Failure> {
        let source = format!("--source={commit}");
        let arguments = ["restore", source.as_str(), "--worktree", "--", path];
        let run = GitRun {
            environment: vec![("GIT_LITERAL_PATHSPECS".into(), "1".into())],
            ..GitRun::new(Access::Write, arguments)
        };
        self.run_git_as(operation, run).await?;
        Ok(Told::new("git.got-file")
            .with(PATH, path)
            .with(COMMIT, shown(commit)))
    }
}

/// What the status item says while the file is taken.
pub(super) fn progress(path: &str) -> Message {
    let name = path.rsplit('/').next().unwrap_or(path);
    Message::new("progress.get-file").with("name", name)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// G14, GT-113: what of a working file is lost: a change that is not in the index, a file that git does not know or
    /// ignores; not a file as it is in the index, and not a file that is gone.
    #[test]
    fn g14_gt113_what_a_file_loses() {
        for (status, is_lost) in [
            ("D  a.ts\0?? a.ts\0", true),
            ("R  a.ts\0 M old.ts\0", false),
            ("R  a.ts\0old.ts\0?? a.ts\0", true),
            ("", false),
            (" M a.ts\0", true),
            ("MM a.ts\0", true),
            ("M  a.ts\0", false),
            ("A  a.ts\0", false),
            (" D a.ts\0", false),
            ("?? a.ts\0", true),
            ("!! a.ts\0", true),
            ("UU a.ts\0", true),
        ] {
            assert_eq!(has_changes(status.as_bytes()), is_lost, "{status:?}");
        }
    }

    /// G14: a file that the commit deleted has nothing to open in it, one that it made nothing before it.
    #[test]
    fn g14_what_a_file_of_a_commit_can_do() {
        use ChangeKind::{Added, Copied, Deleted, Modified, Renamed};
        let commands = |kind| {
            let file = ChangedFile {
                kind,
                path: "a.ts".into(),
                old_path: None,
            };
            OF_A_FILE.map(|command| can_run(command, &file))
        };
        assert_eq!(commands(Modified), [true; 5]);
        assert_eq!(commands(Renamed), [true; 5]);
        assert_eq!(commands(Added), [true, false, true, true, true]);
        assert_eq!(commands(Copied), [true, false, true, true, true]);
        assert_eq!(commands(Deleted), [false, true, false, false, true]);
    }
}

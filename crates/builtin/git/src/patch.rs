//! Patches (G42, GT-66, GT-67, docs/decisions/0196).
//!
//! - `git.create-patch`, `git.copy-as-patch` are about the selected row of the window Commit, `git.create-patch-of-file` and
//!   `git.copy-patch-of-file` about the files of a menu, `git.create-patch-of-commit` and `git.copy-patch-of-commit` about
//!   the selected commit of the log: into a file, whose name is asked for, or onto the clipboard. Git writes the file, new
//!   files are in the patch too.
//! - `git.apply-patch` and `git.apply-patch-from-clipboard` read a patch ([`parse`]) and show its files in the window Commit
//!   with a flag each ([`applying`]); nothing is changed before the person presses Apply.
//!
//! What changes something is an operation of the queue ([`PatchOperation`]).

use webcyclone_plugin_api::{
    commands::{Argument, Command, Parameter},
    diagnostics::Severity,
    dialogs::TextPrompt,
    errors::ApiError,
    manifest::Contribution,
    notifications::Notification,
    texts::Message,
    values::ValueKind,
};

use crate::{
    Git,
    commit::{
        Change,
        commands::{IN_THE_COMMIT_TAB, lines, text},
    },
    failure::{Failure, Reason},
    history::ON_ONE_COMMIT,
    operations::{Operation, Told},
    repository::Head,
    run::{Access, GitRun},
};

pub mod applying;
pub mod parse;

use applying::Applying;

/// Of the selected row of the window Commit.
pub const CREATE: &str = "git.create-patch";
pub const COPY: &str = "git.copy-as-patch";
/// Of the selected commit of the log.
pub const CREATE_OF_COMMIT: &str = "git.create-patch-of-commit";
pub const COPY_OF_COMMIT: &str = "git.copy-patch-of-commit";
/// The answer of the field of the name.
pub const CREATE_AS: &str = "git.create-patch-as";
pub const APPLY: &str = "git.apply-patch";
pub const APPLY_FROM_CLIPBOARD: &str = "git.apply-patch-from-clipboard";
/// The answer of the field of the file.
pub const APPLY_FROM: &str = "git.apply-patch-from";
/// Of the files that are shown.
pub const APPLY_CHOSEN: &str = "git.apply-chosen-patch";
pub const CANCEL: &str = "git.cancel-patch";
pub const PREVIEW: &str = "git.preview-patched-file";

const NEW_NAME: &str = "git.patch-name";
const FILE: &str = "git.patch-file";

const TEXT: &str = "text";
const PATHS: &str = "paths";
const COMMIT: &str = "commit";
/// The selected commit of the log.
const ELEMENT: &str = "element";
/// The core says so of a file that is not there.
const NOT_FOUND: &str = "documents.not-found";

/// What a patch is made of.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Source {
    /// The changes of these files of the working tree against HEAD, by their paths in the repository.
    Files(Vec<String>),
    /// A commit against its parent, with its message.
    Commit(String),
}

/// What git does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PatchOperation {
    /// Into a file with an absolute path, else onto the clipboard.
    Create { of: Source, file: Option<String> },
    /// The text of a patch changes the files.
    Apply {
        text: String,
        strip: usize,
        reversed: bool,
        count: usize,
    },
}

impl PatchOperation {
    /// What the status item says while it runs.
    pub(crate) fn message(&self) -> Message {
        Message::new(match self {
            Self::Create { .. } => "progress.patch-create",
            Self::Apply { .. } => "progress.patch-apply",
        })
    }
}

const NOTIFICATIONS: [(&str, &str, Severity); 9] = [
    (
        "git.patch-created",
        "patch.outcomes.created",
        Severity::Information,
    ),
    (
        "git.patch-copied",
        "patch.outcomes.copied",
        Severity::Information,
    ),
    (
        "git.patch-empty",
        "patch.outcomes.empty",
        Severity::Information,
    ),
    (
        "git.patch-not-copied",
        "patch.outcomes.not-copied",
        Severity::Warning,
    ),
    (
        "git.not-a-patch",
        "patch.outcomes.not-a-patch",
        Severity::Warning,
    ),
    (
        "git.patch-applied",
        "patch.outcomes.applied",
        Severity::Information,
    ),
    (
        "git.patch-merged",
        "patch.outcomes.merged",
        Severity::Information,
    ),
    (
        "git.patch-conflict",
        "patch.outcomes.conflict",
        Severity::Warning,
    ),
    (
        "git.patch-does-not-fit",
        "patch.outcomes.does-not-fit",
        Severity::Warning,
    ),
];

pub(crate) fn contributions() -> Vec<Contribution> {
    let parameter = |name: &str, required| Parameter {
        name: name.into(),
        kind: ValueKind::Text,
        required,
    };
    let command = |id: &str, title_key: &str, condition: Option<&str>, parameters| {
        Contribution::from(Command {
            id: id.into(),
            title_key: title_key.into(),
            condition: condition.map(str::to_owned),
            parameters,
        })
    };
    let prompt = |id: &str, title_key: &str, placeholder_key: &str, command: &str| {
        Contribution::from(TextPrompt {
            id: id.into(),
            title_key: title_key.into(),
            placeholder_key: Some(placeholder_key.into()),
            command: command.into(),
        })
    };
    let in_the_window = Some(IN_THE_COMMIT_TAB);
    let mut contributions = vec![
        command(CREATE, "commands.create-patch", in_the_window, Vec::new()),
        command(COPY, "commands.copy-as-patch", in_the_window, Vec::new()),
        command(
            CREATE_OF_COMMIT,
            "commands.create-patch-of-commit",
            Some(ON_ONE_COMMIT),
            vec![parameter(ELEMENT, false)],
        ),
        command(
            COPY_OF_COMMIT,
            "commands.copy-patch-of-commit",
            Some(ON_ONE_COMMIT),
            vec![parameter(ELEMENT, false)],
        ),
        command(
            CREATE_AS,
            "commands.create-patch-as",
            None,
            vec![
                parameter(TEXT, true),
                parameter(PATHS, false),
                parameter(COMMIT, false),
            ],
        ),
        command(APPLY, "commands.apply-patch", None, Vec::new()),
        command(
            APPLY_FROM_CLIPBOARD,
            "commands.apply-patch-from-clipboard",
            None,
            Vec::new(),
        ),
        command(
            APPLY_FROM,
            "commands.apply-patch-from",
            None,
            vec![parameter(TEXT, true)],
        ),
        command(
            APPLY_CHOSEN,
            "commands.apply-chosen-patch",
            in_the_window,
            Vec::new(),
        ),
        command(CANCEL, "commands.cancel-patch", in_the_window, Vec::new()),
        command(
            PREVIEW,
            "commands.preview-patched-file",
            in_the_window,
            Vec::new(),
        ),
        prompt(
            NEW_NAME,
            "patch.name-title",
            "patch.name-placeholder",
            CREATE_AS,
        ),
        prompt(
            FILE,
            "patch.file-title",
            "patch.file-placeholder",
            APPLY_FROM,
        ),
    ];
    contributions.extend(NOTIFICATIONS.map(|(id, text_key, severity)| {
        Contribution::from(Notification {
            id: id.into(),
            severity,
            text_key: text_key.into(),
            actions: Vec::new(),
        })
    }));
    contributions
}

/// A name for a file: letters, digits and a few signs, with `-` for the rest.
fn file_name(words: &str) -> String {
    const LONGEST: usize = 60;
    let is_good = |sign: char| sign.is_alphanumeric() || matches!(sign, '.' | '_' | '-');
    let parts = words.split(|sign: char| !is_good(sign));
    let parts: Vec<&str> = parts.filter(|part| !part.is_empty()).collect();
    let name: String = parts.join("-").chars().take(LONGEST).collect();
    let name = name.trim_matches(['.', '-']);
    match name.is_empty() {
        true => "changes".to_owned(),
        false => name.to_owned(),
    }
}

/// The file of a patch says what it is: whoever runs the command makes no other file with it, such as one that a program
/// reads at its start.
fn with_an_extension(file: &str) -> String {
    let is_one = [".patch", ".diff"].iter().any(|end| file.ends_with(end));
    match is_one {
        true => file.to_owned(),
        false => format!("{file}.patch"),
    }
}

impl Git {
    /// Does a command of the patches; `None` for another command.
    pub(crate) async fn patch_command(
        &self,
        command: &str,
        args: &[Argument],
    ) -> Option<Result<(), ApiError>> {
        let own = [
            CREATE,
            COPY,
            CREATE_OF_COMMIT,
            COPY_OF_COMMIT,
            CREATE_AS,
            APPLY,
            APPLY_FROM_CLIPBOARD,
            APPLY_FROM,
            APPLY_CHOSEN,
            CANCEL,
            PREVIEW,
        ];
        if !own.contains(&command) {
            return None;
        }
        if !self.repository_now().await {
            return Some(self.say("git.no-repository-commit-window"));
        }
        let given = text(args, TEXT).unwrap_or_default().trim().to_owned();
        let commit = text(args, COMMIT).filter(|commit| !commit.is_empty());
        Some(match command {
            CREATE | COPY => {
                let changes = self.commit.lock().changes_at_cursor();
                self.patch_of_changes(changes, command == COPY).await
            }
            CREATE_OF_COMMIT | COPY_OF_COMMIT => {
                let named = match text(args, ELEMENT) {
                    Some(name) => self.commit_named(name).await,
                    None => None,
                };
                match named {
                    Some(id) => {
                        let copies = command == COPY_OF_COMMIT;
                        self.make_a_patch(Source::Commit(id), copies).await
                    }
                    None => self.say("git.no-commit-selected"),
                }
            }
            CREATE_AS => {
                let of = match commit {
                    Some(commit) => Source::Commit(commit),
                    None => Source::Files(lines(args, PATHS)),
                };
                self.create_a_patch_as(of, &given).await
            }
            APPLY => self.ask_for_a_patch(String::new(), None),
            APPLY_FROM => self.read_a_patch(given).await,
            APPLY_FROM_CLIPBOARD => {
                let text = self.host.clipboard.read_text().await;
                match text {
                    Ok(text) => self.show_a_patch(&text.unwrap_or_default()).await,
                    Err(error) => Err(error),
                }
            }
            APPLY_CHOSEN => self.apply_the_chosen(),
            CANCEL => {
                self.commit.set_patch(None);
                Ok(())
            }
            _ => self.preview_a_patched_file().await,
        })
    }

    /// The patch of some changes: into a file or onto the clipboard.
    pub(crate) async fn patch_of_changes(
        &self,
        changes: Vec<Change>,
        copies: bool,
    ) -> Result<(), ApiError> {
        let paths: Vec<String> = changes.iter().flat_map(Change::paths).collect();
        if paths.is_empty() {
            return self.say("git.patch-empty");
        }
        self.make_a_patch(Source::Files(paths), copies).await
    }

    async fn make_a_patch(&self, of: Source, copies: bool) -> Result<(), ApiError> {
        if copies {
            let copy = PatchOperation::Create { of, file: None };
            return self.enqueue(Operation::Patch(copy));
        }
        let name = match &of {
            Source::Files(paths) if paths.len() == 1 => {
                let path = paths[0].trim_end_matches('/');
                path.rsplit('/').next().unwrap_or(path).to_owned()
            }
            Source::Files(_) => match self.snapshot().map(|snapshot| snapshot.head) {
                Some(Head::Branch { name, .. } | Head::Unborn { name }) => name,
                _ => String::new(),
            },
            Source::Commit(id) => id.chars().take(8).collect(),
        };
        let root = self.host.project.root().await;
        let file = format!("{}/{}.patch", root.trim_end_matches('/'), file_name(&name));
        self.ask_for_the_name(&of, file, None)
    }

    fn ask_for_the_name(
        &self,
        of: &Source,
        file: String,
        error: Option<Message>,
    ) -> Result<(), ApiError> {
        let of = match of {
            Source::Files(paths) => Argument::new(PATHS, paths.join("\n")),
            Source::Commit(id) => Argument::new(COMMIT, id.as_str()),
        };
        let dialogs = &self.host.dialogs;
        dialogs.ask_text(NEW_NAME.into(), file, error, vec![of])
    }

    /// The person said where: a file that is there already is not written over.
    async fn create_a_patch_as(&self, of: Source, file: &str) -> Result<(), ApiError> {
        if file.is_empty() {
            return Ok(());
        }
        let file = self.absolute(&with_an_extension(file)).await;
        let is_there = match self.host.documents.read(file.clone()).await {
            Ok(_) => true,
            Err(error) => error.code != NOT_FOUND,
        };
        if is_there {
            return self.ask_for_the_name(&of, file, Some(Message::new("patch.is-there")));
        }
        let file = Some(file);
        self.enqueue(Operation::Patch(PatchOperation::Create { of, file }))
    }

    /// A path from the root of the project where it is not a whole one.
    async fn absolute(&self, path: &str) -> String {
        if path.starts_with('/') {
            return path.to_owned();
        }
        let root = self.host.project.root().await;
        format!("{}/{path}", root.trim_end_matches('/'))
    }

    fn ask_for_a_patch(&self, file: String, error: Option<Message>) -> Result<(), ApiError> {
        let dialogs = &self.host.dialogs;
        dialogs.ask_text(FILE.into(), file, error, Vec::new())
    }

    async fn read_a_patch(&self, file: String) -> Result<(), ApiError> {
        if file.is_empty() {
            return Ok(());
        }
        let path = self.in_project(&self.absolute(&file).await).await;
        match self.host.documents.read(path).await {
            Ok(text) => self.show_a_patch(&text).await,
            Err(error) => {
                let why = Message::new("patch.unreadable").with("reason", error.message);
                self.ask_for_a_patch(file, Some(why))
            }
        }
    }

    pub(crate) async fn patch_operate(
        &self,
        operation: &Operation,
        what: &PatchOperation,
    ) -> Option<Told> {
        let done = match what {
            PatchOperation::Create { of, file } => {
                self.write_a_patch(operation, of, file.as_deref()).await
            }
            PatchOperation::Apply {
                text,
                strip,
                reversed,
                count,
            } => {
                self.apply_a_patch(operation, text, *strip, *reversed, *count)
                    .await
            }
        };
        Some(done.unwrap_or_else(|failure| self.failed(&failure, operation)))
    }

    async fn write_a_patch(
        &self,
        operation: &Operation,
        of: &Source,
        file: Option<&str>,
    ) -> Result<Told, Failure> {
        let mut arguments: Vec<String> = match of {
            // This commit and no other: `-1` of a merge is the patch of the commit before it. `--root` is for the first
            // commit, whose range would be read as all that came after it.
            Source::Commit(id) => {
                let only = format!("{id}^!");
                ["format-patch", "--root", "--binary", "--stdout", &only]
                    .map(str::to_owned)
                    .to_vec()
            }
            Source::Files(paths) => {
                let tree = self.tree_of_files(operation, paths).await?;
                let diff = ["diff-tree", "-p", "--binary", "-M", "--no-color"];
                let diff = diff.into_iter().chain(["--no-ext-diff", "HEAD^{tree}"]);
                diff.map(str::to_owned).chain([tree]).collect()
            }
        };
        let read = GitRun::new(Access::Read, arguments.clone());
        let patch = self.run_git_as(operation, read).await?.stdout;
        // A merge has no patch of its own.
        if patch.is_empty() {
            return Ok(Told::new("git.patch-empty"));
        }
        let Some(file) = file else {
            // Other signs than the ones of Unicode would come back as others.
            let copied = match String::from_utf8(patch) {
                Ok(patch) => self.host.clipboard.write_text(patch).await,
                Err(_) => {
                    let told = Told::new("git.patch-not-copied");
                    return Ok(told.with("reason", "a changed file is not in UTF-8"));
                }
            };
            return Ok(match copied {
                Ok(()) => Told::new("git.patch-copied"),
                Err(error) => Told::new("git.patch-not-copied").with("reason", error.message),
            });
        };
        arguments.retain(|argument| argument != "--stdout");
        arguments.insert(1, format!("--output={file}"));
        self.run_git(operation, Access::Write, arguments).await?;
        Ok(Told::new("git.patch-created").with("file", file))
    }

    /// Git changes the files, or merges where the text around is another one by now: the patch says which text it was made
    /// for. A patch of a text that git does not have changes nothing.
    async fn apply_a_patch(
        &self,
        operation: &Operation,
        text: &str,
        strip: usize,
        reversed: bool,
        count: usize,
    ) -> Result<Told, Failure> {
        let run = |merges: bool| {
            let mut arguments = vec!["apply".to_owned(), format!("-p{strip}")];
            arguments.push("--whitespace=nowarn".into());
            arguments.extend(reversed.then(|| "--reverse".to_owned()));
            arguments.extend(merges.then(|| "--3way".to_owned()));
            arguments.push("-".into());
            GitRun::new(Access::Write, arguments).with_input(text)
        };
        let Err(refused) = self.run_git_as(operation, run(false)).await else {
            return Ok(Told::new("git.patch-applied").with("count", count.to_string()));
        };
        if matches!(refused.reason, Reason::Untrusted | Reason::Locked { .. }) {
            return Err(refused);
        }
        let paths: Vec<String> = parse::parse(text)
            .iter()
            .flat_map(|file| {
                let (before, after) = file.paths(strip, reversed);
                let paths = [before, after].into_iter().flatten();
                paths.map(str::to_owned).collect::<Vec<_>>()
            })
            .collect();
        match self.run_git_as(operation, run(true)).await {
            Ok(_) => {
                // The merge goes through the index: the person did not stage anything.
                let reset = crate::files::run_about(["reset", "-q"], &paths);
                self.run_git_as(operation, reset).await?;
                Ok(Told::new("git.patch-merged").with("count", count.to_string()))
            }
            Err(merged) => {
                let conflicts = self.unmerged_of(operation, &paths).await?;
                Ok(match conflicts.is_empty() {
                    false => Told::new("git.patch-conflict").with("files", conflicts.join(", ")),
                    true => {
                        let words = [&refused.text, &merged.text];
                        let words = words.into_iter().find(|text| !text.trim().is_empty());
                        let words = words.map(|text| text.trim().to_owned());
                        Told::new("git.patch-does-not-fit").with("git", words.unwrap_or_default())
                    }
                })
            }
        }
    }

    /// Which of these files have a conflict now.
    async fn unmerged_of(
        &self,
        operation: &Operation,
        paths: &[String],
    ) -> Result<Vec<String>, Failure> {
        let list = ["diff", "--name-only", "--diff-filter=U", "-z"].map(str::to_owned);
        let listed = self
            .run_git(operation, Access::Read, list.to_vec())
            .await?
            .stdout;
        let listed = String::from_utf8_lossy(&listed).into_owned();
        let conflicts = listed.split('\0').filter(|path| !path.is_empty());
        let ours = conflicts.filter(|path| paths.iter().any(|own| own == path));
        Ok(ours.map(str::to_owned).collect())
    }

    /// The files of a patch in the window Commit, to be chosen.
    async fn show_a_patch(&self, text: &str) -> Result<(), ApiError> {
        let files = parse::parse(text);
        if files.is_empty() {
            return self.say("git.not-a-patch");
        }
        let known = self.known_files().await;
        self.commit.set_patch(Some(Applying::of(files, known)));
        self.commit.ask_to_show(crate::commit::WindowTab::Commit);
        let windows = &self.host.tool_windows;
        windows.show(crate::commit::WINDOW.into(), true)
    }

    fn apply_the_chosen(&self) -> Result<(), ApiError> {
        let Some(applying) = self.commit.lock().patch.clone() else {
            return Ok(());
        };
        let count = applying.chosen().count();
        if count == 0 {
            return self.say("git.not-a-patch");
        }
        let text: String = applying.chosen().map(|file| file.text.as_str()).collect();
        self.commit.set_patch(None);
        self.enqueue(Operation::Patch(PatchOperation::Apply {
            text,
            strip: applying.strip(),
            reversed: applying.is_reversed(),
            count,
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// GT-66: the name of a branch or of a file gives the name of the patch.
    #[test]
    fn g42_gt66_the_name_of_a_patch() {
        for (words, name) in [
            ("feature/ABC-12 fix", "feature-ABC-12-fix"),
            ("a.ts", "a.ts"),
            ("..", "changes"),
            ("", "changes"),
            ("ветка: новая", "ветка-новая"),
        ] {
            assert_eq!(file_name(words), name, "{words}");
        }
        assert_eq!(file_name(&"x".repeat(200)).len(), 60);
        for (file, name) in [
            ("/a/b.patch", "/a/b.patch"),
            ("b.diff", "b.diff"),
            ("/home/.profile", "/home/.profile.patch"),
        ] {
            assert_eq!(with_an_extension(file), name);
        }
    }
}

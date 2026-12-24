//! What the window Project does with the files of the project (RS-13, UI-13, UI-23, docs/decisions/0147, 0174):
//! commands of the core, since a plugin writes no disk itself (AR-3) and the contract has no such function. A file or a
//! directory is made, copied, moved — renamed too —, moved to the Trash of the system after the question of a person
//! ([`question`]), shown in the Finder. Carried over from `crates/editor/src/files.rs` of `gpui-final`.
//!
//! Only inside the project, and never the root of the project: neither by `..` nor through a symbolic link of a directory
//! that leads out of it ([`stays_inside`]). Nothing is written over: a name that is there is `editor.exists`. The writes
//! go through the layer of the core (docs/decisions/0114): a refusal of the system is the card of the window, as for
//! every write, and a directory copied in part says what is there. The tabs of a file that moved stay open with its new
//! path and its text, changes that are not saved and the history of undo; the tabs of what was deleted close
//! ([`tabs`]).
//!
//! The ones that change or take away files that are there — move and delete — only a person runs
//! (`core::PERSON_ONLY_COMMANDS`).
//!
//! Open in Right Split of `gpui-final` is not here: the editors have no splits on Rune yet. It comes back with them
//! (S6, `webcyclone-23y.2.5`).

use std::{
    fmt, io,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, PoisonError},
};

use webcyclone_core::{
    Calls, ErrorCode, ProjectPaths, Runtime,
    api::{
        BoxFuture,
        commands::{Argument, Command, Parameter},
        errors::ApiError,
        manifest::Contribution,
        project::{ChangeKind, FileChange, ProjectEvent},
        values::{Value, ValueKind},
    },
    for_agent, is_for_agent, writes,
};

use super::{
    plugin::PATH,
    requests::{Asker, Request},
};
use crate::messages::Messages;

pub mod question;
pub(super) mod tabs;

/// Makes an empty file (`path`), with the directories above it, and opens it.
pub const CREATE_FILE: &str = "editor.create-file";
/// Makes a directory (`path`), with the ones above it.
pub const CREATE_DIRECTORY: &str = "editor.create-directory";
/// Copies a file or a directory with what it has (`path`) to a path of the project that is not there (`to`).
pub const COPY_FILE: &str = "editor.copy-file";
/// Moves a file or a directory (`path`) to a path of the project that is not there (`to`): a rename in its directory,
/// or Cut and Paste. Only a person runs it.
pub const MOVE_FILE: &str = "editor.move-file";
/// Asks the person whether to delete a file or a directory (`path`) and moves it to the Trash of the system. Only a
/// person runs it.
pub const DELETE_FILE: &str = "editor.delete-file";
/// Shows a file or a directory of the project (`path`) in the Finder.
pub const REVEAL_FILE: &str = "editor.reveal-file";

/// The argument with where a file goes.
pub const TO: &str = "to";

/// Shows a file in the Finder; the tests hear which one.
pub type Reveal = Arc<dyn Fn(&Path) -> Result<(), String> + Send + Sync>;

pub(super) fn contributions() -> Vec<Contribution> {
    let command = |id: &str, title_key: &str, parameters: &[&str]| {
        let parameters = parameters.iter().map(|name| Parameter {
            name: (*name).into(),
            kind: ValueKind::Text,
            required: true,
        });
        Command {
            id: id.into(),
            title_key: title_key.into(),
            condition: None,
            parameters: parameters.collect(),
        }
        .into()
    };
    // With required parameters: the project tree runs them with its rows, Find Action does not show them.
    vec![
        command(CREATE_FILE, "editor.commands.create_file", &[PATH]),
        command(
            CREATE_DIRECTORY,
            "editor.commands.create_directory",
            &[PATH],
        ),
        command(COPY_FILE, "editor.commands.copy_file", &[PATH, TO]),
        command(MOVE_FILE, "editor.commands.move_file", &[PATH, TO]),
        command(DELETE_FILE, "editor.commands.delete_file", &[PATH]),
        command(REVEAL_FILE, "editor.commands.reveal_file", &[PATH]),
    ]
}

/// The commands of the files, on the threads of the core.
#[derive(Clone)]
pub(super) struct Files {
    pub paths: Arc<ProjectPaths>,
    pub calls: Calls,
    pub runtime: Arc<dyn Runtime>,
    pub messages: Messages,
    pub asker: Asker,
    pub reveal: Option<Reveal>,
}

impl Files {
    /// Runs a command of this module: `None` for another one. [`CREATE_FILE`] gives the name of the file to open.
    pub(super) async fn run(
        &self,
        command: &str,
        args: &[Argument],
    ) -> Option<Result<Option<String>, ApiError>> {
        let path = text(args, PATH).unwrap_or_default();
        Some(match command {
            CREATE_FILE => self.create(command, path, false).await.map(Some),
            CREATE_DIRECTORY => self.create(command, path, true).await.map(|_| None),
            COPY_FILE | MOVE_FILE => {
                let to = text(args, TO).unwrap_or_default();
                let made = self.copy_or_move(command, path, to).await;
                self.told_to_the_person(made)
            }
            DELETE_FILE => {
                let asked = self.ask_to_delete(&path).await;
                self.told_to_the_person(asked)
            }
            REVEAL_FILE => {
                let shown = self.show(&path);
                self.told_to_the_person(shown)
            }
            _ => return None,
        })
    }

    /// What goes wrong is a card of the window as well: the project tree that runs these does not wait for them. The same
    /// words twice are one card.
    fn told_to_the_person(&self, done: Result<(), ApiError>) -> Result<Option<String>, ApiError> {
        match done {
            Ok(()) => Ok(None),
            Err(error) => {
                // A refusal of the process is the one card of the window already (docs/decisions/0114).
                if !writes::is_refused() {
                    self.messages.command_failed(error.clone());
                }
                Err(error)
            }
        }
    }

    /// Runs `work` to its end also when nobody waits for it any more: a write that the system refuses is tried for longer
    /// than a command may take, and what follows it — the tabs, the plugins — comes after it all the same.
    async fn to_the_end<T: Send + 'static>(
        &self,
        command: &str,
        work: BoxFuture<'static, Result<T, ApiError>>,
    ) -> Result<T, ApiError> {
        let (done, ended) = async_channel::bounded(1);
        let messages = self.messages.clone();
        let by_agent = is_for_agent();
        self.runtime.spawn(Box::pin(async move {
            let result = match by_agent {
                true => AsAnAgent(work).await,
                false => work.await,
            };
            if let Err(async_channel::SendError(Err(error))) = done.send(result).await
                && !writes::is_refused()
            {
                messages.command_failed(error);
            }
        }));
        ended.recv().await.unwrap_or_else(|_| {
            Err(ErrorCode::DocumentsNotOpen.error(
                format!("command {command}"),
                "the project is closed",
                "an open project",
                "open the project again",
            ))
        })
    }

    /// `editor.create-file` and `editor.create-directory` (UI-13). Returns the name of what was made.
    async fn create(
        &self,
        command: &str,
        path: String,
        is_directory: bool,
    ) -> Result<String, ApiError> {
        if path.is_empty() {
            return Err(ErrorCode::ProjectInvalidPath.error(
                format!("command {command}"),
                "there is no path",
                "the path of a file or a directory of the project to make",
                "pass the argument `path`",
            ));
        }
        let name = inside(&self.paths, command, &path)?;
        let file = self.paths.resolve(&name)?;
        stays_inside(&self.paths, command, &name, &file)?;
        if file.symlink_metadata().is_ok() {
            return Err(exists(command, &name, &file));
        }
        // The first of the names that is not there: what the listeners of the project hear was made.
        let names: Vec<&str> = name.split('/').collect();
        let made = (1..=names.len())
            .map(|count| names[..count].join("/"))
            .find(|prefix| {
                let path = self.paths.resolve(prefix);
                path.is_ok_and(|path| path.symlink_metadata().is_err())
            })
            .unwrap_or_else(|| name.clone());
        let (paths, calls) = (self.paths.clone(), self.calls.clone());
        let place = command.to_owned();
        let work = async move {
            let (target, guard) = (file.clone(), paths.clone());
            let written = writes::write(
                &file,
                writes::Place::Project,
                writes::Kind::Whole,
                writes::Patience::Again,
                None,
                // Each try tells the layer of the writes how it ended: a refusal of the process is tried again and is the
                // one card of the window (docs/decisions/0114, 0147).
                move || {
                    is_inside(&guard, &target)?;
                    let made = match (is_directory, target.parent()) {
                        (true, _) => writes::create_dir_all(&target, None),
                        (false, None) => writes::create_new(&target).map(drop),
                        (false, Some(parent)) => writes::create_dir_all(parent, None)
                            .and_then(|()| writes::create_new(&target).map(drop)),
                    };
                    told(&target, made)
                },
            );
            written.await.map_err(|error| match error.kind() {
                io::ErrorKind::AlreadyExists => exists(&place, &name, &file),
                _ => unwritable(&place, &name, &file, &error),
            })?;
            // Without waiting for the watch of the disk, which a project may not have.
            calls.project_event(ProjectEvent::FilesChanged(vec![FileChange {
                path: made,
                kind: ChangeKind::Created,
            }]));
            Ok(name)
        };
        self.to_the_end(command, Box::pin(work)).await
    }

    /// `editor.copy-file` and `editor.move-file` (UI-23): the listeners of the project hear what came and went without
    /// waiting for the watch of the disk; the tabs of what moved follow it.
    async fn copy_or_move(&self, command: &str, path: String, to: String) -> Result<(), ApiError> {
        let is_move = command == MOVE_FILE;
        let found = existing(&self.paths, command, &path)?;
        let (name, file) = target(&self.paths, command, &found, &to)?;
        let place = format!("command {command}");
        // A tab whose file went away has the text of the person under this name: a tab that moves does not take it. The one
        // of a copy hears of the new file from the watch of the disk, and asks the person.
        let of_the_target = |answer| Request::IsOpen {
            name: name.clone(),
            answer,
        };
        if is_move && self.asker.ask(&place, of_the_target).await? {
            return Err(open_without_a_file(command, &name));
        }
        let (paths, calls, asker) = (self.paths.clone(), self.calls.clone(), self.asker.clone());
        let command = command.to_owned();
        let work = async move {
            match is_move {
                true => move_one(&paths, &command, &found, &name, &file).await?,
                false => copy_all(&paths, &command, &found, &name, &file).await?,
            }
            let mut changes = vec![FileChange {
                path: name.clone(),
                kind: ChangeKind::Created,
            }];
            if !is_move {
                calls.project_event(ProjectEvent::FilesChanged(changes));
                return Ok(());
            }
            changes.push(FileChange {
                path: found.name.clone(),
                kind: ChangeKind::Deleted,
            });
            let moved = |answer| Request::Moved {
                from: found.name.clone(),
                to: name.clone(),
                answer,
            };
            // The tabs first: the plugins hear of the files with the documents under their new names. A window that is
            // closed has no tabs to follow.
            let _ = asker.ask(&place, moved).await;
            calls.project_event(ProjectEvent::FilesChanged(changes));
            Ok(())
        };
        self.to_the_end(if is_move { MOVE_FILE } else { COPY_FILE }, Box::pin(work))
            .await
    }

    /// `editor.delete-file`: the window asks the person; the command ends when the question is there.
    async fn ask_to_delete(&self, path: &str) -> Result<(), ApiError> {
        let found = existing(&self.paths, DELETE_FILE, path)?;
        let ask = |answer| Request::AskToDelete { found, answer };
        self.asker.ask(&format!("command {DELETE_FILE}"), ask).await
    }

    /// `editor.reveal-file`: the root too, whose row is the directory of the project. The system is asked on this thread
    /// of the core.
    fn show(&self, path: &str) -> Result<(), ApiError> {
        let name = self.paths.name(path)?;
        if Path::new(&name).is_absolute() {
            return Err(outside(REVEAL_FILE, path));
        }
        let file = self.paths.resolve(&name)?;
        if file.symlink_metadata().is_err() {
            return Err(not_found(REVEAL_FILE, &name));
        }
        if !name.is_empty() {
            stays_inside(&self.paths, REVEAL_FILE, &name, &file)?;
        }
        let shown = match &self.reveal {
            Some(reveal) => reveal(&file),
            None => webcyclone_core::reveal_with_the_system(&file, Some(self.paths.root())),
        };
        shown.map_err(|why| {
            ErrorCode::SystemCannotOpen.error(
                place(REVEAL_FILE, &name),
                format!("the file manager did not show it: {why}"),
                "a system with a file manager",
                "copy its path and open it yourself",
            )
        })
    }
}

/// A future whose steps are a part of a call of an agent (docs/decisions/0102): the mark of the thread does not come to a
/// task by itself.
struct AsAnAgent<T>(BoxFuture<'static, T>);

impl<T> Future for AsAnAgent<T> {
    type Output = T;

    fn poll(
        mut self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<T> {
        for_agent(|| self.0.as_mut().poll(cx))
    }
}

/// The text of an argument.
fn text(args: &[Argument], name: &str) -> Option<String> {
    args.iter().find_map(|argument| match &argument.value {
        Value::Text(text) if argument.name == name => Some(text.clone()),
        _ => None,
    })
}

/// A file or a directory of the project that is there.
#[derive(Clone, Debug)]
pub struct Found {
    /// From the root of the project.
    pub name: String,
    pub file: PathBuf,
    pub is_directory: bool,
}

fn place(command: &str, name: &str) -> String {
    format!("command {command}, path {name}")
}

fn outside(command: &str, path: &str) -> ApiError {
    ErrorCode::ProjectOutsideRoot.error(
        place(command, path),
        "the path is not in the project",
        "a path relative to the root of the project",
        "pass the path of something inside the project",
    )
}

fn not_found(command: &str, name: &str) -> ApiError {
    ErrorCode::ProjectNotFound.error(
        place(command, name),
        "the project has no file or directory with this path",
        "the path of a file or a directory the project has",
        "read the directory again: it may have gone meanwhile",
    )
}

/// The name of a path of the project, not the root: the commands act inside the project only.
fn inside(paths: &ProjectPaths, command: &str, path: &str) -> Result<String, ApiError> {
    let name = paths.name(path)?;
    if Path::new(&name).is_absolute() {
        return Err(outside(command, path));
    }
    if name.is_empty() {
        return Err(ErrorCode::EditorProjectRoot.error(
            place(command, path),
            "the root of the project is not moved, renamed, deleted or copied",
            "the path of a file or a directory inside the project",
            "pass the path of something inside the project",
        ));
    }
    Ok(name)
}

/// The directory of a path is out of the project: a symbolic link leads there.
#[derive(Debug)]
struct LeadsOut(PathBuf);

impl fmt::Display for LeadsOut {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let to = self.0.display();
        write!(f, "its directory is a link to {to}, out of the project")
    }
}

impl std::error::Error for LeadsOut {}

/// Whether the directory of `file`, or the nearest one above it that is there, is in the project by its real path. The
/// last name of the path may be a link itself: it is moved, copied and deleted as a link, not as what it leads to.
fn is_inside(paths: &ProjectPaths, file: &Path) -> io::Result<()> {
    let real_root = match paths.real_root() {
        Some(real) => real.to_owned(),
        None => paths.root().canonicalize()?,
    };
    for directory in file.ancestors().skip(1) {
        // A link that leads nowhere is there too: what it would lead to is not known.
        if directory.symlink_metadata().is_err() {
            continue;
        }
        let real = directory.canonicalize()?;
        return match real.starts_with(&real_root) {
            true => Ok(()),
            false => Err(io::Error::other(LeadsOut(real))),
        };
    }
    Ok(())
}

/// What is copied cannot be read by its permissions: no refusal of a write, which another try or a new start of the
/// program would help (docs/decisions/0114).
#[derive(Debug)]
struct Unreadable {
    file: PathBuf,
    error: io::Error,
}

impl fmt::Display for Unreadable {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "`{}` cannot be read: {}",
            self.file.display(),
            self.error
        )
    }
}

impl std::error::Error for Unreadable {}

/// Opens a file to copy it.
fn open_to_copy(file: &Path) -> io::Result<std::fs::File> {
    std::fs::File::open(file).map_err(|error| match error.kind() {
        // EPERM is what a program that protects the machine answers while it decides: it is tried again.
        io::ErrorKind::PermissionDenied if error.raw_os_error() != Some(1) => {
            io::Error::other(Unreadable {
                file: file.to_owned(),
                error,
            })
        }
        _ => error,
    })
}

fn leads_out(error: &io::Error) -> Option<&LeadsOut> {
    error.get_ref()?.downcast_ref()
}

/// [`is_inside`] as the error of a command.
fn stays_inside(
    paths: &ProjectPaths,
    command: &str,
    name: &str,
    file: &Path,
) -> Result<(), ApiError> {
    is_inside(paths, file).map_err(|error| unwritable(command, name, file, &error))
}

/// The file or the directory of `path`, which must be there.
fn existing(paths: &ProjectPaths, command: &str, path: &str) -> Result<Found, ApiError> {
    let name = inside(paths, command, path)?;
    let file = paths.resolve(&name)?;
    let Ok(metadata) = file.symlink_metadata() else {
        return Err(not_found(command, &name));
    };
    stays_inside(paths, command, &name, &file)?;
    Ok(Found {
        name,
        file,
        is_directory: metadata.is_dir(),
    })
}

/// Where `found` goes: a path of the project that is not there, in a directory that is, and not inside `found`.
fn target(
    paths: &ProjectPaths,
    command: &str,
    found: &Found,
    to: &str,
) -> Result<(String, PathBuf), ApiError> {
    let name = inside(paths, command, to)?;
    if tabs::is_in(&name, &found.name) {
        return Err(ErrorCode::EditorIntoItself.error(
            place(command, &found.name),
            format!("`{name}` is in `{}` itself", found.name),
            "a place outside of the directory",
            "choose another place",
        ));
    }
    let file = paths.resolve(&name)?;
    if file.symlink_metadata().is_ok() {
        return Err(exists(command, &name, &file));
    }
    if !file.parent().is_some_and(Path::is_dir) {
        return Err(ErrorCode::ProjectNotFound.error(
            place(command, &name),
            "the directory where it goes is not there",
            "a path in a directory the project has",
            "make the directory first, or choose another place",
        ));
    }
    stays_inside(paths, command, &name, &file)?;
    Ok((name, file))
}

fn exists(command: &str, name: &str, file: &Path) -> ApiError {
    let what = match file.is_dir() {
        true => "a directory",
        false => "a file",
    };
    ErrorCode::EditorExists.error(
        place(command, name),
        format!("the project has {what} with this path: nothing is written over"),
        "the path of nothing in the project",
        "choose another name",
    )
}

/// The file of an open document is gone, its text is in the tab.
fn open_without_a_file(command: &str, name: &str) -> ApiError {
    ErrorCode::EditorExists.error(
        place(command, name),
        "a document with this path is open, though its file is not on the disk: its text would be lost",
        "the path of nothing in the project",
        "save or close that document first, or choose another name",
    )
}

/// Tells the layer of the writes how a try ended (docs/decisions/0047, 0114): a refusal of this process is tried again
/// and is the card of the window when the tries end.
fn told<T>(file: &Path, tried: io::Result<T>) -> io::Result<T> {
    match tried {
        Ok(value) => {
            writes::wrote(writes::Place::Project);
            Ok(value)
        }
        Err(error) => Err(writes::failed_to_write(writes::Place::Project, file, error)),
    }
}

/// What a write that failed says.
fn unwritable(command: &str, name: &str, file: &Path, error: &io::Error) -> ApiError {
    if let Some(out) = leads_out(error) {
        return ErrorCode::ProjectOutsideRoot.error(
            place(command, name),
            format!("the path leads out of the project: {out}"),
            "a path whose directories are in the project",
            "do it in the directory that the link leads to, with another program",
        );
    }
    let failure =
        writes::Failure::found_in(error).unwrap_or_else(|| writes::Failure::of(error, file));
    ErrorCode::DocumentsUnwritable.error(
        place(command, name),
        format!("it cannot be written: {error}"),
        "a path in a directory the user may write to",
        failure.fix(),
    )
}

/// One step of the system: what another process put at the new path meanwhile is never replaced.
async fn move_one(
    paths: &Arc<ProjectPaths>,
    command: &str,
    found: &Found,
    name: &str,
    file: &Path,
) -> Result<(), ApiError> {
    let (from, to, guard) = (found.file.clone(), file.to_owned(), paths.clone());
    let moved = writes::write(
        file,
        writes::Place::Project,
        writes::Kind::Whole,
        writes::Patience::Again,
        None,
        move || {
            is_inside(&guard, &from)?;
            is_inside(&guard, &to)?;
            told(&to, writes::rename_no_replace(&from, &to))
        },
    );
    moved.await.map_err(|error| match error.kind() {
        io::ErrorKind::AlreadyExists => exists(command, name, file),
        _ => unwritable(command, name, file, &error),
    })
}

/// What a copy of a directory makes, in order: the directories before what they have.
#[derive(Clone)]
enum Step {
    Directory(PathBuf),
    File(PathBuf),
    Link(PathBuf, PathBuf),
}

impl Step {
    /// From what is copied; empty for itself.
    fn relative(&self) -> &Path {
        match self {
            Self::Directory(relative) | Self::File(relative) | Self::Link(relative, _) => relative,
        }
    }
}

/// How far a copy came: a try that the system refused goes on from there (docs/decisions/0114).
#[derive(Default)]
struct Copying {
    steps: Option<Vec<Step>>,
    done: usize,
}

/// A file, or a directory with what it has; links are copied as links. A directory copied in part stays, and the
/// error says how much of it is there.
async fn copy_all(
    paths: &Arc<ProjectPaths>,
    command: &str,
    found: &Found,
    name: &str,
    file: &Path,
) -> Result<(), ApiError> {
    let copying = Arc::new(Mutex::new(Copying::default()));
    let (from, to, guard) = (found.file.clone(), file.to_owned(), paths.clone());
    let progress = copying.clone();
    let copied = writes::write(
        file,
        writes::Place::Project,
        writes::Kind::Whole,
        writes::Patience::Again,
        None,
        move || {
            is_inside(&guard, &from)?;
            is_inside(&guard, &to)?;
            let mut copying = progress.lock().unwrap_or_else(PoisonError::into_inner);
            if copying.steps.is_none() {
                copying.steps = Some(steps(&from)?);
            }
            let steps = copying.steps.clone().unwrap_or_default();
            for step in &steps[copying.done..] {
                let made = under(&to, step.relative());
                told(&made, copy_step(&from, &made, step))?;
                copying.done += 1;
            }
            Ok(())
        },
    );
    copied.await.map_err(|error| {
        let copying = copying.lock().unwrap_or_else(PoisonError::into_inner);
        let total = copying.steps.as_ref().map_or(0, Vec::len);
        match (copying.done, error.kind()) {
            (0, io::ErrorKind::AlreadyExists) => exists(command, name, file),
            (0, _) => unwritable(command, name, file, &error),
            (done, _) => ErrorCode::EditorPartlyDone.error(
                place(command, name),
                format!(
                    "{done} of the {total} files and directories of `{}` are copied to `{name}`, the rest is not: \
                     {error}",
                    found.name
                ),
                "a copy of the whole directory",
                "look at what is there, delete what is not needed and copy again",
            ),
        }
    })
}

/// `relative` of `path`, or `path` itself: `join` of the empty path would add a separator, and a file is then a directory
/// to the system.
fn under(path: &Path, relative: &Path) -> PathBuf {
    match relative.as_os_str().is_empty() {
        true => path.to_owned(),
        false => path.join(relative),
    }
}

/// The steps of a copy of `from`: itself, then what it has, a directory before what is in it.
fn steps(from: &Path) -> io::Result<Vec<Step>> {
    let mut steps = Vec::new();
    let mut waiting = vec![PathBuf::new()];
    while let Some(relative) = waiting.pop() {
        let path = under(from, &relative);
        let metadata = path.symlink_metadata()?;
        if metadata.is_symlink() {
            steps.push(Step::Link(relative, std::fs::read_link(&path)?));
        } else if metadata.is_dir() {
            let mut entries: Vec<_> = std::fs::read_dir(&path)?
                .map(|entry| entry.map(|entry| relative.join(entry.file_name())))
                .collect::<io::Result<_>>()?;
            entries.sort();
            entries.reverse();
            steps.push(Step::Directory(relative));
            waiting.extend(entries);
        } else {
            steps.push(Step::File(relative));
        }
    }
    Ok(steps)
}

/// Makes `made`, the copy of a step of `from`.
fn copy_step(from: &Path, made: &Path, step: &Step) -> io::Result<()> {
    let source = under(from, step.relative());
    match step {
        // What another program made there meanwhile is not mixed with the copy.
        Step::Directory(relative) if relative.as_os_str().is_empty() && made.exists() => {
            Err(io::ErrorKind::AlreadyExists.into())
        }
        // Made in a try before this one.
        Step::Directory(_) if made.is_dir() => Ok(()),
        Step::Directory(_) => writes::create_dir_all(made, None).and_then(|()| {
            let mode = std::fs::metadata(&source)?.permissions();
            std::fs::set_permissions(made, mode)
        }),
        Step::File(_) => {
            let mut reading = open_to_copy(&source)?;
            let mut writing = writes::create_new(made)?;
            let copied = io::copy(&mut reading, &mut writing)
                .and_then(|_| writing.sync_all())
                .and_then(|()| std::fs::set_permissions(made, reading.metadata()?.permissions()));
            if copied.is_err() {
                // Not a copy: the next try makes it again.
                drop(writing);
                let _ = std::fs::remove_file(made);
            }
            copied
        }
        #[cfg(unix)]
        Step::Link(_, target) => writes::symlink(target, made),
        #[cfg(not(unix))]
        Step::Link(relative, _) => Err(io::Error::new(
            io::ErrorKind::Unsupported,
            format!("`{}` is a link", relative.display()),
        )),
    }
}

/// Moves what the person agreed to delete to the Trash of the system: the end of the write, and the error the person
/// reads; `None` for a refusal of the process, which is the one card of the window already (docs/decisions/0114).
pub(super) async fn to_the_trash(
    paths: Arc<ProjectPaths>,
    found: &Found,
) -> Result<(), Option<ApiError>> {
    let file = found.file.clone();
    let trashed = writes::write(
        &found.file,
        writes::Place::Project,
        writes::Kind::Whole,
        writes::Patience::Again,
        None,
        move || {
            is_inside(&paths, &file)?;
            told(&file, writes::trash(&file))
        },
    );
    trashed.await.map_err(|error| {
        if writes::is_refused() {
            return None;
        }
        let is_refusal =
            writes::Failure::found_in(&error) == Some(writes::Failure::RefusedToProcess);
        if is_refusal || leads_out(&error).is_some() {
            return Some(unwritable(DELETE_FILE, &found.name, &found.file, &error));
        }
        Some(ErrorCode::EditorNotTrashed.error(
            place(DELETE_FILE, &found.name),
            format!("it did not go to the Trash, so it is where it was: {error}"),
            "a file or a directory on a disk with the Trash of the system",
            "delete it in the Finder",
        ))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rs13_ui23_a_copy_makes_a_directory_before_what_it_has() {
        let dir = tempfile::tempdir().unwrap();
        let from = dir.path().join("a");
        std::fs::create_dir_all(from.join("b")).unwrap();
        std::fs::write(from.join("b/c.ts"), "c").unwrap();
        std::fs::write(from.join("d.ts"), "d").unwrap();
        let steps = steps(&from).unwrap();
        let shown = steps.iter().map(|step| {
            let kind = match step {
                Step::Directory(_) => "dir",
                Step::File(_) => "file",
                Step::Link(..) => "link",
            };
            format!("{kind} {}", step.relative().display())
        });
        let shown: Vec<String> = shown.collect();
        assert_eq!(shown, ["dir ", "dir b", "file b/c.ts", "file d.ts"]);
    }
}

//! What the window Project does with the files of the project (UI-23, docs/decisions/0147): commands of the core, as
//! `editor.create-file` is, since a plugin writes no disk itself (AR-3) and the contract has no such function. A file
//! or a directory is copied, moved — renamed too —, moved to the Trash of the system after the question of a person,
//! shown in the Finder, opened in a split on the right.
//!
//! Only inside the project, and never the root of the project. Nothing is written over: a name that is there is
//! `editor.exists`. The writes go through the layer of the core (docs/decisions/0114): a refusal of the system is the
//! card of the window, as for every write, and a directory copied in part says what is there. The tabs of a file that
//! moved stay open with its new path and its text, changes that are not saved and the history of undo; the tabs of
//! what was deleted close.
//!
//! The ones that change or take away files that are there — move and delete — only a person runs
//! (`core::PERSON_ONLY_COMMANDS`, decision 39 of docs/plans/stage-6a.md).

use std::{
    io,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, PoisonError},
};

use gpui_kit::{
    Context, Entity, InteractiveElement as _, ParentElement as _, SharedString,
    StatefulInteractiveElement as _, Styled as _, TestSupportExt as _, Window,
    component::{
        WindowExt as _,
        button::{Button, ButtonVariants as _},
        dialog::DialogFooter,
    },
    div,
};
use rust_i18n::t;
use webcyclone_core::{
    ErrorCode, ProjectPaths,
    api::{
        commands::{Argument, Command, Parameter},
        errors::ApiError,
        manifest::Contribution,
        project::{ChangeKind, FileChange, ProjectEvent},
        values::{Value, ValueKind},
    },
    writes,
};

use crate::{document::Document, tabs::EditorTabs};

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
/// Opens a file (`path`) in a split on the right of the editor in front.
pub const OPEN_IN_RIGHT_SPLIT: &str = "editor.open-in-right-split";

/// The argument with where a file goes.
pub(crate) const TO: &str = "to";
const PATH: &str = crate::plugin::PATH;

/// Element ids of the question of Delete: its title, what it says and its buttons.
pub const DELETE_QUESTION_ID: &str = "delete-question";
pub const DELETE_DETAIL_ID: &str = "delete-detail";
pub const DELETE_ID: &str = "delete-confirm";
pub const KEEP_ID: &str = "delete-cancel";

pub(crate) fn contributions() -> Vec<Contribution> {
    let parameter = |name: &str| Parameter {
        name: name.into(),
        kind: ValueKind::Text,
        required: true,
    };
    let command = |id: &str, title_key: &str, parameters: Vec<Parameter>| {
        Command {
            id: id.into(),
            title_key: title_key.into(),
            condition: None,
            parameters,
        }
        .into()
    };
    // With required parameters: the project tree runs them with its nodes, Find Action does not show them.
    vec![
        command(
            COPY_FILE,
            "commands.copy_file",
            vec![parameter(PATH), parameter(TO)],
        ),
        command(
            MOVE_FILE,
            "commands.move_file",
            vec![parameter(PATH), parameter(TO)],
        ),
        command(DELETE_FILE, "commands.delete_file", vec![parameter(PATH)]),
        command(REVEAL_FILE, "commands.reveal_file", vec![parameter(PATH)]),
        command(
            OPEN_IN_RIGHT_SPLIT,
            "commands.open_in_right_split",
            vec![parameter(PATH)],
        ),
    ]
}

/// The text of an argument.
pub(crate) fn text(args: &[Argument], name: &str) -> Option<String> {
    args.iter().find_map(|argument| match &argument.value {
        Value::Text(text) if argument.name == name => Some(text.clone()),
        _ => None,
    })
}

/// A file or a directory of the project that is there.
pub(crate) struct Found {
    /// From the root of the project.
    pub(crate) name: String,
    pub(crate) file: PathBuf,
    pub(crate) is_directory: bool,
}

fn place(command: &str, name: &str) -> String {
    format!("command {command}, path {name}")
}

/// The name of a path of the project, not the root: the commands act inside the project only.
fn inside(paths: &ProjectPaths, command: &str, path: &str) -> Result<String, ApiError> {
    let name = paths.name(path)?;
    if Path::new(&name).is_absolute() {
        return Err(ErrorCode::ProjectOutsideRoot.error(
            place(command, path),
            "the path is not in the project",
            "a path relative to the root of the project",
            "pass the path of something inside the project",
        ));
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

/// The file or the directory of `path`, which must be there.
pub(crate) fn existing(paths: &ProjectPaths, command: &str, path: &str) -> Result<Found, ApiError> {
    let name = inside(paths, command, path)?;
    let file = paths.resolve(&name)?;
    let Ok(metadata) = file.symlink_metadata() else {
        return Err(ErrorCode::ProjectNotFound.error(
            place(command, &name),
            "the project has no file or directory with this path",
            "the path of a file or a directory the project has",
            "read the directory again: it may have gone meanwhile",
        ));
    };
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
    if name == found.name || name.starts_with(&format!("{}/", found.name)) {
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
    let directory = file.parent().filter(|directory| directory.is_dir());
    if directory.is_none() {
        return Err(ErrorCode::ProjectNotFound.error(
            place(command, &name),
            "the directory where it goes is not there",
            "a path in a directory the project has",
            "make the directory first, or choose another place",
        ));
    }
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

/// Tells the layer of the writes how a try ended (docs/decisions/0047, 0114): a refusal of this process is tried again
/// and is the card of the window when the tries end.
pub(crate) fn told<T>(file: &Path, tried: io::Result<T>) -> io::Result<T> {
    match tried {
        Ok(value) => {
            writes::wrote(writes::Place::Project);
            Ok(value)
        }
        Err(error) => Err(writes::failed_to_write(writes::Place::Project, file, error)),
    }
}

/// What a write that failed says, as `editor.create-file` does.
fn unwritable(command: &str, name: &str, file: &Path, error: &io::Error) -> ApiError {
    let failure =
        writes::Failure::found_in(error).unwrap_or_else(|| writes::Failure::of(error, file));
    ErrorCode::DocumentsUnwritable.error(
        place(command, name),
        format!("it cannot be written: {error}"),
        "a path in a directory the user may write to",
        failure.fix(),
    )
}

/// `editor.copy-file` and `editor.move-file`: the listeners of the project hear what came and went without waiting
/// for the watch of the disk; the tabs of what moved follow it. `moved` is told on the main thread.
pub(crate) async fn copy_or_move(
    paths: &ProjectPaths,
    calls: &webcyclone_core::Calls,
    command: &str,
    args: &[Argument],
    moving: bool,
) -> Result<Option<(String, String)>, ApiError> {
    let path = text(args, PATH).unwrap_or_default();
    let to = text(args, TO).unwrap_or_default();
    let found = existing(paths, command, &path)?;
    let (name, file) = target(paths, command, &found, &to)?;
    match moving {
        true => move_one(command, &found, &name, &file).await?,
        false => copy_all(command, &found, &name, &file).await?,
    }
    let mut changes = vec![FileChange {
        path: name.clone(),
        kind: ChangeKind::Created,
    }];
    if moving {
        changes.push(FileChange {
            path: found.name.clone(),
            kind: ChangeKind::Deleted,
        });
    }
    calls.project_event(ProjectEvent::FilesChanged(changes));
    Ok(moving.then_some((found.name, name)))
}

/// One step of the system: what another process put at `to` meanwhile is never replaced.
async fn move_one(command: &str, found: &Found, name: &str, file: &Path) -> Result<(), ApiError> {
    let (from, to) = (found.file.clone(), file.to_owned());
    let moved = writes::write(
        file,
        writes::Place::Project,
        writes::Kind::Whole,
        writes::Patience::Again,
        None,
        move || told(&to, writes::rename_no_replace(&from, &to)),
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

/// How far a copy came: a try that the system refused goes on from there (docs/decisions/0114).
#[derive(Default)]
struct Copying {
    steps: Option<Vec<Step>>,
    done: usize,
}

/// A file, or a directory with what it has; links are copied as links. A directory copied in part stays, and the
/// error says how much of it is there.
async fn copy_all(command: &str, found: &Found, name: &str, file: &Path) -> Result<(), ApiError> {
    let copying = Arc::new(Mutex::new(Copying::default()));
    let (from, to) = (found.file.clone(), file.to_owned());
    let progress = copying.clone();
    let copied = writes::write(
        file,
        writes::Place::Project,
        writes::Kind::Whole,
        writes::Patience::Again,
        None,
        move || {
            let mut copying = progress.lock().unwrap_or_else(PoisonError::into_inner);
            if copying.steps.is_none() {
                copying.steps = Some(steps(&from)?);
            }
            let steps = copying.steps.clone().unwrap_or_default();
            for step in &steps[copying.done..] {
                let made = match step {
                    Step::Directory(relative) | Step::File(relative) | Step::Link(relative, _)
                        if !relative.as_os_str().is_empty() =>
                    {
                        to.join(relative)
                    }
                    _ => to.clone(),
                };
                told(&made, copy_step(&from, &to, step))?;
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

/// The steps of a copy of `from`: itself, then what it has, a directory before what is in it.
fn steps(from: &Path) -> io::Result<Vec<Step>> {
    let mut steps = Vec::new();
    let mut waiting = vec![PathBuf::new()];
    while let Some(relative) = waiting.pop() {
        let path = match relative.as_os_str().is_empty() {
            true => from.to_owned(),
            false => from.join(&relative),
        };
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

fn copy_step(from: &Path, to: &Path, step: &Step) -> io::Result<()> {
    // `join` of the empty path would add a separator: a file is then a directory to the system.
    let at = |relative: &Path| match relative.as_os_str().is_empty() {
        true => to.to_owned(),
        false => to.join(relative),
    };
    let of = |relative: &Path| match relative.as_os_str().is_empty() {
        true => from.to_owned(),
        false => from.join(relative),
    };
    match step {
        Step::Directory(relative) => {
            let made = at(relative);
            match made.is_dir() && !relative.as_os_str().is_empty() {
                // Made in a try before this one.
                true => Ok(()),
                false => writes::create_dir_all(&made, None).and_then(|()| {
                    let mode = std::fs::metadata(of(relative))?.permissions();
                    std::fs::set_permissions(&made, mode)
                }),
            }
        }
        Step::File(relative) => {
            let source = of(relative);
            let made = at(relative);
            let mut reading = std::fs::File::open(&source)?;
            let mut writing = writes::create_new(&made)?;
            let copied = io::copy(&mut reading, &mut writing)
                .and_then(|_| writing.sync_all())
                .and_then(|()| std::fs::set_permissions(&made, reading.metadata()?.permissions()));
            if copied.is_err() {
                // Not a copy: the next try makes it again.
                drop(writing);
                let _ = std::fs::remove_file(&made);
            }
            copied
        }
        #[cfg(unix)]
        Step::Link(relative, target) => writes::symlink(target, &at(relative)),
        #[cfg(not(unix))]
        Step::Link(relative, _) => Err(io::Error::new(
            io::ErrorKind::Unsupported,
            format!("`{}` is a link", relative.display()),
        )),
    }
}

/// Shows a file or a directory of the project in the Finder: the tests see what it would show.
pub(crate) fn reveal(tabs: &EditorTabs, args: Vec<Argument>, cx: &mut gpui_kit::App) {
    let path = text(&args, PATH).unwrap_or_default();
    // The root too: Reveal in Finder of its row shows the directory of the project.
    let Ok(name) = tabs.services().paths.name(&path) else {
        return;
    };
    if let Ok(file) = tabs.services().paths.absolute(&name) {
        webcyclone_ui::reveal_path(&file, cx);
    }
}

/// Delete…: the question with the name, what goes with a directory, and the changes that are not saved in the
/// documents of what goes. Delete moves it to the Trash of the system; the tabs of what went close; the listeners of
/// the project hear that it went.
pub(crate) fn ask_to_delete(
    tabs: &mut EditorTabs,
    found: Found,
    window: &mut Window,
    cx: &mut Context<EditorTabs>,
) {
    let documents = tabs.documents_in(&found.name, cx);
    let unsaved = documents
        .iter()
        .filter(|document| document.read(cx).is_modified())
        .count();
    let shown = found
        .name
        .rsplit('/')
        .next()
        .unwrap_or(&found.name)
        .to_owned();
    let title = match found.is_directory {
        true => t!("delete.directory_title", name = shown),
        false => t!("delete.file_title", name = shown),
    };
    let mut lines = vec![match found.is_directory {
        true => t!("delete.directory_detail").into_owned(),
        false => t!("delete.file_detail").into_owned(),
    }];
    match unsaved {
        0 => {}
        1 => lines.push(t!("delete.unsaved_one").into_owned()),
        count => lines.push(t!("delete.unsaved_many", count = count).into_owned()),
    }
    let detail = SharedString::from(lines.join(" "));
    let title = SharedString::from(title.into_owned());
    let (yes, no) = (t!("delete.delete"), t!("delete.cancel"));
    let (yes, no) = (SharedString::from(yes), SharedString::from(no));
    let this = cx.weak_entity();
    let found = Arc::new(found);
    window.open_dialog(cx, move |dialog, _, _| {
        let (this, found) = (this.clone(), found.clone());
        let footer = DialogFooter::new()
            .child(
                Button::new(KEEP_ID)
                    .label(no.clone())
                    .ghost()
                    .tab_stop(false)
                    .on_click(|_, window, cx| window.close_dialog(cx)),
            )
            .child(
                Button::new(DELETE_ID)
                    .label(yes.clone())
                    .danger()
                    .tab_stop(false)
                    .on_click(move |_, window, cx| {
                        window.close_dialog(cx);
                        let _ = this.update(cx, |_, cx| to_the_trash(&found, window, cx));
                    }),
            );
        dialog
            .title(
                div()
                    .id(DELETE_QUESTION_ID)
                    .test_support()
                    .aria_label(title.clone())
                    .child(title.clone()),
            )
            .child(
                div()
                    .id(DELETE_DETAIL_ID)
                    .test_support()
                    .aria_label(detail.clone())
                    .text_size(webcyclone_ui::look::TEXT_SIZE)
                    .whitespace_normal()
                    .child(detail.clone()),
            )
            .footer(footer)
    });
}

/// After the person said Delete: to the Trash in the background, then the tabs close.
fn to_the_trash(found: &Found, window: &mut Window, cx: &mut Context<EditorTabs>) {
    let file = found.file.clone();
    let name = found.name.clone();
    let trashing = file.clone();
    let trashed = writes::write(
        &file,
        writes::Place::Project,
        writes::Kind::Whole,
        writes::Patience::Again,
        None,
        move || told(&trashing, writes::trash(&trashing)),
    );
    cx.spawn_in(window, async move |this, cx| {
        let trashed = trashed.await;
        let _ = this.update_in(cx, |tabs, window, cx| match trashed {
            Ok(()) => {
                for document in tabs.documents_in(&name, cx) {
                    tabs.forget_deleted(&document, window, cx);
                }
                let gone = FileChange {
                    path: name.clone(),
                    kind: ChangeKind::Deleted,
                };
                tabs.services()
                    .calls
                    .project_event(ProjectEvent::FilesChanged(vec![gone]));
            }
            // A refusal of the process is the one card of the window already (docs/decisions/0114).
            Err(_) if writes::is_refused() => {}
            Err(error) => {
                let error = match writes::Failure::found_in(&error) {
                    Some(writes::Failure::RefusedToProcess) => {
                        unwritable(DELETE_FILE, &name, &file, &error)
                    }
                    _ => ErrorCode::EditorNotTrashed.error(
                        place(DELETE_FILE, &name),
                        format!("it did not go to the Trash, so it is where it was: {error}"),
                        "a file or a directory on a disk with the Trash of the system",
                        "delete it in the Finder",
                    ),
                };
                tabs.services().messages.command_failed(error);
            }
        });
    })
    .detach();
}

/// The documents of a file or of the files of a directory, by their names from the root.
pub(crate) fn is_in(document: &str, name: &str) -> bool {
    document == name || document.starts_with(&format!("{name}/"))
}

/// The new name of a document whose file or directory moved from `from` to `to`.
pub(crate) fn moved_name(document: &str, from: &str, to: &str) -> Option<String> {
    match document.strip_prefix(from) {
        Some("") => Some(to.to_owned()),
        Some(rest) if rest.starts_with('/') => Some(format!("{to}{rest}")),
        _ => None,
    }
}

/// The tabs of the documents that moved follow them (docs/decisions/0147): the same document under the new name, with
/// its text, its changes and its history of undo.
pub(crate) fn follow_move(
    tabs: &mut EditorTabs,
    from: &str,
    to: &str,
    cx: &mut Context<EditorTabs>,
) {
    let documents: Vec<Entity<Document>> = tabs.documents_in(from, cx);
    for document in documents {
        let old = document.read(cx).name().to_owned();
        if let Some(name) = moved_name(&old, from, to) {
            tabs.rename_document(&document, name, cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ui23_a_document_moves_with_its_file_or_its_directory() {
        assert_eq!(
            moved_name("src/a.ts", "src/a.ts", "src/b.ts").as_deref(),
            Some("src/b.ts")
        );
        assert_eq!(
            moved_name("src/a/b.ts", "src/a", "lib/a").as_deref(),
            Some("lib/a/b.ts")
        );
        assert_eq!(moved_name("src/ab.ts", "src/a", "lib/a"), None);
        assert!(is_in("src/a/b.ts", "src/a"));
        assert!(is_in("src/a", "src/a"));
        assert!(!is_in("src/ab", "src/a"));
    }

    #[test]
    fn ui23_a_copy_makes_a_directory_before_what_it_has() {
        let dir = tempfile::tempdir().unwrap();
        let from = dir.path().join("a");
        std::fs::create_dir_all(from.join("b")).unwrap();
        std::fs::write(from.join("b/c.ts"), "c").unwrap();
        std::fs::write(from.join("d.ts"), "d").unwrap();
        let shown: Vec<String> = steps(&from)
            .unwrap()
            .iter()
            .map(|step| match step {
                Step::Directory(path) => format!("dir {}", path.display()),
                Step::File(path) => format!("file {}", path.display()),
                Step::Link(path, _) => format!("link {}", path.display()),
            })
            .collect();
        assert_eq!(shown, ["dir ", "dir b", "file b/c.ts", "file d.ts"]);
    }
}

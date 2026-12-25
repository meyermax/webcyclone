//! Files that go to other programs and come from them (U33, UI-60, docs/decisions/0189): Copy and Cut of the window
//! Project put the files themselves on the clipboard besides their paths, Paste takes the ones another program put there,
//! and files dropped from the file manager are copied into the directory under the pointer, or open in the editor under
//! it. What is outside of the project is only copied: nothing of another place moves or goes away.

use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

use async_channel::Sender;
use rune::{ClipboardContent, Tx};
use webcyclone_core::{
    Calls, ErrorCode, ProjectPaths,
    api::{
        commands::{Argument, Command, Parameter},
        diagnostics::Severity,
        dialogs::{Dialogs, TextPrompt},
        errors::ApiError,
        manifest::Contribution,
        notifications::Notification,
        project::{ChangeKind, FileChange, ProjectEvent},
        texts::Message,
        values::ValueKind,
    },
};

use super::{Found, OTHERS, copy_all, first_made, others, stays_inside, text, texts};
use crate::{
    editor::{
        Editor, News, bring_to_front,
        plugin::{OPEN_FILE, PATH},
        splits::layout::GroupId,
    },
    messages::Messages,
    window::State,
};

/// Puts files of the project on the clipboard, with a text for the programs that take only that.
pub const COPY_FILES: &str = "editor.copy-files";
/// Copies the files of the clipboard into a directory of the project.
pub const PASTE_FILES: &str = "editor.paste-files";
/// What the field of a name that is taken runs.
pub const PASTE_FILE_AS: &str = "editor.paste-file-as";

const NAME: &str = "editor.paste-file-name";
const NOTHING: &str = "editor.nothing-to-paste";
const SELECT_IN_PROJECT: &str = "project-tree.select-path";

const DIRECTORY: &str = "directory";
const TEXT: &str = "text";

pub fn contributions() -> Vec<Contribution> {
    let parameter = |name: &str, required| Parameter {
        name: name.into(),
        kind: ValueKind::Text,
        required,
    };
    let command = |id: &str, title_key: &str, parameters| -> Contribution {
        Command {
            id: id.into(),
            title_key: title_key.into(),
            condition: None,
            parameters,
        }
        .into()
    };
    vec![
        command(
            COPY_FILES,
            "editor.refactor.outside.copy_files",
            vec![parameter(PATH, true), others(), parameter(TEXT, false)],
        ),
        command(
            PASTE_FILES,
            "editor.refactor.outside.paste_files",
            vec![parameter(DIRECTORY, true)],
        ),
        command(
            PASTE_FILE_AS,
            "editor.refactor.outside.paste_file_as",
            vec![
                parameter(PATH, true),
                others(),
                parameter(DIRECTORY, true),
                parameter(TEXT, false),
            ],
        ),
        TextPrompt {
            id: NAME.into(),
            title_key: "editor.refactor.outside.name".into(),
            placeholder_key: None,
            command: PASTE_FILE_AS.into(),
        }
        .into(),
        Notification {
            id: NOTHING.into(),
            severity: Severity::Information,
            text_key: "editor.refactor.outside.nothing".into(),
            actions: Vec::new(),
        }
        .into(),
    ]
}

pub fn run(
    s: &mut State,
    command: &str,
    args: &[Argument],
    tx: &mut Tx,
) -> Option<Result<(), ApiError>> {
    let directory = || text(args, DIRECTORY).unwrap_or_default();
    match command {
        COPY_FILES => Some(copy(s, args, tx)),
        PASTE_FILES => {
            let directory = directory();
            tx.read_clipboard(
                move |s: &mut State, content: &ClipboardContent, _tx| match content.files() {
                    [] => say_there_is_nothing(s),
                    files => bring_in(s, files.to_vec(), directory),
                },
            );
            Some(Ok(()))
        }
        PASTE_FILE_AS => {
            let files = all_of(args).into_iter().map(PathBuf::from).collect();
            let name = text(args, TEXT).unwrap_or_default();
            start(s, files, directory(), Some(name));
            Some(Ok(()))
        }
        _ => None,
    }
}

/// The path and the others with it.
fn all_of(args: &[Argument]) -> Vec<String> {
    let first = text(args, PATH).into_iter();
    first.chain(texts(args, OTHERS)).collect()
}

fn copy(s: &State, args: &[Argument], tx: &mut Tx) -> Result<(), ApiError> {
    let Some(link) = &s.editor.link else {
        return Ok(());
    };
    let files = all_of(args).into_iter();
    let files = files.map(|name| link.paths.resolve(&name));
    let files: Vec<PathBuf> = files.collect::<Result<_, _>>()?;
    let paths = || {
        let paths = files.iter().map(|file| file.to_string_lossy());
        paths.collect::<Vec<_>>().join("\n")
    };
    let content = ClipboardContent::new(text(args, TEXT).unwrap_or_else(paths));
    tx.copy_rich(match cfg!(target_os = "macos") {
        true => content.with_files(files),
        // The clipboard of the other systems has either: Paste of the tree knows what Cut took by the text.
        false => content,
    });
    Ok(())
}

fn say_there_is_nothing(s: &State) {
    if let Some(project) = &s.project {
        let host = project.registry.host_of(&project.host, "editor");
        let _ = host.notifications.show(NOTHING.into(), Vec::new());
    }
}

/// Copies files of other places into a directory of the project.
pub fn bring_in(s: &State, files: Vec<PathBuf>, directory: String) {
    start(s, files, directory, None);
}

fn start(s: &State, files: Vec<PathBuf>, directory: String, name: Option<String>) {
    let (Some(project), Some(link)) = (&s.project, &s.editor.link) else {
        return;
    };
    let host = project.registry.host_of(&project.host, "editor");
    let bringing = Bringing {
        paths: link.paths.clone(),
        calls: link.calls.clone(),
        messages: link.messages.clone(),
        send: link.send.clone(),
        dialogs: host.dialogs.clone(),
        directory,
    };
    link.runtime.spawn(Box::pin(bringing.bring(files, name)));
}

struct Bringing {
    paths: Arc<ProjectPaths>,
    calls: Calls,
    messages: Messages,
    send: Sender<News>,
    dialogs: Arc<dyn Dialogs>,
    directory: String,
}

impl Bringing {
    /// `typed`: the name of the first one. The names that are taken are asked about one after another: nothing is written
    /// over.
    async fn bring(self, files: Vec<PathBuf>, typed: Option<String>) {
        if let Some(typed) = &typed
            && let Some(wrong) = wrong_name(typed.trim())
        {
            return self.ask(&files, typed, wrong);
        }
        let (mut made, mut taken) = (Vec::new(), Vec::new());
        for (index, from) in files.into_iter().enumerate() {
            let typed = typed.as_deref().filter(|_| index == 0);
            let name = typed.map_or_else(|| name_of(&from), |typed| typed.trim().to_owned());
            match self.bring_one(&from, &name).await {
                Ok(Some(path)) => made.push(path),
                Ok(None) => taken.push((from, name)),
                Err(error) => self.messages.command_failed(error),
            }
        }
        if let Some(last) = made.last() {
            let args = vec![Argument::new(PATH, last.as_str())];
            // A build without the window Project has no such command.
            if let Ok(selected) = self.calls.run_command_by_person(SELECT_IN_PROJECT, args) {
                let _ = selected.await;
            }
            let _ = self.send.try_send(News::Made(made));
        }
        if let Some((_, name)) = taken.first() {
            let name = name.clone();
            let files: Vec<PathBuf> = taken.into_iter().map(|(from, _)| from).collect();
            self.ask(&files, &name, "editor.refactor.outside.taken");
        }
    }

    /// The path in the project; `None`: something has it already.
    async fn bring_one(&self, from: &Path, name: &str) -> Result<Option<String>, ApiError> {
        let path = match self.directory.as_str() {
            "" => name.to_owned(),
            directory => format!("{directory}/{name}"),
        };
        let file = self.paths.resolve(&path)?;
        stays_inside(&self.paths, PASTE_FILES, &path, &file)?;
        if file.symlink_metadata().is_ok() {
            return Ok(None);
        }
        // A directory with the project in it would be copied into itself.
        let roots = [Some(self.paths.root()), self.paths.real_root()];
        if roots
            .into_iter()
            .flatten()
            .any(|root| root.starts_with(from))
        {
            return Err(ErrorCode::ProjectInvalidPath.error(
                format!("command {PASTE_FILES}, `{}`", from.display()),
                "the directory has the project in it",
                "a file or a directory beside the project",
                "copy what is in the directory",
            ));
        }
        let made = first_made(&self.paths, &path);
        let found = Found {
            name: from.to_string_lossy().into_owned(),
            is_directory: from.is_dir(),
            file: from.to_owned(),
        };
        let copied = copy_all(&self.paths, PASTE_FILES, &found, &path, &file).await;
        // Also what was copied before an error is there.
        self.calls
            .project_event(ProjectEvent::FilesChanged(vec![FileChange {
                path: made,
                kind: ChangeKind::Created,
            }]));
        copied.map(|()| Some(path))
    }

    /// The field of the name of the first one, with why the name before was not taken.
    fn ask(&self, files: &[PathBuf], typed: &str, wrong: &str) {
        let mut files = files.iter().map(|file| file.to_string_lossy().into_owned());
        let Some(first) = files.next() else {
            return;
        };
        let args = vec![
            Argument::new(PATH, first),
            Argument::new(OTHERS, files.collect::<Vec<_>>()),
            Argument::new(DIRECTORY, self.directory.as_str()),
        ];
        let wrong = Message {
            key: wrong.into(),
            arguments: Vec::new(),
        };
        let asked = self
            .dialogs
            .ask_text(NAME.into(), typed.to_owned(), Some(wrong), args);
        if let Err(error) = asked {
            self.messages.command_failed(error);
        }
    }
}

fn name_of(file: &Path) -> String {
    let name = file.file_name();
    name.map_or_else(String::new, |name| name.to_string_lossy().into_owned())
}

/// Why a text is not the name of a file.
fn wrong_name(name: &str) -> Option<&'static str> {
    match name {
        "" => Some("editor.refactor.outside.empty"),
        "." | ".." => Some("editor.refactor.outside.not_a_name"),
        name if name.contains(['/', '\\', '\0']) => Some("editor.refactor.outside.not_a_name"),
        _ => None,
    }
}

/// Files dropped on an editor from the file manager open in its split, the last one in front; a directory does not.
pub fn open_dropped(editor: &mut Editor, files: &[PathBuf], split: GroupId) {
    let group = editor.parts.splits.layout().group(split);
    if let Some(front) = group.and_then(|group| group.front()) {
        bring_to_front(editor, front);
    }
    let Some(link) = &editor.link else {
        return;
    };
    let (calls, files) = (link.calls.clone(), files.to_vec());
    link.runtime.spawn(Box::pin(async move {
        for file in files.iter().filter(|file| file.is_file()) {
            // The editor knows a file of the project by its absolute path too.
            let args = vec![Argument::new(PATH, file.to_string_lossy().into_owned())];
            if let Ok(opened) = calls.run_command_by_person(OPEN_FILE, args) {
                let _ = opened.await;
            }
        }
    }));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn u33_a_typed_name_is_one_name() {
        for name in ["a.ts", ".env", "a b", "a..b"] {
            assert_eq!(wrong_name(name), None, "{name}");
        }
        for name in ["", ".", "..", "a/b", "a\\b"] {
            assert!(wrong_name(name).is_some(), "{name}");
        }
        assert_eq!(name_of(Path::new("/a/b.ts")), "b.ts");
        assert_eq!(name_of(Path::new("/")), "");
    }
}

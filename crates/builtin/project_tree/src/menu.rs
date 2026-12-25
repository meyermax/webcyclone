//! The menu of the right button of the window Project and the keys of its items (UI-23, docs/decisions/0147): New ▸;
//! Cut, Copy, Copy Path, Copy Path From Project Root, Paste; Find Usages, Find in Files…; Rename…, Move…, Copy To…;
//! Reformat Code, Optimize Imports; Delete…, Safe Delete…; Open in Right Split, Reveal in Finder, Open in Terminal. Each
//! item is a command of the plugin with the parameter `element`: the menu gives it the row it was opened for, its keys
//! and Find Action the selected one (`menus.wit`). What changes the disk is a command of the core (`editor.copy-file`,
//! `editor.move-file`, `editor.delete-file`): the plugin writes nothing itself (AR-3). Rename… and Move… are the dialogs
//! of the core (`editor.rename-file`, `editor.move`): the imports change with the file (N17).

use webcyclone_plugin_api::{
    commands::{Argument, Command, Parameter},
    diagnostics::Severity,
    dialogs::TextPrompt,
    errors::ApiError,
    keymap::{KeyBinding, Platform},
    manifest::Contribution,
    menus::{Menu, MenuItem},
    notifications::Notification,
    project::{ChangeKind, FileChange},
    texts::Message,
    values::ValueKind,
};

use super::{
    DIRECTORY, ELEMENT, ELEMENTS, ProjectTree, ROOT, TEXT, WINDOW, join, parameter, parent,
    rows_of, text,
};

pub(crate) const CUT: &str = "project-tree.cut";
pub(crate) const COPY: &str = "project-tree.copy";
/// The absolute path on the clipboard, as text.
pub(crate) const COPY_PATH: &str = "project-tree.copy-path";
/// The path from the root of the project on the clipboard, as text.
pub(crate) const COPY_RELATIVE_PATH: &str = "project-tree.copy-relative-path";
pub(crate) const PASTE: &str = "project-tree.paste";
/// What the field of a name that is taken where Paste puts it runs.
pub(crate) const PASTE_AS: &str = "project-tree.paste-as";
const PASTE_NAME: &str = "project-tree.paste-name";
/// Find in Files… in the directory of the row, of a file its directory (UI-68).
pub(crate) const FIND_IN_DIRECTORY: &str = "project-tree.find-in-directory";
/// Replace in Files… in the same directory.
pub(crate) const REPLACE_IN_DIRECTORY: &str = "project-tree.replace-in-directory";
/// The dialogs of the core for the row (N17, docs/decisions/0187).
pub(crate) const RENAME: &str = "project-tree.rename";
pub(crate) const MOVE: &str = "project-tree.move";
/// Copy with a new name, Find Usages and Safe Delete of the row (N50, docs/decisions/0187).
pub(crate) const COPY_TO: &str = "project-tree.copy-to";
pub(crate) const FIND_USAGES: &str = "project-tree.find-usages";
pub(crate) const SAFE_DELETE: &str = "project-tree.safe-delete";
/// Reformat Code and Optimize Imports of a file, or of the files of a directory (N52, docs/decisions/0183).
pub(crate) const REFORMAT: &str = "project-tree.reformat-code";
pub(crate) const OPTIMIZE_IMPORTS: &str = "project-tree.optimize-imports";
/// The same by Prettier of the project and by nobody else (L8, docs/decisions/0209).
pub(crate) const PRETTIER: &str = "project-tree.reformat-with-prettier";
pub(crate) const DELETE: &str = "project-tree.delete";
/// The file in the split at the right of the one the person works in (E26, docs/decisions/0177).
pub(crate) const OPEN_IN_RIGHT_SPLIT: &str = "project-tree.open-in-right-split";
pub(crate) const REVEAL_IN_FINDER: &str = "project-tree.reveal-in-finder";
/// A tab of the terminal in the directory of the row, of a file its directory, of the root the project.
pub(crate) const OPEN_IN_TERMINAL: &str = "project-tree.open-in-terminal";

/// The notifications: Paste without anything cut or copied, a directory pasted into itself.
const INTO_ITSELF: &str = "project-tree.into-itself";

/// Commands of the core (docs/decisions/0147).
const COPY_FILE: &str = "editor.copy-file";
const MOVE_FILE: &str = "editor.move-file";
/// The files themselves on the clipboard, and what another program put there (U33, docs/decisions/0189).
const COPY_FILES: &str = "editor.copy-files";
const PASTE_FILES: &str = "editor.paste-files";
const DELETE_FILE: &str = "editor.delete-file";
const REVEAL_FILE: &str = "editor.reveal-file";
const RENAME_FILE: &str = "editor.rename-file";
const MOVE_TO: &str = "editor.move";
const COPY_FILE_TO: &str = "editor.copy-to";
const FIND_FILE_USAGES: &str = "editor.find-file-usages";
const SAFE_DELETE_FILE: &str = "editor.safe-delete-file";
const OPEN_FILE_IN_RIGHT_SPLIT: &str = "editor.open-in-right-split";
const REFORMAT_FILES: &str = "editor.reformat-files";
const OPTIMIZE_IMPORTS_IN_FILES: &str = "editor.optimize-imports-in-files";
const REFORMAT_WITH_PRETTIER: &str = "editor.reformat-files-with-prettier";
const FIND_IN_FILES: &str = "ui.find-in-files";
const REPLACE_IN_FILES: &str = "editor.replace-in-files";
const NEW_TAB_IN_DIRECTORY: &str = "terminal.new-tab-in-directory";
const SHOW_CUT: &str = "ui.show-cut";

/// Arguments of the fields.
const PATH: &str = "path";
const OTHERS: &str = "others";
const MOVING: &str = "moving";

/// Where the items work: in the window, on a row of a file or a directory, not on the root of the project (decision
/// 39 of docs/plans/stage-6a.md). `project-element` is the key of the core for the selected node
/// (docs/decisions/0147).
const IN_WINDOW: &str = "tool-window == project-tree.project";
const NOT_THE_ROOT: &str = "tool-window == project-tree.project && (project-element == file || project-element == directory)";
/// The same for what is done with one file at a time (U10, docs/decisions/0189).
const ON_ONE: &str = "tool-window == project-tree.project && !several-elements && (project-element == file || project-element == directory)";
const ON_ONE_OR_THE_ROOT: &str = "tool-window == project-tree.project && !several-elements";
const ON_A_FILE: &str =
    "tool-window == project-tree.project && !several-elements && project-element == file";
/// The keys: in the window, not in an editor, the terminal, a tab of a view or the search in the files, where Cmd+C and
/// the others are theirs.
/// The focus is never in two of them; the negations say it to the check of the keymap (docs/decisions/0140).
const KEYS: &str =
    "tool-window == project-tree.project && !editor && !terminal && !view && !find-in-files";

/// The groups of the menu, in the order of the reference; New ▸ is over them (`new.rs`).
const GROUPS: [(i32, &[&str]); 6] = [
    (20, &[CUT, COPY, COPY_PATH, COPY_RELATIVE_PATH, PASTE]),
    (30, &[FIND_USAGES, FIND_IN_DIRECTORY, REPLACE_IN_DIRECTORY]),
    (40, &[RENAME, MOVE, COPY_TO]),
    (45, &[REFORMAT, OPTIMIZE_IMPORTS, PRETTIER]),
    (50, &[DELETE, SAFE_DELETE]),
    (
        60,
        &[OPEN_IN_RIGHT_SPLIT, REVEAL_IN_FINDER, OPEN_IN_TERMINAL],
    ),
];

/// The keys of the keymap data the keymap of WebCyclone is made from (see NOTICE), by the definitions of their
/// actions there: macOS, then Windows and Linux, the first of each the one the menu shows. Copy Path From Project
/// Root and Reveal in Finder have none there; the ones of Find in Files and Replace in Files are the ones of the window
/// (`ui.find-in-files`, `editor.replace-in-files`), which looks at the selected row itself. The key that the keyboards of macOS call delete is Backspace (`⌫`), the one
/// the menu of the reference shows; the data has Delete (`⌦`) first.
const BINDINGS: [(&str, &[&str], &[&str]); 14] = [
    (CUT, &["cmd-x"], &["ctrl-x", "shift-delete"]),
    (COPY, &["cmd-c"], &["ctrl-c", "ctrl-insert"]),
    (COPY_PATH, &["cmd-shift-c"], &["ctrl-shift-c"]),
    (PASTE, &["cmd-v"], &["ctrl-v", "shift-insert"]),
    (RENAME, &["shift-f6"], &["shift-f6"]),
    (MOVE, &["f6"], &["f6"]),
    (COPY_TO, &["f5"], &["f5"]),
    (FIND_USAGES, &["alt-f7"], &["alt-f7"]),
    (SAFE_DELETE, &["cmd-delete"], &["alt-delete"]),
    (REFORMAT, &["alt-cmd-l"], &["ctrl-alt-l"]),
    (OPTIMIZE_IMPORTS, &["ctrl-alt-o"], &["ctrl-alt-o"]),
    (PRETTIER, &["alt-shift-cmd-p"], &["ctrl-alt-shift-p"]),
    (
        DELETE,
        &["backspace", "delete", "cmd-backspace"],
        &["delete"],
    ),
    (OPEN_IN_RIGHT_SPLIT, &["shift-enter"], &["shift-enter"]),
];

pub(crate) fn contributions() -> Vec<Contribution> {
    let mut contributions = Vec::new();
    let command = |id: &str, title: &str, condition: &str, parameters| -> Contribution {
        Command {
            id: id.into(),
            title_key: title.into(),
            condition: Some(condition.into()),
            parameters,
        }
        .into()
    };
    // The commands that take all the selected rows.
    let takes_all = [
        CUT,
        COPY,
        COPY_PATH,
        COPY_RELATIVE_PATH,
        MOVE,
        SAFE_DELETE,
        DELETE,
    ];
    let elements = |id: &str| {
        let mut parameters = vec![parameter(ELEMENT, false)];
        parameters.extend(takes_all.contains(&id).then(|| Parameter {
            name: ELEMENTS.into(),
            kind: ValueKind::Texts,
            required: false,
        }));
        parameters
    };
    for (id, title, condition) in [
        (CUT, "commands.cut", NOT_THE_ROOT),
        (COPY, "commands.copy", NOT_THE_ROOT),
        (COPY_PATH, "commands.copy_path", IN_WINDOW),
        (
            COPY_RELATIVE_PATH,
            "commands.copy_relative_path",
            NOT_THE_ROOT,
        ),
        (PASTE, "commands.paste", IN_WINDOW),
        (FIND_IN_DIRECTORY, "commands.find_in_directory", IN_WINDOW),
        (
            REPLACE_IN_DIRECTORY,
            "commands.replace_in_directory",
            IN_WINDOW,
        ),
        (RENAME, "commands.rename", ON_ONE),
        (MOVE, "commands.move", NOT_THE_ROOT),
        (COPY_TO, "commands.copy_to", ON_ONE),
        (FIND_USAGES, "commands.find_usages", ON_ONE),
        (SAFE_DELETE, "commands.safe_delete", NOT_THE_ROOT),
        (REFORMAT, "commands.reformat_code", ON_ONE_OR_THE_ROOT),
        (
            OPTIMIZE_IMPORTS,
            "commands.optimize_imports",
            ON_ONE_OR_THE_ROOT,
        ),
        (
            PRETTIER,
            "commands.reformat_with_prettier",
            ON_ONE_OR_THE_ROOT,
        ),
        (DELETE, "commands.delete", NOT_THE_ROOT),
        (
            OPEN_IN_RIGHT_SPLIT,
            "commands.open_in_right_split",
            ON_A_FILE,
        ),
        (REVEAL_IN_FINDER, "commands.reveal_in_finder", IN_WINDOW),
        (OPEN_IN_TERMINAL, "commands.open_in_terminal", IN_WINDOW),
    ] {
        contributions.push(command(id, title, condition, elements(id)));
    }
    // Only the fields run them: required parameters keep them out of Find Action.
    contributions.push(command(
        PASTE_AS,
        "commands.paste_as",
        IN_WINDOW,
        vec![
            parameter(TEXT, true),
            parameter(PATH, true),
            parameter(DIRECTORY, true),
            parameter(MOVING, true),
        ],
    ));
    contributions.push(
        TextPrompt {
            id: PASTE_NAME.into(),
            title_key: "paste.title".into(),
            placeholder_key: None,
            command: PASTE_AS.into(),
        }
        .into(),
    );
    contributions.push(
        Notification {
            id: INTO_ITSELF.into(),
            severity: Severity::Information,
            text_key: "notifications.into-itself".into(),
            actions: Vec::new(),
        }
        .into(),
    );
    for (group, commands) in GROUPS {
        for (order, command) in commands.iter().enumerate() {
            contributions.push(
                MenuItem {
                    command: (*command).into(),
                    menu: Menu::ToolWindow(WINDOW.into()),
                    group,
                    // Between them are the ones of the core, such as Open in Browser.
                    order: order as i32 * 10,
                }
                .into(),
            );
        }
    }
    for (command, macos, others) in BINDINGS {
        let platforms = [
            (macos, vec![Platform::Macos]),
            (others, vec![Platform::Windows, Platform::Linux]),
        ];
        for (keys, platforms) in platforms {
            // A binding added later is stronger: the first of the list last.
            for keys in keys.iter().rev() {
                contributions.push(
                    KeyBinding {
                        command: command.into(),
                        keys: (*keys).into(),
                        platforms: platforms.clone(),
                        context: Some(KEYS.into()),
                    }
                    .into(),
                );
            }
        }
    }
    contributions
}

/// What was cut or copied: the paths of the project and the text put on the clipboard for them.
#[derive(Clone)]
pub(crate) struct Copied {
    paths: Vec<String>,
    cut: bool,
    text: String,
}

/// The name of the last part of a path.
fn name_of(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

/// One name: not empty, not `.` or `..`, without `/` and `\`.
fn is_one_name(name: &str) -> bool {
    !name.is_empty() && name != "." && name != ".." && !name.contains(['/', '\\'])
}

impl ProjectTree {
    pub(crate) async fn run_menu_command(
        &self,
        command: &str,
        args: Vec<Argument>,
    ) -> Option<Result<(), ApiError>> {
        Some(match command {
            CUT => self.copy(args, true).await,
            COPY => self.copy(args, false).await,
            COPY_PATH => self.copy_path(args, true).await,
            COPY_RELATIVE_PATH => self.copy_path(args, false).await,
            PASTE => self.paste(args).await,
            PASTE_AS => self.paste_as(args).await,
            RENAME => self.ask_where_to(args, RENAME_FILE),
            MOVE => self.ask_where_to(args, MOVE_TO),
            DELETE => self.with_rows(&args, DELETE_FILE),
            COPY_TO => self.with_element(args, COPY_FILE_TO),
            FIND_USAGES => self.with_element(args, FIND_FILE_USAGES),
            SAFE_DELETE => self.with_rows(&args, SAFE_DELETE_FILE),
            REFORMAT => self.in_files(args, REFORMAT_FILES),
            OPTIMIZE_IMPORTS => self.in_files(args, OPTIMIZE_IMPORTS_IN_FILES),
            PRETTIER => self.in_files(args, REFORMAT_WITH_PRETTIER),
            OPEN_IN_RIGHT_SPLIT => self.with_element(args, OPEN_FILE_IN_RIGHT_SPLIT),
            FIND_IN_DIRECTORY => self.in_directory(FIND_IN_FILES, &args),
            REPLACE_IN_DIRECTORY => self.in_directory(REPLACE_IN_FILES, &args),
            OPEN_IN_TERMINAL => self.in_directory(NEW_TAB_IN_DIRECTORY, &args),
            REVEAL_IN_FINDER => {
                let path = text(&args, ELEMENT).unwrap_or_default();
                let args = vec![Argument::new(PATH, path)];
                self.host.commands.execute(REVEAL_FILE.into(), args)
            }
            _ => return None,
        })
    }

    /// Runs a command of the core with the directory of the row.
    fn in_directory(&self, command: &str, args: &[Argument]) -> Result<(), ApiError> {
        let directory = self.directory_of(text(args, ELEMENT));
        let args = vec![Argument::new(DIRECTORY, directory)];
        self.host.commands.execute(command.into(), args)
    }

    /// The directory of a row: itself, or the one of a file; the root without a row.
    pub(crate) fn directory_of(&self, element: Option<String>) -> String {
        match element {
            None => ROOT.to_owned(),
            Some(id) if self.is_file(&id) => parent(&id),
            Some(id) => id,
        }
    }

    /// A command of the core for the row, which is not the root: nothing without one.
    fn with_element(&self, args: Vec<Argument>, command: &str) -> Result<(), ApiError> {
        let Some(path) = text(&args, ELEMENT).filter(|path| path != ROOT) else {
            return Ok(());
        };
        let args = vec![Argument::new(PATH, path)];
        self.host.commands.execute(command.into(), args)
    }

    /// A command of the core for all the rows (U10): nothing without one.
    fn with_rows(&self, args: &[Argument], command: &str) -> Result<(), ApiError> {
        let rows = rows_of(args);
        let args = paths(&rows);
        match rows.is_empty() {
            true => Ok(()),
            false => self.host.commands.execute(command.into(), args),
        }
    }

    /// A command of the core for a file, or for the files of a directory; of the project without a row.
    fn in_files(&self, args: Vec<Argument>, command: &str) -> Result<(), ApiError> {
        let element = text(&args, ELEMENT).unwrap_or_default();
        let name = match element != ROOT && self.is_file(&element) {
            true => PATH,
            false => DIRECTORY,
        };
        let args = vec![Argument::new(name, element)];
        self.host.commands.execute(command.into(), args)
    }

    async fn absolute(&self, path: &str) -> String {
        let root = self.host.project.root().await;
        match path {
            ROOT => root,
            path => format!("{}/{path}", root.trim_end_matches('/')),
        }
    }

    /// Cut and Copy: the files on the clipboard, and their absolute paths as text, each on its line; Paste copies or moves the rows. A row
    /// that is cut is muted until Paste moves it; Copy takes the mark away.
    async fn copy(&self, args: Vec<Argument>, cut: bool) -> Result<(), ApiError> {
        let rows = rows_of(&args);
        if rows.is_empty() {
            return Ok(());
        }
        let shown = self.all_absolute(&rows).await;
        let mut args = paths(&rows);
        args.push(Argument::new(TEXT, shown.clone()));
        self.host.commands.execute(COPY_FILES.into(), args)?;
        let mark = if cut { rows.join("\n") } else { String::new() };
        *self.copied() = Some(Copied {
            paths: rows,
            cut,
            text: shown,
        });
        self.show_cut(mark)
    }

    async fn all_absolute(&self, paths: &[String]) -> String {
        let mut all = Vec::new();
        for path in paths {
            all.push(self.absolute(path).await);
        }
        all.join("\n")
    }

    fn show_cut(&self, path: String) -> Result<(), ApiError> {
        let args = vec![Argument::new(PATH, path)];
        self.host.commands.execute(SHOW_CUT.into(), args)
    }

    /// Copy Path and Copy Path From Project Root: the paths as text, each on its line; of the root without a row.
    async fn copy_path(&self, args: Vec<Argument>, absolute: bool) -> Result<(), ApiError> {
        let mut paths = rows_of(&args);
        if paths.is_empty() {
            paths.push(ROOT.to_owned());
        }
        let shown = match absolute {
            true => self.all_absolute(&paths).await,
            false => paths.join("\n"),
        };
        self.host.clipboard.write_text(shown).await
    }

    /// Paste: what was cut or copied goes into the directory of the row. A name that the directory has asks for
    /// another one, of several one after another; nothing is written over. When the clipboard has something else by now, the
    /// core pastes the files that another program put there, or says that there are none.
    async fn paste(&self, args: Vec<Argument>) -> Result<(), ApiError> {
        let directory = self.directory_of(text(&args, ELEMENT));
        let copied = self.copied().clone();
        let clipboard = self.host.clipboard.read_text().await?;
        let Some(copied) = copied.filter(|copied| clipboard.as_deref() == Some(&copied.text))
        else {
            self.forget_copied()?;
            let args = vec![Argument::new(DIRECTORY, directory)];
            return self.host.commands.execute(PASTE_FILES.into(), args);
        };
        let is_into =
            |path: &String| directory == *path || directory.starts_with(&format!("{path}/"));
        if copied.paths.iter().any(is_into) {
            return self.host.notifications.show(INTO_ITSELF.into(), Vec::new());
        }
        let mut paths = copied.paths;
        // Cut and pasted where it is: it stays.
        if copied.cut {
            paths.retain(|path| parent(path) != directory);
        }
        let mut free: Vec<String> = Vec::new();
        let mut taken = Vec::new();
        for path in paths {
            let name = name_of(&path);
            let is_second = free.iter().any(|other| name_of(other) == name);
            match is_second || self.has(&directory, name).await {
                true => taken.push(path),
                false => free.push(path),
            }
        }
        if let Some(first) = free.first() {
            let to = join(&directory, name_of(first));
            self.paste_to(&free, &to, copied.cut)?;
        } else if taken.is_empty() {
            return self.forget_copied();
        }
        *self.unnamed() = taken;
        self.ask_the_next_name(&directory, copied.cut)
    }

    /// The field of the name of the next one of what is pasted whose name is taken.
    fn ask_the_next_name(&self, directory: &str, cut: bool) -> Result<(), ApiError> {
        let next = {
            let mut unnamed = self.unnamed();
            (!unnamed.is_empty()).then(|| unnamed.remove(0))
        };
        match next {
            Some(path) => self.ask_paste_name(&path, cut, directory, name_of(&path), "paste.taken"),
            None => Ok(()),
        }
    }

    /// The field of the name of what is pasted, with why the name before was not taken.
    fn ask_paste_name(
        &self,
        path: &str,
        cut: bool,
        directory: &str,
        typed: &str,
        error: &str,
    ) -> Result<(), ApiError> {
        let args = vec![
            Argument::new(PATH, path),
            Argument::new(DIRECTORY, directory.to_owned()),
            Argument::new(MOVING, if cut { "true" } else { "false" }),
        ];
        self.host
            .dialogs
            .ask_text(PASTE_NAME.into(), typed.into(), Some(message(error)), args)
    }

    /// What the field of the name of Paste gave; then the next one is asked about.
    async fn paste_as(&self, args: Vec<Argument>) -> Result<(), ApiError> {
        let typed = text(&args, TEXT).unwrap_or_default();
        let path = text(&args, PATH).unwrap_or_default();
        let cut = text(&args, MOVING).as_deref() == Some("true");
        let directory = text(&args, DIRECTORY).unwrap_or_default();
        let name = typed.trim();
        let again = |error| self.ask_paste_name(&path, cut, &directory, &typed, error);
        if name.is_empty() {
            return again("rename.empty");
        }
        if !is_one_name(name) {
            return again("rename.not-a-name");
        }
        if self.has(&directory, name).await {
            return again("paste.taken");
        }
        let to = join(&directory, name);
        self.paste_to(&[path], &to, cut)?;
        self.ask_the_next_name(&directory, cut)
    }

    /// Copies or moves: the first one to `to`, the others to its directory. What moved is not cut any more. The last of the
    /// new rows is selected when the core says it is there.
    fn paste_to(&self, all: &[String], to: &str, moving: bool) -> Result<(), ApiError> {
        if moving {
            // The core may ask about the imports first (N17): the row is selected when the file is there.
            *self.renaming() = all.last().cloned();
            let mut args = paths(all);
            args.push(Argument::new("to", to));
            self.host.commands.execute(MOVE_FILE.into(), args)?;
            return self.forget_copied();
        }
        let directory = parent(to);
        let mut last = to.to_owned();
        for (index, path) in all.iter().enumerate() {
            if index > 0 {
                last = join(&directory, name_of(path));
            }
            let args = vec![
                Argument::new(PATH, path.as_str()),
                Argument::new("to", last.as_str()),
            ];
            self.host.commands.execute(COPY_FILE.into(), args)?;
        }
        self.reveal(&last)
    }

    /// Nothing is cut or copied any more.
    fn forget_copied(&self) -> Result<(), ApiError> {
        let was_cut = self.copied().take().is_some_and(|copied| copied.cut);
        match was_cut {
            true => self.show_cut(String::new()),
            false => Ok(()),
        }
    }

    /// Whether the directory has an entry with the name.
    async fn has(&self, directory: &str, name: &str) -> bool {
        let entries = self.host.project.read_directory(directory.into()).await;
        entries.is_ok_and(|entries| entries.iter().any(|entry| entry.name == name))
    }

    /// Rename… and Move…: the dialog of the core, which changes what names the file as well (N17). The row is selected
    /// under its new name when the core says it is there.
    fn ask_where_to(&self, args: Vec<Argument>, command: &str) -> Result<(), ApiError> {
        *self.renaming() = rows_of(&args).pop();
        self.with_rows(&args, command)
    }

    /// The files came and went: the new path of what Rename… or Move… was asked about.
    pub(crate) fn renamed(&self, files: &[FileChange]) -> Option<String> {
        let path = self.renaming().clone()?;
        let is_gone = |file: &FileChange| file.kind == ChangeKind::Deleted && file.path == path;
        if !files.iter().any(is_gone) {
            return None;
        }
        *self.renaming() = None;
        let mut came = files.iter().filter(|file| file.kind == ChangeKind::Created);
        came.next().map(|file| file.path.clone())
    }
}

/// The arguments of a command of the core for files: the first one, and the others when there are any (U10).
fn paths(all: &[String]) -> Vec<Argument> {
    let Some((first, others)) = all.split_first() else {
        return Vec::new();
    };
    let mut args = vec![Argument::new(PATH, first.as_str())];
    if !others.is_empty() {
        args.push(Argument::new(OTHERS, others.to_vec()));
    }
    args
}

fn message(key: &str) -> Message {
    Message {
        key: key.into(),
        arguments: Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ui23_a_new_name_is_one_name() {
        for name in ["a.ts", ".env", "a b", "a..b"] {
            assert!(is_one_name(name), "{name}");
        }
        for name in ["", ".", "..", "a/b", "a\\b"] {
            assert!(!is_one_name(name), "{name}");
        }
        assert_eq!(name_of("src/a/b.ts"), "b.ts");
        assert_eq!(name_of("b.ts"), "b.ts");
    }
}

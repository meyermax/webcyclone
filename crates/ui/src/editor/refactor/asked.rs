//! What the person is asked before a file moves (N17, UI-61, UI-62, LG-033): the dialogs Rename and Move with "Search for
//! references" and "Search in comments and strings", and whether the names of a file that was pasted elsewhere change with
//! it. The state of the dialogs; [`super::view`] draws them.

use rune::{Key, KeyEvent, TextEdit};
use rust_i18n::t;
use webcyclone_core::{
    ProjectPaths, SettingsStore,
    api::{
        commands::{Argument, Command, Parameter},
        errors::ApiError,
        icons::{ActionIcon, Icon},
        manifest::Contribution,
        menus::{Menu, MenuItem},
        settings::{Setting, SettingChoice, Settings as _},
        tool_windows::WindowAction,
        values::{Value, ValueKind},
    },
};

use super::{
    copying::{self, COPY_TO, OPENS},
    declarations::{self, MOVE_DECLARATIONS},
    delete::{self, FIND_FILE_USAGES, SAFE_DELETE_FILE, Used},
    deleting::{self, DELETE_SYMBOL},
    exports::{self, CHANGE_EXPORT},
    interface_usages::{self, EXTRACT_AN_INTERFACE},
    moving::Wanted,
    paths::{Move, directory, from_directory, last},
    plan::Plan,
    preview::Pending,
    rename,
    signature::{
        callers::{self, Question},
        changing::{self, CHANGE_FUNCTION},
        object::CHANGE_PARAMETERS,
    },
    symbol::{self, RENAME_SYMBOL},
};
use crate::{
    editor::{
        Editor, News,
        files::{self, COPY_FILE, Found, MOVE_FILE, OTHERS, TO},
        plugin::PATH,
    },
    key_contexts::REFACTORING_PREVIEW,
};

/// Rename File…: the dialog about the file or the directory `path`, or about the document in front.
pub const RENAME_FILE: &str = "editor.rename-file";
/// Move…: the same for its directory; `to` is the path that stands in the dialog at first.
pub const MOVE: &str = "editor.move";
/// The setting: whether the names of a file that is moved by Cut and Paste change with it.
pub const UPDATE_IMPORTS: &str = "editor.update-imports";
const ASK: &str = "ask";
const ALWAYS: &str = "always";
const NEVER: &str = "never";

/// The arguments of `editor.move-file` that say what is changed with the file; without them the setting says it.
pub const REFERENCES: &str = "references";
pub const MENTIONS: &str = "comments-and-strings";
/// Shows what is changed in the window Find first.
pub const PREVIEW: &str = "preview";

/// The buttons of the preview in the window Find.
pub const DO_REFACTOR: &str = "editor.do-refactor";
pub const CANCEL_REFACTORING: &str = "editor.cancel-refactoring";

/// The group of Rename… in the menu of the text, and the place of Copy behind the one of Move.
pub const MENU_GROUP: i32 = 30;
const MENU_ORDER: i32 = 21;

/// The parameters of `editor.move-file` besides the paths.
pub fn parameters() -> impl Iterator<Item = Parameter> {
    [REFERENCES, MENTIONS, PREVIEW]
        .into_iter()
        .map(|name| Parameter {
            name: name.into(),
            kind: ValueKind::Boolean,
            required: false,
        })
}

/// The parameters of `editor.copy-file` besides the paths: the names in the copy, and whether it opens.
pub fn of_a_copy() -> impl Iterator<Item = Parameter> {
    [REFERENCES, OPENS].into_iter().map(|name| Parameter {
        name: name.into(),
        kind: ValueKind::Boolean,
        required: false,
    })
}

/// The buttons in the title of the window Find.
pub(in crate::editor) fn preview_actions() -> Vec<WindowAction> {
    let button = |command: &str, icon| WindowAction {
        command: command.into(),
        icon: Icon::Action(icon),
    };
    vec![
        button(DO_REFACTOR, ActionIcon::Run),
        button(CANCEL_REFACTORING, ActionIcon::Close),
    ]
}

pub(in crate::editor) fn contributions() -> Vec<Contribution> {
    let of_the_preview = |id: &str, title_key: &str| Command {
        id: id.into(),
        title_key: title_key.into(),
        condition: Some(REFACTORING_PREVIEW.into()),
        parameters: Vec::new(),
    };
    let command = |id: &str, title_key: &str| {
        let parameters = [PATH, TO].into_iter().map(|name| Parameter {
            name: name.into(),
            kind: ValueKind::Text,
            required: false,
        });
        let others = (id == MOVE).then(files::others);
        Command {
            id: id.into(),
            title_key: title_key.into(),
            condition: None,
            parameters: parameters.chain(others).collect(),
        }
    };
    // With a required parameter: Find Action does not show them.
    let of_a_path = |id: &str, title_key: &str, choice: Option<&str>| {
        let parameter = |name: &str, kind, required| Parameter {
            name: name.into(),
            kind,
            required,
        };
        let mut parameters = vec![parameter(PATH, ValueKind::Text, true)];
        parameters.extend(choice.map(|name| parameter(name, ValueKind::Boolean, false)));
        if id == SAFE_DELETE_FILE {
            parameters.push(files::others());
        }
        Command {
            id: id.into(),
            title_key: title_key.into(),
            condition: None,
            parameters,
        }
    };
    let in_the_menu = |command: &str, order| {
        Contribution::from(MenuItem {
            command: command.into(),
            menu: Menu::Editor,
            group: MENU_GROUP,
            order,
        })
    };
    let choice = |value: &str, title_key: &str| SettingChoice {
        value: value.into(),
        title_key: title_key.into(),
    };
    vec![
        Command {
            id: RENAME_SYMBOL.into(),
            title_key: "editor.refactor.commands.rename_symbol".into(),
            condition: None,
            parameters: symbol::parameters(),
        }
        .into(),
        command(RENAME_FILE, "editor.refactor.commands.rename_file").into(),
        command(MOVE, "editor.refactor.commands.move").into(),
        command(COPY_TO, "editor.refactor.commands.copy_to").into(),
        Command {
            id: DELETE_SYMBOL.into(),
            title_key: "editor.refactor.commands.delete_symbol".into(),
            condition: None,
            parameters: deleting::parameters(),
        }
        .into(),
        Command {
            id: CHANGE_EXPORT.into(),
            title_key: "editor.refactor.commands.change_export".into(),
            condition: None,
            parameters: exports::parameters_of_a_place(),
        }
        .into(),
        Command {
            id: CHANGE_PARAMETERS.into(),
            title_key: "editor.refactor.commands.change_parameters".into(),
            condition: None,
            parameters: exports::parameters_of_a_place(),
        }
        .into(),
        Command {
            id: CHANGE_FUNCTION.into(),
            title_key: "editor.refactor.commands.change_function".into(),
            condition: None,
            parameters: changing::parameters(),
        }
        .into(),
        Command {
            id: EXTRACT_AN_INTERFACE.into(),
            title_key: "editor.refactor.commands.extract_an_interface".into(),
            condition: None,
            parameters: interface_usages::parameters(),
        }
        .into(),
        Command {
            id: MOVE_DECLARATIONS.into(),
            title_key: "editor.refactor.commands.move_declarations".into(),
            condition: None,
            parameters: declarations::parameters(),
        }
        .into(),
        of_a_path(
            SAFE_DELETE_FILE,
            "editor.refactor.commands.safe_delete_file",
            Some(MENTIONS),
        )
        .into(),
        of_a_path(
            FIND_FILE_USAGES,
            "editor.refactor.commands.find_file_usages",
            None,
        )
        .into(),
        of_the_preview(DO_REFACTOR, "editor.refactor.commands.do_refactor").into(),
        of_the_preview(CANCEL_REFACTORING, "editor.refactor.commands.cancel").into(),
        in_the_menu(COPY_TO, MENU_ORDER),
        Setting {
            key: UPDATE_IMPORTS.into(),
            kind: ValueKind::Text,
            default: Value::Text(ASK.into()),
            description_key: "editor.refactor.settings.update_imports".into(),
            choices: vec![
                choice(ASK, "editor.refactor.settings.ask"),
                choice(ALWAYS, "editor.refactor.settings.always"),
                choice(NEVER, "editor.refactor.settings.never"),
            ],
            program: false,
        }
        .into(),
    ]
}

/// What a move does with the names of the file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct How {
    pub wanted: Wanted,
    /// The person is asked first, when there is something to change.
    pub asks: bool,
    /// What is changed is shown first.
    pub previews: bool,
}

fn update_imports(settings: &SettingsStore) -> String {
    match settings.get(UPDATE_IMPORTS.into()) {
        Ok(Value::Text(value)) => value,
        _ => ASK.into(),
    }
}

/// What a yes-or-no argument says; `None`: it is not among them.
pub(in crate::editor) fn said(args: &[Argument], name: &str) -> Option<bool> {
    let mut args = args.iter().filter(|argument| argument.name == name);
    args.find_map(|argument| match argument.value {
        Value::Boolean(value) => Some(value),
        _ => None,
    })
}

/// By the arguments of the command, or by the setting when they do not say it.
pub fn how(args: &[Argument], settings: &SettingsStore) -> How {
    let by_setting = update_imports(settings);
    let references = said(args, REFERENCES);
    How {
        wanted: Wanted {
            references: references.unwrap_or(by_setting != NEVER),
            mentions: said(args, MENTIONS).unwrap_or(false),
        },
        asks: references.is_none() && by_setting == ASK,
        previews: said(args, PREVIEW).unwrap_or(false),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Rename,
    Move,
}

/// What a command asks the window to ask.
#[derive(Clone, Debug)]
pub enum Asked {
    /// The dialogs Rename and Move.
    WhereTo {
        kind: Kind,
        found: Found,
        /// The paths of what goes with it to the directory (U10).
        others: Vec<String>,
        /// The path that stands there at first; `None`: the one it has.
        to: Option<String>,
    },
    /// A move by Paste: whether the names of the file change with it.
    Names {
        change: Move,
        plan: Plan,
    },
    /// The same for a move of several to a directory (U10).
    NamesOfSeveral {
        paths: Vec<String>,
        directory: String,
        /// How many places of the project name them.
        places: usize,
    },
    /// A new name meets another one (N46).
    Conflicts(Box<Pending>),
    /// The dialog Copy (N50).
    Copy {
        found: Found,
        to: Option<String>,
    },
    /// Safe Delete of files: the question, and who uses what would go (N50).
    Delete(Vec<Found>),
    Used(Box<Used>),
    /// Which callers get the new parameters of a function too (N49).
    Callers(Box<Question>),
    /// Nothing: a refactoring changed the code, and the calls do not have to follow what the person edited before it.
    IsDone,
}

/// More directories than this are not offered under the field.
const MOST_DIRECTORIES: usize = 8;

/// The dialogs Rename and Move.
pub struct WhereTo {
    pub kind: Kind,
    /// The path of the file or of the directory.
    pub name: String,
    pub is_directory: bool,
    /// The paths of what goes with it (U10).
    pub others: Vec<String>,
    /// The new name, or the directory it goes to.
    pub field: TextEdit,
    pub references: bool,
    pub mentions: bool,
    /// Why the last answer was not taken.
    pub error: Option<String>,
    /// The directories that begin as the field does, and the one the keys chose.
    pub directories: Vec<String>,
    pub chosen: Option<usize>,
    /// The text the directories were asked for.
    offered_for: Option<String>,
    /// The path that is being looked at on the disk.
    checked: Option<String>,
    /// The button was Preview.
    previews: bool,
}

/// The dialog that is open.
pub enum Dialog {
    WhereTo(Box<WhereTo>),
    Names {
        change: Move,
        plan: Plan,
    },
    NamesOfSeveral {
        paths: Vec<String>,
        directory: String,
        places: usize,
    },
}

impl WhereTo {
    /// Everything that goes, the one of the dialog first.
    fn names(&self) -> Vec<String> {
        let others = self.others.iter().cloned();
        std::iter::once(self.name.clone()).chain(others).collect()
    }

    /// Where the answer leads; the error says why it is none.
    fn target(&self) -> Result<String, String> {
        let typed = self.field.text.trim();
        match self.kind {
            Kind::Rename => {
                if typed.is_empty() {
                    return Err(t!("editor.refactor.dialog.no_name").into_owned());
                }
                if matches!(typed, "." | "..") || typed.contains(['/', '\\']) {
                    return Err(t!("editor.refactor.dialog.not_a_name").into_owned());
                }
                Ok(join(directory(&self.name), typed))
            }
            Kind::Move => {
                let directory = from_directory("", typed.trim_start_matches('/'));
                let directory =
                    directory.ok_or_else(|| t!("editor.refactor.dialog.outside").into_owned())?;
                Ok(join(&directory, last(&self.name)))
            }
        }
    }
}

pub(in crate::editor) fn join(directory: &str, name: &str) -> String {
    match directory {
        "" => name.to_owned(),
        directory => format!("{directory}/{name}"),
    }
}

/// Opens the dialog; one that was open goes.
pub(in crate::editor) fn open(editor: &mut Editor, asked: Asked) {
    let dialog = match asked {
        Asked::Conflicts(pending) => {
            rename::ask_about_conflicts(editor, *pending);
            return;
        }
        Asked::Copy { found, to } => return copying::ask(editor, found, to),
        Asked::Delete(found) => return delete::ask_about_files(editor, &found),
        Asked::Used(used) => return delete::heard(editor, *used),
        Asked::Callers(question) => return callers::ask(editor, *question),
        Asked::IsDone => {
            let tabs = editor.tabs.iter_mut();
            tabs.for_each(|tab| tab.parts.refactor.watched.is_done());
            return;
        }
        Asked::Names { change, plan } => Dialog::Names { change, plan },
        Asked::NamesOfSeveral {
            paths,
            directory,
            places,
        } => Dialog::NamesOfSeveral {
            paths,
            directory,
            places,
        },
        Asked::WhereTo {
            kind,
            found,
            others,
            to,
        } => {
            let to = to.unwrap_or_else(|| found.name.clone());
            let shown = match kind {
                Kind::Rename => last(&to),
                Kind::Move => directory(&to),
            };
            let mut field = TextEdit::new(shown);
            // The name without its end: what is typed keeps the kind of the file.
            let end = match kind {
                Kind::Rename if !found.is_directory => {
                    shown.rfind('.').filter(|at| *at > 0).unwrap_or(shown.len())
                }
                _ => shown.len(),
            };
            field.set_selection(0, end);
            let link = editor.link.as_ref();
            let by_setting = link.map(|link| update_imports(&link.settings));
            Dialog::WhereTo(Box::new(WhereTo {
                kind,
                name: found.name,
                is_directory: found.is_directory,
                others,
                field,
                references: by_setting.is_none_or(|value| value != NEVER),
                mentions: false,
                error: None,
                directories: Vec::new(),
                chosen: None,
                offered_for: None,
                checked: None,
                previews: false,
            }))
        }
    };
    editor.parts.refactor.dialog = Some(dialog);
    editor.dirty = true;
}

pub(super) fn where_to(editor: &mut Editor) -> Option<&mut WhereTo> {
    match &mut editor.parts.refactor.dialog {
        Some(Dialog::WhereTo(dialog)) => Some(dialog),
        _ => None,
    }
}

pub(super) fn close(editor: &mut Editor) {
    editor.parts.refactor.dialog = None;
}

/// A key in the field of the dialog. Whether it was taken.
pub(super) fn key(editor: &mut Editor, event: &KeyEvent) -> bool {
    let Some(dialog) = where_to(editor) else {
        return false;
    };
    match event.key {
        Key::Enter => match dialog.chosen.take() {
            Some(chosen) => {
                if let Some(directory) = dialog.directories.get(chosen).cloned() {
                    choose(dialog, &directory);
                }
            }
            None => refactor(editor, false),
        },
        Key::Down | Key::Up if !dialog.directories.is_empty() => {
            let last = dialog.directories.len() - 1;
            dialog.chosen = match (dialog.chosen, &event.key) {
                (None, Key::Down) => Some(0),
                (None, _) => Some(last),
                (Some(at), Key::Down) => (at < last).then_some(at + 1),
                (Some(at), _) => at.checked_sub(1),
            };
        }
        _ => return false,
    }
    true
}

/// A directory of the list goes into the field.
pub(super) fn choose(dialog: &mut WhereTo, directory: &str) {
    dialog.field = TextEdit::new(directory);
    dialog.field.set_selection(directory.len(), directory.len());
    dialog.chosen = None;
}

/// The buttons Refactor and Preview: the answer is looked at on a thread of the core, and the dialog closes when it can be done.
pub(super) fn refactor(editor: &mut Editor, previews: bool) {
    let Some(dialog) = where_to(editor) else {
        return;
    };
    let to = match dialog.target() {
        Ok(to) => to,
        Err(error) => {
            dialog.error = Some(error);
            return;
        }
    };
    if to == dialog.name && dialog.others.is_empty() {
        close(editor);
        return;
    }
    let names = dialog.names();
    dialog.error = None;
    dialog.checked = Some(to.clone());
    dialog.previews = previews;
    let Some(link) = &editor.link else {
        return;
    };
    let (paths, send) = (link.paths.clone(), link.send.clone());
    link.runtime.spawn(Box::pin(async move {
        let result = may_go(&paths, &names, &to);
        let _ = send.try_send(News::MayGo { to, result });
    }));
}

/// Whether the first of the names may become `to` and the others may go to the same directory; one that is there already
/// may. The error says why one cannot, by its name when there are several.
fn may_go(paths: &ProjectPaths, names: &[String], to: &str) -> Result<(), String> {
    let [name] = names else {
        for name in names {
            let to = join(directory(to), last(name));
            if to != *name {
                files::may_go(paths, name, &to)
                    .map_err(|error| format!("{}: {}", last(name), why(&error)))?;
            }
        }
        return Ok(());
    };
    files::may_go(paths, name, to).map_err(|error| why(&error))
}

/// The disk was looked at: the file goes, or the dialog says why it cannot.
pub(in crate::editor) fn heard(editor: &mut Editor, to: &str, result: Result<(), String>) {
    let Some(dialog) = where_to(editor) else {
        return;
    };
    if dialog.checked.as_deref() != Some(to) {
        return; // another answer was given since
    }
    dialog.checked = None;
    if let Err(error) = result {
        dialog.error = Some(error);
        return;
    }
    let names = dialog.names();
    let wanted = Wanted {
        references: dialog.references,
        mentions: dialog.mentions,
    };
    let previews = dialog.previews;
    close(editor);
    move_files(editor, &names, to, wanted, previews);
}

/// What the dialog says of an error of the move.
pub(super) fn why(error: &ApiError) -> String {
    match error.code.as_str() {
        "editor.exists" => t!("editor.refactor.dialog.taken").into_owned(),
        "editor.into-itself" => t!("editor.refactor.dialog.into_itself").into_owned(),
        "project.not-found" => t!("editor.refactor.dialog.no_directory").into_owned(),
        _ => error.message.clone(),
    }
}

/// The answer to the question about a move by Paste.
pub(super) fn answer_the_names(editor: &mut Editor, references: bool, previews: bool) {
    let wanted = Wanted {
        references,
        mentions: false,
    };
    match editor.parts.refactor.dialog.take() {
        Some(Dialog::Names { change, .. }) => {
            move_files(editor, &[change.from], &change.to, wanted, previews);
        }
        Some(Dialog::NamesOfSeveral {
            paths, directory, ..
        }) => {
            let to = paths.first().map(|path| join(&directory, last(path)));
            move_files(editor, &paths, &to.unwrap_or_default(), wanted, false);
        }
        other => editor.parts.refactor.dialog = other,
    }
}

/// The arguments with the paths: the first one, and the others when there are any (U10).
pub(super) fn paths(paths: &[String]) -> Vec<Argument> {
    let Some((first, others)) = paths.split_first() else {
        return Vec::new();
    };
    let mut args = vec![Argument::new(PATH, first.as_str())];
    if !others.is_empty() {
        args.push(Argument::new(OTHERS, others.to_vec()));
    }
    args
}

/// Runs the move as the command it is, the first of the files to `to` and the others to its directory; what goes wrong is
/// a card of the window.
pub(super) fn move_files(
    editor: &Editor,
    names: &[String],
    to: &str,
    wanted: Wanted,
    previews: bool,
) {
    let mut args = paths(names);
    args.extend([
        Argument::new(TO, to),
        Argument::new(REFERENCES, Value::Boolean(wanted.references)),
        Argument::new(MENTIONS, Value::Boolean(wanted.mentions)),
        Argument::new(PREVIEW, Value::Boolean(previews)),
    ]);
    run(editor, MOVE_FILE, args);
}

/// What was dragged is let go over a directory (UI-61, U11): the dialog Move asks, unless the setting says what happens.
pub(super) fn drop_into(editor: &mut Editor, names: &[String], directory: &str) {
    let Some(first) = names.first() else {
        return;
    };
    let by_setting = editor
        .link
        .as_ref()
        .map(|link| update_imports(&link.settings));
    let command = match by_setting.as_deref() {
        Some(ALWAYS | NEVER) => MOVE_FILE,
        _ => MOVE,
    };
    let mut args = paths(names);
    args.push(Argument::new(TO, join(directory, last(first))));
    run(editor, command, args);
}

/// The same with the keys that copy: the dialog Copy asks about one, several are copied under their names. A name that is
/// taken is a card of the window: nothing is written over.
pub(super) fn copy_into(editor: &mut Editor, names: &[String], directory: &str) {
    let to = |name: &String| {
        let to = join(directory, last(name));
        vec![Argument::new(PATH, name.as_str()), Argument::new(TO, to)]
    };
    match names {
        [name] => run(editor, COPY_TO, to(name)),
        names => run_in_turn(editor, COPY_FILE, names.iter().map(to).collect()),
    }
}

/// Runs a command several times, one after the other.
pub(super) fn run_in_turn(editor: &Editor, command: &'static str, all: Vec<Vec<Argument>>) {
    let Some(link) = &editor.link else {
        return;
    };
    let calls = link.calls.clone();
    link.runtime.spawn(Box::pin(async move {
        for args in all {
            if let Ok(call) = calls.run_command_by_person(command, args) {
                let _ = call.await;
            }
        }
    }));
}

/// Runs a command of the core as the person does; what goes wrong is a card of the window.
pub(super) fn run(editor: &Editor, command: &str, args: Vec<Argument>) {
    let Some(link) = &editor.link else {
        return;
    };
    if let Ok(call) = link.calls.run_command_by_person(command, args) {
        link.runtime.spawn(Box::pin(async move {
            let _ = call.await;
        }));
    }
}

/// The start of a frame: the directories for what stands in the field of Move.
pub(in crate::editor) fn poll(editor: &mut Editor) {
    let Some(dialog) = where_to(editor) else {
        return;
    };
    let is_new = dialog.offered_for.as_ref() != Some(&dialog.field.text);
    if dialog.kind != Kind::Move || !is_new {
        return;
    }
    let typed = dialog.field.text.clone();
    dialog.offered_for = Some(typed.clone());
    dialog.error = None;
    if let Some(link) = &editor.link {
        let (paths, send) = (link.paths.clone(), link.send.clone());
        link.runtime.spawn(Box::pin(async move {
            let found = directories(&paths, &typed);
            let _ = send.try_send(News::Directories { typed, found });
        }));
    }
}

/// The directories of the disk for the field.
pub(in crate::editor) fn offer(editor: &mut Editor, typed: &str, found: Vec<String>) {
    if let Some(dialog) = where_to(editor)
        && dialog.offered_for.as_deref() == Some(typed)
    {
        dialog.directories = found;
        dialog.chosen = None;
    }
}

/// The directories of the project whose path goes on from `typed`.
fn directories(paths: &ProjectPaths, typed: &str) -> Vec<String> {
    let typed = typed.trim().trim_start_matches('/');
    let (above, begins) = typed.rsplit_once('/').unwrap_or(("", typed));
    let Some(above) = from_directory("", above) else {
        return Vec::new();
    };
    let Ok(entries) = std::fs::read_dir(paths.root().join(&above)) else {
        return Vec::new();
    };
    let begins = begins.to_lowercase();
    let names = entries.flatten().filter_map(|entry| {
        let name = entry.file_name().into_string().ok()?;
        let is_shown = !name.starts_with('.') || begins.starts_with('.');
        let fits = is_shown && name != "node_modules" && name.to_lowercase().starts_with(&begins);
        (fits && entry.file_type().ok()?.is_dir()).then(|| join(&above, &name))
    });
    // The one that stands there already is no offer.
    let mut found: Vec<String> = names.filter(|name| name != typed).collect();
    found.sort();
    found.truncate(MOST_DIRECTORIES);
    found
}

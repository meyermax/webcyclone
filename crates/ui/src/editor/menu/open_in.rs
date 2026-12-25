//! Open In ▸ (U35, ED-117, UI-66, NV-09, docs/decisions/0189): the file in front, or the selected row of the window
//! Project, in the file manager, in the application the system has for it, in the browser, in the terminal, on the page of
//! its repository, and the list of the directories above it. One set of commands for the text, the tabs and the tree: the
//! menu of the tree gives them its row (`element`), the menu of a tab its file (`path`).

use std::path::{Path, PathBuf};

use rune::Tx;
use rust_i18n::t;
use webcyclone_core::api::{
    commands::{Argument, Command, Parameter},
    errors::ApiError,
    manifest::Contribution,
    menus::{Menu, MenuItem},
    values::{Value, ValueKind},
};

use super::{copy, items::OPENING, view};
use crate::{
    editor::{
        files::REVEAL_FILE,
        kinds::commands::{file_in_front, open_outside},
        no_editor,
        plugin::PATH,
    },
    menus::{Item, Line},
    tool_windows,
    window::State,
};

pub const FINDER: &str = "editor.open-in-finder";
pub const ASSOCIATED: &str = "editor.open-in-associated-application";
pub const BROWSER: &str = "editor.open-in-browser";
pub const TERMINAL: &str = "editor.open-in-terminal";
pub const FILE_PATH: &str = "editor.open-file-path";
pub const HOSTING: &str = "editor.open-on-hosting";

/// The command of the terminal; without its plugin there is no item.
pub const NEW_TERMINAL: &str = "terminal.new-tab-in-directory";

/// The row of the window Project that a command is about.
const ELEMENT: &str = "element";
const PROJECT: &str = "project-tree.project";
/// Before a path in the rows of the list of the directories.
const PLACE: &str = "place:";

/// The files a browser shows as a page.
const PAGES: [&str; 4] = ["html", "htm", "xhtml", "svg"];

const IN_THE_TEXT: &str = "editor";
const ON_A_FILE: &str = "editor || (tool-window == project-tree.project && !several-elements && project-element == file)";
const ON_A_ROW: &str = "editor || (tool-window == project-tree.project && !several-elements)";

/// The commands with their titles, where they work, and their order in the menus of the text and of the window Project.
/// That window has its own for the file manager and the terminal, at 10 and 20.
const COMMANDS: [(&str, &str, &str, Option<i32>); 6] = [
    (
        FINDER,
        "editor.menu.commands.open_in_finder",
        IN_THE_TEXT,
        None,
    ),
    (
        ASSOCIATED,
        "editor.menu.commands.open_in_associated",
        ON_A_FILE,
        Some(11),
    ),
    (
        BROWSER,
        "editor.menu.commands.open_in_browser",
        ON_A_FILE,
        Some(12),
    ),
    (
        TERMINAL,
        "editor.menu.commands.open_in_terminal",
        IN_THE_TEXT,
        None,
    ),
    (
        FILE_PATH,
        "editor.menu.commands.open_file_path",
        ON_A_ROW,
        Some(21),
    ),
    (
        HOSTING,
        "editor.menu.commands.open_on_hosting",
        ON_A_FILE,
        Some(22),
    ),
];

pub(super) fn contributions() -> impl Iterator<Item = Contribution> {
    let commands = COMMANDS.iter().map(|(id, title_key, condition, _)| {
        let parameter = |name: &str| Parameter {
            name: name.into(),
            kind: ValueKind::Text,
            required: false,
        };
        Command {
            id: (*id).into(),
            title_key: (*title_key).into(),
            condition: Some((*condition).into()),
            parameters: vec![parameter(ELEMENT), parameter(PATH)],
        }
        .into()
    });
    let item = |command: &str, menu: Menu, order: i32| {
        MenuItem {
            command: command.into(),
            menu,
            group: OPENING,
            order,
        }
        .into()
    };
    let of_the_text = (20..).zip(&COMMANDS);
    let of_the_text = of_the_text.map(move |(order, (id, ..))| item(id, Menu::Editor, order));
    let of_the_tree = COMMANDS.iter().filter_map(move |(id, _, _, order)| {
        Some(item(id, Menu::ToolWindow(PROJECT.into()), (*order)?))
    });
    commands.chain(of_the_text).chain(of_the_tree)
}

/// Whether a menu about this file has the item: a page for the browser, a build with the terminal for the terminal.
pub fn is_shown(s: &State, command: &str, name: &str) -> bool {
    match command {
        BROWSER => is_a_page(name),
        TERMINAL => s.project.as_ref().is_some_and(|project| {
            let registry = project.runner.catalog().registry();
            registry.find::<Command>(NEW_TERMINAL).is_some()
        }),
        _ => true,
    }
}

/// Whether a browser shows the file as a page.
pub fn is_a_page(name: &str) -> bool {
    let extension = Path::new(name).extension().and_then(|it| it.to_str());
    extension.is_some_and(|it| PAGES.contains(&it.to_ascii_lowercase().as_str()))
}

/// What a command is about.
struct Subject {
    /// As the tabs and the tree call it: absolute outside of the project.
    name: String,
    file: PathBuf,
    /// The row of the tree it was asked for.
    element: Option<String>,
}

fn subject(s: &State, args: &[Argument]) -> Option<Result<Subject, ApiError>> {
    let given = |wanted: &str| {
        args.iter().find_map(|argument| match &argument.value {
            Value::Text(text) if argument.name == wanted => Some(text.clone()),
            _ => None,
        })
    };
    let paths = &s.project.as_ref()?.paths;
    let element = given(ELEMENT);
    if let Some(name) = element.clone().or_else(|| given(PATH)) {
        return Some(paths.absolute(&name).map(|file| Subject {
            name,
            file,
            element,
        }));
    }
    let file = file_in_front(&s.editor)?;
    let name = paths.name(&file.to_string_lossy());
    Some(name.map(|name| Subject {
        name,
        file,
        element: None,
    }))
}

/// Runs a command of the list; `None`: it is not one of them.
pub(in crate::editor) fn run(
    s: &mut State,
    command: &str,
    args: &[Argument],
    tx: &mut Tx,
) -> Option<Result<(), ApiError>> {
    COMMANDS.iter().find(|(id, ..)| *id == command)?;
    let subject = match subject(s, args) {
        Some(Ok(subject)) => subject,
        Some(Err(error)) => return Some(Err(error)),
        None => return Some(Err(no_editor(command))),
    };
    match command {
        FINDER => person_runs(s, REVEAL_FILE, Argument::new(PATH, subject.name)),
        TERMINAL => {
            let directory = subject.name.rsplit_once('/');
            let directory = directory.map_or("", |(directory, _)| directory);
            person_runs(s, NEW_TERMINAL, Argument::new("directory", directory));
        }
        // The browser is the application the system has for a page.
        ASSOCIATED | BROWSER => open_outside(&s.editor, subject.file),
        FILE_PATH => show_the_places(s, subject, tx),
        HOSTING => {
            let is_in_front = s.editor.front().is_some_and(|tab| tab.name == subject.name);
            let of_the_text = is_in_front && subject.element.is_none();
            copy::open_the_page(s, subject.file, subject.name, of_the_text, tx);
        }
        _ => return None,
    }
    Some(Ok(()))
}

fn person_runs(s: &State, command: &str, argument: Argument) {
    if let Some(project) = &s.project {
        project.runner.run_with(command, vec![argument]);
    }
}

/// The file and the directories above it, up to the root of the disk; the nearest directory is the one chosen first.
fn show_the_places(s: &mut State, subject: Subject, tx: &mut Tx) {
    let is_directory = subject.file.is_dir();
    let lines = subject.file.ancestors().map(|place| {
        let title = place.file_name().map(|name| name.to_string_lossy());
        let title = title.unwrap_or_else(|| place.to_string_lossy());
        Line::Item(Item::new(
            format!("{PLACE}{}", place.display()),
            title.into_owned(),
        ))
    });
    let lines: Vec<Line> = lines.collect();
    let line = usize::from(!is_directory);
    match subject.element {
        Some(element) => tool_windows::open_list(s, PROJECT, &element, lines, line, tx),
        None => view::open_list(
            s,
            view::List {
                line,
                chosen: Some(chosen),
                ..view::List::of_commands(lines)
            },
        ),
    }
}

/// A row of the list was chosen: a directory opens in the file manager, a file is shown there. `false`: it is no such
/// row.
pub(crate) fn chosen(s: &mut State, row: &str) -> bool {
    let Some(place) = row.strip_prefix(PLACE) else {
        return false;
    };
    let place = PathBuf::from(place);
    if place.is_dir() {
        open_outside(&s.editor, place);
    } else if let Some(project) = &s.project
        && let Ok(name) = project.paths.name(&place.to_string_lossy())
    {
        person_runs(s, REVEAL_FILE, Argument::new(PATH, name));
    }
    true
}

/// What the line of the submenu says.
pub(crate) fn title() -> String {
    t!("menus.themes.open_in").into_owned()
}

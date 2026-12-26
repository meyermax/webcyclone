//! The navigation bar (U38, UI-78, docs/decisions/0191): the way to the file in front in one line, from the project over
//! its directories to the file. The person goes to it by a command, walks along it with the arrows and opens under a step
//! what is in it: the entries of a directory, the classes and functions of the file. It is in the status bar, under the
//! title bar or nowhere; the command shows it also then, for as long as the person walks.
//!
//! The way is the one of the document in front, read anew for each frame; while the person walks it stays as it was. The
//! directories are read in the background (AR-4).

#[cfg(test)]
mod tests;
mod view;

use std::path::Path;

use async_channel::{Receiver, Sender};
use rune::{Key, KeyEvent, Tx};
use rust_i18n::t;
use webcyclone_core::{
    ContextKeys,
    api::{
        commands::{Argument, Command},
        manifest::Contribution,
        menus::Menu,
        project::{DirectoryEntry, EntryKind},
        settings::{Setting, SettingChoice},
        values::{Value, ValueKind},
    },
    name_fits,
};

use crate::{
    editor::{
        code_view::{breadcrumbs, settings},
        tabs::popup::{Item, Popup, Pressed},
        take_focus,
    },
    key_contexts::{self, ProjectElement},
    menus::{
        model::{Line, Place as At},
        view::{self as menu_view, Names, Whose},
    },
    palettes::open,
    tool_windows,
    window::{Done, Scene, State},
};

pub(crate) use view::{height, on_top, overlay, view};

/// The command that goes to the bar.
pub const JUMP: &str = "ui.navigation-bar";
/// The commands that put it somewhere, or take it away.
pub const IN_STATUS_BAR: &str = "ui.navigation-bar-in-status-bar";
pub const ON_TOP: &str = "ui.navigation-bar-on-top";
pub const HIDE: &str = "ui.hide-navigation-bar";

/// Where the bar is.
pub const SETTING: &str = "ui.navigation-bar";
/// What the setting is: a place, or none.
pub const STATUS_BAR: &str = "status-bar";
pub const TOP: &str = "top";
pub const HIDDEN: &str = "hidden";

/// The commands of the places, with the place of each.
pub(crate) const PLACES: [(&str, &str); 3] =
    [(IN_STATUS_BAR, STATUS_BAR), (ON_TOP, TOP), (HIDE, HIDDEN)];

/// The key of the bar, which has the keys while the person walks.
pub const BAR: &str = "navigation-bar";
/// The list under a step, and what was typed in it.
pub const LIST: &str = "navigation-bar-list";
pub const TYPED: &str = "navigation-bar-typed";
/// The menu of the right button and its submenu.
pub const MENU: &str = "navigation-bar-menu";
pub const SUBMENU: &str = "navigation-bar-menu-more";

/// The key of a step by its place in the way, from zero.
pub fn step_key(at: usize) -> String {
    format!("{BAR}-{at}")
}

/// The key of a row of the list by its place in it, from zero.
pub fn row_key(at: usize) -> String {
    format!("{LIST}-{at}")
}

/// The key of an item of the menu by its command.
pub fn item_key(command: &str) -> String {
    format!("{MENU}-item-{command}")
}

/// The tool window whose menu a step has.
const PROJECT: &str = "project-tree.project";

/// The entries that the tree of the project does not show either: its setting.
const IGNORED: &str = "project-tree.ignored";
/// What the setting has at first: a program without the tree of the project has no setting.
const USUALLY_IGNORED: [&str; 4] = [".git", ".hg", ".svn", ".DS_Store"];

/// A step of the way.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Step {
    /// In the project, as the names of its files; the project itself has an empty one, a file from elsewhere the whole
    /// path.
    path: String,
    name: String,
    is_file: bool,
}

/// What a row of the list is.
#[derive(Clone, Debug, PartialEq, Eq)]
enum What {
    Directory(String),
    File(String),
    /// A class or a function of the document in front, by its id, and where it begins.
    Part(u64, usize),
}

/// What is open under the step the person is at.
enum List {
    Closed,
    /// The directory is being read: the number of the reading, and whether a list was open before, which stays.
    Reading {
        number: u64,
        is_open: bool,
    },
    /// There is nothing in it, or it cannot be read.
    Empty,
    Open {
        rows: Vec<Row>,
        popup: Popup<usize>,
    },
}

impl List {
    fn is_open(&self) -> bool {
        match self {
            Self::Closed => false,
            Self::Reading { is_open, .. } => *is_open,
            Self::Empty | Self::Open { .. } => true,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Row {
    title: String,
    what: What,
    /// How many others it is in, in the file.
    depth: usize,
}

/// The person walks along the bar.
struct Walk {
    steps: Vec<Step>,
    /// The step they are at.
    at: usize,
    list: List,
    /// What had the focus: it gets it back.
    return_to: Option<String>,
}

/// The menu of a step while it is open.
struct OpenMenu {
    menu: menu_view::Open,
    at: (f32, f32),
    /// What the commands of the menu see: the tree of the project with the step as its element.
    context: ContextKeys,
    return_to: Option<String>,
}

/// The rows of a directory that was read, with the number of the reading.
type Came = (u64, Vec<Row>);

/// The state of the bar.
pub struct NavigationBar {
    walk: Option<Walk>,
    menu: Option<OpenMenu>,
    readings: u64,
    came: (Sender<Came>, Receiver<Came>),
}

impl Default for NavigationBar {
    fn default() -> Self {
        Self {
            walk: None,
            menu: None,
            readings: 0,
            came: async_channel::unbounded(),
        }
    }
}

impl NavigationBar {
    /// The lines of the menu of a step while it is open.
    pub fn menu(&self) -> Option<&[Line]> {
        Some(self.menu.as_ref()?.menu.lines())
    }
}

/// The setting and the commands, for the plugin `ui`.
pub fn contributions() -> impl Iterator<Item = Contribution> {
    let choice = |(value, title): (&str, &str)| SettingChoice {
        value: Value::Text(value.into()),
        title_key: title.into(),
    };
    let setting = Setting {
        key: SETTING.into(),
        kind: ValueKind::Text,
        default: Value::Text(STATUS_BAR.into()),
        description_key: "settings.navigation_bar".into(),
        choices: [
            (STATUS_BAR, "navigation_bar.in_status_bar"),
            (TOP, "navigation_bar.top"),
            (HIDDEN, "navigation_bar.hidden"),
        ]
        .map(choice)
        .into(),
        program: false,
    };
    let command = |(id, title): (&str, &str)| -> Contribution {
        Command {
            id: id.into(),
            title_key: title.into(),
            condition: None,
            parameters: Vec::new(),
        }
        .into()
    };
    let commands = [
        (JUMP, "commands.navigation_bar"),
        (IN_STATUS_BAR, "commands.navigation_bar_in_status_bar"),
        (ON_TOP, "commands.navigation_bar_on_top"),
        (HIDE, "commands.hide_navigation_bar"),
    ];
    std::iter::once(setting.into()).chain(commands.map(command))
}

/// Does a command of the bar.
pub fn run(s: &mut State, command: &str, args: Vec<Argument>, tx: &mut Tx) -> Done {
    if command == JUMP {
        jump(s, tx);
        return Done::Did(Ok(()));
    }
    let Some((_, place)) = PLACES.iter().find(|(id, _)| *id == command) else {
        return Done::NotMine(args);
    };
    settings::set(s, SETTING, Value::Text((*place).to_owned()));
    Done::Did(Ok(()))
}

/// Where the bar is now: [`STATUS_BAR`], [`TOP`], or nowhere.
fn place(s: &State) -> Option<&'static str> {
    let project = s.project.as_ref()?;
    let chosen = settings::choice(&project.settings, SETTING);
    let is_walking = s.navigation_bar.walk.is_some();
    let has_status_bar = !crate::shell::status_widgets::is_hidden(s);
    match chosen.as_str() {
        TOP if is_walking || !s.view_modes.is_quiet() => Some(TOP),
        STATUS_BAR if has_status_bar => Some(STATUS_BAR),
        // Only for the walk: where there is a place.
        _ if is_walking && has_status_bar => Some(STATUS_BAR),
        _ if is_walking => Some(TOP),
        _ => None,
    }
}

/// The way to the document in front, or only to the project when nothing of it is in front.
fn way(s: &State) -> Vec<Step> {
    let Some(project) = &s.project else {
        return Vec::new();
    };
    let root = Step {
        path: String::new(),
        name: crate::projects::titles::name_of(&project.root),
        is_file: false,
    };
    let front = match s.editor.front_view() {
        Some(_) => None,
        None => s.editor.front().map(|tab| tab.name.as_str()),
    };
    let Some(file) = front else {
        return vec![root];
    };
    if Path::new(file).is_absolute() {
        let name = file.rsplit('/').next().unwrap_or(file);
        return vec![Step {
            path: file.to_owned(),
            name: name.to_owned(),
            is_file: true,
        }];
    }
    let mut steps = vec![root];
    let ends = file.match_indices('/').map(|(at, _)| at);
    let mut start = 0;
    for end in ends.chain([file.len()]) {
        steps.push(Step {
            path: file[..end].to_owned(),
            name: file[start..end].to_owned(),
            is_file: end == file.len(),
        });
        start = end + 1;
    }
    steps
}

/// The steps that are drawn.
fn steps(s: &State) -> Vec<Step> {
    match &s.navigation_bar.walk {
        Some(walk) => walk.steps.clone(),
        None => way(s),
    }
}

/// The command: the person is at the last step.
fn jump(s: &mut State, tx: &mut Tx) {
    let last = way(s).len().saturating_sub(1);
    walk(s, last, tx);
}

/// The person is at a step; the walk begins if they were elsewhere.
fn walk(s: &mut State, at: usize, tx: &mut Tx) {
    if s.navigation_bar.walk.is_none() {
        let steps = way(s);
        if steps.is_empty() {
            return;
        }
        s.navigation_bar.walk = Some(Walk {
            steps,
            at: 0,
            list: List::Closed,
            return_to: tx.focused().map(str::to_owned),
        });
    }
    if let Some(walk) = &mut s.navigation_bar.walk {
        walk.at = at.min(walk.steps.len() - 1);
        walk.list = List::Closed;
    }
    tx.focus(BAR, false);
}

/// The walk ends; what had the focus has it again.
fn leave(s: &mut State, tx: &mut Tx) {
    let walk = s.navigation_bar.walk.take();
    if let Some(key) = walk.and_then(|walk| walk.return_to) {
        tx.return_focus(key, false);
    }
}

/// The focus went elsewhere, but not into the list of the bar.
fn lost_the_focus(s: &mut State) {
    let walk = s.navigation_bar.walk.as_ref();
    if walk.is_some_and(|walk| !walk.list.is_open()) {
        s.navigation_bar.walk = None;
    }
}

/// Opens what is in the step the person is at.
fn open_list(s: &mut State) {
    let Some(walk) = &s.navigation_bar.walk else {
        return;
    };
    let step = walk.steps[walk.at].clone();
    if step.is_file {
        let parts = breadcrumbs::parts(&s.editor).unwrap_or_default();
        let rows = parts.into_iter().map(|part| Row {
            title: part.title,
            what: What::Part(part.tab, part.at),
            depth: part.depth,
        });
        let rows = rows.collect();
        shows(s, rows);
        return;
    }
    let Some(project) = &s.project else {
        return;
    };
    s.navigation_bar.readings += 1;
    let number = s.navigation_bar.readings;
    let (files, bell) = (project.host.project.clone(), s.bell.clone());
    let ignored = match project.host.settings.get(IGNORED.into()) {
        Ok(Value::Texts(names)) => names,
        _ => USUALLY_IGNORED.map(str::to_owned).into(),
    };
    let send = s.navigation_bar.came.0.clone();
    project.runtime.spawn(Box::pin(async move {
        let entries = files.read_directory(step.path.clone()).await;
        let rows = rows_of(&step.path, entries.unwrap_or_default(), &ignored);
        // The window may be gone.
        if send.try_send((number, rows)).is_ok() {
            bell.ring();
        }
    }));
    if let Some(walk) = &mut s.navigation_bar.walk {
        walk.list = List::Reading {
            number,
            is_open: walk.list.is_open(),
        };
    }
}

/// The rows of a directory: its directories, then its files, by their names.
fn rows_of(directory: &str, entries: Vec<DirectoryEntry>, ignored: &[String]) -> Vec<Row> {
    let entries = entries.into_iter();
    let mut entries: Vec<DirectoryEntry> = entries
        .filter(|entry| {
            !ignored
                .iter()
                .any(|name| name_fits(name.trim(), &entry.name))
        })
        .filter(|entry| matches!(entry.kind, EntryKind::Directory | EntryKind::File))
        .collect();
    entries.sort_by_cached_key(|entry| {
        let is_file = matches!(entry.kind, EntryKind::File);
        (is_file, entry.name.to_lowercase(), entry.name.clone())
    });
    let rows = entries.into_iter().map(|entry| {
        let path = match directory {
            "" => entry.name.clone(),
            directory => format!("{directory}/{}", entry.name),
        };
        Row {
            title: entry.name,
            what: match entry.kind {
                EntryKind::Directory => What::Directory(path),
                _ => What::File(path),
            },
            depth: 0,
        }
    });
    rows.collect()
}

/// The list of the step has these rows; the one that leads to the next step is highlighted.
fn shows(s: &mut State, rows: Vec<Row>) {
    let Some(walk) = &mut s.navigation_bar.walk else {
        return;
    };
    let items = rows.iter().enumerate().map(|(at, row)| Item {
        what: at,
        name: at.to_string(),
        title: row.title.clone(),
        keys: None,
        is_available: true,
    });
    let Some(mut popup) = Popup::list(items.collect()) else {
        walk.list = List::Empty;
        return;
    };
    let next = walk.steps.get(walk.at + 1);
    let leads = |row: &Row| match &row.what {
        What::Directory(path) | What::File(path) => next.is_some_and(|next| next.path == *path),
        What::Part(..) => false,
    };
    if let Some(at) = rows.iter().position(leads) {
        popup.highlight(at);
    }
    walk.list = List::Open { rows, popup };
}

/// What was read since the frame before.
pub fn poll(s: &mut State) -> bool {
    let mut is_new = false;
    while let Ok((number, rows)) = s.navigation_bar.came.1.try_recv() {
        let walk = s.navigation_bar.walk.as_ref();
        if walk.is_some_and(
            |walk| matches!(walk.list, List::Reading { number: wanted, .. } if wanted == number),
        ) {
            shows(s, rows);
            is_new = true;
        }
    }
    is_new
}

/// Closes the list; the person stays at its step.
fn close_list(s: &mut State, tx: &mut Tx) {
    if let Some(walk) = &mut s.navigation_bar.walk {
        walk.list = List::Closed;
        tx.focus(BAR, false);
    }
}

/// A row of the list was chosen: a directory is the next step, with its own list; a file opens; the caret goes to a part
/// of the file.
fn choose(s: &mut State, row: usize, tx: &mut Tx) {
    let Some(walk) = &mut s.navigation_bar.walk else {
        return;
    };
    let List::Open { rows, .. } = &walk.list else {
        return;
    };
    let Some(Row { title, what, .. }) = rows.get(row).cloned() else {
        return;
    };
    match what {
        What::Directory(path) => {
            walk.steps.truncate(walk.at + 1);
            walk.steps.push(Step {
                path,
                name: title,
                is_file: false,
            });
            walk.at += 1;
            open_list(s);
        }
        What::File(path) => {
            leave(s, tx);
            take_focus(&mut s.editor);
            if let Some(project) = &s.project
                && let Err(error) = open::open_file(&project.runner, &path, None)
            {
                project.messages.command_failed(error);
            }
        }
        What::Part(tab, at) => {
            leave(s, tx);
            breadcrumbs::go(&mut s.editor, tab, at);
        }
    }
}

/// Moves along the way; a list that is open opens under the other step.
fn step_by(s: &mut State, by: isize) {
    let Some(walk) = &mut s.navigation_bar.walk else {
        return;
    };
    let Some(at) = walk.at.checked_add_signed(by) else {
        return;
    };
    if at >= walk.steps.len() {
        return;
    }
    walk.at = at;
    if !matches!(walk.list, List::Closed) {
        open_list(s);
    }
}

/// A key of the bar while no list is open.
fn key_of_the_bar(s: &mut State, event: &KeyEvent, tx: &mut Tx) -> bool {
    let Some(walk) = &s.navigation_bar.walk else {
        return false;
    };
    let last = walk.steps.len() as isize;
    match &event.key {
        Key::Left => step_by(s, -1),
        Key::Right => step_by(s, 1),
        Key::Home => step_by(s, -(walk.at as isize)),
        Key::End => step_by(s, last - 1 - walk.at as isize),
        Key::Down | Key::Up | Key::Enter => open_list(s),
        Key::Escape => leave(s, tx),
        _ => return false,
    }
    true
}

/// A key of the list.
fn key_of_the_list(s: &mut State, event: &KeyEvent, tx: &mut Tx) -> bool {
    let Some(walk) = &mut s.navigation_bar.walk else {
        return false;
    };
    let is_last = walk.at + 1 == walk.steps.len();
    let pressed = match (&event.key, &mut walk.list) {
        (Key::Left, _) => {
            step_by(s, -1);
            return true;
        }
        (Key::Right, _) if !is_last => {
            step_by(s, 1);
            return true;
        }
        // From the last step the way goes on into the highlighted directory.
        (Key::Right, List::Open { rows, popup }) => {
            let row = popup.highlighted();
            let inside = row.filter(|row| matches!(rows[*row].what, What::Directory(_)));
            if let Some(row) = inside {
                choose(s, row, tx);
            }
            return true;
        }
        (_, List::Open { popup, .. }) => popup.key(event),
        (Key::Escape, _) => Pressed::Closes,
        _ => return false,
    };
    match pressed {
        Pressed::NotMine => return false,
        Pressed::Stays => reveal(s, tx),
        Pressed::Closes => close_list(s, tx),
        Pressed::Chose(row) => choose(s, row, tx),
    }
    true
}

fn reveal(s: &State, tx: &mut Tx) {
    let walk = s.navigation_bar.walk.as_ref();
    if let Some(List::Open { popup, .. }) = walk.map(|walk| &walk.list)
        && let Some(row) = popup.highlighted()
    {
        tx.scroll_into_view(row_key(row));
    }
}

/// A press on a step: its list opens.
fn press(s: &mut State, at: usize, tx: &mut Tx) {
    walk(s, at, tx);
    open_list(s);
}

const WHOSE: Whose = Whose {
    open: |s| Some(&mut s.navigation_bar.menu.as_mut()?.menu),
    choose: |s, command, tx| {
        let Some(open) = s.navigation_bar.menu.take() else {
            return;
        };
        if let Some(key) = open.return_to {
            tx.return_focus(key, false);
        }
        if let Some(project) = &s.project {
            project.runner.run(command, &open.context);
        }
    },
    close: close_menu,
    names: |_| Names {
        menu: MENU.into(),
        submenu: SUBMENU.into(),
        item: item_key(""),
        theme: format!("{MENU}-theme-"),
    },
    is_modal: true,
};

fn close_menu(s: &mut State, tx: &mut Tx) {
    let open = s.navigation_bar.menu.take();
    if let Some(key) = open.and_then(|open| open.return_to) {
        tx.return_focus(key, false);
    }
}

/// The right button on a step: the menu its element has in the tree of the project.
fn open_menu(s: &mut State, step: &Step, at: (f32, f32), tx: &mut Tx) {
    let mut context = ContextKeys::new();
    context.add(key_contexts::MAIN_WINDOW);
    context.set(key_contexts::TOOL_WINDOW, PROJECT);
    context.set(key_contexts::TOOL_WINDOW_CONTENT, "tree");
    context.set_element(step.path.clone());
    let kind = ProjectElement::of(&step.path, !step.is_file);
    context.set(key_contexts::PROJECT_ELEMENT, kind.as_str());
    let lines = tool_windows::lines_of_the_menu(s, &Menu::ToolWindow(PROJECT.into()), &context);
    let Some(menu) = menu_view::Open::new(lines, At::default()) else {
        return;
    };
    let walk = s.navigation_bar.walk.take();
    let return_to = match walk {
        Some(walk) => walk.return_to,
        None => tx.focused().map(str::to_owned),
    };
    s.navigation_bar.menu = Some(OpenMenu {
        menu,
        at,
        context,
        return_to,
    });
}

/// The names of the steps, the one the person is at in brackets, for the tests.
#[cfg(test)]
fn shown(s: &State) -> String {
    let at = s.navigation_bar.walk.as_ref().map(|walk| walk.at);
    let steps = steps(s).into_iter().enumerate();
    let names = steps.map(|(place, step)| match at == Some(place) {
        true => format!("[{}]", step.name),
        false => step.name,
    });
    names.collect::<Vec<_>>().join(" > ")
}

/// The rows of the open list, the highlighted one after `* `, for the tests.
#[cfg(test)]
fn listed(s: &State) -> Vec<String> {
    let walk = s.navigation_bar.walk.as_ref();
    let Some(List::Open { rows, popup }) = walk.map(|walk| &walk.list) else {
        return Vec::new();
    };
    let shown = popup.shown().map(|(at, _)| {
        let mark = if popup.highlighted() == Some(at) {
            "* "
        } else {
            ""
        };
        format!("{mark}{}{}", "  ".repeat(rows[at].depth), rows[at].title)
    });
    shown.collect()
}

/// The scenes of the bar.
pub const SCENES: &[Scene] = &[
    ("u38-navigation-bar", |s| scene(s)),
    ("u38-navigation-bar-dark", |s| {
        scene(s);
        crate::window::set_dark(s, true);
    }),
];

/// The list of the second step with what a project has.
fn scene(s: &mut State) {
    let step = |path: &str, name: &str, is_file| Step {
        path: path.into(),
        name: name.into(),
        is_file,
    };
    s.navigation_bar.walk = Some(Walk {
        steps: vec![
            step("", "sample", false),
            step("src", "src", false),
            step("src/main.ts", "main.ts", true),
        ],
        at: 1,
        list: List::Closed,
        return_to: None,
    });
    let entry = |(name, kind): (&str, EntryKind)| DirectoryEntry {
        name: name.into(),
        kind,
        symbolic_link: false,
    };
    let entries = [
        ("orders", EntryKind::Directory),
        ("tests", EntryKind::Directory),
        ("main.ts", EntryKind::File),
        ("styles.css", EntryKind::File),
        ("view.tsx", EntryKind::File),
    ];
    shows(s, rows_of("src", entries.map(entry).into(), &[]));
}

/// What the bar is called for a screen reader.
fn label() -> String {
    t!("navigation_bar.label").into_owned()
}

//! The menus of the title bar (U24, docs/decisions/0191): the one of the gear at its right, with what the program is set
//! up with, and the one of the right button, about how the person marks the project. An item with a command is there only
//! while the command is, with its keys from the keymap.

use std::path::{Path, PathBuf};

use rune::{Align, Cx, El, FileDialogOptions, FileDialogResult, Key, KeyEvent, Side, Tx};
use rust_i18n::t;
use webcyclone_core::api::{
    commands::Command,
    manifest::Contribution,
    settings::Setting,
    values::{Value, ValueKind},
};

use crate::{
    editor::{code_view::settings, kinds::picture, runs::widget},
    menus::{
        model::{Item, Line, Place},
        view::{self, Names, Whose},
    },
    own_menus::{self, ROOM, TOOLBAR, TOOLBAR_SHOWN, plugin::ADD_TO_TOOLBAR},
    palettes,
    projects::{plugin, titles::name_of},
    settings_window::{self, Page},
    switcher::mark::{Mark, NAMES},
    tool_windows::shown_keys,
    window::{Scene, State},
};

/// Whether the bar takes the color of the project.
pub const GRADIENT_SETTING: &str = "ui.project-gradient";

/// The buttons at the right of the bar.
pub const SEARCH_ID: &str = "title-bar-search";
pub const GEAR_ID: &str = "title-bar-settings";
/// The open menu and the submenu in it.
pub const MENU: &str = "title-menu";
pub const SUBMENU: &str = "title-menu-more";

/// The file in front, in the bar without its buttons (U57).
pub const FILE_ID: &str = "title-bar-file";
/// Shows and hides the buttons of the bar.
pub const TOGGLE_TOOLBAR: &str = "ui.toggle-toolbar";

/// The key of the button of a command.
pub fn button_key(command: &str) -> String {
    format!("title-bar-button-{command}")
}

/// The key of an item by its name: the command, or one of the names below.
pub fn item_key(name: &str) -> String {
    format!("title-menu-item-{name}")
}

/// The key of the line that opens a submenu.
pub fn submenu_key(name: &str) -> String {
    format!("title-menu-theme-{name}")
}

const WIDTH: f32 = 240.;

/// The names of the items that are no commands.
pub const KEYMAP: &str = "keymap";
pub const SET_ICON: &str = "set-icon";
pub const REMOVE_ICON: &str = "remove-icon";
pub const GRADIENT: &str = "gradient";
pub const CUSTOMIZE: &str = "customize";
/// What is done with the button the menu is about.
pub const REMOVE: &str = "remove-button";
pub const TO_THE_LEFT: &str = "button-left";
pub const TO_THE_RIGHT: &str = "button-right";
/// The submenu of the colors, and what stands before the name of one; without a name it is the color of the name.
pub const COLORS: &str = "colors";
const COLOR: &str = "color-";

/// The name of the item of a color; `None`: of the one the name of the project gives.
pub fn color_item(color: Option<&str>) -> String {
    format!("{COLOR}{}", color.unwrap_or_default())
}

/// A menu while it is open.
pub(crate) struct Opened {
    menu: view::Open,
    spot: Spot,
    /// The item of the bar it is about, by its name in the setting (U57).
    button: Option<String>,
    /// What had the focus: it gets it back.
    return_to: Option<String>,
}

/// Where it hangs.
#[derive(Clone, Copy)]
enum Spot {
    /// Where the pointer was, in the points of the window.
    At(f32, f32),
    UnderTheGear,
    /// Under a button of the runs (R1).
    Under(&'static str),
}

const WHOSE: Whose = Whose {
    open: |s| s.shell.title_menu.as_mut().map(|open| &mut open.menu),
    choose,
    close,
    names: |_| Names {
        menu: MENU.into(),
        submenu: SUBMENU.into(),
        item: item_key(""),
        theme: submenu_key(""),
    },
    is_modal: true,
};

/// The setting, for the plugin `ui`.
pub fn contributions() -> impl Iterator<Item = Contribution> {
    let setting = Setting {
        key: GRADIENT_SETTING.into(),
        kind: ValueKind::Boolean,
        default: Value::Boolean(false),
        description_key: "settings.project_gradient".into(),
        choices: Vec::new(),
        program: false,
    };
    let toggle = Command {
        id: TOGGLE_TOOLBAR.into(),
        title_key: "commands.toggle_toolbar".into(),
        condition: None,
        parameters: Vec::new(),
    };
    [setting.into(), toggle.into()].into_iter()
}

/// What the bar has after the project; `None`: the person hid its buttons.
pub(super) fn toolbar(s: &State) -> Option<Vec<String>> {
    let settings = &s.project.as_ref()?.settings;
    settings::is_on(settings, TOOLBAR_SHOWN).then(|| own_menus::toolbar(settings))
}

/// Whether the bar has this item.
pub(super) fn has(s: &State, item: &str) -> bool {
    toolbar(s).is_some_and(|items| items.iter().any(|it| it == item))
}

/// Runs the command of the bar; `false`: it is another one.
pub(super) fn run(s: &mut State, command: &str) -> bool {
    if command != TOGGLE_TOOLBAR {
        return false;
    }
    let is_shown = toolbar(s).is_some();
    settings::set(s, TOOLBAR_SHOWN, Value::Boolean(!is_shown));
    true
}

/// The item of a command; `None`: nobody has it.
fn command(s: &State, id: &str, title: Option<String>) -> Option<Line> {
    let project = s.project.as_ref()?;
    let entry = project.registry.find::<Command>(id)?;
    let title = title.unwrap_or_else(|| {
        let (plugin, key) = (entry.plugin.as_str(), &entry.value.title_key);
        project.registry.text(plugin, key, &rust_i18n::locale())
    });
    let keymap = project.keymap.keymap();
    Some(Line::Item(Item {
        keys: keymap.shortcuts(id).first().map(shown_keys),
        ..Item::new(id, title)
    }))
}

/// What the gear shows.
fn of_the_gear(s: &State) -> Vec<Line> {
    let of_the_program = [
        command(
            s,
            crate::plugin::OPEN_SETTINGS,
            Some(t!("menu.settings").into_owned()),
        ),
        command(s, "plugins.toggle", None),
    ];
    let of_the_person = [
        command(s, crate::schemes::QUICK_SWITCH, None),
        Page::KEYMAP
            .title()
            .map(|title| Line::Item(Item::new(KEYMAP, title))),
    ];
    let mut lines: Vec<Line> = of_the_program.into_iter().flatten().collect();
    lines.push(Line::Separator);
    lines.extend(of_the_person.into_iter().flatten());
    lines
}

/// What the right button shows.
fn of_the_project(s: &State) -> Option<Vec<Line>> {
    let mark = s.projects.program.as_ref()?.mark_of(&root(s)?);
    let color = |color: Option<&'static str>, title: String| {
        Line::Item(Item {
            is_checked: Some(mark.color == color),
            ..Item::new(color_item(color), title)
        })
    };
    let mut colors = vec![
        color(None, t!("title_menu.color_of_the_name").into_owned()),
        Line::Separator,
    ];
    colors.extend(NAMES.map(|name| color(Some(name), title_of(name))));
    let mut lines = vec![
        Line::Submenu {
            name: COLORS.into(),
            title: t!("title_menu.colors").into_owned(),
            lines: colors,
        },
        Line::Item(Item::new(SET_ICON, t!("title_menu.set_icon"))),
    ];
    if mark.picture.is_some() {
        let remove = Item::new(REMOVE_ICON, t!("title_menu.remove_icon"));
        lines.push(Line::Item(remove));
    }
    lines.extend([
        Line::Item(Item::new(plugin::RENAME, t!("title_menu.rename"))),
        Line::Separator,
        Line::Item(Item {
            is_checked: Some(has_gradient(s)),
            ..Item::new(GRADIENT, t!("title_menu.gradient"))
        }),
    ]);
    Some(lines)
}

/// What changes the bar itself.
fn of_the_bar(s: &State) -> impl Iterator<Item = Line> {
    let shown = command(s, TOGGLE_TOOLBAR, Some(t!("menu.toolbar").into_owned()));
    let shown = shown.map(|line| match line {
        Line::Item(item) => Line::Item(Item {
            is_checked: Some(toolbar(s).is_some()),
            ..item
        }),
        line => line,
    });
    let customize = Item::new(CUSTOMIZE, t!("own_menus.button.customize"));
    let lines = [
        shown,
        command(s, ADD_TO_TOOLBAR, None),
        Some(Line::Item(customize)),
    ];
    lines.into_iter().flatten()
}

/// The right button on an item of the bar.
pub(super) fn about_a_button(s: &mut State, item: &str, (x, y): (f32, f32), tx: &mut Tx) {
    let items = toolbar(s).unwrap_or_default();
    let is_at = |end: Option<&String>| end.is_some_and(|it| it == item);
    let line = |name: &str, title: String, is_available| {
        Line::Item(Item {
            is_available,
            ..Item::new(name, title)
        })
    };
    let (is_first, is_last) = (is_at(items.first()), is_at(items.last()));
    let mut lines = vec![
        line(REMOVE, t!("own_menus.button.remove").into_owned(), true),
        line(
            TO_THE_LEFT,
            t!("own_menus.button.left").into_owned(),
            !is_first,
        ),
        line(
            TO_THE_RIGHT,
            t!("own_menus.button.right").into_owned(),
            !is_last,
        ),
        Line::Separator,
    ];
    lines.extend(of_the_bar(s));
    open(s, lines, Spot::At(x, y), tx);
    if let Some(open) = &mut s.shell.title_menu {
        open.button = Some(item.to_owned());
    }
}

/// Does with an item of the bar what its menu says.
fn change_the_bar(s: &mut State, name: &str, item: &str) {
    let mut items = toolbar(s).unwrap_or_default();
    match name {
        REMOVE => items.retain(|it| it != item || it == ROOM),
        _ => items = own_menus::moved(items, item, name == TO_THE_RIGHT),
    }
    settings::set(s, TOOLBAR, Value::Texts(items));
}

fn title_of(color: &str) -> String {
    let title = match color {
        "red" => t!("title_menu.color.red"),
        "orange" => t!("title_menu.color.orange"),
        "ochre" => t!("title_menu.color.ochre"),
        "green" => t!("title_menu.color.green"),
        "sea-green" => t!("title_menu.color.sea_green"),
        "teal" => t!("title_menu.color.teal"),
        "blue" => t!("title_menu.color.blue"),
        "indigo" => t!("title_menu.color.indigo"),
        "purple" => t!("title_menu.color.purple"),
        "magenta" => t!("title_menu.color.magenta"),
        other => other.into(),
    };
    title.into_owned()
}

/// Whether the person wants the color of the project in the bar.
pub(super) fn has_gradient(s: &State) -> bool {
    let project = s.project.as_ref();
    project.is_some_and(|project| settings::is_on(&project.settings, GRADIENT_SETTING))
}

/// The root the marks of the project of the window are kept by.
fn root(s: &State) -> Option<PathBuf> {
    let paths = &s.project.as_ref()?.paths;
    Some(paths.real_root().unwrap_or(paths.root()).to_owned())
}

fn open(s: &mut State, lines: Vec<Line>, spot: Spot, tx: &mut Tx) {
    // One that is open gives its place, and what had the focus before it.
    let before = s.shell.title_menu.take();
    let return_to = match before {
        Some(open) => open.return_to,
        None => tx.focused().map(str::to_owned),
    };
    let menu = view::Open::new(lines, Place::default());
    s.shell.title_menu = menu.map(|menu| Opened {
        menu,
        spot,
        button: None,
        return_to,
    });
}

/// A press on the gear.
pub(super) fn gear(s: &mut State, tx: &mut Tx) {
    let lines = of_the_gear(s);
    open(s, lines, Spot::UnderTheGear, tx);
}

/// The menu of a button of the bar, whose key is `button`.
pub(crate) fn open_under(s: &mut State, lines: Vec<Line>, button: &'static str, tx: &mut Tx) {
    open(s, lines, Spot::Under(button), tx);
}

/// The right button on the bar or on the button of the project.
pub(super) fn about_the_project(s: &mut State, (x, y): (f32, f32), tx: &mut Tx) {
    let mut lines = of_the_project(s).unwrap_or_default();
    if !lines.is_empty() {
        lines.push(Line::Separator);
    }
    lines.extend(of_the_bar(s));
    open(s, lines, Spot::At(x, y), tx);
}

fn close(s: &mut State, tx: &mut Tx) {
    let closed = s.shell.title_menu.take();
    if let Some(key) = closed.and_then(|open| open.return_to) {
        tx.return_focus(key, false);
    }
}

/// An item was chosen: the menu closes, then what the item says is done.
fn choose(s: &mut State, name: &str, tx: &mut Tx) {
    let button = s.shell.title_menu.as_mut();
    let button = button.and_then(|open| open.button.take());
    close(s, tx);
    if widget::chose(s, name) {
        return;
    }
    match name {
        REMOVE | TO_THE_LEFT | TO_THE_RIGHT => {
            if let Some(button) = button {
                change_the_bar(s, name, &button);
            }
        }
        CUSTOMIZE => settings_window::open_at(s, Page::MENUS_AND_TOOLBARS, tx),
        KEYMAP => settings_window::open_at(s, Page::KEYMAP, tx),
        SET_ICON => ask_for_a_picture(tx),
        REMOVE_ICON => mark(s, |mark| mark.picture = None),
        GRADIENT => settings::set(s, GRADIENT_SETTING, Value::Boolean(!has_gradient(s))),
        name => match name.strip_prefix(COLOR) {
            Some(color) => mark(s, |mark| mark.color = Mark::color_named(color)),
            None => {
                crate::editor::take_focus(&mut s.editor);
                let context = palettes::place_keys(s, tx);
                palettes::run_bound(s, name, &context, tx);
            }
        },
    }
}

/// Changes how the project of the window is marked.
fn mark(s: &mut State, change: impl FnOnce(&mut Mark)) {
    let Some((program, root)) = s.projects.program.clone().zip(root(s)) else {
        return;
    };
    let mut mark = program.mark_of(&root);
    change(&mut mark);
    program.mark(&root, mark);
}

/// The project of the window is called so; an empty name, or the one of the directory, is none of the person's.
pub(crate) fn rename(s: &mut State, name: &str) {
    let of_the_directory = root(s).map(|root| name_of(&root));
    let name = Some(name.trim().to_owned());
    let name = name.filter(|name| !name.is_empty() && Some(name) != of_the_directory.as_ref());
    mark(s, |mark| mark.name = name);
}

/// Asks the system for the file of the picture.
fn ask_for_a_picture(tx: &mut Tx) {
    let title = t!("title_menu.set_icon").into_owned();
    let options = FileDialogOptions {
        title: title.clone(),
        filters: vec![(title, picture::EXTENSIONS.map(str::to_owned).into())],
        ..FileDialogOptions::default()
    };
    tx.open_file(options, |s: &mut State, chosen: FileDialogResult, _| {
        if let Ok(Some(file)) = chosen {
            chose(s, &file);
        }
    });
}

fn chose(s: &mut State, file: &Path) {
    // The same file may have another picture by now.
    s.switcher.pictures.forget(file);
    mark(s, |mark| mark.picture = Some(file.to_owned()));
}

/// The open menu, over the window.
pub(super) fn overlay(s: &State, cx: &Cx<State>) -> Option<El> {
    let open = s.shell.title_menu.as_ref()?;
    let height = cx.window_size().1;
    let label = match open.spot {
        Spot::At(..) if open.button.is_some() => t!("menu.toolbar"),
        Spot::At(..) => t!("title_menu.project"),
        Spot::UnderTheGear => t!("title_menu.gear"),
        Spot::Under(_) => t!("editor.runs.title"),
    };
    let placed = |menu: El| {
        let menu = menu
            .label(label.into_owned())
            .focusable(true)
            .autofocus()
            .no_focus_ring()
            .modal_tx(true, close)
            .on_key(key);
        match open.spot {
            Spot::At(x, y) => view::under_the_pointer(menu, &open.menu, (x, y), height),
            Spot::UnderTheGear => menu.anchored(GEAR_ID, Side::Bottom, Align::End, 4.),
            Spot::Under(button) => menu.anchored(button, Side::Bottom, Align::Start, 4.),
        }
    };
    let mut menus = view::overlay(s, &open.menu, WHOSE, WIDTH, height, placed).into_iter();
    // A press in a submenu is one in the menu, which takes every other one: the submenus are inside it.
    Some(menus.next()?.children(menus))
}

/// The keys of the menu; what is typed is not for the text behind it either.
fn key(s: &mut State, event: &KeyEvent, tx: &mut Tx) -> bool {
    let is_typed = matches!(event.key, Key::Text(_)) && !event.mods.cmd && !event.mods.ctrl;
    view::key(s, event, WHOSE, tx) || is_typed
}

/// The lines of the open menu, for the tests.
#[cfg(test)]
pub(crate) fn lines(s: &State) -> Option<&[Line]> {
    Some(s.shell.title_menu.as_ref()?.menu.lines())
}

/// The scenes of the menus.
pub const SCENES: &[Scene] = &[
    ("u24-title-bar-gear", |s| {
        let lines = of_the_gear(s);
        scene(s, lines, Spot::UnderTheGear);
    }),
    ("u24-title-bar-project", |s| {
        let lines = of_the_project(s).unwrap_or_default();
        scene(s, lines, Spot::At(120., 20.));
    }),
];

fn scene(s: &mut State, lines: Vec<Line>, spot: Spot) {
    let menu = view::Open::new(lines, Place::default());
    s.shell.title_menu = menu.map(|menu| Opened {
        menu,
        spot,
        button: None,
        return_to: None,
    });
}

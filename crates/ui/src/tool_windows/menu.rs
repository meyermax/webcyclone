//! The menus of a tool window. The one of the button "⋮" in its title has what is about the window, with a check mark
//! where a setting is on (`Menu::ToolWindowTitle`, docs/decisions/0194).
//!
//! The one of the right button (PL-5, UI-23, docs/decisions/0147, 0157): the items that plugins add
//! to the menu of the window (`menus.menu-item`, `Menu::ToolWindow`), in their groups with a line between two groups,
//! each with the keys that run its command where the focus is, gray where the command is not available. The right
//! button selects the row under the pointer first, so the command gets that row as any command of the window gets the
//! selected one (`menus.wit`). The contract has no submenus: the core knows the commands that go into one ([`THEMES`],
//! U8, docs/decisions/0189). The menu is one of the window ([`crate::menus`]).

use std::collections::BTreeMap;

use rune::{Align, El, KeyContext, KeyEvent, Side, Tx};
use rust_i18n::t;
use webcyclone_core::{
    ContextKeys, Keymap, Keys, SettingsStore,
    api::{
        commands::Command,
        manifest::Contribution,
        menus::{Menu, TitleItem},
        settings::Settings as _,
        values::Value,
    },
};
use webcyclone_view_api::MenuLine as ViewMenuLine;

use super::{
    host::WantedMenu,
    options::PROJECT,
    panel::{Content, Panel},
    view::{action_key, content_key, options_key, row_key},
};
use crate::{
    editor::{
        code_view::settings,
        menu::{git, marks, open_in, run},
        services::plugin as services,
        views,
    },
    file_templates,
    menus::{
        Item, Line, Place,
        model::{Added, Press, Theme, arranged},
        view::{self, Names, Whose},
    },
    own_menus,
    plugin::{HIDE_ACTIVE_TOOL_WINDOW, SHRINK_TOOL_WINDOW, STRETCH_TOOL_WINDOW},
    shell::moving::MAXIMIZE,
    window::State,
};

/// The key of the menu of a tool window while it is open.
pub fn menu_key(window: &str) -> String {
    format!("tool-window-menu-{window}")
}

/// The key of an item of the menu: the id of its command.
pub fn menu_item_key(window: &str, command: &str) -> String {
    format!("tool-window-menu-item-{window}-{command}")
}

/// The key of the line that opens a submenu.
pub fn submenu_key(window: &str, name: &str) -> String {
    format!("tool-window-menu-theme-{window}-{name}")
}

/// Opens the kinds of files of New ▸ as a list: the keys and the button "+" of the window Project (U9,
/// docs/decisions/0189).
pub const NEW_IN_PROJECT: &str = "editor.new-in-project";
/// The name of its submenu.
const NEW: &str = "new";

/// The narrowest a menu is: the longest titles of the menu of the window Project fit with their keys.
const MENU_WIDTH: f32 = 280.;

/// The submenus of the windows, by the commands of the plugins of the build. One whose items a window has not is not
/// shown, one with a single item is that item.
static THEMES: [Theme; 10] = [
    Theme {
        name: git::NAME,
        commands: &git::COMMANDS,
    },
    Theme {
        name: NEW,
        commands: &[
            "project-tree.new",
            "project-tree.new-directory",
            "project-tree.new-typescript",
            "project-tree.new-tsx",
            "project-tree.new-javascript",
            "project-tree.new-html",
            "project-tree.new-stylesheet",
            "project-tree.new-json",
            "project-tree.new-package-json",
            "project-tree.new-editorconfig",
            // Of the templates of the person (U32).
            file_templates::NEW,
        ],
    },
    Theme {
        name: "copy-path",
        commands: &[
            "project-tree.copy-path",
            "project-tree.copy-relative-path",
            "git.copy-hosting-link",
        ],
    },
    Theme {
        name: "refactor",
        commands: &[
            "project-tree.rename",
            "project-tree.move",
            "project-tree.copy-to",
            "project-tree.safe-delete",
            "navigation.structure-refactor-this",
            "navigation.structure-rename",
            "navigation.structure-safe-delete",
        ],
    },
    Theme {
        name: "open-in",
        commands: &[
            "project-tree.reveal-in-finder",
            open_in::ASSOCIATED,
            open_in::BROWSER,
            "project-tree.open-in-terminal",
            open_in::FILE_PATH,
            open_in::HOSTING,
        ],
    },
    Theme {
        name: "mark-directory",
        commands: &[
            "editor.mark-directory-as-excluded",
            "editor.mark-directory-as-tests",
            "editor.mark-directory-as-resources",
        ],
    },
    // Of the menu of the title (U7).
    Theme {
        name: "appearance",
        commands: &[
            "editor.toggle-tree-folders-first",
            "editor.toggle-tree-sort-by-type",
            "editor.toggle-tree-excluded",
            "editor.toggle-tree-guides",
            "editor.toggle-tree-compact",
        ],
    },
    Theme {
        name: "behavior",
        commands: &[
            "editor.toggle-tabs-preview",
            "editor.toggle-tree-files-on-click",
            "editor.toggle-tree-directories-on-click",
            "editor.toggle-tree-follows-editor",
        ],
    },
    Theme {
        name: "local-history",
        commands: &[crate::local_history::SHOW, crate::local_history::PUT_LABEL],
    },
    Theme {
        name: run::NAME,
        commands: &run::COMMANDS,
    },
];

/// The submenu Move To of the title.
pub const MOVE_TO: &str = "move-to";

/// What the line of a submenu says.
fn title_of(theme: &Theme) -> String {
    let title = match theme.name {
        NEW => t!("menus.themes.new"),
        "copy-path" => t!("menus.themes.copy_path"),
        "refactor" => t!("menus.themes.refactor"),
        "open-in" => t!("menus.themes.open_in"),
        "local-history" => t!("local_history.title"),
        "mark-directory" => t!("menus.themes.mark_directory"),
        "appearance" => t!("menus.themes.appearance"),
        "behavior" => t!("menus.themes.behavior"),
        git::NAME => t!("menus.themes.git"),
        run::NAME => t!("editor.runs.menu.more"),
        name => name.into(),
    };
    title.into_owned()
}

const WHOSE: Whose = Whose {
    open: |s| {
        let open = s.tool_windows.menu.as_mut();
        open.map(|open| &mut open.menu)
    },
    choose,
    close: |s, _| s.tool_windows.menu = None,
    names: |s| {
        let open = s.tool_windows.menu.as_ref();
        let window = open.map_or("", |open| &*open.window);
        Names {
            menu: menu_key(window),
            submenu: format!("tool-window-submenu-{window}"),
            item: menu_item_key(window, ""),
            theme: submenu_key(window, ""),
        }
    },
    is_modal: false,
};

/// Where a menu hangs.
enum Spot {
    /// Where the pointer was, in the points of the window.
    At(f32, f32),
    /// Under an element of the window: its key, and which of its edges the menu keeps to.
    Under(String, Align),
}

/// The menu while it is open.
pub(crate) struct OpenMenu {
    /// The tool window; for the tab of a view in the editors the key of its content.
    window: String,
    is_in_the_editors: bool,
    spot: Spot,
    menu: view::Open,
    /// What the commands of the menu see: the window and its selected element when the menu opened.
    context: ContextKeys,
    /// The items of a view that do not just run their command where the menu was opened, by the names they have in the menu.
    own: BTreeMap<String, Does>,
}

/// What such an item does.
enum Does {
    /// Gives a setting this value (G19).
    Sets(String, Value),
    /// Runs its command about another element.
    About(Other),
}

/// The name in a menu of the item that gives a setting a value.
fn name_of_a_value(setting: &str, value: &Value) -> String {
    match value {
        Value::Text(value) => format!("{setting}={value}"),
        Value::Integer(value) => format!("{setting}={value}"),
        Value::Boolean(value) => format!("{setting}={value}"),
        _ => setting.to_owned(),
    }
}

/// The key of such an item in the menu of a view. The one of a switch has the name of its setting alone.
pub fn menu_value_key(window: &str, setting: &str, value: &Value) -> String {
    menu_item_key(window, &name_of_a_value(setting, value))
}

/// What an item of a view is about when it is not what the view has selected (`ViewMenuLine::ItemOf`, G8).
struct Other {
    command: String,
    element: String,
    context: String,
}

/// The name of such an item in the menu: a command may be there once for each element.
fn name_of(command: &str, element: &str) -> String {
    format!("{command} {element}")
}

/// The key of such an item.
pub fn menu_item_of_key(window: &str, command: &str, element: &str) -> String {
    menu_item_key(window, &name_of(command, element))
}

/// The right button on a row of a tree or a list, or on the empty place below the rows (`row` is `None`): the row is
/// selected, the focus comes into the window, and the menu of the window opens at the pointer. On the empty place the
/// menu is the one of the row of the root of the project, where the tree has it (decision 41 of
/// docs/plans/stage-6a.md); elsewhere nothing opens. Without items nothing opens either.
pub(super) fn open(s: &mut State, window: &str, row: Option<&str>, at: (f32, f32), tx: &mut Tx) {
    let tool_windows = &mut s.tool_windows;
    let Some(requester) = tool_windows.requester.clone() else {
        return;
    };
    let Some(panel) = tool_windows.panels.get_mut(window) else {
        return;
    };
    let Content::Elements(elements) = &panel.content else {
        return;
    };
    let index = match row {
        Some(id) => elements.row_of(id),
        None => elements.root_row(),
    };
    let Some(index) = index else {
        return;
    };
    panel.act(&requester, |elements| elements.select_for_menu(index));
    let menu = Menu::ToolWindow(window.to_owned());
    show(s, window, &menu, Spot::At(at.0, at.1), tx);
}

/// The menu of the right button for the selected row of a table.
pub(super) fn open_of_table(s: &mut State, window: &str, at: (f32, f32), tx: &mut Tx) {
    let menu = Menu::ToolWindow(window.to_owned());
    show(s, window, &menu, Spot::At(at.0, at.1), tx);
}

/// The menu of the button "⋮" in the title of the window `window`.
fn of_title(window: &str) -> Menu {
    Menu::ToolWindowTitle(TitleItem {
        window: window.to_owned(),
        setting: None,
        value: None,
    })
}

/// The button "⋮" of the title was pressed.
pub(super) fn open_of_title(s: &mut State, window: &str, tx: &mut Tx) {
    let button = Spot::Under(options_key(window), Align::End);
    show(s, window, &of_title(window), button, tx);
}

/// The commands of the lists of the window Project, for the manifest.
pub(crate) fn contributions() -> [Contribution; 1] {
    let command = Command {
        id: NEW_IN_PROJECT.into(),
        title_key: "editor.menu.commands.new_in_project".into(),
        condition: Some(format!("tool-window == {PROJECT} && !several-elements")),
        parameters: Vec::new(),
    };
    [command.into()]
}

/// New ▸ of the selected row as a list of its own, under the button "+". Without a selected row it is about the root of
/// the project.
pub(super) fn open_new(s: &mut State, tx: &mut Tx) {
    let tool_windows = &mut s.tool_windows;
    if let Some(requester) = tool_windows.requester.clone()
        && let Some(panel) = tool_windows.panels.get_mut(PROJECT)
        && let Content::Elements(elements) = &panel.content
        && elements.selected_row().is_none()
        && let Some(root) = elements.root_row()
    {
        panel.act(&requester, |elements| elements.select_for_menu(root));
    }
    super::take_focus(s, PROJECT, tx);
    let context = super::context_keys(s, PROJECT);
    let menu = lines(s, &Menu::ToolWindow(PROJECT.to_owned()), &context);
    let kinds = menu.into_iter().find_map(|line| match line {
        Line::Submenu { name, lines, .. } if name == NEW => Some(lines),
        _ => None,
    });
    let menu = view::Open::new(kinds.unwrap_or_default(), Place::line(0));
    s.tool_windows.menu = menu.map(|menu| OpenMenu {
        window: PROJECT.to_owned(),
        is_in_the_editors: false,
        spot: Spot::Under(action_key(PROJECT, NEW_IN_PROJECT), Align::End),
        menu,
        context,
        own: BTreeMap::new(),
    });
}

/// The list of a command of the core about a row of the window, under it, with a line chosen already (U35).
pub(crate) fn open_list(
    s: &mut State,
    window: &str,
    element: &str,
    lines: Vec<Line>,
    line: usize,
    tx: &mut Tx,
) {
    if s.tool_windows.panel(window).is_none() {
        return;
    }
    super::take_focus(s, window, tx);
    let context = super::context_keys(s, window);
    let menu = view::Open::new(lines, Place::line(line));
    s.tool_windows.menu = menu.map(|menu| OpenMenu {
        window: window.to_owned(),
        is_in_the_editors: false,
        spot: Spot::Under(row_key(window, element), Align::Start),
        menu,
        context,
        own: BTreeMap::new(),
    });
}

/// Opens a menu of the window, which gets the focus. Without items nothing opens.
fn show(s: &mut State, window: &str, menu: &Menu, spot: Spot, tx: &mut Tx) {
    super::take_focus(s, window, tx);
    let context = super::context_keys(s, window);
    let Some(menu) = view::Open::new(lines(s, menu, &context), Place::default()) else {
        return;
    };
    s.tool_windows.menu = Some(OpenMenu {
        window: window.to_owned(),
        is_in_the_editors: false,
        spot,
        menu,
        context,
        own: BTreeMap::new(),
    });
}

/// The menu that a native view opened (`ViewHost::open_menu`, docs/decisions/0163): its lines are the view's, their keys
/// the ones of the keymap. The keys of the menu are the window's, so the focus comes out of the view while it is open: the
/// conditions of the commands see `place`, the key contexts of the view where the menu was asked for
/// (docs/decisions/0167).
pub(super) fn open_of_view(s: &mut State, wanted: WantedMenu, place: &KeyContext, tx: &mut Tx) {
    let WantedMenu {
        window,
        key,
        at,
        lines,
        ..
    } = wanted;
    let Some(project) = &s.project else {
        return;
    };
    let mut own = BTreeMap::new();
    let lines = of_a_view(lines, &project.keymap.keymap(), &project.settings, &mut own);
    let Some(menu) = view::Open::new(lines, Place::default()) else {
        return;
    };
    // A tab of a view in the editors has the menu as a tool window has it (U28, docs/decisions/0190).
    let tab = views::find(&s.editor, &window, &key).map(views::content_key);
    let mut context = match &tab {
        Some(_) => crate::shell::context_keys(s),
        None if s.tool_windows.panel(&window).is_some() => super::context_keys(s, &window),
        None => return,
    };
    crate::palettes::keys::add_context(&mut context, place);
    match &tab {
        Some(tab) => tx.focus(tab.clone(), false),
        None => super::take_focus(s, &window, tx),
    }
    s.tool_windows.menu = Some(OpenMenu {
        is_in_the_editors: tab.is_some(),
        window: tab.unwrap_or(window),
        spot: Spot::At(at.0, at.1),
        menu,
        context,
        own,
    });
}

fn of_a_view(
    lines: Vec<ViewMenuLine>,
    keymap: &Keymap,
    settings: &SettingsStore,
    own: &mut BTreeMap<String, Does>,
) -> Vec<Line> {
    let lines = lines.into_iter().map(|line| match line {
        ViewMenuLine::Separator => Line::Separator,
        ViewMenuLine::Item {
            command,
            title,
            available,
        } => Line::Item(Item {
            keys: keymap.shortcuts(&command).first().map(shown_keys),
            is_available: available,
            ..Item::new(command, title)
        }),
        ViewMenuLine::ItemOf {
            command,
            title,
            available,
            element,
            context,
        } => {
            let name = name_of(&command, &element);
            let other = Other {
                command,
                element,
                context,
            };
            own.insert(name.clone(), Does::About(other));
            Line::Item(Item {
                is_available: available,
                ..Item::new(name, title)
            })
        }
        ViewMenuLine::Submenu { name, title, lines } => Line::Submenu {
            name,
            title,
            lines: of_a_view(lines, keymap, settings, own),
        },
        ViewMenuLine::Choice {
            setting,
            value,
            title,
        } => {
            let name = name_of_a_value(&setting, &value);
            let is_checked = settings.get(setting.clone()).is_ok_and(|now| now == value);
            own.insert(name.clone(), Does::Sets(setting, value));
            Line::Item(Item {
                is_checked: Some(is_checked),
                ..Item::new(name, title)
            })
        }
        ViewMenuLine::Switch { setting, title } => {
            let is_on = matches!(settings.get(setting.clone()), Ok(Value::Boolean(true)));
            let other = Does::Sets(setting.clone(), Value::Boolean(!is_on));
            own.insert(setting.clone(), other);
            Line::Item(Item {
                is_checked: Some(is_on),
                ..Item::new(setting, title)
            })
        }
    });
    lines.collect()
}

/// The items of the menu for the selected element: the ones of the catalog, a line between two groups, and the submenus. A
/// command that takes the element is inactive without one, as a button of the title is.
pub(crate) fn lines(s: &State, menu: &Menu, context: &ContextKeys) -> Vec<Line> {
    let Some(project) = &s.project else {
        return Vec::new();
    };
    let catalog = project.runner.catalog();
    let keymap = project.keymap.keymap();
    let element = context.element().map(|element| vec![element.to_owned()]);
    let selected = match context.elements() {
        [] => element.unwrap_or_default(),
        several => several.to_vec(),
    };
    let files = match menu {
        Menu::ToolWindow(window) => s.tool_windows.panel(window).map(Panel::selected_paths),
        Menu::Editor | Menu::ToolWindowTitle(_) => None,
    };
    let files = files.unwrap_or_default();
    let row = run::of_a_row(&files, context.element());
    let is_of_the_services = *menu == Menu::ToolWindow(services::WINDOW.into());
    let entries = catalog.menu(menu, context, &rust_i18n::locale());
    let entries = own_menus::of_the_person(project, menu, context, entries);
    let entries = entries.into_iter().filter(|entry| {
        open_in::is_shown(s, &entry.command, context.element().unwrap_or_default())
            && marks::is_shown(&entry.command, entry.is_available)
            && git::is_shown(s, &entry.command, context.element().unwrap_or_default())
            && run::is_shown(&entry.command, row.as_ref())
            && (!is_of_the_services || services::is_shown(&entry.command, context.element()))
    });
    let added = entries.map(|mut entry| {
        let lacks_element = entry.takes_element && context.element().is_none();
        if let Some((title, does)) = marks::item(&s.tool_windows.marks, &entry.command, &selected) {
            entry.title = title;
            entry.is_available &= does;
        }
        if let Some((title, does)) = git::item(s, &entry.command, &files, context.element()) {
            entry.title = title;
            entry.is_available &= does;
        }
        if let Some(title) = run::title(&entry.command, row.as_ref()) {
            entry.title = title;
        }
        Added {
            group: entry.group,
            item: Item {
                keys: keymap.shortcuts(&entry.command).first().map(shown_keys),
                is_available: entry.is_available && !lacks_element,
                is_checked: entry.mark.and_then(|mark| mark.is_on(&project.settings)),
                ..Item::new(entry.command, entry.title)
            },
        }
    });
    let mut lines = arranged(added.collect(), &THEMES, title_of);
    if let Menu::ToolWindowTitle(TitleItem { window, .. }) = menu {
        if !lines.is_empty() {
            lines.push(Line::Separator);
        }
        lines.extend(about_the_place(s, window, &keymap));
    }
    lines
}

/// What every tool window has in the menu of its title (U1, UI-28, docs/decisions/0188): where it stands, how big it is, and
/// Hide.
fn about_the_place(s: &State, window: &str, keymap: &Keymap) -> [Line; 5] {
    let item = |command: &str, title: String, is_checked| {
        Line::Item(Item {
            keys: keymap.shortcuts(command).first().map(shown_keys),
            is_checked,
            ..Item::new(command, title)
        })
    };
    let places = crate::shell::moving::places_of(s, window).into_iter();
    let places = places.map(|(command, title, is_there)| item(command, title, Some(is_there)));
    let modes = crate::shell::away::modes_of(s, window).into_iter();
    let modes = modes.map(|(command, title, is_it)| item(command, title, Some(is_it)));
    let stretch = t!("commands.stretch_tool_window").into_owned();
    let shrink = t!("commands.shrink_tool_window").into_owned();
    let maximize = t!("commands.maximize_tool_window").into_owned();
    let is_maximized = s.shell.places.maximized() == Some(window);
    [
        Line::Submenu {
            name: MOVE_TO.into(),
            title: t!("move_tool_window.title").into_owned(),
            lines: places.collect(),
        },
        Line::Submenu {
            name: "view-mode".into(),
            title: t!("tool_window_mode.title").into_owned(),
            lines: modes.collect(),
        },
        Line::Submenu {
            name: "resize".into(),
            title: t!("move_tool_window.resize").into_owned(),
            lines: vec![
                item(STRETCH_TOOL_WINDOW, stretch, None),
                item(SHRINK_TOOL_WINDOW, shrink, None),
                Line::Separator,
                item(MAXIMIZE, maximize, Some(is_maximized)),
            ],
        },
        Line::Separator,
        item(
            HIDE_ACTIVE_TOOL_WINDOW,
            t!("tool_windows.hide").into_owned(),
            None,
        ),
    ]
}

/// The keys as Find Action shows them on macOS, one keystroke after another: `⌘C`, `⇧F6`.
pub fn shown_keys(keys: &Keys) -> String {
    let strokes = keys.keystrokes().iter().map(|stroke| {
        let modifiers = &stroke.modifiers;
        let mut shown = String::new();
        for (on, mark) in [
            (modifiers.ctrl, "⌃"),
            (modifiers.alt, "⌥"),
            (modifiers.shift, "⇧"),
            (modifiers.cmd, "⌘"),
        ] {
            if on {
                shown.push_str(mark);
            }
        }
        let key = match stroke.key.as_str() {
            "backspace" => "⌫".to_owned(),
            "delete" => "⌦".to_owned(),
            "enter" => "⏎".to_owned(),
            "escape" => "⎋".to_owned(),
            "tab" => "⇥".to_owned(),
            "space" => "Space".to_owned(),
            "up" => "↑".to_owned(),
            "down" => "↓".to_owned(),
            "left" => "←".to_owned(),
            "right" => "→".to_owned(),
            key if key.chars().count() == 1 => key.to_uppercase(),
            key => {
                let mut chars = key.chars();
                chars.next().map_or_else(String::new, |first| {
                    first.to_uppercase().chain(chars).collect()
                })
            }
        };
        shown.push_str(&key);
        shown
    });
    strokes.collect::<Vec<_>>().join(" ")
}

/// The open menu of the window `window` and its submenus, drawn over everything at the place of the pointer in a window of
/// the system `height` high.
pub(crate) fn overlay(s: &State, window: &str, height: f32) -> Vec<El> {
    let open = s.tool_windows.menu.as_ref();
    let Some(open) = open.filter(|open| open.window == window) else {
        return Vec::new();
    };
    view::overlay(s, &open.menu, WHOSE, MENU_WIDTH, height, |menu| {
        let menu = match &open.spot {
            Spot::At(x, y) => view::under_the_pointer(menu, &open.menu, (*x, *y), height),
            Spot::Under(key, align) => menu.anchored(key.as_str(), Side::Bottom, *align, 4.),
        };
        // The keys of the window are the menu's; this is for the focus that went elsewhere.
        menu.on_escape(|s: &mut State, tx: &mut Tx| {
            pressed(s, |s| view::press(s, Press::Escape, WHOSE, tx));
        })
    })
}

/// A key of the menu. When it closes the menu, what the menu was opened in has the keys again: a view in the editors gets
/// them here, the one of a tool window from its window (`native::focus_inside`).
fn pressed(s: &mut State, press: impl FnOnce(&mut State) -> bool) -> bool {
    let is_in_the_editors = |s: &State| {
        let open = s.tool_windows.menu.as_ref();
        open.is_some_and(|open| open.is_in_the_editors)
    };
    let was_there = is_in_the_editors(s);
    let is_done = press(s);
    if was_there && !is_in_the_editors(s) {
        s.editor.give_the_view_the_focus();
    }
    is_done
}

/// An item was chosen: the menu closes and the command runs where the menu was opened, with the element it was opened
/// for.
fn choose(s: &mut State, command: &str, tx: &mut Tx) {
    let Some(mut open) = s.tool_windows.menu.take() else {
        return;
    };
    match open.is_in_the_editors {
        true => s.editor.give_the_view_the_focus(),
        false => crate::shell::away::focus(s, &open.window, content_key(&open.window), tx),
    }
    if open_in::chosen(s, command) {
        return;
    }
    let other = match open.own.remove(command) {
        Some(Does::Sets(setting, value)) => {
            settings::set(s, &setting, value);
            return;
        }
        Some(Does::About(other)) => Some(other),
        None => None,
    };
    if let Some(other) = &other {
        open.context.set_element(&other.element);
        open.context.set_elements(Vec::new());
        open.context.add(&other.context);
    }
    if let Some(project) = &s.project {
        let command = other
            .as_ref()
            .map_or(command, |other| other.command.as_str());
        project.runner.run(command, &open.context);
    }
}

/// The keys of the menu itself while it is open in the window: Escape closes it or its submenu, the arrows move over its
/// items and into a submenu, Enter chooses one.
pub(crate) fn on_key(s: &mut State, window: &str, event: &KeyEvent, tx: &mut Tx) -> bool {
    let open = s.tool_windows.menu.as_ref();
    if open.is_none_or(|open| open.window != window) {
        return false;
    }
    pressed(s, |s| view::key(s, event, WHOSE, tx))
}

impl super::ToolWindows {
    /// The lines of the menu of the right button of a window while it is open.
    pub fn menu(&self, window: &str) -> Option<Vec<Line>> {
        let open = self.menu.as_ref().filter(|open| open.window == window)?;
        Some(open.menu.lines().to_vec())
    }
}

/// The key of the row a menu was opened on, for the tests.
#[allow(dead_code)]
pub(crate) fn opened_on(window: &str, element: &str) -> String {
    row_key(window, element)
}

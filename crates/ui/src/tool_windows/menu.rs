//! The menus of a tool window. The one of the button "⋮" in its title has what is about the window, with a check mark
//! where a setting is on (`Menu::ToolWindowTitle`, docs/decisions/0194).
//!
//! The one of the right button (PL-5, UI-23, docs/decisions/0147, 0157): the items that plugins add
//! to the menu of the window (`menus.menu-item`, `Menu::ToolWindow`), in their groups with a line between two groups,
//! each with the keys that run its command where the focus is, gray where the command is not available. The right
//! button selects the row under the pointer first, so the command gets that row as any command of the window gets the
//! selected one (`menus.wit`). The menu is drawn by the window over everything at the pointer (`El::anchored_rect`): no
//! menu of the system, so that a test without a window sees it and a screen reader reads it as a menu.

use rune::{Align, El, Key, KeyContext, KeyEvent, Side, TextStyle, Tx, col, row, text};
use rust_i18n::t;
use webcyclone_core::{
    ContextKeys, Keys,
    api::{
        menus::{Menu, TitleItem},
        settings::Settings as _,
        values::Value,
    },
};
use webcyclone_view_api::{Glyph, Look, MenuLine as ViewMenuLine, Says as _};

use super::{
    host::WantedMenu,
    panel::Content,
    view::{content_key, options_key, row_key},
};
use crate::{
    icons,
    look::{PLATE_RADIUS, ROW_HEIGHT},
    plugin::{HIDE_ACTIVE_TOOL_WINDOW, SHRINK_TOOL_WINDOW, STRETCH_TOOL_WINDOW},
    theme::TEXT_SIZE,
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

/// The narrowest a menu is: the longest titles of the menu of the window Project fit with their keys.
const MENU_WIDTH: f32 = 280.;
/// The place of the check mark before the titles.
const CHECK: f32 = 14.;

/// A line of the menu as it was made: what a person sees in it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MenuLine {
    /// Between two groups of items.
    Separator,
    Item(ShownItem),
}

/// An item of the menu.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShownItem {
    pub command: String,
    pub title: String,
    /// The strongest keys of the command, as Find Action shows them (`⌘C`), if it has any.
    pub keys: Option<String>,
    /// Gray and not pressed otherwise.
    pub is_available: bool,
    /// Whether the setting of the item is on; `None`: the item has none.
    pub is_checked: Option<bool>,
}

/// Where a menu hangs.
enum Place {
    /// Where the pointer was, in the points of the window.
    At(f32, f32),
    /// Under the button "⋮" of the title.
    UnderTheButton,
}

/// The menu while it is open.
pub(crate) struct OpenMenu {
    window: String,
    place: Place,
    pub(crate) lines: Vec<MenuLine>,
    /// The item the keys moved to.
    highlighted: Option<usize>,
    /// What the commands of the menu see: the window and its selected element when the menu opened.
    context: ContextKeys,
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
    panel.act(&requester, |elements| elements.select(index));
    let menu = Menu::ToolWindow(window.to_owned());
    show(s, window, &menu, Place::At(at.0, at.1), tx);
}

/// The menu of the button "⋮" in the title of the window `window`.
fn of_title(window: &str) -> Menu {
    Menu::ToolWindowTitle(TitleItem {
        window: window.to_owned(),
        setting: None,
    })
}

/// Whether the title has the button "⋮": its menu has an item.
pub(super) fn has_title_menu(s: &State, window: &str, context: &ContextKeys) -> bool {
    !lines(s, &of_title(window), context).is_empty()
}

/// The button "⋮" of the title was pressed.
pub(super) fn open_of_title(s: &mut State, window: &str, tx: &mut Tx) {
    show(s, window, &of_title(window), Place::UnderTheButton, tx);
}

/// Opens a menu of the window, which gets the focus. Without items nothing opens.
fn show(s: &mut State, window: &str, menu: &Menu, place: Place, tx: &mut Tx) {
    super::take_focus(s, window, tx);
    let context = super::context_keys(s, window);
    let lines = lines(s, menu, &context);
    if lines.is_empty() {
        return;
    }
    s.tool_windows.menu = Some(OpenMenu {
        window: window.to_owned(),
        place,
        lines,
        highlighted: None,
        context,
    });
}

/// The menu that a native view opened (`ViewHost::open_menu`, docs/decisions/0163): its lines are the view's, their keys
/// the ones of the keymap. The keys of the menu are the window's, so the focus comes out of the view while it is open: the
/// conditions of the commands see `place`, the key contexts of the view where the menu was asked for
/// (docs/decisions/0167).
pub(super) fn open_of_view(s: &mut State, wanted: WantedMenu, place: &KeyContext, tx: &mut Tx) {
    let WantedMenu {
        window, at, lines, ..
    } = wanted;
    let Some(project) = &s.project else {
        return;
    };
    let keymap = project.keymap.keymap();
    let lines: Vec<MenuLine> = lines
        .into_iter()
        .map(|line| match line {
            ViewMenuLine::Separator => MenuLine::Separator,
            ViewMenuLine::Item {
                command,
                title,
                available,
            } => MenuLine::Item(ShownItem {
                keys: keymap.shortcuts(&command).first().map(shown_keys),
                command,
                title,
                is_available: available,
                is_checked: None,
            }),
        })
        .collect();
    if lines.is_empty() || s.tool_windows.panel(&window).is_none() {
        return;
    }
    let mut context = super::context_keys(s, &window);
    crate::palettes::keys::add_context(&mut context, place);
    super::take_focus(s, &window, tx);
    s.tool_windows.menu = Some(OpenMenu {
        window,
        place: Place::At(at.0, at.1),
        lines,
        highlighted: None,
        context,
    });
}

/// The items of the menu for the selected element: the ones of the catalog, a line between two groups. A command that
/// takes the element is inactive without one, as a button of the title is.
fn lines(s: &State, menu: &Menu, context: &ContextKeys) -> Vec<MenuLine> {
    let Some(project) = &s.project else {
        return Vec::new();
    };
    let catalog = project.runner.catalog();
    let entries = catalog.menu(menu, context, &rust_i18n::locale());
    let keymap = project.keymap.keymap();
    let mut lines = Vec::new();
    let mut group = None;
    for entry in entries {
        if group.is_some_and(|group| group != entry.group) {
            lines.push(MenuLine::Separator);
        }
        group = Some(entry.group);
        let lacks_element = entry.takes_element && context.element().is_none();
        let keys = keymap.shortcuts(&entry.command).first().map(shown_keys);
        let mark = entry.setting.map(|setting| project.settings.get(setting));
        lines.push(MenuLine::Item(ShownItem {
            keys,
            is_checked: match mark {
                Some(Ok(Value::Boolean(is_on))) => Some(is_on),
                _ => None,
            },
            command: entry.command,
            title: entry.title,
            is_available: entry.is_available && !lacks_element,
        }));
    }
    if let Menu::ToolWindowTitle(TitleItem { window, .. }) = menu {
        if !lines.is_empty() {
            lines.push(MenuLine::Separator);
        }
        lines.extend(about_the_place(s, window, &keymap));
    }
    lines
}

/// What every tool window has in the menu of its title (U1, UI-28): where it stands, how big it is, and Hide.
fn about_the_place(s: &State, window: &str, keymap: &webcyclone_core::Keymap) -> Vec<MenuLine> {
    let item = |command: &str, title: String, is_checked| {
        MenuLine::Item(ShownItem {
            command: command.to_owned(),
            title,
            keys: keymap.shortcuts(command).first().map(shown_keys),
            is_available: true,
            is_checked,
        })
    };
    let moves = crate::shell::moving::of_title(s, window).into_iter();
    let mut lines: Vec<MenuLine> = moves
        .map(|(command, title, is_there)| item(command, title, Some(is_there)))
        .collect();
    lines.extend([
        MenuLine::Separator,
        item(
            STRETCH_TOOL_WINDOW,
            t!("commands.stretch_tool_window").into_owned(),
            None,
        ),
        item(
            SHRINK_TOOL_WINDOW,
            t!("commands.shrink_tool_window").into_owned(),
            None,
        ),
        MenuLine::Separator,
        item(
            HIDE_ACTIVE_TOOL_WINDOW,
            t!("tool_windows.hide").into_owned(),
            None,
        ),
    ]);
    lines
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

/// The open menu of the window `window`, drawn over everything at the place of the pointer.
pub(super) fn overlay(s: &State, window: &str) -> Option<El> {
    let open = s
        .tool_windows
        .menu
        .as_ref()
        .filter(|open| open.window == window)?;
    let look = &s.look;
    let mut menu = col()
        .key(menu_key(window))
        .role("menu")
        .min_w(MENU_WIDTH)
        .padding(4.)
        .radius(8.)
        .fill(look.popup())
        .border(1., look.border());
    menu = match open.place {
        Place::At(x, y) => menu.anchored_rect([x, y, 0., 0.], Side::Bottom, Align::Start, 0.),
        Place::UnderTheButton => {
            menu.anchored(options_key(window).as_str(), Side::Bottom, Align::End, 4.)
        }
    };
    menu = menu
        .anchored_margin(8.)
        .on_escape(|s: &mut State, _tx: &mut Tx| s.tool_windows.menu = None)
        // A press elsewhere closes it.
        .on_any_press(|s: &mut State, _button, at, _tx: &mut Tx| {
            if !(0. ..=at.w).contains(&at.x) || !(0. ..=at.h).contains(&at.y) {
                s.tool_windows.menu = None;
            }
        });
    let has_marks = open
        .lines
        .iter()
        .any(|line| matches!(line, MenuLine::Item(item) if item.is_checked.is_some()));
    let mut index = 0;
    for line in &open.lines {
        match line {
            MenuLine::Separator => {
                menu = menu.child(
                    rune::el()
                        .role("separator")
                        .h(1.)
                        .my(4.)
                        .mx(4.)
                        .fill(look.border()),
                );
            }
            MenuLine::Item(item) => {
                menu = menu.child(item_row(
                    window,
                    item,
                    open.highlighted == Some(index),
                    has_marks,
                    look,
                ));
                index += 1;
            }
        }
    }
    Some(menu)
}

fn item_row(window: &str, item: &ShownItem, highlighted: bool, has_marks: bool, look: &Look) -> El {
    let color = if item.is_available {
        look.text()
    } else {
        look.muted().alpha(0.6)
    };
    let mut row = row()
        .key(menu_item_key(window, &item.command))
        .role("menuitem")
        .label(item.title.clone())
        .disabled(!item.is_available)
        .w_full()
        .h(ROW_HEIGHT)
        .px(8.)
        .gap(24.)
        .center_y()
        .radius(PLATE_RADIUS);
    if let Some(is_checked) = item.is_checked {
        row = row.says_checked(is_checked);
    }
    let title = text(item.title.clone()).color(color).truncate();
    row = row.child(match has_marks {
        false => title.grow(1.),
        true => rune::row()
            .grow(1.)
            .min_w(0.)
            .gap(8.)
            .center_y()
            .child(match item.is_checked {
                Some(true) => {
                    icons::glyph(Glyph::Check).element(look.dark, CHECK, Some(look.text()))
                }
                _ => rune::el().size(CHECK, CHECK),
            })
            .child(title.grow(1.)),
    });
    if let Some(keys) = &item.keys {
        row = row.description(keys.clone()).child(
            text(keys.clone())
                .font(TextStyle::new(TEXT_SIZE, 400.))
                .color(look.muted()),
        );
    }
    if highlighted {
        row = row.fill(look.selected_row());
    }
    if item.is_available {
        let command = item.command.clone();
        row = row
            .hover(look.hover())
            .on_press(move |s: &mut State, tx: &mut Tx| choose(s, &command, tx));
    }
    row
}

/// An item was chosen: the menu closes and the command runs where the menu was opened, with the element it was opened
/// for.
fn choose(s: &mut State, command: &str, tx: &mut Tx) {
    let Some(open) = s.tool_windows.menu.take() else {
        return;
    };
    tx.focus(content_key(&open.window), false);
    if let Some(project) = &s.project {
        project.runner.run(command, &open.context);
    }
}

/// The keys of the menu itself while it is open in the window: Escape closes it, the arrows move over its items, Enter
/// chooses one.
pub(super) fn on_key(s: &mut State, window: &str, event: &KeyEvent, tx: &mut Tx) -> bool {
    let Some(open) = s
        .tool_windows
        .menu
        .as_mut()
        .filter(|open| open.window == window)
    else {
        return false;
    };
    let items: Vec<&ShownItem> = open
        .lines
        .iter()
        .filter_map(|line| match line {
            MenuLine::Item(item) => Some(item),
            MenuLine::Separator => None,
        })
        .collect();
    let available: Vec<usize> = (0..items.len())
        .filter(|&index| items[index].is_available)
        .collect();
    match &event.key {
        Key::Escape => {
            s.tool_windows.menu = None;
            true
        }
        Key::Down | Key::Up => {
            let now = open
                .highlighted
                .and_then(|index| available.iter().position(|&a| a == index));
            let next = match (&event.key, now) {
                (_, None) if available.is_empty() => None,
                (Key::Down, None) => Some(0),
                (Key::Up, None) => Some(available.len() - 1),
                (Key::Down, Some(now)) => Some((now + 1) % available.len()),
                (_, Some(now)) => Some((now + available.len() - 1) % available.len()),
                (_, None) => None,
            };
            open.highlighted = next.map(|next| available[next]);
            true
        }
        Key::Enter => {
            let command = open
                .highlighted
                .and_then(|index| items.get(index))
                .map(|item| item.command.clone());
            match command {
                Some(command) => choose(s, &command, tx),
                None => s.tool_windows.menu = None,
            }
            true
        }
        _ => false,
    }
}

impl super::ToolWindows {
    /// The lines of the menu of the right button of a window while it is open.
    pub fn menu(&self, window: &str) -> Option<Vec<MenuLine>> {
        let open = self.menu.as_ref().filter(|open| open.window == window)?;
        Some(open.lines.clone())
    }
}

/// The key of the row a menu was opened on, for the tests.
#[allow(dead_code)]
pub(crate) fn opened_on(window: &str, element: &str) -> String {
    row_key(window, element)
}

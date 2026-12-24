//! The menu of the right button in the text while it is open (E19, ED-40, docs/decisions/0177). The window draws it over
//! everything at the pointer, as the menus of the tool windows: a test without a screen sees it, and a reader of the
//! screen reads a menu. The text keeps the focus; its keys go to the menu first.

use rune::{
    Align, Cx, El, Key, KeyEvent, PointerButton, PointerEvent, Side, TextStyle, Tx, col, el, row,
    text,
};
use webcyclone_core::{ContextKeys, api::menus::Menu};
use webcyclone_view_api::{Look, Says as _};

use super::{
    items::{THEMES, title_of},
    model::{self, Added, Does, Item, Line, Place, Press},
};
use crate::{
    editor::{
        Tab,
        bar::tab_key,
        kinds::{commands::SHOW_PICTURE, picture},
        language::view::GAP,
        splits, take_focus,
        view::text_key,
    },
    key_contexts,
    look::{PLATE_RADIUS, ROW_HEIGHT},
    palettes,
    theme::TEXT_SIZE,
    tool_windows::shown_keys,
    window::State,
};

/// The key of the menu.
pub const MENU: &str = "editor-menu";
/// The key of the submenu that is open.
pub const SUBMENU: &str = "editor-submenu";

/// The key of the item with the command.
pub fn item_key(command: &str) -> String {
    format!("editor-menu-item-{command}")
}

/// The key of the line that opens a submenu.
pub fn submenu_key(name: &str) -> String {
    format!("editor-menu-theme-{name}")
}

/// The narrowest the menu and a submenu are.
const WIDTH: f32 = 260.;
/// The widest a path beside the title of an item is.
const DETAIL: f32 = 420.;

/// The menu while it is open.
pub struct Open {
    /// Where the pointer was, in the points of the window; `None`: the list of a command stands at the caret.
    at: Option<(f32, f32)>,
    lines: Vec<Line>,
    place: Place,
    /// What the conditions of the commands saw when it opened.
    context: ContextKeys,
    /// The press that goes down is in the submenu, which hears of it before the menu.
    is_in_the_submenu: bool,
    /// The element the list of a command stands over.
    over: Option<&'static str>,
    chosen: Option<Chosen>,
}

/// What a row does that is not a command; `false`: it is one.
pub type Chosen = fn(&mut State, &str) -> bool;

/// The list of a command.
pub struct List {
    pub lines: Vec<Line>,
    /// The line that is chosen when it opens.
    pub line: usize,
    /// The element it stands over; `None`: it stands at the caret.
    pub over: Option<&'static str>,
    pub chosen: Option<Chosen>,
}

impl List {
    /// The list of commands at the caret.
    pub const fn of_commands(lines: Vec<Line>) -> Self {
        Self {
            lines,
            line: 0,
            over: None,
            chosen: None,
        }
    }
}

/// The right button in the text of a tab, or the key of the menu: the menu opens at the pointer.
pub(in crate::editor) fn open(s: &mut State, tab: u64, at: (f32, f32)) {
    splits::view::enter_tab(&mut s.editor, tab);
    // The popups at the caret are about the place it left.
    s.editor.language.close();
    let Some(front) = s.editor.front() else {
        return;
    };
    let context = context(front);
    let lines = lines(s, &context);
    s.editor.parts.menu.open = (!lines.is_empty()).then(|| Open {
        at: Some(at),
        lines,
        place: Place::default(),
        context,
        is_in_the_submenu: false,
        over: None,
        chosen: None,
    });
}

/// The caret goes to the place under the button; a press in a selection keeps it, so that the menu is about it. The field
/// of Rune leaves this to the one that has the button.
pub(in crate::editor) fn put_the_caret(tab: u64, (x, y): (f32, f32), tx: &mut Tx) {
    // The key is of the code editor, the field is inside it.
    tx.text_at_in(text_key(tab), x, y, true, move |s: &mut State, hit, _| {
        let Some((hit, tab)) = hit.zip(s.editor.tab_mut(tab)) else {
            return;
        };
        let at = hit.offset();
        let is_selected = tab.edit.carets().iter().any(|caret| {
            let (from, to) = (caret.anchor.min(caret.focus), caret.anchor.max(caret.focus));
            from < to && (from..=to).contains(&at)
        });
        if !is_selected {
            tab.edit.set_caret(at);
            // The commands of the menu ask for the line of the caret.
            s.editor.touched();
        }
    });
}

/// The list of a command opens, with a line chosen already.
pub(in crate::editor) fn open_list(s: &mut State, list: List) {
    s.editor.language.close();
    let Some(front) = s.editor.front() else {
        return;
    };
    let context = context(front);
    s.editor.parts.menu.open = (!list.lines.is_empty()).then_some(Open {
        at: None,
        lines: list.lines,
        place: Place {
            line: Some(list.line),
            inside: None,
        },
        context,
        is_in_the_submenu: false,
        over: list.over,
        chosen: list.chosen,
    });
}

/// The keys of the place for the conditions of the commands: the text of the tab, whatever has the focus while the button
/// is down.
fn context(tab: &Tab) -> ContextKeys {
    let mut keys = ContextKeys::new();
    keys.add(key_contexts::MAIN_WINDOW);
    keys.add(key_contexts::EDITOR);
    keys.set(key_contexts::EDITOR_LANGUAGE, tab.language.clone());
    keys
}

fn lines(s: &State, context: &ContextKeys) -> Vec<Line> {
    model::arranged(added(s, context), &THEMES)
}

/// The items of the menu at the caret of the text in front, for a list of some of them.
pub(in crate::editor) fn items(s: &State) -> Vec<Item> {
    let Some(front) = s.editor.front() else {
        return Vec::new();
    };
    let added = added(s, &context(front)).into_iter();
    added.map(|added| added.item).collect()
}

fn added(s: &State, context: &ContextKeys) -> Vec<Added> {
    let Some(project) = &s.project else {
        return Vec::new();
    };
    let catalog = project.runner.catalog();
    let keymap = project.keymap.keymap();
    let entries = catalog.menu(&Menu::Editor, context, &rust_i18n::locale());
    // Only a text that is a picture too has one to show.
    let is_picture = s
        .editor
        .front()
        .is_some_and(|tab| picture::is_picture(&tab.name));
    let entries = entries
        .into_iter()
        .filter(|entry| is_picture || entry.command != SHOW_PICTURE);
    let added = entries.map(|entry| Added {
        group: entry.group,
        item: Item {
            keys: keymap.shortcuts(&entry.command).first().map(shown_keys),
            command: entry.command,
            title: entry.title,
            detail: None,
            is_available: entry.is_available,
        },
    });
    added.collect()
}

/// A key while the menu is open: all of them are the menu's, the ones it does not know do nothing.
pub(in crate::editor) fn key(s: &mut State, event: &KeyEvent, tx: &mut Tx) -> bool {
    let Some(open) = &mut s.editor.parts.menu.open else {
        return false;
    };
    let press = match event.key {
        Key::Up => Press::Up,
        Key::Down => Press::Down,
        Key::Left => Press::Left,
        Key::Right => Press::Right,
        Key::Enter => Press::Enter,
        Key::Escape => Press::Escape,
        _ => return true,
    };
    match model::press(&open.lines, open.place, press) {
        Does::Goes(place) => open.place = place,
        Does::Chooses(command) => choose(s, &command, tx),
        Does::Closes => s.editor.parts.menu.open = None,
    }
    true
}

/// The menu closes and the command runs in the text it was opened in.
fn choose(s: &mut State, command: &str, tx: &mut Tx) {
    let Some(open) = s.editor.parts.menu.open.take() else {
        return;
    };
    take_focus(&mut s.editor);
    if !open.chosen.is_some_and(|chosen| chosen(s, command)) {
        palettes::run_bound(s, command, &open.context, tx);
    }
}

/// The pointer came to a line, or to an item of the submenu that is open.
fn point(s: &mut State, place: Place) {
    if let Some(open) = &mut s.editor.parts.menu.open {
        open.place = place;
    }
}

/// The menu and its submenu over the window.
pub(in crate::editor) fn overlay(s: &State, cx: &mut Cx<State>) -> Vec<El> {
    let (Some(open), Some(front)) = (&s.editor.parts.menu.open, s.editor.front) else {
        return Vec::new();
    };
    let look = &s.look;
    let menu = plate(MENU, look);
    let (side, align) = (Side::Bottom, Align::Start);
    let mut menu = match (open.at, open.over) {
        (Some((x, y)), _) => menu.anchored_rect([x, y, 0., 0.], side, align, 0.),
        (None, Some(over)) => menu.anchored(over, Side::Top, Align::End, GAP),
        (None, None) => match cx.caret(&text_key(front)) {
            Some(caret) => menu.anchored_rect(caret, side, align, GAP),
            // The line of the caret is out of sight.
            None => menu.anchored(tab_key(front), side, align, GAP),
        },
    };
    let mut submenu = None;
    for (at, line) in open.lines.iter().enumerate() {
        let is_here = open.place.line == Some(at);
        menu = menu.child(match line {
            Line::Separator => el()
                .role("separator")
                .h(1.)
                .my(4.)
                .mx(4.)
                .fill(look.border()),
            Line::Item(item) => {
                let place = Place {
                    line: Some(at),
                    inside: None,
                };
                item_row(item, place, is_here, look)
            }
            Line::Submenu { theme, items } => {
                let key = submenu_key(theme.name);
                if let (true, Some(inside)) = (is_here, open.place.inside) {
                    let mut plate =
                        plate(SUBMENU, look).anchored(key.clone(), Side::Right, Align::Start, 4.);
                    for (item_at, item) in items.iter().enumerate() {
                        let place = Place {
                            line: Some(at),
                            inside: Some(Some(item_at)),
                        };
                        let is_here = inside == Some(item_at);
                        plate = plate.child(item_row(item, place, is_here, look));
                    }
                    submenu = Some(plate.on_any_press(
                        |s: &mut State, _: PointerButton, at: PointerEvent, _: &mut Tx| {
                            if let Some(open) = &mut s.editor.parts.menu.open {
                                open.is_in_the_submenu = is_inside(&at);
                            }
                        },
                    ));
                }
                theme_row(key, title_of(theme), at, is_here, look)
            }
        });
    }
    // The submenu stands after the menu, so it hears of a press before it.
    let menu = menu.on_any_press(
        |s: &mut State, _: PointerButton, at: PointerEvent, _: &mut Tx| {
            let menu = &mut s.editor.parts.menu.open;
            let was_in_the_submenu = menu
                .as_mut()
                .is_some_and(|open| std::mem::take(&mut open.is_in_the_submenu));
            if !is_inside(&at) && !was_in_the_submenu {
                *menu = None;
            }
        },
    );
    std::iter::once(menu).chain(submenu).collect()
}

fn is_inside(at: &PointerEvent) -> bool {
    (0. ..=at.w).contains(&at.x) && (0. ..=at.h).contains(&at.y)
}

fn plate(key: &str, look: &Look) -> El {
    col()
        .key(key.to_owned())
        .role("menu")
        .min_w(WIDTH)
        .padding(4.)
        .radius(8.)
        .fill(look.popup())
        .border(1., look.border())
        .anchored_margin(8.)
}

fn line(key: String, title: String, is_here: bool) -> El {
    let row = row()
        .key(key)
        .role("menuitem")
        .label(title)
        .w_full()
        .h(ROW_HEIGHT)
        .px(8.)
        .gap(24.)
        .center_y()
        .radius(PLATE_RADIUS);
    match is_here {
        true => row.says_selected(true),
        false => row,
    }
}

fn item_row(item: &Item, place: Place, is_here: bool, look: &Look) -> El {
    let color = match item.is_available {
        true => look.text(),
        false => look.muted().alpha(0.6),
    };
    let mut row = line(item_key(&item.command), item.title.clone(), is_here)
        .disabled(!item.is_available)
        .child(text(item.title.clone()).color(color).grow(1.).truncate());
    if let Some(detail) = &item.detail {
        let detail = text(detail.clone()).color(look.muted());
        row = row.child(detail.max_w(DETAIL).truncate());
    }
    if let Some(keys) = &item.keys {
        row = row.description(keys.clone()).child(
            text(keys.clone())
                .font(TextStyle::new(TEXT_SIZE, 400.))
                .color(look.muted()),
        );
    }
    if is_here && item.is_available {
        row = row.fill(look.selected_row());
    }
    // The pointer over a gray item closes the submenu of another line too.
    let row = row.on_hover_change(move |s: &mut State, is_over: bool, _: &mut Tx| {
        if is_over {
            point(s, place);
        }
    });
    if !item.is_available {
        return row;
    }
    let command = item.command.clone();
    row.on_press(move |s: &mut State, tx: &mut Tx| choose(s, &command, tx))
}

/// The line of a submenu, which opens under the pointer.
fn theme_row(key: String, title: String, at: usize, is_here: bool, look: &Look) -> El {
    let opens = move |s: &mut State| {
        let is_open = |open: &Open| open.place.line == Some(at) && open.place.inside.is_some();
        let menu = s.editor.parts.menu.open.as_ref();
        if !menu.is_some_and(is_open) {
            point(
                s,
                Place {
                    line: Some(at),
                    inside: Some(None),
                },
            );
        }
    };
    let mut row = line(key, title.clone(), is_here)
        .expanded(is_here)
        .child(text(title).color(look.text()).grow(1.).truncate())
        .child(text("›").color(look.muted()));
    if is_here {
        row = row.fill(look.selected_row());
    }
    row.on_hover_change(move |s: &mut State, is_over: bool, _: &mut Tx| {
        if is_over {
            opens(s);
        }
    })
    .on_press(move |s: &mut State, _: &mut Tx| opens(s))
}

impl Open {
    pub fn lines(&self) -> &[Line] {
        &self.lines
    }

    pub fn place(&self) -> Place {
        self.place
    }
}

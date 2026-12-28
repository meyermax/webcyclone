//! The menus of the view of the code (E17, E36, docs/decisions/0180): of the problems in the corner, of the numbers of the
//! lines. An item runs a command, turns a setting or sets one of its choices, and has a check beside what is so now. The
//! text keeps the focus, so the keys of the menu come through the keys of the text ([`key`]).

use rune::{Align, El, Key, KeyEvent, Side, TextStyle, Tx, col, el, row, text};
use webcyclone_core::api::values::Value;
use webcyclone_view_api::{Glyph, Look, Says as _, UI_TEXT_SIZE};

use super::{definition, settings};
use crate::{
    editor::{
        blame, docker, http,
        kinds::level::{self, Level},
        language::{documentation, hierarchy},
        problems::inspection,
    },
    icons,
    shell::{frame::EDITORS_KEY, moving},
    tool_windows::{content_key, shown_keys},
    window::State,
};

/// The key of the open menu.
pub const MENU: &str = "code-view-menu";
const WIDTH: f32 = 240.;
const ROW: f32 = 26.;
const CHECK: f32 = 14.;

/// The key of an item by its place among the items, from zero.
pub fn item_key(at: usize) -> String {
    format!("{MENU}-{at}")
}

/// What an item does.
#[derive(Clone, Debug, PartialEq)]
pub enum Act {
    Command(&'static str),
    /// Writes a value of a setting.
    Set(&'static str, Value),
    /// How many of the problems the file in front shows.
    Highlight(Level),
    /// A place of Quick Definition is shown.
    Definition(usize),
    /// What a button of Quick Documentation does.
    Documentation(documentation::Button),
    /// What an item of the window Hierarchy does.
    Hierarchy(hierarchy::Button),
    /// What a person does with a service of Compose (R30).
    Docker(docker::Choice),
    /// An environment of the HTTP client is chosen (R27).
    Http(http::Choose),
    /// What an item about a breakpoint does (R8).
    Debugger(crate::editor::debugger::Button),
    /// What an item of the column of the authors does (G16).
    Blame(blame::column::Button),
    /// What an item of the menu of an arrow before a test or a script does (R4, R13).
    Runs(crate::editor::runs::margin::Button),
    /// Inspect Code looks through a scope with this name (U50).
    Inspect(String),
    /// What an item of the menu of the button of a tool window does.
    ToolWindow(moving::Press),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    pub title: String,
    pub is_checked: bool,
    pub act: Act,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Line {
    Separator,
    /// The name of the items below it.
    Title(String),
    Item(Item),
}

/// Where a menu hangs.
#[derive(Clone, Debug, PartialEq)]
pub enum Place {
    /// A point of the window.
    At(f32, f32),
    /// Under an element at the right of something: the menu goes to the left.
    Under(String),
    /// Under an element, from its left edge.
    Below(String),
}

/// The menu while it is open.
#[derive(Clone, Debug, PartialEq)]
pub struct Menu {
    pub place: Place,
    pub lines: Vec<Line>,
    /// The item the keys moved to, by its place among the items.
    pub highlighted: Option<usize>,
    /// What had the focus, when the menu has it: it was opened from outside of the text.
    return_to: Option<String>,
}

impl Menu {
    pub fn new(place: Place, lines: Vec<Line>) -> Self {
        Self {
            place,
            lines,
            highlighted: None,
            return_to: None,
        }
    }

    pub fn items(&self) -> impl Iterator<Item = &Item> {
        self.lines.iter().filter_map(|line| match line {
            Line::Item(item) => Some(item),
            _ => None,
        })
    }
}

/// An item that turns a setting.
pub fn switch(s: &State, title: String, key: &'static str) -> Line {
    let link = s.editor.link.as_ref();
    let is_on = link.is_some_and(|link| settings::is_on(&link.settings, key));
    Line::Item(Item {
        title,
        is_checked: is_on,
        act: Act::Set(key, Value::Boolean(!is_on)),
    })
}

/// An item that sets one of the choices of a setting.
pub fn choice(s: &State, title: String, key: &'static str, value: &str) -> Line {
    let link = s.editor.link.as_ref();
    let now = link.map(|link| settings::choice(&link.settings, key));
    Line::Item(Item {
        title,
        is_checked: now.as_deref() == Some(value),
        act: Act::Set(key, Value::Text(value.to_owned())),
    })
}

/// An item that runs a command.
pub fn command(title: String, id: &'static str) -> Line {
    Line::Item(Item {
        title,
        is_checked: false,
        act: Act::Command(id),
    })
}

/// The menu that is open, for the tests of the other parts of the window.
#[cfg(test)]
pub(crate) fn opened(s: &State) -> Option<&Menu> {
    s.editor.parts.code_view.menu.as_ref()
}

/// Opens a menu that takes the keys itself, for a place outside of the text, such as a tool window; `window` gets the
/// focus back.
pub(crate) fn open_of_window(s: &mut State, window: &str, menu: Menu, tx: &mut Tx) {
    open_and_return(s, menu, content_key(window), tx);
}

/// Opens a menu that takes the keys itself, for a part of the frame of the window, such as the status bar; what has the
/// focus gets it back.
pub(crate) fn open_over_the_window(s: &mut State, menu: Menu, tx: &mut Tx) {
    let before = tx.focused().unwrap_or(EDITORS_KEY).to_owned();
    open_and_return(s, menu, before, tx);
}

fn open_and_return(s: &mut State, mut menu: Menu, before: String, tx: &mut Tx) {
    menu.return_to = Some(before);
    s.editor.parts.code_view.menu = Some(menu);
    // The menu before may still fade out: this one takes its place, and what is not new does not ask for the focus.
    tx.focus(MENU, false);
}

fn close(s: &mut State, tx: &mut Tx) {
    if let Some(menu) = s.editor.parts.code_view.menu.take()
        && let Some(before) = menu.return_to
    {
        tx.focus(before, false);
    }
}

/// An item was chosen: the menu closes, then what the item says is done.
fn choose(s: &mut State, at: usize, tx: &mut Tx) {
    let Some(menu) = s.editor.parts.code_view.menu.take() else {
        return;
    };
    let act = menu.items().nth(at).map(|item| item.act.clone());
    if let Some(before) = &menu.return_to {
        tx.focus(before.clone(), false);
    }
    match act {
        Some(Act::Command(command)) => {
            crate::editor::take_focus(&mut s.editor);
            let context = crate::palettes::place_keys(s, tx);
            crate::palettes::run_bound(s, command, &context, tx);
        }
        Some(Act::Set(key, value)) => settings::set(s, key, value),
        Some(Act::Highlight(level)) => level::set(&mut s.editor, level),
        Some(Act::Definition(place)) => definition::choose(s, place),
        Some(Act::Documentation(button)) => documentation::press(s, button),
        Some(Act::Hierarchy(button)) => hierarchy::press(s, button, tx),
        Some(Act::Docker(choice)) => docker::choose(s, choice),
        Some(Act::Http(choice)) => http::choose(s, choice),
        Some(Act::Debugger(button)) => crate::editor::debugger::press(s, button),
        Some(Act::Blame(button)) => blame::column::press(s, button, tx),
        Some(Act::Runs(button)) => crate::editor::runs::margin::press(s, button),
        Some(Act::Inspect(name)) => inspection::scope(s, &name),
        Some(Act::ToolWindow(press)) => moving::press(s, press, tx),
        None => {}
    }
}

/// The keys of the open menu: Escape closes it, the arrows go over its items, round, Enter chooses one. The other keys are
/// not the text's either while it is open.
pub fn key(s: &mut State, event: &KeyEvent, tx: &mut Tx) -> bool {
    let Some(menu) = &mut s.editor.parts.code_view.menu else {
        return false;
    };
    // A menu has an item at least.
    let count = menu.items().count().max(1);
    match event.key {
        Key::Escape => close(s, tx),
        Key::Down => menu.highlighted = Some(menu.highlighted.map_or(0, |at| (at + 1) % count)),
        Key::Up => {
            menu.highlighted = Some(
                menu.highlighted
                    .unwrap_or(0)
                    .checked_sub(1)
                    .unwrap_or(count - 1),
            )
        }
        Key::Enter => {
            if let Some(at) = menu.highlighted {
                choose(s, at, tx);
            }
        }
        _ => {}
    }
    true
}

/// The open menu, over the window.
pub fn overlay(s: &State) -> Option<El> {
    let open = s.editor.parts.code_view.menu.as_ref()?;
    let look = &s.look;
    let menu = col()
        .key(MENU)
        .role("menu")
        .min_w(WIDTH)
        .padding(4.)
        .radius(8.)
        .fill(look.popup())
        .border(1., look.line_on(look.popup()))
        .instant_changes()
        .on_escape(|s: &mut State, tx: &mut Tx| close(s, tx))
        // A press elsewhere closes it.
        .on_any_press(|s: &mut State, _button, at, _: &mut Tx| {
            if !(0. ..=at.w).contains(&at.x) || !(0. ..=at.h).contains(&at.y) {
                // The focus goes where the press is.
                s.editor.parts.code_view.menu = None;
            }
        });
    let menu = match open.return_to {
        Some(_) => menu.focusable(true).autofocus().no_focus_ring().on_key(key),
        None => menu,
    };
    let menu = match &open.place {
        Place::At(x, y) => menu.anchored_rect([*x, *y, 0., 0.], Side::Bottom, Align::Start, 0.),
        Place::Under(element) => menu.anchored(element.as_str(), Side::Bottom, Align::End, 4.),
        Place::Below(element) => menu.anchored(element.as_str(), Side::Bottom, Align::Start, 4.),
    };
    let mut at = 0;
    let lines = open.lines.iter().map(|line| match line {
        Line::Separator => el()
            .role("separator")
            .h(1.)
            .my(4.)
            .mx(4.)
            .fill(look.line_on(look.popup())),
        Line::Title(title) => row().h(ROW).px(8.).center_y().child(
            text(title.clone())
                .font(TextStyle::new(UI_TEXT_SIZE, 400.))
                .color(look.muted()),
        ),
        Line::Item(item) => {
            let made = item_row(s, item, at, open.highlighted == Some(at), look);
            at += 1;
            made
        }
    });
    Some(menu.anchored_margin(8.).children(lines))
}

fn item_row(s: &State, item: &Item, at: usize, is_highlighted: bool, look: &Look) -> El {
    let check = match item.is_checked {
        true => icons::glyph(Glyph::Check).element(look.dark, CHECK, Some(look.text())),
        false => el().size(CHECK, CHECK),
    };
    let command = match &item.act {
        Act::Command(command) => Some(*command),
        Act::Set(setting, _) => crate::find_window::shows::Switch::command_of(setting),
        _ => None,
    };
    let keys = s
        .project
        .as_ref()
        .zip(command)
        .and_then(|(project, command)| {
            let keymap = project.keymap.keymap();
            keymap.shortcuts(command).first().map(shown_keys)
        });
    let title = text(item.title.clone())
        .font(TextStyle::new(UI_TEXT_SIZE, 400.))
        .color(look.text());
    let mut row = row()
        .key(item_key(at))
        .role("menuitem")
        .label(item.title.clone())
        .says_checked(item.is_checked)
        .w_full()
        .h(ROW)
        .px(8.)
        .gap(8.)
        .center_y()
        .radius(4.)
        .hover(look.hover())
        .preserve_focus_on_press(true)
        .on_press(move |s: &mut State, tx: &mut Tx| choose(s, at, tx))
        .child(check)
        .child(title.grow(1.).truncate());
    if let Some(keys) = keys {
        row = row.description(keys.clone()).child(
            text(keys)
                .font(TextStyle::new(UI_TEXT_SIZE, 400.))
                .color(look.muted()),
        );
    }
    match is_highlighted {
        true => row.fill(look.selected_row()),
        false => row,
    }
}

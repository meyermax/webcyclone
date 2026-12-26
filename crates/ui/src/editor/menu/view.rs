//! The menu of the right button in the text while it is open (E19, ED-40, docs/decisions/0177). The window draws it over
//! everything at the pointer, as the menus of the tool windows: a test without a screen sees it, and a reader of the
//! screen reads a menu. The text keeps the focus; its keys go to the menu first.

use rune::{Align, Cx, El, KeyEvent, Side, Tx};
use webcyclone_core::{ContextKeys, api::menus::Menu};

use super::{
    git,
    items::{THEMES, title_of},
    open_in, run,
};
use crate::{
    editor::{
        Tab,
        bar::tab_key,
        kinds::{commands::SHOW_PICTURE, picture},
        language::view::GAP,
        markdown::edit::commands::is_shown,
        splits, take_focus,
        view::text_key,
    },
    key_contexts,
    menus::{
        Item, Line, Place,
        model::{Added, arranged},
        view::{self, Names, Whose},
    },
    own_menus, palettes,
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

const WHOSE: Whose = Whose {
    open: |s| {
        let open = s.editor.parts.menu.open.as_mut();
        open.map(|open| &mut open.menu)
    },
    choose,
    close: |s, _| s.editor.parts.menu.open = None,
    names: |_| Names {
        menu: MENU.into(),
        submenu: SUBMENU.into(),
        item: item_key(""),
        theme: submenu_key(""),
    },
    is_modal: false,
};

/// The menu while it is open.
pub struct Open {
    /// Where the pointer was, in the points of the window; `None`: the list of a command stands at the caret.
    at: Option<(f32, f32)>,
    menu: view::Open,
    /// What the conditions of the commands saw when it opened.
    context: ContextKeys,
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
    let lines = arranged(added(s, &context), &THEMES, title_of);
    s.editor.parts.menu.open = view::Open::new(lines, Place::default()).map(|menu| Open {
        at: Some(at),
        menu,
        context,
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
    // Nothing draws it without a tab. A picture has no text for the commands.
    if s.editor.front.is_none() {
        return;
    }
    let context = s.editor.front().map_or_else(ContextKeys::new, context);
    let menu = view::Open::new(list.lines, Place::line(list.line));
    s.editor.parts.menu.open = menu.map(|menu| Open {
        at: None,
        menu,
        context,
        over: list.over,
        chosen: list.chosen,
    });
}

/// The keys of the place for the conditions of the commands: the text of the tab, whatever has the focus while the button
/// is down.
pub(in crate::editor) fn context(tab: &Tab) -> ContextKeys {
    let mut keys = ContextKeys::new();
    keys.add(key_contexts::MAIN_WINDOW);
    keys.add(key_contexts::EDITOR);
    keys.set(key_contexts::EDITOR_LANGUAGE, tab.language.clone());
    keys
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
    let entries = own_menus::of_the_person(project, &Menu::Editor, context, entries);
    // Only a text that is a picture too has one to show.
    let is_picture = s
        .editor
        .front()
        .is_some_and(|tab| picture::is_picture(&tab.name));
    let name = s.editor.front().map_or("", |tab| &*tab.name);
    let language = s.editor.front().map_or("", |tab| &*tab.language);
    let here = run::of_the_text(s);
    let entries = entries
        .into_iter()
        .filter(|entry| is_picture || entry.command != SHOW_PICTURE)
        .filter(|entry| is_shown(&entry.command, language))
        .filter(|entry| open_in::is_shown(s, &entry.command, name))
        .filter(|entry| git::is_shown(s, &entry.command, name))
        .filter(|entry| run::is_shown(&entry.command, here.as_ref()));
    let file = [(name.to_owned(), false)];
    let added = entries.map(|entry| {
        let (title, does) =
            git::item(s, &entry.command, &file, None).unwrap_or((entry.title, true));
        let title = run::title(&entry.command, here.as_ref()).unwrap_or(title);
        Added {
            group: entry.group,
            item: Item {
                keys: keymap.shortcuts(&entry.command).first().map(shown_keys),
                is_available: entry.is_available && does,
                ..Item::new(entry.command, title)
            },
        }
    });
    added.collect()
}

/// A key while the menu is open: all of them are the menu's, the ones it does not know do nothing.
pub(in crate::editor) fn key(s: &mut State, event: &KeyEvent, tx: &mut Tx) -> bool {
    s.editor.parts.menu.open.is_some() && {
        view::key(s, event, WHOSE, tx);
        true
    }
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

/// The menu and its submenus over the window.
pub(in crate::editor) fn overlay(s: &State, cx: &mut Cx<State>) -> Vec<El> {
    let (Some(open), Some(front)) = (&s.editor.parts.menu.open, s.editor.front) else {
        return Vec::new();
    };
    let (side, align) = (Side::Bottom, Align::Start);
    let height = cx.window_size().1;
    view::overlay(s, &open.menu, WHOSE, WIDTH, height, |menu| {
        match (open.at, open.over) {
            (Some(at), _) => view::under_the_pointer(menu, &open.menu, at, height),
            (None, Some(over)) => menu.anchored(over, Side::Top, Align::End, GAP),
            (None, None) => match cx.caret(&text_key(front)) {
                Some(caret) => menu.anchored_rect(caret, side, align, GAP),
                // The line of the caret is out of sight.
                None => menu.anchored(tab_key(front), side, align, GAP),
            },
        }
    })
}

impl Open {
    /// The list stands where the menu was that asked for it.
    pub(in crate::editor) fn stands_at(&mut self, at: (f32, f32)) {
        self.at = Some(at);
    }

    pub fn lines(&self) -> &[Line] {
        self.menu.lines()
    }

    pub fn place(&self) -> &Place {
        self.menu.place()
    }
}

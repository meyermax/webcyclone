//! Quick Definition (N4, NV-21, NV-22, docs/decisions/0186): the code of the declaration of the name at the caret in a popup
//! over it, without leaving the place. More places than one — a declaration and what implements it — are gone through
//! with Left and Right, or chosen in a list. F4 opens the place, a button puts them all into the window Find. The code is
//! the view beside the lists ([`crate::code_preview`]).

use std::ops::Range;

use rune::{Align, Cursor, Cx, El, Key, KeyEvent, Side, TextStyle, Tx, el, row, text};
use rust_i18n::t;
use webcyclone_core::{
    ELEMENT,
    api::{
        self,
        commands::Argument,
        icons::{ActionIcon, Icon},
        languages::{Location, Target},
        text::Position,
        values::Value,
    },
};
use webcyclone_view_api::{Look, UI_TEXT_SIZE};

use super::menu::{Act, Item, Line, Menu, Place};
use crate::{
    code_preview::{self, Preview},
    editor::{
        Editor, follow_the_front,
        language::{
            link,
            tools::definition::{Definitions, ask_definition, of_row::ask_of_the_row},
            view,
        },
        view::PAD_Y,
    },
    find_window::Found,
    icons,
    tool_windows::{content_key, row_key},
    window::State,
};

pub const QUICK_DEFINITION: &str = "editor.quick-definition";
pub const QUICK_TYPE_DEFINITION: &str = "editor.quick-type-definition";
/// The same keys on a file of the window Project: the text of the file (NV-21).
pub const QUICK_DEFINITION_OF_FILE: &str = "editor.quick-definition-of-file";
/// The window Project, and where the command is for.
pub const PROJECT: &str = "project-tree.project";
pub const ON_A_FILE: &str =
    "tool-window == project-tree.project && !several-elements && project-element == file";

/// The keys of the elements.
pub const POPUP: &str = "quick-definition";
const PREVIEW: &str = "quick-definition-code";
pub const PREVIOUS: &str = "quick-definition-previous";
pub const NEXT: &str = "quick-definition-next";
pub const PLACES: &str = "quick-definition-places";
pub const EDIT_SOURCE: &str = "quick-definition-edit-source";
pub const IN_FIND: &str = "quick-definition-in-find";

/// The words that there is no code of an item.
pub const NOTHING: &str = "quick-definition-nothing";

const WIDTH: f32 = 720.;
/// Beside the list of completion, which has a width of its own.
const WIDTH_BESIDE: f32 = 520.;
const HEADER: f32 = 30.;
/// The title of the preview.
const TITLE: f32 = 30.;
/// How many lines of a declaration are seen at once: a short one has some room, a long one scrolls.
const FEWEST: usize = 3;
const MOST: usize = 20;

/// What the popup is about, and what it stands beside.
#[derive(Clone, Debug, PartialEq, Eq)]
enum About {
    /// A name of a text: another version closes the popup, and so does a move of the caret.
    Name {
        tab: u64,
        version: u32,
        caret: usize,
        range: Range<usize>,
    },
    /// A row of the window Project: the popup has the keys, and gives them back to the window.
    File(String),
    /// A row of the list of completion: the code is beside the list and follows what is chosen in it.
    Row {
        tab: u64,
        /// The version of the text and the item that the code was asked for last.
        asked: (u32, usize),
    },
}

/// The popup while it is open.
pub struct Definition {
    about: About,
    name: String,
    places: Vec<Location>,
    chosen: usize,
    preview: Preview,
}

impl Definition {
    pub fn places(&self) -> &[Location] {
        &self.places
    }

    pub fn chosen(&self) -> usize {
        self.chosen
    }

    pub fn preview(&self) -> &Preview {
        &self.preview
    }

    /// The next place, or the previous one, round.
    fn step(&mut self, forward: bool) {
        let count = self.places.len();
        let by = if forward { 1 } else { count - 1 };
        self.chosen = (self.chosen + by) % count;
    }
}

fn preview_of(s: &mut State) -> Option<&mut Preview> {
    let open = s.editor.parts.code_view.definition.as_mut();
    open.map(|open| &mut open.preview)
}

/// Runs a command of this module. `false`: it is not one.
pub fn run(s: &mut State, command: &str) -> bool {
    let target = match command {
        QUICK_DEFINITION => Target::Declaration,
        QUICK_TYPE_DEFINITION => Target::TypeDefinition,
        _ => return false,
    };
    if s.editor.dirty {
        follow_the_front(&mut s.editor);
    }
    if target != Target::Declaration || !ask_of_the_chosen(s) {
        ask_definition(&mut s.editor, target);
    }
    true
}

/// Asks for the declaration of the chosen row of the list of completion. `false`: there is no list.
fn ask_of_the_chosen(s: &mut State) -> bool {
    let search = s
        .project
        .as_ref()
        .map(|project| project.services.search.clone());
    search.is_some_and(|search| ask_of_the_row(&mut s.editor, search))
}

/// Escape closes the code beside the list before the list. Whether there was some.
pub(in crate::editor) fn close_of_a_row(editor: &mut Editor) -> bool {
    let open = &mut editor.parts.code_view.definition;
    let is_of_a_row = |open: &mut Definition| matches!(open.about, About::Row { .. });
    open.take_if(is_of_a_row).is_some()
}

/// The places are known, or more of them. Whether something is shown anew.
pub(in crate::editor) fn heard(editor: &mut Editor, found: Definitions) -> bool {
    let Some(tab) = editor.front().filter(|tab| tab.version == found.version) else {
        return false;
    };
    let (id, caret) = (tab.id, tab.edit.focus);
    let open = &mut editor.parts.code_view.definition;
    let is_about =
        |about: &About| matches!(about, About::Name { range, .. } if *range == found.range);
    if !found.is_first {
        // It may be closed by now.
        if let Some(open) = open
            && is_about(&open.about)
        {
            open.places = found.places;
        }
        return true;
    }
    let about = match found.row {
        Some(row) => About::Row {
            tab: id,
            asked: (found.version, row),
        },
        None => About::Name {
            tab: id,
            version: found.version,
            caret,
            range: found.range,
        },
    };
    *open = Some(Definition {
        about,
        name: found.name,
        places: found.places,
        chosen: 0,
        preview: Preview::new(PREVIEW, preview_of).from_the_top(),
    });
    if found.row.is_none() {
        editor.language.close();
    }
    true
}

/// The code beside the list is of what is chosen in it now: another item is asked about. Whether the list is there.
fn follow_the_list(s: &mut State) -> bool {
    let editor = &s.editor;
    let chosen = editor.language.chosen_row();
    let Some((chosen, tab)) = chosen.zip(editor.front()) else {
        return false;
    };
    // What was typed is in the list a moment later.
    if editor.dirty {
        return true;
    }
    let now = (tab.version, chosen);
    let front = tab.id;
    let open = s.editor.parts.code_view.definition.as_mut();
    let Some(About::Row { tab, asked }) = open.map(|open| &mut open.about) else {
        return false;
    };
    if *tab != front {
        return false;
    }
    if std::mem::replace(asked, now) != now {
        ask_of_the_chosen(s);
    }
    true
}

/// What it does in each frame: another text, another tab or a move of the caret closes it; the code of the chosen place
/// is read. Whether something changed.
pub fn poll(s: &mut State, tx: &mut Tx) -> bool {
    let open = s.editor.parts.code_view.definition.as_ref();
    let is_beside =
        open.is_some_and(|open| matches!(open.about, About::Row { .. })) && follow_the_list(s);
    let Some(open) = &mut s.editor.parts.code_view.definition else {
        return false;
    };
    let front = s
        .editor
        .front
        .and_then(|id| s.editor.tabs.iter().find(|tab| tab.id == id));
    let is_current = match &open.about {
        About::Name {
            tab: id,
            version,
            caret,
            ..
        } => front.is_some_and(|tab| {
            let now = (tab.id, tab.version, tab.edit.focus);
            now == (*id, *version, *caret) && !s.editor.dirty
        }),
        About::File(_) => s.shell.places.is_shown(PROJECT),
        About::Row { .. } => is_beside,
    };
    if !is_current {
        close(s);
        return true;
    }
    if let Some(project) = &s.project {
        open.preview
            .show(open.places.get(open.chosen), project, &s.bell);
    }
    code_preview::poll(&mut open.preview, tx)
}

fn close(s: &mut State) {
    let part = &mut s.editor.parts.code_view;
    part.definition = None;
    if part.menu.as_ref().is_some_and(is_mine) {
        part.menu = None;
    }
}

/// Quick Definition of a file of the window Project: its text, from the top.
pub fn show_file(s: &mut State, args: &[Argument], tx: &mut Tx) {
    let path = args.iter().find_map(|argument| match &argument.value {
        Value::Text(path) if argument.name == ELEMENT => Some(path.clone()),
        _ => None,
    });
    let Some(path) = path else {
        return;
    };
    s.editor.parts.code_view.definition = Some(Definition {
        about: About::File(path.clone()),
        name: path.rsplit('/').next().unwrap_or(&path).to_owned(),
        places: vec![Location {
            path,
            range: api::text::Range::at(Position::new(0, 0)),
        }],
        chosen: 0,
        preview: Preview::new(PREVIEW, preview_of).from_the_top(),
    });
    tx.focus(POPUP, false);
}

/// Closes the popup; the focus goes back to where it was opened from.
fn leave(s: &mut State, tx: &mut Tx) {
    let open = s.editor.parts.code_view.definition.as_ref();
    let is_of_a_file = open.is_some_and(|open| matches!(open.about, About::File(_)));
    close(s);
    match is_of_a_file {
        true => tx.focus(content_key(PROJECT), false),
        false => {
            crate::editor::take_focus(&mut s.editor);
        }
    }
}

fn is_mine(menu: &Menu) -> bool {
    menu.place == Place::Under(PLACES.into())
}

/// The keys of the open popup, before the text: Left and Right go through the places, F4 opens the one that is shown,
/// Escape closes it. Whether the key was one of them.
pub fn key(s: &mut State, event: &KeyEvent) -> bool {
    let mods = event.mods;
    let Some(open) = &mut s.editor.parts.code_view.definition else {
        return false;
    };
    if mods.shift || mods.ctrl || mods.alt || mods.cmd {
        return false;
    }
    match event.key {
        Key::Escape => close(s),
        Key::Function(4) => edit_source(s),
        Key::Left | Key::Right if open.places.len() > 1 => open.step(event.key == Key::Right),
        _ => return false,
    }
    true
}

/// Opens the place that is shown, as every jump does.
fn edit_source(s: &mut State) {
    let open = s.editor.parts.code_view.definition.as_ref();
    let place = open.and_then(|open| open.places.get(open.chosen)).cloned();
    let is_a_file = open.is_some_and(|open| matches!(open.about, About::File(_)));
    close(s);
    if let Some(place) = place {
        s.editor.language.close();
        crate::editor::take_focus(&mut s.editor);
        // The caret of a file that is open stays.
        match is_a_file {
            true => link::open(&mut s.editor, &place.path),
            false => link::open_place(&mut s.editor, &place),
        }
    }
}

/// All the places go into the window Find.
fn show_in_find(s: &mut State) {
    let Some(open) = s.editor.parts.code_view.definition.take() else {
        return;
    };
    let shared = s
        .editor
        .link
        .as_ref()
        .and_then(|link| link.windows.shared());
    if let Some(shared) = shared {
        shared
            .find
            .show(Found::of_usages(open.name, None, open.places));
    }
}

/// A place was chosen in the list.
pub(super) fn choose(s: &mut State, place: usize) {
    if let Some(open) = &mut s.editor.parts.code_view.definition
        && place < open.places.len()
    {
        open.chosen = place;
    }
}

/// The list of the places, under the button that says which one is shown.
fn open_list(s: &mut State) {
    let Some(open) = &s.editor.parts.code_view.definition else {
        return;
    };
    let lines = open.places.iter().enumerate().map(|(at, place)| {
        Line::Item(Item {
            title: format!(
                "{}:{}",
                link::shown_path(&place.path),
                place.range.start.line + 1
            ),
            is_checked: at == open.chosen,
            act: Act::Definition(at),
        })
    });
    let menu = Menu::new(Place::Under(PLACES.into()), lines.collect());
    s.editor.parts.code_view.menu = Some(menu);
}

/// How many lines the declaration that begins at a line has: to where the brackets it opens are closed.
fn lines_of(code: &str, line: usize) -> usize {
    let mut depth = 0_i32;
    for (at, line) in code.lines().skip(line).take(MOST).enumerate() {
        for character in line.chars() {
            match character {
                '(' | '[' | '{' => depth += 1,
                ')' | ']' | '}' => depth -= 1,
                _ => {}
            }
        }
        if depth <= 0 {
            return at + 1;
        }
    }
    MOST
}

/// The popup at the name.
pub fn overlay(s: &State, cx: &Cx<State>) -> Option<El> {
    let open = s.editor.parts.code_view.definition.as_ref()?;
    let beside = match &open.about {
        About::Name { range, .. } => view::place_of(s, cx, range.clone())?,
        About::File(path) => cx.window_layout(&row_key(PROJECT, path))?,
        // It is a part of the list.
        About::Row { .. } => return None,
    };
    let card = card_of(s, open);
    Some(card.anchored_rect(beside, Side::Bottom, Align::Start, view::GAP))
}

/// The code of the chosen item, for the place beside the list of completion.
pub(in crate::editor) fn beside_the_list(s: &State) -> Option<El> {
    let open = s.editor.parts.code_view.definition.as_ref()?;
    matches!(open.about, About::Row { .. }).then(|| card_of(s, open).w(WIDTH_BESIDE))
}

fn card_of(s: &State, open: &Definition) -> El {
    let look = &s.look;
    let lines = match (open.preview.text(), open.preview.place()) {
        // A file is read as far as there is room.
        (Some(code), _) if matches!(open.about, About::File(_)) => code.lines().count(),
        (Some(code), Some((_, line))) => lines_of(code, line),
        _ => FEWEST,
    };
    let count = open.preview.text().map_or(1, |code| code.lines().count());
    let line = s.code_font.style_of(count).line_px();
    let code = lines.clamp(FEWEST, MOST) as f32 * line + 2. * PAD_Y + TITLE;
    let card = view::card(POPUP, look)
        .role("dialog")
        .label(t!("editor.code_view.definition.title", name = open.name).into_owned())
        .w(WIDTH)
        // A press in its code took the focus: the text has it again.
        .on_escape(leave)
        // A press elsewhere closes it; the list of the places is beside it.
        .on_any_press(|s: &mut State, _button, at, _: &mut Tx| {
            let is_inside = (0. ..=at.w).contains(&at.x) && (0. ..=at.h).contains(&at.y);
            if !is_inside && s.editor.parts.code_view.menu.is_none() {
                close(s);
            }
        })
        .child(header(open, look));
    let card = match open.places.is_empty() {
        true => card.child(
            text(t!("editor.tools.no_declaration", name = open.name).into_owned())
                .key(NOTHING)
                .role("status")
                .font(TextStyle::new(UI_TEXT_SIZE, 400.))
                .color(look.muted())
                .wrap()
                .px(12.)
                .py(8.),
        ),
        false => card.child(code_preview::view(s, &open.preview).h(code)),
    };
    match &open.about {
        About::Name { .. } | About::Row { .. } => card,
        About::File(_) => card.focusable(true).no_focus_ring().on_key(
            |s: &mut State, event: &KeyEvent, tx: &mut Tx| {
                if event.key == Key::Escape {
                    leave(s, tx);
                    return true;
                }
                key(s, event)
            },
        ),
    }
}

fn header(open: &Definition, look: &Look) -> El {
    let style = TextStyle::new(UI_TEXT_SIZE, 420.);
    let words = |what: String| text(what).font(style).color(look.popup_text());
    let button = |key: &'static str, label: String| {
        el().key(key)
            .role("button")
            .label(label)
            .h(22.)
            .px(6.)
            .center()
            .radius(4.)
            .hover(look.hover())
            .cursor(Cursor::Pointer)
            .preserve_focus_on_press(true)
    };
    let arrow = |key, forward: bool| {
        let (label, icon) = match forward {
            true => (t!("editor.code_view.definition.next"), ActionIcon::Next),
            false => (
                t!("editor.code_view.definition.previous"),
                ActionIcon::Previous,
            ),
        };
        button(key, label.into_owned())
            .on_press(move |s: &mut State, _: &mut Tx| {
                if let Some(open) = &mut s.editor.parts.code_view.definition {
                    open.step(forward);
                }
            })
            .child(icons::element(&Icon::Action(icon), look.dark, 16.))
    };
    let mut header = row()
        .w_full()
        .h(HEADER)
        .px(6.)
        .gap(2.)
        .center_y()
        .child(words(open.name.clone()).px(6.).truncate().shrink());
    if open.places.len() > 1 {
        let which = t!(
            "editor.assist.overload",
            number = open.chosen + 1,
            count = open.places.len()
        );
        let which = which.into_owned();
        header = header
            .child(arrow(PREVIOUS, false))
            .child(
                button(PLACES, which.clone())
                    .on_press(|s: &mut State, _: &mut Tx| open_list(s))
                    .child(words(which)),
            )
            .child(arrow(NEXT, true));
    }
    if open.places.is_empty() {
        return header;
    }
    let source = t!("editor.code_view.documentation.edit_source").into_owned();
    let find = t!("editor.code_view.definition.in_find").into_owned();
    let header = header.child(el().grow(1.)).child(
        button(EDIT_SOURCE, source.clone())
            .on_press(|s: &mut State, _: &mut Tx| edit_source(s))
            .child(words(source)),
    );
    // The window Find shows places of a name, a file is none.
    if matches!(open.about, About::File(_)) {
        return header;
    }
    header.child(
        button(IN_FIND, find.clone())
            .on_press(|s: &mut State, _: &mut Tx| show_in_find(s))
            .child(words(find)),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// N4, NV-21: the popup is as high as the declaration, to a limit.
    #[test]
    fn n4_nv21_the_lines_of_a_declaration() {
        let code = "const a = 1;\nfunction b(\n  c: string,\n) {\n  return [c];\n}\nconst d = 2;\n";
        assert_eq!(lines_of(code, 0), 1);
        assert_eq!(lines_of(code, 1), 5);
        assert_eq!(lines_of(code, 6), 1);
        let long = format!("class A {{\n{}}}\n", "  a = 1;\n".repeat(MOST));
        assert_eq!(lines_of(&long, 0), MOST);
    }
}

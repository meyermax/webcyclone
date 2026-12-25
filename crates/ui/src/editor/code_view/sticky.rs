//! The sticky lines (E37, ED-92, docs/decisions/0180): the first lines of the class, the function, the element the lines at
//! the top are in stay over them while the text is scrolled, the outer one above the inner one. A click goes to the line, the
//! right button opens a menu that turns them off.
//!
//! What is around the lines in sight says the structure of the text ([`Structure::scopes_around`]); it is asked again when the
//! text is read or other lines come into sight, not at each step of the scroll. Rune holds a line at the top and pushes it
//! out at the end of its part, in the frame that scrolls: here is only where each of them begins and ends. What is not seen
//! would still take the presses of the text under it, so a line hears them only while it is held ([`Held`]).

use std::{cell::RefCell, ops::Range, rc::Rc};

use rune::{Cursor, El, PointerPress, Tx, el, row, text};
use rust_i18n::t;
use webcyclone_core::{
    SettingsStore,
    api::{settings::Settings as _, values::Value},
};
use webcyclone_view_api::{CodeKinds, Look};

use super::{
    folding::folds::Change,
    margin::Numbers,
    menu::{self, Act, Item, Line, Menu, Place},
    place::cells,
    rows::Rows,
    settings::{is_among, is_on, with},
};
use crate::{
    editor::{
        Editor, Tab, code, follow_the_front,
        sight::{self, Height},
        splits::view::enter_tab,
        structure::Structure,
        take_focus,
        view::{PAD_X, PAD_Y},
        words,
    },
    seen::DOCUMENT,
    settings_window::pages::Page,
    window::State,
};

pub const STICKY_LINES: &str = "editor.sticky-lines";
/// How many of them stand at the top at most.
pub const LIMIT: &str = "editor.sticky-lines-limit";
/// The languages without them.
pub const EXCEPT: &str = "editor.sticky-lines-except";
pub const TOGGLE: &str = "editor.toggle-sticky-lines";
pub const CONFIGURE: &str = "editor.configure-sticky-lines";

/// As many as the reference has.
pub const LIMIT_STANDARD: i64 = 5;
/// More would leave no room for the text.
const LIMIT_MOST: i64 = 20;
/// The page of the settings window with its settings.
const IN_THE_SETTINGS: Page = Page::Own("sticky-lines");
/// How much of the color of the text lies over the ground of a sticky line.
const SHARE: f32 = 0.05;
/// How far a line has to be held before it is seen, in points: at its own place it is the text that is seen.
const SEEN_AFTER: f32 = 0.5;
/// How many bytes of a line are drawn: more do not fit in any window.
const DRAWN: usize = 400;

/// The key of a sticky line by its line in the text, from zero.
pub fn sticky_key(line: usize) -> String {
    format!("{DOCUMENT}sticky-{line}")
}

/// A part of the code that keeps its first line in sight.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Header {
    /// Where its name is, or its beginning when it has none: the caret goes there.
    pub at: usize,
    /// Where the part ends.
    pub end: usize,
    /// The first and the last of its lines.
    pub first: usize,
    pub last: usize,
    /// The first line as it is drawn, with the kinds of its words.
    pub text: String,
    pub kinds: CodeKinds,
}

/// Between which places of the scroll each sticky line of the last view is held at the top.
#[derive(Clone, Default)]
pub(in crate::editor) struct Held(Rc<RefCell<Vec<Range<f32>>>>);

impl Held {
    /// Whether other lines are held at `after` than at `before`: the view has to be built again.
    pub fn differs(&self, before: f32, after: f32) -> bool {
        let places = self.0.borrow();
        let mut places = places.iter();
        places.any(|place| place.contains(&before) != place.contains(&after))
    }
}

/// The sticky lines of a tab.
#[derive(Default)]
pub struct Sticky {
    /// In the order of the text, so an outer part is before the ones in it.
    headers: Vec<Header>,
    /// The version of the text and the lines they are of.
    of: Option<(u32, usize, usize)>,
    /// The version and the caret [`uncover`] saw last.
    caret: Option<(u32, usize)>,
    pub(in crate::editor) held: Held,
}

impl Sticky {
    /// The text is another version: the lines go with it until it is read.
    pub fn edited(&mut self, change: &Change) {
        self.of = None;
        let moved = |at: &mut usize| {
            if *at >= change.replaced.end {
                *at = *at + change.inserted - change.replaced.len();
                return true;
            }
            false
        };
        for header in &mut self.headers {
            if moved(&mut header.at) {
                header.first = header.first.saturating_add_signed(change.lines);
            }
            if change.replaced.start < header.end {
                header.last = header.last.saturating_add_signed(change.lines);
            }
            moved(&mut header.end);
        }
        self.headers.retain(|header| header.last > header.first);
    }

    #[cfg(test)]
    pub(super) fn headers(&self) -> &[Header] {
        &self.headers
    }
}

/// How many lines a tab may have at the top; none when a person turned them off.
fn limit(settings: &SettingsStore, language: &str) -> usize {
    if !is_on(settings, STICKY_LINES) || is_among(settings, EXCEPT, language) {
        return 0;
    }
    match settings.get(LIMIT.into()) {
        Ok(Value::Integer(limit)) => limit.clamp(0, LIMIT_MOST) as usize,
        _ => LIMIT_STANDARD as usize,
    }
}

/// Finds the parts around the lines in sight when they are others than before. Whether the tab looks another way.
pub(super) fn follow(tab: &mut Tab, settings: &SettingsStore, height: &Height) -> bool {
    if limit(settings, &tab.language) == 0 {
        let sticky = &mut tab.parts.code_view.sticky;
        // Turned on again, they are looked for again.
        sticky.of = None;
        return !std::mem::take(&mut sticky.headers).is_empty();
    }
    let (Some(structure), Some((first, last))) = (
        tab.structure().cloned(),
        height.lines_around(tab, words::STEP),
    ) else {
        return false;
    };
    // The lines by steps: a scroll of a few of them is of the same ones.
    let first = first / words::STEP * words::STEP;
    let last = (last / words::STEP + 1) * words::STEP;
    let of = Some((tab.version, first, last));
    if tab.parts.code_view.sticky.of == of {
        return false;
    }
    let last = last.min(tab.lines.saturating_sub(1));
    let headers = headers(tab, &structure, first, last);
    let sticky = &mut tab.parts.code_view.sticky;
    sticky.of = of;
    let is_changed = sticky.headers != headers;
    sticky.headers = headers;
    is_changed
}

/// The parts that have a line from `first` to `last`, one for a line they begin on.
fn headers(tab: &Tab, structure: &Structure, first: usize, last: usize) -> Vec<Header> {
    let content = &*tab.snapshot;
    let (from, to) = (tab.start_of(first), tab.start_of(last));
    let mut scopes = structure.scopes_around(content, from);
    scopes.extend(structure.scopes_in(content, from..to));
    let mut lines = LinesOf::new(content, from, first);
    let mut headers: Vec<Header> = Vec::new();
    for scope in scopes {
        // The line of the name: what is before it are decorators and comments.
        let named = scope.name.start.max(scope.range.start);
        let first = lines.of(named);
        let last = lines.of(scope.range.end);
        // Of two that begin on a line the outer one is there longer.
        let is_there = headers.iter().any(|header| header.first == first);
        if last > first && !is_there {
            let text = line_around(content, named, tab.indentation.size.max(1) as usize);
            headers.push(Header {
                at: named,
                end: scope.range.end,
                first,
                last,
                kinds: code::kinds_of(&tab.language, &text),
                text,
            });
        }
    }
    headers.sort_by_key(|header| header.first);
    headers
}

/// The line of an offset as it is drawn.
fn line_around(content: &str, at: usize, tab_size: usize) -> String {
    let start = content[..at].rfind('\n').map_or(0, |feed| feed + 1);
    let line = content[start..].lines().next().unwrap_or_default();
    let mut end = line.len().min(DRAWN);
    while !line.is_char_boundary(end) {
        end -= 1;
    }
    cells(&line[..end], tab_size)
}

/// The lines of offsets, counted from the last one asked for: the ones of a part are near each other.
pub(super) struct LinesOf<'a> {
    content: &'a str,
    at: usize,
    line: usize,
}

impl<'a> LinesOf<'a> {
    /// `line`: the line of the offset `at`.
    pub fn new(content: &'a str, at: usize, line: usize) -> Self {
        Self { content, at, line }
    }

    pub fn of(&mut self, offset: usize) -> usize {
        let bytes = self.content.as_bytes();
        let offset = offset.min(bytes.len());
        let feeds = |range: Range<usize>| bytes[range].iter().filter(|&&b| b == b'\n').count();
        match offset < self.at {
            true => self.line -= feeds(offset..self.at),
            false => self.line += feeds(self.at..offset),
        }
        self.at = offset;
        self.line
    }
}

/// A header with how many of the others are above it at the top.
struct Shown<'a> {
    header: &'a Header,
    above: usize,
    /// Its first row and the row after its last one.
    rows: Range<usize>,
}

/// The headers that have rows, `limit` of them one in another at most.
fn shown<'a>(headers: &'a [Header], rows: &Rows, limit: usize) -> Vec<Shown<'a>> {
    let mut around: Vec<usize> = Vec::new();
    let mut shown = Vec::new();
    for header in headers {
        while around.last().is_some_and(|last| *last < header.first) {
            around.pop();
        }
        let of = rows.of(header.first)..rows.of(header.last) + 1;
        let is_folded = rows.is_hidden(header.first) || of.len() < 2;
        if is_folded || around.len() >= limit {
            continue;
        }
        shown.push(Shown {
            header,
            above: around.len(),
            rows: of,
        });
        around.push(header.last);
    }
    shown
}

/// How the lines are drawn: as the text and the numbers before it.
pub(in crate::editor) struct Drawn {
    pub style: rune::TextStyle,
    pub numbers: Numbers,
    pub caret_line: usize,
    /// How wide what stands before the text is, and what of it is after the numbers.
    pub margin: f32,
    pub after_the_numbers: f32,
}

/// The sticky lines, over the text and the numbers. Each is in a box as high as its part, which holds it there.
pub(in crate::editor) fn view(
    settings: &SettingsStore,
    tab: &Tab,
    rows: &Rows,
    look: &Look,
    drawn: &Drawn,
) -> Vec<El> {
    let limit = limit(settings, &tab.language);
    let Sticky { headers, held, .. } = &tab.parts.code_view.sticky;
    let mut places = held.0.borrow_mut();
    places.clear();
    if limit == 0 || headers.is_empty() {
        return Vec::new();
    }
    let line = drawn.style.line_px();
    let scroll = tab.scroll.get()[1];
    // The inner ones first: the outer one is drawn over the one its end pushes out.
    let shown = shown(headers, rows, limit).into_iter().rev();
    let boxes = shown.map(|shown| {
        let top = PAD_Y + shown.rows.start as f32 * line;
        let above = shown.above as f32 * line;
        let place = top - above + SEEN_AFTER..PAD_Y + shown.rows.end as f32 * line;
        let is_held = place.contains(&scroll);
        places.push(place);
        el().key(format!("{}-part", sticky_key(shown.header.first)))
            .pin(Some(0.), Some(top), Some(0.), None)
            .h(shown.rows.len() as f32 * line)
            // A screen reader has them in the text.
            .a11y_hidden()
            // Over what stands before the text, which is held at the left.
            .paint_order(1)
            .child(
                row()
                    .key(format!("{}-held", sticky_key(shown.header.first)))
                    .w_full()
                    .h(line)
                    .sticky_top(above)
                    .child(one(tab, look, drawn, shown.header, is_held)),
            )
    });
    boxes.collect()
}

/// A sticky line: its number and its text. At its own place it hears nothing.
fn one(tab: &Tab, look: &Look, drawn: &Drawn, header: &Header, is_held: bool) -> El {
    let (id, at, line) = (tab.id, header.at, drawn.style.line_px());
    let ground = look.editor_card().mix(look.text(), SHARE);
    let color = match header.first == drawn.caret_line {
        true => look.text(),
        false => look.muted(),
    };
    let number = drawn.numbers.before(header.first, drawn.caret_line);
    let words = code::line(header.text.clone(), &header.kinds, look);
    let margin = row()
        .w(drawn.margin)
        .h(line)
        .justify_end()
        .pr(drawn.after_the_numbers)
        .sticky_left(0.)
        .fill(ground)
        .child(text(number).font(drawn.style).color(color));
    let shown = row()
        .key(sticky_key(header.first))
        .w_full()
        .h(line)
        .fill(ground)
        .stuck_reveal(SEEN_AFTER)
        .child(margin)
        .child(el().pl(PAD_X).child(words.font(drawn.style)));
    match is_held {
        true => shown
            .cursor(Cursor::Pointer)
            .preserve_focus_on_press(true)
            .on_press(move |s: &mut State, _: &mut Tx| go(&mut s.editor, id, at))
            .on_secondary_press(move |s: &mut State, at: PointerPress, _: &mut Tx| {
                open_menu(s, id, at)
            }),
        false => shown,
    }
}

/// A click: the caret goes to the name, which comes into sight.
fn go(editor: &mut Editor, id: u64, at: usize) {
    enter_tab(editor, id);
    take_focus(editor);
    if editor.dirty {
        follow_the_front(editor);
    }
    let Some(tab) = editor.tab_mut(id) else {
        return;
    };
    let at = at.min(tab.edit.text.len());
    if !tab.edit.text.is_char_boundary(at) {
        return;
    }
    tab.select(at, at);
    editor.touched();
    sight::want(editor, id);
}

/// The caret may have moved: a line that the ones at the top would cover comes out from under them. A caret that stayed,
/// as when a person only scrolls, moves nothing.
pub(in crate::editor) fn uncover(editor: &mut Editor, id: u64) {
    let Some(tab) = editor.tab_mut(id) else {
        return;
    };
    let caret = Some((tab.version, tab.edit.focus));
    let before = std::mem::replace(&mut tab.parts.code_view.sticky.caret, caret);
    if before.is_none() || before == caret || editor.wanted_in_sight == Some(id) {
        return;
    }
    let Some(limit) = editor.link.as_ref().and_then(|link| {
        let tab = editor.tab(id)?;
        Some(limit(&link.settings, &tab.language)).filter(|limit| *limit > 0)
    }) else {
        return;
    };
    let height = editor.height.clone();
    let Some(tab) = editor.tab(id) else {
        return;
    };
    let rows = tab.rows();
    let line = rows.shown(tab.caret_line);
    let is_around = |shown: &&Shown| shown.header.first < line && line <= shown.header.last;
    let shown = shown(&tab.parts.code_view.sticky.headers, &rows, limit);
    let above = shown.iter().filter(is_around).count();
    if above > 0 && sight::keep_clear(tab, &height, rows.of(line), above) {
        editor.seen = None;
    }
}

/// The menu of the right button over a sticky line.
fn open_menu(s: &mut State, id: u64, at: PointerPress) {
    enter_tab(&mut s.editor, id);
    let Some(settings) = s.editor.link.as_ref().map(|link| &link.settings) else {
        return;
    };
    let Some(tab) = s.editor.front() else {
        return;
    };
    let item = |title: String, act: Act| {
        Line::Item(Item {
            title,
            is_checked: false,
            act,
        })
    };
    let language = tab.language.clone();
    let title = t!("editor.code_view.sticky.disable_for", language = language);
    let lines = vec![
        menu::command(
            t!("editor.code_view.commands.configure_sticky_lines").into_owned(),
            CONFIGURE,
        ),
        Line::Separator,
        item(
            t!("editor.code_view.sticky.disable").into_owned(),
            Act::Set(STICKY_LINES, Value::Boolean(false)),
        ),
        item(
            title.into_owned(),
            Act::Set(EXCEPT, with(settings, EXCEPT, &language)),
        ),
    ];
    s.editor.parts.code_view.menu = Some(Menu::new(Place::At(at.x, at.y), lines));
}

/// Does a command of the sticky lines; `false`: it is not one of them.
pub fn run(s: &mut State, command: &str, tx: &mut Tx) -> bool {
    match command {
        TOGGLE => super::settings::toggle(s, STICKY_LINES),
        CONFIGURE => crate::settings_window::open_at(s, IN_THE_SETTINGS, tx),
        _ => return false,
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    fn header(first: usize, last: usize) -> Header {
        Header {
            at: first * 10,
            end: last * 10 + 1,
            first,
            last,
            text: String::new(),
            kinds: Vec::new(),
        }
    }

    /// E37, ED-92: a line stands under the ones around it, no more of them than the limit; a part that is folded into one
    /// row has none.
    #[test]
    fn e37_ed92_a_line_is_under_the_ones_around_it() {
        let headers = [
            header(0, 20),
            header(2, 9),
            header(4, 8),
            header(11, 19),
            header(30, 40),
        ];
        let places = |rows: &Rows, limit: usize| -> Vec<(usize, usize, Range<usize>)> {
            let shown = shown(&headers, rows, limit).into_iter();
            shown
                .map(|shown| (shown.header.first, shown.above, shown.rows))
                .collect()
        };
        let rows = Rows::new(50, [], []);
        let expected = [
            (0, 0, 0..21),
            (2, 1, 2..10),
            (4, 2, 4..9),
            (11, 1, 11..20),
            (30, 0, 30..41),
        ];
        assert_eq!(places(&rows, 5), expected);
        let of_two = [(0, 0), (2, 1), (11, 1), (30, 0)];
        let found = places(&rows, 2).into_iter();
        assert_eq!(
            found
                .map(|(line, above, _)| (line, above))
                .collect::<Vec<_>>(),
            of_two
        );
        let folded = Rows::new(50, [(2, 9)], []);
        let expected = [(0, 0, 0..14), (11, 1, 4..13), (30, 0, 23..34)];
        assert_eq!(places(&folded, 5), expected);
    }

    /// E37: an edit above moves the parts, one inside of a part moves its end.
    #[test]
    fn e37_the_lines_go_with_an_edit() {
        let after = |replaced: Range<usize>, inserted: usize, lines: isize| {
            let mut sticky = Sticky {
                headers: vec![header(2, 9)],
                of: Some((1, 0, 32)),
                ..Sticky::default()
            };
            sticky.edited(&Change {
                replaced,
                inserted,
                lines,
            });
            assert_eq!(sticky.of, None, "they are looked for again");
            let header = sticky.headers.first();
            header.map(|header| (header.at, header.first, header.last))
        };
        assert_eq!(after(5..5, 3, 1), Some((23, 3, 10)));
        assert_eq!(after(30..30, 3, 2), Some((20, 2, 11)));
        assert_eq!(after(95..95, 5, 1), Some((20, 2, 9)));
        assert_eq!(after(30..60, 0, -7), None);
    }
}

//! The list at the caret that a refactoring asks with (N18, docs/decisions/0187): which expression, how many of its
//! occurrences. What the chosen line is about is marked in the text. The text keeps the focus, the keys go to the list
//! first.

use std::ops::Range;

use rune::{
    Align, Cx, El, Key, KeyEvent, PointerButton, PointerEvent, ScrollSpec, Side, TextHighlight,
    TextStyle, Tx, row, text,
};
use webcyclone_view_api::{Look, Says as _, UI_TEXT_SIZE};

use crate::{
    editor::{
        Editor, Tab,
        language::view::{GAP, card},
        view::text_key,
        words,
    },
    scroll_bars,
    surface::{CONTROL_RADIUS, row_ground},
    window::State,
};

/// The key of the list.
pub const CHOICE: &str = "refactor-choice";
const ROW: f32 = 22.;
/// How much of the color is in the ground of what the chosen line is about.
const MARK_SHARE: f32 = 0.3;

/// The key of a line.
pub fn choice_key(at: usize) -> String {
    format!("refactor-choice-{at}")
}

/// What is done with the line that was chosen.
type Then = Box<dyn FnOnce(&mut State, usize) + Send + Sync>;

pub struct Row {
    pub label: String,
    /// What it is about, in the text of the tab.
    pub places: Vec<Range<usize>>,
}

/// The list while it is open. It has a line at least.
pub struct Choice {
    tab: u64,
    /// What was selected when it opened.
    selected: (usize, usize),
    title: String,
    rows: Vec<Row>,
    at: usize,
    then: Then,
}

impl Choice {
    pub fn rows(&self) -> &[Row] {
        &self.rows
    }

    pub fn at(&self) -> usize {
        self.at
    }
}

/// Opens the list for a tab; without a line there is nothing to choose.
pub fn ask(
    editor: &mut Editor,
    tab: u64,
    title: String,
    rows: Vec<Row>,
    then: impl FnOnce(&mut State, usize) + Send + Sync + 'static,
) {
    editor.language.close();
    let Some(of) = editor.tab(tab).filter(|_| !rows.is_empty()) else {
        return;
    };
    let selected = (of.edit.anchor, of.edit.focus);
    editor.parts.refactor.choice = Some(Choice {
        tab,
        selected,
        title,
        rows,
        at: 0,
        then: Box::new(then),
    });
    editor.touched();
}

/// The caret may have moved: the list is about the place it was at.
pub fn caret_moved(editor: &mut Editor, id: u64) {
    let Some(choice) = &editor.parts.refactor.choice else {
        return;
    };
    let is_there = |tab: &Tab| (tab.edit.anchor, tab.edit.focus) == choice.selected;
    if choice.tab != id || !editor.tab(id).is_some_and(is_there) {
        close(editor);
    }
}

/// The list goes: its text is another one now, or another tab is in front.
pub fn close(editor: &mut Editor) {
    editor.parts.refactor.choice = None;
}

fn choose(s: &mut State, at: usize) {
    if let Some(choice) = s.editor.parts.refactor.choice.take()
        && at < choice.rows.len()
    {
        (choice.then)(s, at);
    }
}

/// A key while the list is open: all of them are the list's, the ones it does not know do nothing.
pub fn key(s: &mut State, event: &KeyEvent) -> bool {
    let Some(choice) = &mut s.editor.parts.refactor.choice else {
        return false;
    };
    let last = choice.rows.len() - 1;
    match event.key {
        Key::Up => choice.at = choice.at.checked_sub(1).unwrap_or(last),
        Key::Down => choice.at = if choice.at == last { 0 } else { choice.at + 1 },
        Key::Home => choice.at = 0,
        Key::End => choice.at = last,
        Key::Enter => {
            let at = choice.at;
            choose(s, at);
        }
        Key::Escape => close(&mut s.editor),
        _ => return true,
    }
    s.editor.touched();
    true
}

/// What the chosen line is about, in the lines in sight.
pub fn highlights(s: &State, tab: &Tab) -> Vec<TextHighlight> {
    let choice = s.editor.parts.refactor.choice.as_ref();
    let Some(choice) = choice.filter(|choice| choice.tab == tab.id) else {
        return Vec::new();
    };
    // Between a key and the next frame the text is newer than the list.
    if tab.edit.text.len() != tab.snapshot.len() {
        return Vec::new();
    }
    let line = s.code_font.style().line_px();
    let height = s.editor.height.points_of(tab.id);
    let in_sight = words::in_sight(tab, &tab.rows(), line, height);
    let is_seen = |place: &&Range<usize>| {
        let mut seen = in_sight.iter();
        seen.any(|seen| place.start < seen.end && seen.start < place.end)
    };
    let ground = s.look.accent().alpha(MARK_SHARE);
    let places = choice.rows[choice.at].places.iter().filter(is_seen);
    places
        .map(|place| TextHighlight::new(place.clone(), ground).pad(0.).radius(2.))
        .collect()
}

pub fn overlay(s: &State, cx: &mut Cx<State>) -> Option<El> {
    let choice = s.editor.parts.refactor.choice.as_ref()?;
    let caret = cx.caret(&text_key(choice.tab))?;
    let list = view(choice, &s.look).on_any_press(
        |s: &mut State, _: PointerButton, at: PointerEvent, _: &mut Tx| {
            let is_inside = (0. ..=at.w).contains(&at.x) && (0. ..=at.h).contains(&at.y);
            if !is_inside {
                close(&mut s.editor);
            }
        },
    );
    Some(list.anchored_rect(caret, Side::Bottom, Align::Start, GAP))
}

fn view(choice: &Choice, look: &Look) -> El {
    let style = TextStyle::new(UI_TEXT_SIZE, 420.);
    let mut list = card(CHOICE, look)
        .role("listbox")
        .label(choice.title.clone())
        .min_w(200.)
        .max_w(640.)
        .max_h(ROW * 16.)
        .px(4.)
        .py(4.)
        .scroll(ScrollSpec::default())
        .child(
            text(choice.title.as_str())
                .role("heading")
                .px(8.)
                .pb(4.)
                .font(style)
                .color(look.muted()),
        );
    for (at, line) in choice.rows.iter().enumerate() {
        let is_on = at == choice.at;
        let label = text(line.label.as_str())
            .font(style)
            .color(look.popup_text())
            .truncate();
        let line = row()
            .key(choice_key(at))
            .role("option")
            .label(line.label.clone())
            .says_selected(is_on)
            .h(ROW)
            .px(8.)
            .center_y()
            .radius(CONTROL_RADIUS)
            .fill(row_ground(is_on, look))
            .on_hover_change(move |s: &mut State, is_over: bool, _: &mut Tx| {
                if let Some(choice) = &mut s.editor.parts.refactor.choice
                    && is_over
                {
                    choice.at = at;
                }
            })
            .on_press(move |s: &mut State, _: &mut Tx| choose(s, at))
            .child(label);
        list = list.child(line);
    }
    scroll_bars::down(list, look)
}

//! What a choice in the completion list and a template put into the text in front, and the keys that go through the
//! places they left (stage E, E21, E47, E48, docs/decisions/0181). The rules without a window are in `templates`; this
//! is the side of the editors: the edit is one step of undo, the plugins hear of it at once, and it is not taken for
//! what the person typed.

pub mod live;
pub mod matching;
pub mod own;
pub mod parents;
pub mod user;
pub mod words;

#[cfg(test)]
mod template_tests;
#[cfg(test)]
mod tests;

use std::{ops::Range, sync::Arc};

use rune::{Caret, Key, KeyEvent, TextDecoration};
use webcyclone_core::api::{
    code_insight::TabStop, documents::DocumentEvent, languages::SymbolKind,
};
use webcyclone_view_api::Look;

use super::{
    Editor, Tab,
    carets::chosen::{at_every_caret, leave_the_empty_calls},
    edits, language,
    templates::{
        call::{self, Callee, PARENTHESES},
        scan,
        stops::{Go, Kind, Stops},
        template::{Expansion, Layout, Value, expand, provided},
    },
    text,
};

/// What goes into the text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Put {
    Text(String),
    /// A text with places to fill in.
    Places(Kind, Expansion),
}

impl Put {
    pub fn text(&self) -> &str {
        match self {
            Self::Text(text) => text,
            Self::Places(_, out) => &out.text,
        }
    }
}

/// Puts `put` in the place of `range` with the edits that come with it — the import of a name —, as one step of undo,
/// and the caret where the person goes on. `false`: the text was not changed.
pub fn put(
    editor: &mut Editor,
    id: u64,
    range: Range<usize>,
    put: &Put,
    others: Vec<(Range<usize>, String)>,
) -> bool {
    let Some(tab) = editor.tab(id) else {
        return false;
    };
    if tab.edit.has_extra_carets() {
        return at_every_caret(editor, id, range, put, others);
    }
    // Where the text goes, moved by what the other edits do before it.
    let before: isize = others
        .iter()
        .filter(|(place, _)| place.end <= range.start)
        .map(|(place, new)| new.len() as isize - place.len() as isize)
        .sum();
    let start = range.start.saturating_add_signed(before);
    let end = start + put.text().len();
    let mut all = vec![(range, put.text().to_owned())];
    all.extend(others);
    if !edits::make(editor, id, &all, Some((end, end))) {
        return false;
    }
    heard(editor, id);
    let Some(tab) = editor.tab_mut(id) else {
        return true;
    };
    all.sort_by_key(|(range, _)| range.start);
    let snapshot = tab.snapshot.clone();
    let stops = &mut tab.parts.completion.stops;
    stops.edited(&all, snapshot.clone());
    if let Put::Places(kind, out) = put {
        let goes = stops.begin(*kind, out, start, snapshot);
        go(editor, id, goes);
        put_there(editor, id);
    }
    true
}

/// The text of the tab is a version at once and the plugins hear of it, so that the next frame does not take the edit
/// for what the person typed.
pub fn heard(editor: &mut Editor, id: u64) {
    let Some(link) = &editor.link else {
        return;
    };
    let (store, told) = (link.store.clone(), link.told.clone());
    let Some(tab) = editor.tab_mut(id) else {
        return;
    };
    if let Some(event) = tab.follow(&store) {
        told.document_event(&tab.language, event);
    }
    if let Some(active) = tab.selection(&store) {
        told.document_event(&tab.language, DocumentEvent::SelectionChanged(active));
    }
    put_there(editor, id);
}

/// The caret is where the program put it: what is shown for its place stays.
fn put_there(editor: &mut Editor, id: u64) {
    if let Some(tab) = editor.tab_mut(id) {
        let caret = tab.edit.focus;
        editor.language.caret_is_at(caret);
    }
}

/// Moves the caret, or the carets of a variable that has several places.
fn go(editor: &mut Editor, id: u64, goes: Go) {
    let Some(tab) = editor.tab_mut(id) else {
        return;
    };
    match goes {
        Go::End(at) => tab.edit.set_caret(at),
        Go::Stop(places) => {
            let mut carets = places
                .into_iter()
                .map(|place| Caret::selection(place.start, place.end));
            if let Some(first) = carets.next() {
                tab.edit.set_carets(first, carets);
            }
        }
    }
    super::sight::want(editor, id);
    editor.touched();
}

/// Type-Matching Completion for the text as it is now.
pub fn type_matching(editor: &mut Editor) {
    super::follow_the_front(editor);
    language::ask_matching(editor);
}

/// What the name `new_text` is with parentheses after it, when the item is called there (E21).
pub fn with_parentheses(
    text: &str,
    language: &str,
    range: &Range<usize>,
    new_text: &str,
    kind: SymbolKind,
) -> Option<Put> {
    let callee = match kind {
        SymbolKind::Function | SymbolKind::Method => Callee::Function,
        SymbolKind::Class => Callee::Class,
        _ => return None,
    };
    if !call::has_calls(language) || !call::is_called(text, range, new_text, callee) {
        return None;
    }
    let layout = Layout {
        indent: "",
        unit: "",
    };
    let nothing = |_: &str| Value::Asked(String::new());
    let name = new_text.replace('$', "$$");
    let out = expand(&format!("{name}{PARENTHESES}"), layout, nothing);
    Some(Put::Places(Kind::Call, out))
}

/// The text of an item with the places that its provider leaves to fill in; `None`: it has none.
pub fn with_places(tab: &Tab, at: usize, new_text: &str, stops: &[TabStop]) -> Option<Put> {
    let stops: Vec<_> = stops
        .iter()
        .map(|stop| {
            let place = stop.place;
            (stop.number, place.start as usize..place.end as usize)
        })
        .collect();
    let layout = Layout {
        indent: scan::indent(&tab.snapshot, at),
        unit: &own::unit_of(tab),
    };
    let out = provided(new_text, &stops, layout);
    (!stops.is_empty()).then_some(Put::Places(Kind::Template, out))
}

/// The call that was just put has no parameters: the caret goes after its parentheses, if nothing was typed there.
pub fn leave_the_empty_call(editor: &mut Editor, id: u64) -> bool {
    let Some(tab) = editor.tab_mut(id) else {
        return false;
    };
    if tab.edit.has_extra_carets() {
        return leave_the_empty_calls(editor, id);
    }
    let caret = tab.edit.focus;
    let is_empty = caret > 0 && tab.snapshot.get(caret - 1..caret + 1) == Some("()");
    if !is_empty {
        return false;
    }
    let Some(end) = tab.parts.completion.stops.leave_the_call() else {
        return false;
    };
    go(editor, id, Go::End(end));
    put_there(editor, id);
    true
}

/// A template whose name is typed whole goes in by its key, without the list or over one that nobody touched (E47, E48).
/// Whether the key was taken.
pub fn expand_typed(editor: &mut Editor, event: &KeyEvent) -> bool {
    let mods = event.mods;
    let by = match &event.key {
        _ if mods.shift || mods.ctrl || mods.alt || mods.cmd || mods.logo => return false,
        Key::Tab => "tab",
        Key::Enter => "enter",
        Key::Text(typed) if typed == " " => "space",
        _ => return false,
    };
    // A space is typed all the time: the text is looked at only when it is the key.
    if by != "tab" && !own::is_the_key(editor, by) || has_places(editor) {
        return false;
    }
    super::follow_the_front(editor);
    let (Some(id), Some((range, new))) = (editor.front, own::typed(editor, by)) else {
        return false;
    };
    editor.language.close();
    put(editor, id, range, &new, Vec::new())
}

fn has_places(editor: &Editor) -> bool {
    let front = editor.front();
    front.is_some_and(|tab| !tab.parts.completion.stops.is_empty())
}

/// Tab, Shift+Tab, Enter and Escape in the places of what was put. Whether the key was taken.
pub fn key(editor: &mut Editor, event: &KeyEvent) -> bool {
    let mods = event.mods;
    if mods.ctrl || mods.alt || mods.cmd || mods.logo {
        return false;
    }
    if !matches!(event.key, Key::Tab | Key::Enter | Key::Escape) {
        return false;
    }
    if !has_places(editor) {
        return false;
    }
    // What was typed since the last frame moves the places first.
    super::follow_the_front(editor);
    let Some(tab) = editor.front.and_then(|id| editor.tab_mut(id)) else {
        return false;
    };
    let (id, caret) = (tab.id, tab.edit.focus);
    let stops = &mut tab.parts.completion.stops;
    let goes = match event.key {
        Key::Tab => stops.tab(caret, !mods.shift),
        Key::Enter if !mods.shift => stops.enter(caret),
        Key::Escape => {
            // The places are forgotten; the carets of a variable become one.
            let had = !stops.places().is_empty();
            stops.clear();
            if had {
                tab.edit.clear_extra_carets();
                editor.touched();
            }
            return had;
        }
        _ => None,
    };
    let Some(goes) = goes else {
        return false;
    };
    // The person moved the caret: the parameters are asked about once more, they may be of a call that is left.
    go(editor, id, goes);
    true
}

/// The text of the tab is another version: the places move with what was typed.
pub fn text_changed(editor: &mut Editor, id: u64) {
    let Some(tab) = editor.tab_mut(id) else {
        return;
    };
    let stops = &mut tab.parts.completion.stops;
    if stops.is_empty() {
        return;
    }
    let caret = tab.edit.focus;
    follow(stops, &tab.snapshot, caret);
}

fn follow(stops: &mut Stops, now: &Arc<str>, caret: usize) {
    // Only while there are places: the texts are compared from their starts.
    let Some(change) = text::change(stops.text(), now, (0, 0)) else {
        return;
    };
    stops.follow(now, change.replaced, change.inserted, caret);
}

/// The caret of the tab moved: outside of a template its places are forgotten.
pub fn caret_moved(editor: &mut Editor, id: u64) {
    if let Some(tab) = editor.tab_mut(id)
        && !tab.parts.completion.stops.is_empty()
    {
        let caret = tab.edit.focus;
        tab.parts.completion.stops.caret_moved(caret);
    }
}

/// The places of a template, underlined: the one of the caret in the color of the accent.
pub fn decorations(tab: &Tab, look: &Look) -> Vec<TextDecoration> {
    let places = tab.parts.completion.stops.places().into_iter();
    let length = tab.snapshot.len();
    places
        .filter(|(place, _)| !place.is_empty() && place.end <= length)
        .map(|(place, is_now)| {
            let color = if is_now { look.accent() } else { look.muted() };
            TextDecoration::underline(place).color(color)
        })
        .collect()
}

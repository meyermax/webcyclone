//! The new name in the text (N18, docs/decisions/0187): it is selected in all of its places at once, and typing changes
//! them together, by the places of the templates (`editor::templates::stops`). Shift+Tab changes the word that declares
//! it, Escape takes the whole refactoring back, as in WebStorm.

use std::{ops::Range, sync::Arc};

use rune::{Align, Caret, Cx, El, Key, KeyEvent, Mods, Side, TextStyle, Tx, row, text};
use rust_i18n::t;
use webcyclone_view_api::{Look, Says as _, UI_TEXT_SIZE};

use super::code::Named;
use crate::{
    editor::{
        Editor, Tab, completion, edits,
        language::view::{GAP, card, place_of},
        sight,
        templates::{stops, template::Expansion},
        text as texts,
    },
    surface::{CONTROL_RADIUS, row_ground},
    window::State,
};

/// The key of the card with the words that declare the name.
pub const WORDS: &str = "refactor-words";

/// The key of a word of it.
pub fn word_key(word: Word) -> String {
    format!("refactor-word-{}", word.text())
}

/// The word that declares a variable.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Word {
    #[default]
    Const,
    Let,
}

impl Word {
    const ALL: [Self; 2] = [Self::Const, Self::Let];

    pub fn text(self) -> &'static str {
        match self {
            Self::Const => "const",
            Self::Let => "let",
        }
    }
}

/// A name that the person types in its places.
pub struct Naming {
    /// The text without the refactoring, and what was selected in it.
    before: Arc<str>,
    selected: (usize, usize),
    /// How many places it has.
    places: usize,
    /// Whether a word that can be changed stands before the first place.
    has_a_word: bool,
}

/// What the name is given in.
pub struct Start {
    pub named: Named,
    /// The place, of the ones of the name, behind which the caret goes at the end.
    pub ends_at: usize,
    pub has_a_word: bool,
}

/// Makes the edits and selects the name in all of its places. `false`: the text was not changed.
pub fn begin(editor: &mut Editor, id: u64, start: Start) -> bool {
    let Start {
        named,
        ends_at,
        has_a_word,
    } = start;
    let Some(tab) = editor.tab(id) else {
        return false;
    };
    let before: Arc<str> = tab.edit.text.as_str().into();
    let selected = (tab.edit.anchor, tab.edit.focus);
    let (Some(first), Some(last)) = (named.names.first(), named.names.last()) else {
        return false;
    };
    let (from, to) = (first.start, last.end);
    let carets = named.names.iter();
    let carets: Vec<Caret> = carets
        .map(|name| Caret::selection(name.start, name.end))
        .collect();
    if !edits::make_with_carets(editor, id, &named.edits, &carets) {
        return false;
    }
    completion::heard(editor, id);
    let Some(tab) = editor.tab_mut(id) else {
        return false;
    };
    let now = tab.snapshot.clone();
    let end = named.names.get(ends_at).map_or(to, |name| name.end);
    let of_it = |name: &Range<usize>| name.start - from..name.end - from;
    let places = Expansion {
        text: now[from..to].to_owned(),
        stops: vec![named.names.iter().map(of_it).collect()],
        end: end - from,
    };
    let stops = &mut tab.parts.completion.stops;
    stops.edited(&named.edits, now.clone());
    // The carets are there already.
    stops.begin(stops::Kind::Template, &places, from, now);
    tab.parts.refactor.naming = Some(Naming {
        before,
        selected,
        places: named.names.len(),
        has_a_word,
    });
    sight::want(editor, id);
    editor.touched();
    true
}

/// The first place of the name while the person types it.
fn first_place(tab: &Tab) -> Option<Range<usize>> {
    let naming = tab.parts.refactor.naming.as_ref()?;
    let places = tab.parts.completion.stops.places();
    // The places of a template around it stay when the name is done.
    let is_it = places.len() == naming.places;
    let first = places.into_iter().next().filter(|_| is_it)?;
    Some(first.0)
}

/// The word before the first place, with where it is.
fn word_of(tab: &Tab) -> Option<(Word, Range<usize>)> {
    let naming = tab.parts.refactor.naming.as_ref()?;
    let name = first_place(tab).filter(|_| naming.has_a_word)?;
    let before = tab.edit.text.get(..name.start)?.strip_suffix(' ')?;
    let word = Word::ALL
        .into_iter()
        .find(|word| before.ends_with(word.text()))?;
    Some((word, before.len() - word.text().len()..before.len()))
}

/// The text or the caret is another one: the name is typed as long as its places are there.
pub fn follow(tab: &mut Tab) {
    if first_place(tab).is_none() {
        tab.parts.refactor.naming = None;
    }
}

/// A key while the name is typed. Whether it was taken: Tab and Enter end it by the places of the templates.
pub fn key(editor: &mut Editor, event: &KeyEvent) -> bool {
    let id = editor.front().filter(|tab| first_place(tab).is_some());
    let Some(id) = id.map(|tab| tab.id) else {
        return false;
    };
    let shift = Mods {
        shift: true,
        ..Mods::NONE
    };
    match event.key {
        Key::Escape if event.mods == Mods::NONE => take_back(editor, id),
        // The way of the templates goes to its end.
        Key::Tab | Key::Enter if event.mods == Mods::NONE => {
            if let Some(tab) = editor.tab_mut(id) {
                tab.parts.refactor.naming = None;
            }
            false
        }
        Key::Tab if event.mods == shift => {
            let word = editor.tab(id).and_then(word_of);
            if let Some((word, _)) = word {
                let next = match word {
                    Word::Const => Word::Let,
                    Word::Let => Word::Const,
                };
                declare_with(editor, id, next);
            }
            true
        }
        _ => false,
    }
}

/// Changes the word that declares the name; the next one is declared with it too.
fn declare_with(editor: &mut Editor, id: u64, word: Word) {
    editor.parts.refactor.word = word;
    let Some(tab) = editor.tab(id) else {
        return;
    };
    let Some((_, place)) = word_of(tab).filter(|(now, _)| *now != word) else {
        return;
    };
    // All of the carets are behind the word.
    let moved = |at: usize| match at >= place.end {
        true => at - place.len() + word.text().len(),
        false => at,
    };
    let carets = tab.edit.carets().into_iter();
    let carets: Vec<Caret> = carets
        .map(|caret| Caret::selection(moved(caret.anchor), moved(caret.focus)))
        .collect();
    let edit = [(place, word.text().to_owned())];
    // What was typed since the last frame moves the places first.
    completion::text_changed(editor, id);
    if !edits::make_with_carets(editor, id, &edit, &carets) {
        return;
    }
    completion::heard(editor, id);
    if let Some(tab) = editor.tab_mut(id) {
        let now = tab.snapshot.clone();
        tab.parts.completion.stops.edited(&edit, now);
    }
    editor.touched();
}

/// Takes the refactoring back: the text is the one before it.
fn take_back(editor: &mut Editor, id: u64) -> bool {
    let Some(tab) = editor.tab_mut(id) else {
        return false;
    };
    let Some(naming) = tab.parts.refactor.naming.take() else {
        return false;
    };
    tab.parts.completion.stops.clear();
    if let Some(change) = texts::change(&tab.edit.text, &naming.before, (0, 0)) {
        let start = change.replaced.start;
        let old = naming.before[start..start + change.inserted].to_owned();
        let edit = [(change.replaced, old)];
        if edits::make(editor, id, &edit, Some(naming.selected)) {
            completion::heard(editor, id);
        }
    }
    sight::want(editor, id);
    editor.touched();
    true
}

/// The words over the name, with the keys.
pub fn overlay(s: &State, cx: &Cx<State>) -> Option<El> {
    let tab = s.editor.front()?;
    let (now, _) = word_of(tab)?;
    // Between a key and the next frame the places are of the text before it.
    if tab.edit.text.len() != tab.snapshot.len() {
        return None;
    }
    let place = place_of(s, cx, first_place(tab)?)?;
    let look = &s.look;
    let title = t!("editor.refactor.words.title").into_owned();
    let keys = text(t!("editor.refactor.words.keys").into_owned())
        .font(TextStyle::new(UI_TEXT_SIZE, 420.))
        .color(look.muted());
    let words = row()
        .role("radiogroup")
        .label(title)
        .gap(2.)
        .children(Word::ALL.map(|word| word_view(word, word == now, look)));
    let card = card(WORDS, look)
        .px(4.)
        .py(4.)
        .child(row().gap(8.).center_y().child(words).child(keys));
    Some(card.anchored_rect(place, Side::Top, Align::Start, GAP))
}

fn word_view(word: Word, is_on: bool, look: &Look) -> El {
    row()
        .key(word_key(word))
        .role("radio")
        .label(word.text())
        .says_checked(is_on)
        .h(22.)
        .px(8.)
        .center_y()
        .radius(CONTROL_RADIUS)
        .fill(row_ground(is_on, look))
        .on_press(move |s: &mut State, _: &mut Tx| {
            if let Some(id) = s.editor.front {
                declare_with(&mut s.editor, id, word);
            }
        })
        .child(
            text(word.text())
                .font(TextStyle::new(UI_TEXT_SIZE, 420.))
                .color(look.popup_text()),
        )
}

//! The new name in the text (N18, docs/decisions/0187): it is selected in all of its places at once, and typing changes
//! them together, by the places of the templates (`editor::templates::stops`). Shift+Tab changes the word that declares
//! it, Alt+Shift+O writes the documentation of the function (N47), Escape takes the whole refactoring back, as in
//! WebStorm.

use std::{ops::Range, sync::Arc};

use rune::{Align, Caret, Cursor, Cx, El, Key, KeyEvent, Mods, Side, TextStyle, Tx, row, text};
use rust_i18n::t;
use webcyclone_view_api::{Look, Says as _, UI_TEXT_SIZE};

use super::code::{Draft, Named};
use crate::{
    editor::{
        Editor, Tab, completion, edits,
        language::view::{GAP, card, place_of},
        sight,
        templates::{stops, template::Expansion},
        text as texts,
    },
    surface::{CONTROL_RADIUS, row_ground},
    tool_windows::check_box,
    window::State,
};

/// The key of the card with the words that declare the name.
pub const WORDS: &str = "refactor-words";

/// The key of its check box of the documentation.
pub const DOCUMENTATION: &str = "refactor-documentation";

/// The key of a word of it.
pub fn word_key(word: &str) -> String {
    format!("refactor-word-{}", word.replace(' ', "-"))
}

/// The words that may declare a name, right before it: Shift+Tab goes through them. Without any the name has none.
pub type Words = &'static [&'static str];

pub const OF_A_VARIABLE: Words = &["const", "let"];
/// Of a field that gets its value where it is declared or in the constructor.
pub const OF_A_FIELD: Words = &[
    "private readonly",
    "private",
    "protected readonly",
    "protected",
    "readonly",
    "public",
];
/// Of a method, and of a field that a method gives its value.
pub const OF_A_METHOD: Words = &["private", "protected", "public"];

/// The word of a list that the person chose last, or the first one.
pub fn chosen(editor: &Editor, words: Words) -> &'static str {
    let last = editor.parts.refactor.words.iter().rev();
    let mut last = last.filter(|word| words.contains(word));
    last.next().or(words.first()).copied().unwrap_or_default()
}

/// What a refactoring makes.
pub struct Drafts {
    pub plain: Draft,
    /// The same with a documentation of the function; `None`: it is not about one.
    pub documented: Option<Draft>,
}

impl Drafts {
    fn named(&self, is_documented: bool, name: &str) -> Named {
        let documented = self.documented.as_ref().filter(|_| is_documented);
        documented.unwrap_or(&self.plain).clone().named(name)
    }
}

/// A name that the person types in its places.
pub struct Naming {
    /// The text without the refactoring, and what was selected in it.
    before: Arc<str>,
    selected: (usize, usize),
    /// How many places it has, and which of them declares it.
    places: usize,
    declared: usize,
    /// One of them may stand before the place that declares it.
    words: Words,
    drafts: Drafts,
    is_documented: bool,
}

/// Makes the edits and selects the name in all of its places. `false`: the text was not changed.
pub fn begin(editor: &mut Editor, id: u64, drafts: Drafts, name: &str, words: Words) -> bool {
    let Some(tab) = editor.tab(id) else {
        return false;
    };
    let before: Arc<str> = tab.edit.text.as_str().into();
    let selected = (tab.edit.anchor, tab.edit.focus);
    let is_documented = editor.parts.refactor.is_documented && drafts.documented.is_some();
    let named = drafts.named(is_documented, name);
    let naming = Naming {
        before,
        selected,
        places: named.names.len(),
        declared: named.declared,
        words,
        drafts,
        is_documented,
    };
    put(editor, id, &named.edits, &named, (0, name.len()), naming)
}

/// Makes `edits`, after which the text is the one of `named`, with `selected` of the name in each of its places.
fn put(
    editor: &mut Editor,
    id: u64,
    made: &[(Range<usize>, String)],
    named: &Named,
    selected: (usize, usize),
    naming: Naming,
) -> bool {
    let (Some(first), Some(last)) = (named.names.first(), named.names.last()) else {
        return false;
    };
    let (from, to) = (first.start, last.end);
    let carets = named.names.iter();
    let carets: Vec<Caret> = carets
        .map(|name| Caret::selection(name.start + selected.0, name.start + selected.1))
        .collect();
    if !edits::make_with_carets(editor, id, made, &carets) {
        return false;
    }
    completion::heard(editor, id);
    let Some(tab) = editor.tab_mut(id) else {
        return false;
    };
    let now = tab.snapshot.clone();
    let end = named.names.get(named.ends_at).map_or(to, |name| name.end);
    let of_it = |name: &Range<usize>| name.start - from..name.end - from;
    let places = Expansion {
        text: now[from..to].to_owned(),
        stops: vec![named.names.iter().map(of_it).collect()],
        end: end - from,
    };
    let stops = &mut tab.parts.completion.stops;
    stops.edited(made, now.clone());
    // The carets are there already.
    stops.begin(stops::Kind::Template, &places, from, now);
    tab.parts.refactor.naming = Some(naming);
    sight::want(editor, id);
    editor.touched();
    true
}

/// The place that declares the name while the person types it.
fn declared_place(tab: &Tab) -> Option<Range<usize>> {
    let naming = tab.parts.refactor.naming.as_ref()?;
    let places = tab.parts.completion.stops.places();
    // The places of a template around it stay when the name is done.
    let is_it = places.len() == naming.places;
    let declared = places.into_iter().nth(naming.declared).filter(|_| is_it)?;
    Some(declared.0)
}

/// The word before the place that declares the name, with where it is.
fn word_of(tab: &Tab) -> Option<(&'static str, Range<usize>)> {
    let naming = tab.parts.refactor.naming.as_ref()?;
    let name = declared_place(tab)?;
    let before = tab.edit.text.get(..name.start)?.strip_suffix(' ')?;
    // `private readonly` ends as `readonly` does.
    let words = naming.words.iter().copied();
    let fits = words.filter(|word| before.ends_with(*word));
    let word = fits.max_by_key(|word| word.len())?;
    Some((word, before.len() - word.len()..before.len()))
}

/// The text or the caret is another one: the name is typed as long as its places are there.
pub fn follow(tab: &mut Tab) {
    if declared_place(tab).is_none() {
        tab.parts.refactor.naming = None;
    }
}

/// A key while the name is typed. Whether it was taken: Tab and Enter end it by the places of the templates.
/// `typed` is the letter of the key without the modifiers: Alt and a letter is a sign on macOS.
pub fn key(editor: &mut Editor, event: &KeyEvent, typed: Option<char>) -> bool {
    let id = editor.front().filter(|tab| declared_place(tab).is_some());
    let Some(id) = id.map(|tab| tab.id) else {
        return false;
    };
    let shift = Mods {
        shift: true,
        ..Mods::NONE
    };
    let alt_shift = Mods { alt: true, ..shift };
    match &event.key {
        Key::Text(text)
            if event.mods == alt_shift
                && (typed == Some('o') || text.eq_ignore_ascii_case("o")) =>
        {
            document(editor, id);
            true
        }
        Key::Escape if event.mods == Mods::NONE => take_back(editor, id),
        // The way of the templates goes to its end.
        Key::Tab | Key::Enter if event.mods == Mods::NONE => {
            if let Some(tab) = editor.tab_mut(id) {
                tab.parts.refactor.naming = None;
            }
            false
        }
        Key::Tab if event.mods == shift => {
            let next = editor.tab(id).and_then(|tab| {
                let (now, _) = word_of(tab)?;
                let words = tab.parts.refactor.naming.as_ref()?.words;
                let at = words.iter().position(|word| *word == now)?;
                words.get((at + 1) % words.len()).copied()
            });
            if let Some(next) = next {
                declare_with(editor, id, next);
            }
            true
        }
        _ => false,
    }
}

/// Changes the word that declares the name; the next one is declared with it too.
fn declare_with(editor: &mut Editor, id: u64, word: &'static str) {
    let chosen = &mut editor.parts.refactor.words;
    chosen.retain(|other| *other != word);
    chosen.push(word);
    let Some(tab) = editor.tab(id) else {
        return;
    };
    let Some((_, place)) = word_of(tab).filter(|(now, _)| *now != word) else {
        return;
    };
    let moved = |at: usize| match at >= place.end {
        true => at - place.len() + word.len(),
        false => at,
    };
    let carets = tab.edit.carets().into_iter();
    let carets: Vec<Caret> = carets
        .map(|caret| Caret::selection(moved(caret.anchor), moved(caret.focus)))
        .collect();
    let edit = [(place, word.to_owned())];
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

/// Writes the documentation of the function, or takes it away; the next one is written as this one is.
fn document(editor: &mut Editor, id: u64) {
    // What was typed since the last frame moves the places first.
    completion::text_changed(editor, id);
    let Some(tab) = editor.tab_mut(id) else {
        return;
    };
    let place = declared_place(tab);
    let word = word_of(tab).map(|(word, _)| word);
    let naming = &mut tab.parts.refactor.naming;
    let naming = naming.take_if(|it| place.is_some() && it.drafts.documented.is_some());
    let (Some(place), Some(mut naming)) = (place, naming) else {
        return;
    };
    // The carets stay where they are in the name.
    let mut carets = tab.edit.carets().into_iter();
    let is_there = |caret: &Caret| {
        let has = |at: usize| (place.start..=place.end).contains(&at);
        has(caret.anchor) && has(caret.focus)
    };
    let selected = carets.find(is_there);
    let selected = selected.map(|it| (it.anchor - place.start, it.focus - place.start));
    let is_documented = !naming.is_documented;
    let name = tab.edit.text[place].to_owned();
    let named = naming.drafts.named(is_documented, &name);
    let after = named.applied(&naming.before);
    let change = texts::change(&tab.edit.text, &after, (0, 0));
    tab.parts.completion.stops.clear();
    naming.is_documented = is_documented;
    naming.places = named.names.len();
    naming.declared = named.declared;
    editor.parts.refactor.is_documented = is_documented;
    if let Some(change) = change {
        let start = change.replaced.start;
        let new = after[start..start + change.inserted].to_owned();
        let selected = selected.unwrap_or((name.len(), name.len()));
        let edit = [(change.replaced, new)];
        put(editor, id, &edit, &named, selected, naming);
    }
    if let Some(word) = word {
        declare_with(editor, id, word);
    }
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
    let naming = tab.parts.refactor.naming.as_ref()?;
    let now = word_of(tab).map(|(word, _)| word);
    let has_documentation = naming.drafts.documented.is_some();
    if now.is_none() && !has_documentation {
        return None;
    }
    // Between a key and the next frame the places are of the text before it.
    if tab.edit.text.len() != tab.snapshot.len() {
        return None;
    }
    let place = place_of(s, cx, declared_place(tab)?)?;
    let look = &s.look;
    let title = t!("editor.refactor.words.title").into_owned();
    let keys = match now {
        Some(_) => t!("editor.refactor.words.keys"),
        None => t!("editor.refactor.words.keys_of_a_name"),
    };
    let keys = text(keys.into_owned())
        .font(TextStyle::new(UI_TEXT_SIZE, 420.))
        .color(look.muted());
    let words = now.map(|now| {
        let words = naming.words.iter();
        row()
            .role("radiogroup")
            .label(title)
            .gap(2.)
            .children(words.map(|word| word_view(word, *word == now, look)))
    });
    let documentation = has_documentation.then(|| documentation_view(naming.is_documented, look));
    let card = card(WORDS, look).px(4.).py(4.).child(
        row()
            .gap(8.)
            .center_y()
            .children(words)
            .children(documentation)
            .child(keys),
    );
    Some(card.anchored_rect(place, Side::Top, Align::Start, GAP))
}

/// The check box of the documentation, with its key.
fn documentation_view(is_on: bool, look: &Look) -> El {
    let font = TextStyle::new(UI_TEXT_SIZE, 420.);
    let label = t!("editor.refactor.words.documentation").into_owned();
    row()
        .key(DOCUMENTATION)
        .role("checkbox")
        .label(label.clone())
        .says_checked(is_on)
        .cursor(Cursor::Pointer)
        .h(22.)
        .px(4.)
        .gap(6.)
        .center_y()
        .on_press(|s: &mut State, _: &mut Tx| {
            if let Some(id) = s.editor.front {
                document(&mut s.editor, id);
            }
        })
        .child(check_box(is_on, look).a11y_hidden())
        .child(
            text(label)
                .font(font)
                .color(look.popup_text())
                .a11y_hidden(),
        )
        .child(
            text(t!("editor.refactor.words.documentation_keys").into_owned())
                .font(font)
                .color(look.muted())
                .a11y_hidden(),
        )
}

fn word_view(word: &'static str, is_on: bool, look: &Look) -> El {
    row()
        .key(word_key(word))
        .role("radio")
        .label(word)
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
            text(word)
                .font(TextStyle::new(UI_TEXT_SIZE, 420.))
                .color(look.popup_text()),
        )
}

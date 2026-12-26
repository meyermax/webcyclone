//! The keys of the text in front that do more than the field does with them (docs/decisions/0178): the pairs of brackets and
//! quotes (E8), Enter in a comment (E29), the strings of JavaScript (E30), the tags of HTML and JSX (L20), copying without
//! a selection (E6), the keys the field would take before the keymap.
//!
//! A key that has nothing to do here costs a look at the character: only what may be a mark of a pair reads the code around
//! the caret.

use rune::{Caret, Key, KeyEvent, Mods, Tx};

use super::{
    change::Change,
    commands::{self, Here},
    copying, jsdoc,
    pairs::{self, Rules},
    smart_keys,
    tags::{self, has_tags},
};
use crate::{editor::data, window::State};

/// General > Smart Keys, Insert paired brackets.
pub const PAIR_BRACKETS: &str = "editor.pair-brackets";
/// Insert pair quote.
pub const PAIR_QUOTES: &str = "editor.pair-quotes";
/// Surround selection on typing quote or brace.
pub const SURROUND_SELECTION: &str = "editor.surround-selection";
/// Jump outside closing bracket or quote with Tab.
pub const TAB_LEAVES_BRACKETS: &str = "editor.tab-leaves-brackets";

/// Insert documentation comment stub, and the star or the slashes of the next line of a comment.
pub const COMMENT_CONTINUES: &str = "editor.comment-continues";

/// Start a template string when `${` is typed in a string.
pub const STRING_BECOMES_TEMPLATE: &str = "editor.string-becomes-template";
/// Put the selection in a string into `${}` when `$` is typed over it.
pub const DOLLAR_SURROUNDS: &str = "editor.dollar-surrounds-selection";

/// HTML/CSS: insert the closing tag when the opening one ends and when `</` is typed.
pub const CLOSE_TAGS: &str = "editor.close-tags";
/// Add quotes for the value of an attribute on typing `=`.
pub const QUOTE_ATTRIBUTES: &str = "editor.quote-attributes";
/// Simultaneous <tag></tag> editing.
pub const RENAME_TAGS: &str = "editor.rename-paired-tags";

/// A key the text in front has, before its field; whether it is done with.
pub fn on_key(s: &mut State, event: &KeyEvent, tx: &mut Tx) -> bool {
    // The field copies only what is selected (E6).
    if let Some(command @ ('c' | 'x')) = event.edit_command() {
        return copying::copy(s, command == 'x', tx);
    }
    let is_plain = event.mods == Mods::NONE;
    match &event.key {
        Key::Text(typed) => {
            let mut characters = typed.chars();
            match (characters.next(), characters.next()) {
                (Some(character), None) if !is_a_chord(event) => {
                    in_a_name(s, tags::Key::Typed(character))
                        || may_be_a_mark(character)
                            && (of_a_tag(s, character)
                                || of_data(s, character)
                                || smart_key(s, character)
                                || with_pairs(s, |here, rules| {
                                    pairs::typed(here.text, &here.carets, character, rules)
                                }))
                }
                _ => false,
            }
        }
        Key::Enter if is_plain => with_one_caret(s, |here, caret| {
            let goes_on = here.is_on(COMMENT_CONTINUES);
            let comment = goes_on.then(|| jsdoc::enter(here.text, caret, here.language));
            let comment = comment.flatten().or_else(|| {
                has_tags(here.language)
                    .then(|| tags::enter(here.text, caret, here.language, &here.unit))?
            });
            comment.or_else(|| data::entered(here, caret))
        }),
        Key::Backspace if is_plain => {
            in_a_name(s, tags::Key::Backspace)
                || with_pairs(s, |here, rules| {
                    pairs::backspace(here.text, &here.carets, rules)
                })
        }
        Key::Delete if is_plain => in_a_name(s, tags::Key::Delete),
        Key::Tab if is_plain => with_pairs(s, |here, rules| {
            let leaves = here.is_on(TAB_LEAVES_BRACKETS);
            leaves.then(|| pairs::tab_out(here.text, &here.carets, rules))?
        }),
        // Rune's field takes these with every modifier: the keymap sees them first, so that ⌘⌫ is Delete Line. What the
        // keymap has no action for stays the field's.
        Key::Backspace | Key::Delete if !is_plain => crate::palettes::on_key(s, event, tx),
        _ => false,
    }
}

/// What a character does at a caret of a text of a language; `None`: nothing of its own.
type SmartKey = fn(&str, &Caret, &str) -> Option<Change>;

/// `{` and `$` in the strings of JavaScript (E30).
fn smart_key(s: &mut State, character: char) -> bool {
    let (setting, rule): (_, SmartKey) = match character {
        '{' => (STRING_BECOMES_TEMPLATE, smart_keys::brace),
        '$' => (DOLLAR_SURROUNDS, smart_keys::dollar),
        _ => return false,
    };
    with_one_caret(s, |here, caret| {
        let is_on = here.is_on(setting);
        is_on.then(|| rule(here.text, caret, here.language))?
    })
}

/// A key in the name of a tag changes the other tag of the pair too (L20).
fn in_a_name(s: &mut State, key: tags::Key) -> bool {
    let front = s.editor.front();
    front.is_some_and(|tab| has_tags(&tab.language))
        && with_one_caret(s, |here, caret| {
            let change = tags::renames(here.text, caret, here.language, key)?;
            here.is_on(RENAME_TAGS).then_some(change)
        })
}

/// What ends a tag, closes an element and gives an attribute its value (L20).
fn of_a_tag(s: &mut State, character: char) -> bool {
    let (setting, rule): (_, SmartKey) = match character {
        '>' => (CLOSE_TAGS, tags::ends_a_tag),
        '/' => (CLOSE_TAGS, tags::closes),
        '=' => (QUOTE_ATTRIBUTES, tags::gives_a_value),
        '{' => (QUOTE_ATTRIBUTES, tags::gives_a_code),
        _ => return false,
    };
    with_one_caret(s, |here, caret| {
        let is_on = has_tags(here.language) && here.is_on(setting);
        is_on.then(|| rule(here.text, caret, here.language))?
    })
}

/// The colon, the quotes and the brackets of JSON (L22).
fn of_data(s: &mut State, character: char) -> bool {
    matches!(character, ':' | '"' | '{' | '[')
        && with_one_caret(s, |here, caret| data::typed(here, caret, character))
}

/// Letters, digits and blanks are typed the most and are no marks.
fn may_be_a_mark(character: char) -> bool {
    !character.is_alphanumeric() && !character.is_whitespace()
}

/// Whether the character is typed with a modifier that makes it a command. AltGr of Windows is Ctrl and Alt: it types.
fn is_a_chord(event: &KeyEvent) -> bool {
    event.mods.ctrl || event.mods.cmd && !event.mods.alt
}

/// Makes what a rule says of the text in front; whether it said anything.
fn with(s: &mut State, change: impl FnOnce(&Here<'_>) -> Option<Change>) -> bool {
    let editor = &mut s.editor;
    let Some(tab) = editor.front() else {
        return false;
    };
    if tab.is_composing() {
        return false;
    }
    let id = tab.id;
    let Some(change) = Here::of(editor, id).and_then(|here| change(&here)) else {
        return false;
    };
    commands::make(editor, id, &change);
    true
}

/// The rules that know one caret only: with several the key does what it does without them.
fn with_one_caret(s: &mut State, change: impl FnOnce(&Here<'_>, &Caret) -> Option<Change>) -> bool {
    with(s, |here| match here.carets.as_slice() {
        [caret] => change(here, caret),
        _ => None,
    })
}

/// The rules of the pairs, with the settings and the pairs of the language.
fn with_pairs(s: &mut State, change: impl FnOnce(&Here<'_>, &Rules<'_>) -> Option<Change>) -> bool {
    with(s, |here| change(here, &rules_of(here)))
}

fn rules_of<'a>(here: &Here<'a>) -> Rules<'a> {
    let of_a_plugin = here.of_a_plugin().map(|language| {
        let one = |mark: &str| {
            let mut characters = mark.chars();
            characters.next().filter(|_| characters.next().is_none())
        };
        let pairs = language.auto_closing.iter();
        pairs
            .filter_map(|pair| Some((one(&pair.open)?, one(&pair.close)?)))
            .collect()
    });
    Rules {
        language: here.language,
        of_a_plugin: of_a_plugin.unwrap_or_default(),
        brackets: here.is_on(PAIR_BRACKETS),
        quotes: here.is_on(PAIR_QUOTES),
        surround: here.is_on(SURROUND_SELECTION),
    }
}

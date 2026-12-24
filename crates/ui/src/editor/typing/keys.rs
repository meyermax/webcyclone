//! The keys of the text in front that do more than the field does with them (docs/decisions/0178): the pairs of brackets and
//! quotes (E8), copying without a selection (E6), the keys the field would take before the keymap.
//!
//! A key that has nothing to do here costs a look at the character: only what may be a mark of a pair reads the code around
//! the caret.

use rune::{Key, KeyEvent, Mods, Tx};

use super::{
    change::Change,
    commands::{self, Here},
    copying,
    pairs::{self, Rules},
};
use crate::window::State;

/// General > Smart Keys, Insert paired brackets.
pub const PAIR_BRACKETS: &str = "editor.pair-brackets";
/// Insert pair quote.
pub const PAIR_QUOTES: &str = "editor.pair-quotes";
/// Surround selection on typing quote or brace.
pub const SURROUND_SELECTION: &str = "editor.surround-selection";
/// Jump outside closing bracket or quote with Tab.
pub const TAB_LEAVES_BRACKETS: &str = "editor.tab-leaves-brackets";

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
                (Some(character), None) if may_be_a_mark(character) && !is_a_chord(event) => {
                    with_pairs(s, |here, rules| {
                        pairs::typed(here.text, &here.carets, character, rules)
                    })
                }
                _ => false,
            }
        }
        Key::Backspace if is_plain => with_pairs(s, |here, rules| {
            pairs::backspace(here.text, &here.carets, rules)
        }),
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

/// Letters, digits and blanks are typed the most and are no marks.
fn may_be_a_mark(character: char) -> bool {
    !character.is_alphanumeric() && !character.is_whitespace()
}

/// Whether the character is typed with a modifier that makes it a command. AltGr of Windows is Ctrl and Alt: it types.
fn is_a_chord(event: &KeyEvent) -> bool {
    event.mods.ctrl || event.mods.cmd && !event.mods.alt
}

/// Makes what a rule of the pairs says of the text in front; whether it said anything.
fn with_pairs(s: &mut State, change: impl FnOnce(&Here<'_>, &Rules<'_>) -> Option<Change>) -> bool {
    let editor = &mut s.editor;
    let Some(tab) = editor.front() else {
        return false;
    };
    if tab.is_composing() {
        return false;
    }
    let id = tab.id;
    let Some(here) = Here::of(editor, id) else {
        return false;
    };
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
    let rules = Rules {
        language: here.language,
        of_a_plugin: of_a_plugin.unwrap_or_default(),
        brackets: here.is_on(PAIR_BRACKETS),
        quotes: here.is_on(PAIR_QUOTES),
        surround: here.is_on(SURROUND_SELECTION),
    };
    let Some(change) = change(&here, &rules) else {
        return false;
    };
    commands::make(editor, id, &change);
    true
}

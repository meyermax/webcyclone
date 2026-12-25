//! What keys would do for a command before they are bound (U15, docs/decisions/0191): whom they are taken from, who waits
//! for the rest of a chord, what of the system or of typing takes them. The person sees it before the file is written.

use super::{
    Binding, Keymap, Keys, Keystroke, Reserved,
    reserved::reserved,
    resolve::{Below, wins},
};
use crate::{api::keymap::Platform, condition::Condition};

/// A keystroke with the key as it is without Shift on a US keyboard: `cmd-}` is `cmd-shift-]`.
fn with_shift(stroke: &Keystroke) -> Keystroke {
    const SHIFTED: &str = "~!@#$%^&*()_+{}|:\"<>?";
    const PLAIN: &str = "`1234567890-=[]\\;',./";
    let mut plain = stroke.clone();
    let at = match stroke.key.chars().count() {
        1 => SHIFTED.find(stroke.key.as_str()),
        _ => None,
    };
    if let Some(key) = at.and_then(|at| PLAIN.get(at..=at)) {
        plain.key = key.to_owned();
        plain.modifiers.shift = true;
    }
    plain
}

/// What keys would do for a command, bound in the file of the user.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Trial {
    /// The bindings of other commands that do not work any more where the command does, the strongest first.
    pub loses: Vec<Binding>,
    /// The bindings of the start of the chord: they run a moment later, when the chord does not go on.
    pub waits: Vec<Binding>,
    /// What takes the keys besides the keymap.
    pub reserved: Vec<Reserved>,
    /// The keys work for the command only when the others give them up: a command only a person runs does not take the
    /// keys of a lower layer.
    pub must_take: bool,
    /// The keys run the command already.
    pub is_bound: bool,
}

impl Keymap {
    /// Tries `keys` for `command`, which is available when `condition` holds.
    pub(super) fn trial(
        &self,
        command: &str,
        keys: &Keys,
        condition: Option<Condition>,
        platform: Platform,
    ) -> Trial {
        let mut bindings = self.bindings.clone();
        let context = self.context_of(command);
        bindings.push(Binding {
            command: command.to_owned(),
            keys: keys.clone(),
            when: Condition::all([context.clone(), condition]),
            context,
            source: super::Source::User { line: 0 },
        });
        let last = bindings.len() - 1;
        let when = bindings[last].when.clone();
        let others = bindings[..last].iter().enumerate().rev();
        let others: Vec<_> = others
            .filter(|(_, other)| other.command != command)
            .collect();
        // A command only a person runs gives way to what a lower layer binds, wherever that works.
        let is_for_a_person = crate::permissions::PERSON_ONLY_COMMANDS.contains(&command);
        let is_above = |other: &Binding| {
            let of_the_user = matches!(other.source, super::Source::User { .. });
            let overlaps = other.keys.starts_with(keys) || keys.starts_with(&other.keys);
            is_for_a_person && !of_the_user && overlaps
        };
        let loses = others.iter().filter(|(index, other)| {
            let before = &bindings[..last];
            is_above(other) || other.keys.starts_with(keys) && wins(before, *index, when.as_ref())
        });
        let loses: Vec<Binding> = loses.map(|(_, other)| (*other).clone()).collect();
        let waits = others.iter().filter(|(index, other)| {
            other.keys != *keys
                && keys.starts_with(&other.keys)
                && wins(&bindings[..last], *index, when.as_ref())
                && !loses.contains(other)
        });
        let waits = waits.map(|(_, other)| (*other).clone()).collect();
        let is_bound = self.shortcuts(command).contains(keys);
        Trial {
            must_take: loses.iter().any(is_above),
            loses,
            waits,
            reserved: reserved(&bindings[last], platform),
            is_bound,
        }
    }

    /// Where the bindings of the command work that the default keymap and the plugins have: new keys of the person work
    /// there too. `None`: wherever the command is available.
    pub fn context_of(&self, command: &str) -> Option<Condition> {
        let mut contexts: Vec<Condition> = Vec::new();
        for below in self.below.iter().filter(|below| below.command == command) {
            let context = below.context.clone()?;
            if !contexts.contains(&context) {
                contexts.push(context);
            }
        }
        match contexts.len() {
            0 | 1 => contexts.pop(),
            _ => Some(Condition::Any(contexts)),
        }
    }

    /// The keys as the keymap writes them already: `cmd-}` and `cmd-shift-]` are the same on the keyboard, and a binding
    /// of the one takes the other. Keys nobody binds stay as they are.
    pub fn as_bound(&self, keys: &Keys) -> Keys {
        let bound = self.bindings.iter().map(|binding| &binding.keys);
        let known: Vec<&Keystroke> = bound
            .chain(self.below.iter().map(|below| &below.keys))
            .flat_map(Keys::keystrokes)
            .collect();
        let as_known = |stroke: &Keystroke| {
            let with_shift = with_shift(stroke);
            let mut same = known
                .iter()
                .filter(|known| self::with_shift(known) == with_shift);
            // The writing of the person first.
            let is_known = known.contains(&stroke);
            let other = same.next().filter(|_| !is_known);
            other.map_or_else(|| stroke.to_string(), ToString::to_string)
        };
        let written: Vec<String> = keys.keystrokes().iter().map(as_known).collect();
        match keys.doubled_modifier() {
            Some(_) => keys.clone(),
            None => Keys::parse(&written.join(" ")).unwrap_or_else(|_| keys.clone()),
        }
    }

    /// Whether the default keymap or a plugin binds the keys to the command, also when the file of the user takes them away.
    pub(super) fn is_below(&self, command: &str, keys: &Keys) -> bool {
        let is_it = |below: &Below| below.command == command && below.keys == *keys;
        self.below.iter().any(is_it)
    }
}

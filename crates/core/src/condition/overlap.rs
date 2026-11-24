//! Whether a condition can hold at all: how the keymap finds out that two bindings meet.

use std::collections::BTreeSet;

use super::Condition;

/// After so many guesses the answer is "yes": a condition of a plugin must not keep the core busy.
const MAX_GUESSES: usize = 2_000;

/// Whether there are context keys with which the condition holds. A key has one value here: the same
/// key with two values at once is possible (see [`ContextKeys`](super::ContextKeys)), but it is an
/// exception that bindings are not written for.
pub(crate) fn can_hold(condition: &Condition) -> bool {
    let mut equalities = Vec::new();
    collect(condition, &mut equalities);
    let mut keys: Vec<Key> = Vec::new();
    for (name, value) in equalities {
        let index = keys.iter().position(|key| key.name == name);
        let index = index.unwrap_or_else(|| {
            keys.push(Key {
                name,
                values: BTreeSet::new(),
            });
            keys.len() - 1
        });
        keys[index].values.extend(value);
    }
    let mut guesses = MAX_GUESSES;
    search(condition, &keys, &mut Vec::new(), &mut guesses)
}

/// A key of the condition and the values the condition compares it with.
struct Key<'a> {
    name: &'a str,
    values: BTreeSet<&'a str>,
}

/// What a key is guessed to be.
#[derive(Clone, Copy, PartialEq)]
enum State<'a> {
    Absent,
    /// Present without a value or with one the condition does not mention.
    Other,
    Value(&'a str),
}

fn collect<'a>(condition: &'a Condition, found: &mut Vec<(&'a str, Option<&'a str>)>) {
    match condition {
        Condition::Key(key) => found.push((key, None)),
        Condition::Equal { key, value } => found.push((key, Some(value))),
        Condition::Not(condition) => collect(condition, found),
        Condition::All(conditions) | Condition::Any(conditions) => {
            for condition in conditions {
                collect(condition, found);
            }
        }
    }
}

/// `guessed` are the states of the first keys.
fn search<'a>(
    condition: &Condition,
    keys: &[Key<'a>],
    guessed: &mut Vec<(&'a str, State<'a>)>,
    guesses: &mut usize,
) -> bool {
    if let Some(holds) = value(condition, guessed) {
        return holds;
    }
    let Some(key) = keys.get(guessed.len()) else {
        return true; // not reached: with all the states the value is known
    };
    let values = key.values.iter().copied().map(State::Value);
    for state in values.chain([State::Absent, State::Other]) {
        let Some(left) = guesses.checked_sub(1) else {
            return true;
        };
        *guesses = left;
        guessed.push((key.name, state));
        let found = search(condition, keys, guessed, guesses);
        guessed.pop();
        if found {
            return true;
        }
    }
    false
}

/// `None`: depends on the keys that are not guessed yet.
fn value(condition: &Condition, guessed: &[(&str, State<'_>)]) -> Option<bool> {
    let state = |name: &str| {
        let mut states = guessed.iter();
        states
            .find(|(key, _)| *key == name)
            .map(|(_, state)| *state)
    };
    match condition {
        Condition::Key(key) => Some(state(key)? != State::Absent),
        Condition::Equal { key, value } => Some(state(key)? == State::Value(value)),
        Condition::Not(condition) => value(condition, guessed).map(|holds| !holds),
        Condition::All(conditions) => decide(conditions, guessed, false),
        Condition::Any(conditions) => decide(conditions, guessed, true),
    }
}

/// `decisive`: the value of one condition that is the value of the whole list.
fn decide(conditions: &[Condition], guessed: &[(&str, State<'_>)], decisive: bool) -> Option<bool> {
    let mut is_known = true;
    for condition in conditions {
        match value(condition, guessed) {
            Some(holds) if holds == decisive => return Some(decisive),
            Some(_) => {}
            None => is_known = false,
        }
    }
    is_known.then_some(!decisive)
}

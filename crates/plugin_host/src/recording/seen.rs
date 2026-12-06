//! The secrets and the clipboard any plugin of the process got or gave while a recording runs (AG-10, review A of
//! stage 5, finding Н6; docs/decisions/0101).
//!
//! A recording keeps out what its plugin read itself; a value another plugin read and passed on — the clipboard as the
//! argument of a command of the recorded plugin — would be in it whole. So, while at least one recording runs in the
//! process, every value a recording withholds as a secret or the clipboard (the class of the function says where:
//! `withheld secret|clipboard <part>`) is noted here from the calls of every plugin of the process, recorded or not,
//! and every recording replaces those values too when it ends.
//!
//! In memory only, at most [`LONGEST_ALL`] bytes; nothing is noted, and nothing is kept, while no recording runs — the
//! check of the bridge is then one load of an atomic number (AR-4, idle). What it does not catch: a value read before
//! the recording started, and one the plugin changed (a part of it, another case) — as for the recorded plugin itself.

use std::{
    collections::{BTreeSet, VecDeque},
    sync::{
        Mutex,
        atomic::{AtomicUsize, Ordering},
    },
};

use serde_json::Value as Json;

use super::{
    functions::{Class, Function, Kind},
    marks::{LONGEST_TEXT, walk},
};
use crate::lock;

/// A value longer than this, in bytes, is not noted: a text of a recording that long is a mark already, so it cannot be
/// in one whole.
const LONGEST_VALUE: usize = LONGEST_TEXT;

/// The values noted together, in bytes: past it the oldest are forgotten.
const LONGEST_ALL: usize = 8 * 1024 * 1024;

struct Seen {
    /// The recordings that run in the process.
    recordings: AtomicUsize,
    values: Mutex<Values>,
}

#[derive(Default)]
struct Values {
    /// In the order they came.
    list: VecDeque<(Kind, String)>,
    known: BTreeSet<String>,
    bytes: usize,
}

impl Values {
    fn clear(&mut self) {
        *self = Self::default();
    }
}

static SEEN: Seen = Seen {
    recordings: AtomicUsize::new(0),
    values: Mutex::new(Values {
        list: VecDeque::new(),
        known: BTreeSet::new(),
        bytes: 0,
    }),
};

/// A recording that runs: counted until [`Running::end`] or its drop.
pub(crate) struct Running {
    counted: std::sync::atomic::AtomicBool,
}

/// A recording begins in the process.
pub(crate) fn begin() -> Running {
    let _values = lock(&SEEN.values);
    SEEN.recordings.fetch_add(1, Ordering::SeqCst);
    Running {
        counted: std::sync::atomic::AtomicBool::new(true),
    }
}

impl Running {
    /// The values noted so far, to be kept out of the recording that ends; the recording no longer counts. When the
    /// last one ends, the values are forgotten.
    pub(crate) fn end(&self) -> Vec<(Kind, String)> {
        let mut values = lock(&SEEN.values);
        let now = values.list.iter().cloned().collect();
        if self.counted.swap(false, Ordering::SeqCst)
            && SEEN.recordings.fetch_sub(1, Ordering::SeqCst) == 1
        {
            values.clear();
        }
        now
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        if self.counted.load(Ordering::SeqCst) {
            self.end();
        }
    }
}

/// Whether a recording runs in the process: one load of an atomic number.
#[inline]
pub(crate) fn recording() -> bool {
    SEEN.recordings.load(Ordering::Relaxed) > 0
}

/// Whether the values of a call of `function` are noted: those a recording withholds as a secret or the clipboard.
pub(crate) fn noted(function: &Function) -> bool {
    function.class == Class::Withheld
        && matches!(function.kind, Some(Kind::Secret | Kind::Clipboard))
}

/// Notes the values of a call of `function` — its arguments, `args`, or its answer — at the parts its class names,
/// while a recording runs.
pub(crate) fn note(function: &Function, side: &str, value: &Json) {
    if !recording() || !noted(function) {
        return;
    }
    let Some(kind) = function.kind else {
        return;
    };
    let keys: Vec<Vec<&str>> = function
        .parts
        .iter()
        .filter_map(|part| match part.split_once('.') {
            Some((first, rest)) if first == side => Some(rest.split('.').collect()),
            None if *part == side => Some(Vec::new()),
            _ => None,
        })
        .collect();
    if keys.is_empty() {
        return;
    }
    // The call as a recording has it: `{"ok": …}` or `{"error": …}` for an answer.
    let mut texts: Vec<String> = Vec::new();
    for keys in &keys {
        let mut copy = value.clone();
        let mut found = Vec::new();
        walk(&mut copy, keys, &BTreeSet::new(), &mut found);
        texts.extend(found.into_iter().map(|text| text.clone()));
    }
    if texts.is_empty() {
        return;
    }
    let mut values = lock(&SEEN.values);
    if !recording() {
        return;
    }
    for text in texts {
        if text.is_empty() || text.len() > LONGEST_VALUE || values.known.contains(&text) {
            continue;
        }
        values.bytes += text.len();
        values.known.insert(text.clone());
        values.list.push_back((kind, text));
        while values.bytes > LONGEST_ALL {
            let Some((_, oldest)) = values.list.pop_front() else {
                break;
            };
            values.bytes -= oldest.len();
            values.known.remove(&oldest);
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::recording::functions::function;

    /// AG-10, AR-4: a value is noted only while a recording runs, and forgotten when the last one ends; the values
    /// noted are the ones a recording withholds as a secret or the clipboard, and no other.
    #[test]
    fn ag10_ar4_values_are_noted_only_while_a_recording_runs() {
        let read = function("clipboard.read-text").expect("a function");
        let get = function("secrets.get").expect("a function");
        let set = function("secrets.set").expect("a function");
        let storage = function("storage.get").expect("a function");
        note(read, "answer", &json!({ "ok": "before any recording" }));
        assert!(!recording());
        let first = begin();
        note(read, "answer", &json!({ "ok": "copied by the person" }));
        note(get, "answer", &json!({ "ok": "a token of a plugin" }));
        note(
            set,
            "args",
            &json!({ "name": "token", "value": "a token it keeps" }),
        );
        note(storage, "answer", &json!({ "ok": "a stored value" }));
        let second = begin();
        drop(first);
        note(read, "answer", &json!({ "ok": "copied by the person" }));
        assert_eq!(
            second.end(),
            vec![
                (Kind::Clipboard, "copied by the person".to_owned()),
                (Kind::Secret, "a token of a plugin".to_owned()),
                (Kind::Secret, "a token it keeps".to_owned()),
            ]
        );
        assert!(!recording(), "the last recording ended");
        assert!(lock(&SEEN.values).list.is_empty(), "forgotten");
        let third = begin();
        assert_eq!(third.end(), Vec::new(), "nothing of before");
    }
}

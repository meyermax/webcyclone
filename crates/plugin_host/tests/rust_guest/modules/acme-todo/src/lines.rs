//! The lines of the open documents as the plugin keeps them (`src/lines.ts`). An event of a change has 50 ms whatever
//! the size of the file, so a listener applies the edits of the event to its copy and looks again only at the lines
//! they touched; the text is read whole by a command when a document opens and when the plugin missed a change.

use std::{
    cell::RefCell,
    collections::{BTreeSet, HashMap},
};

use webcyclone_plugin_sdk::api::documents::{self, DocumentChange};

use crate::marks::{split, string, utf16};

/// `Number.MAX_SAFE_INTEGER`: what `first` is before an edit set it.
const UNSET: i64 = 9_007_199_254_740_991;

/// The lines of an open document and the version they are of.
#[derive(Clone, Debug)]
pub struct Lines {
    pub version: u32,
    pub lines: Vec<String>,
}

/// What a change did to the lines: `first` to `last` are new, the lines after them moved by `moved`; `whole`: they
/// were read anew, so every line is new.
#[derive(Clone, Copy, Debug)]
pub struct Changed {
    pub first: i64,
    pub last: i64,
    pub moved: i64,
    pub whole: bool,
}

thread_local! {
    static COPIES: RefCell<HashMap<String, Lines>> = RefCell::default();
    /// The documents whose text a command reads whole now.
    static READING: RefCell<BTreeSet<String>> = RefCell::default();
}

/// Whether the text of the document is to be read whole now: once, until the command that reads it has.
pub fn to_read(path: &str) -> bool {
    COPIES.with_borrow_mut(|copies| copies.remove(path));
    READING.with_borrow_mut(|reading| reading.insert(path.to_owned()))
}

/// The lines of the document read whole, by a command: when it opens, or when the plugin missed a change.
pub fn read_whole(path: &str) -> Option<Lines> {
    READING.with_borrow_mut(|reading| reading.remove(path));
    let Some(text) = documents::text(path) else {
        COPIES.with_borrow_mut(|copies| copies.remove(path));
        return None;
    };
    let lines = Lines {
        version: text.version,
        lines: split(&text.text),
    };
    COPIES.with_borrow_mut(|copies| copies.insert(path.to_owned(), lines.clone()));
    Some(lines)
}

/// The document is closed: its copy goes.
pub fn forget(path: &str) {
    COPIES.with_borrow_mut(|copies| copies.remove(path));
}

/// `string.slice(from, to)` in UTF-16 code units, as JavaScript clamps them.
fn slice(text: &str, from: usize, to: Option<usize>) -> String {
    let units = utf16(text);
    let to = to.unwrap_or(units.len()).min(units.len());
    let from = from.min(to);
    string(&units[from..to])
}

/// Runs `work` on the lines of the copy of a document, without copying them: in JavaScript `follow` gives the copy
/// itself, a reference; a clone of 10 000 lines at each key would cost more than the change.
pub fn with_lines<R>(path: &str, work: impl FnOnce(&[String]) -> R) -> Option<R> {
    COPIES.with_borrow(|copies| copies.get(path).map(|copy| work(&copy.lines)))
}

/// Applies a change to the copy of its document; its lines are read with `with_lines`. `None`: the copy is not the one
/// the change follows — the plugin missed something, or a read is under way — and the text is to be read whole
/// (`to_read`).
pub fn follow(change: &DocumentChange) -> Option<Changed> {
    COPIES.with_borrow_mut(|copies| {
        let copy = copies.get_mut(&change.path)?;
        if change.version <= copy.version {
            // The copy has it already: it was read after the change.
            return Some(Changed {
                first: 0,
                last: -1,
                moved: 0,
                whole: false,
            });
        }
        let edits = change.edits.as_ref()?;
        if change.previous_version != copy.version {
            return None;
        }
        let mut first = UNSET;
        let mut last: i64 = -1;
        let mut moved: i64 = 0;
        // Each range is in the text that the edits before it left.
        for edit in edits {
            let (start, end) = (edit.range.start, edit.range.end);
            let line = |at: u32| {
                copy.lines
                    .get(at as usize)
                    .map_or("", String::as_str)
                    .to_owned()
            };
            let head = slice(&line(start.line), 0, Some(start.character as usize));
            let tail = slice(&line(end.line), end.character as usize, None);
            let inserted = split(&format!("{head}{}{tail}", edit.new_text));
            let removed = i64::from(end.line) - i64::from(start.line) + 1;
            // `splice` clamps its start and its count to the array.
            let at = (start.line as usize).min(copy.lines.len());
            let count = (removed.max(0) as usize).min(copy.lines.len() - at);
            let inserted_count = inserted.len() as i64;
            copy.lines.splice(at..at + count, inserted);
            let delta = inserted_count - removed;
            // The lines changed before this edit, where they are now.
            if first > i64::from(end.line) && first != UNSET {
                first += delta;
            }
            if last > i64::from(end.line) {
                last += delta;
            }
            first = first.min(i64::from(start.line));
            last = last.max(i64::from(start.line) + inserted_count - 1);
            moved += delta;
        }
        copy.version = change.version;
        Some(Changed {
            first,
            last,
            moved,
            whole: false,
        })
    })
}

/// What was found in the lines before a change, with what the changed lines have now: the finds before the changed
/// lines stay, the ones after them move with the lines, the ones in them are `fresh`. Each find says its line.
pub fn merge<T: Clone>(
    before: &[T],
    changed: Changed,
    fresh: &[T],
    line_of: impl Fn(&T) -> i64,
    move_to: impl Fn(&T, i64) -> T,
) -> Vec<T> {
    if changed.whole {
        return fresh.to_vec();
    }
    let kept = before
        .iter()
        .filter(|found| line_of(found) < changed.first)
        .cloned();
    let after = before
        .iter()
        .filter(|found| line_of(found) > changed.last - changed.moved)
        .map(|found| move_to(found, line_of(found) + changed.moved));
    kept.chain(fresh.iter().cloned()).chain(after).collect()
}

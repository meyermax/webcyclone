//! The expressions that the program works out at every stop (R21, RN-49, RN-58, docs/decisions/0203): Watches. One that
//! stands in the code has its value after its line, and goes with the line. Nothing here draws or asks anybody.

use webcyclone_core::api::text::TextEdit;

use super::model::short;
use crate::editor::bookmarks::model::moved;

/// Each of them is work for the program at every stop.
pub const LIMIT: usize = 200;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Watch {
    pub id: u64,
    pub expression: String,
    /// The file and the line after which its value stands too, from zero.
    pub at: Option<(String, u32)>,
}

/// The watches of a project, in the order the person gave them.
#[derive(Clone, Debug, Default)]
pub struct Watches {
    all: Vec<Watch>,
    next_id: u64,
    /// The program is not asked for them for now.
    is_paused: bool,
    version: u64,
}

impl Watches {
    /// The ones of the last run, and what the person added in this one after them.
    pub fn put_back(&mut self, kept: Self) {
        let own = std::mem::replace(self, kept);
        self.version += own.version + 1;
        self.is_paused |= own.is_paused;
        for watch in own.all {
            self.add(&watch.expression, watch.at);
        }
    }

    pub fn version(&self) -> u64 {
        self.version
    }

    pub fn all(&self) -> &[Watch] {
        &self.all
    }

    pub fn get(&self, id: u64) -> Option<&Watch> {
        self.all.iter().find(|watch| watch.id == id)
    }

    pub fn is_paused(&self) -> bool {
        self.is_paused
    }

    pub fn pause(&mut self, is_paused: bool) {
        self.version += u64::from(self.is_paused != is_paused);
        self.is_paused = is_paused;
    }

    /// A new one at the end; the one that is there already, when it is the same.
    pub fn add(&mut self, expression: &str, at: Option<(String, u32)>) -> Option<u64> {
        let expression = short(expression);
        let mut same = self.all.iter();
        let same = same.find(|watch| watch.expression == expression && watch.at == at);
        if let Some(same) = same {
            return Some(same.id);
        }
        if expression.is_empty() || self.all.len() >= LIMIT {
            return None;
        }
        self.next_id += 1;
        self.version += 1;
        self.all.push(Watch {
            id: self.next_id,
            expression,
            at,
        });
        Some(self.next_id)
    }

    /// Another expression in the place of one; an empty one takes it away. It has another id: its value is another one.
    pub fn set(&mut self, id: u64, expression: &str) {
        let expression = short(expression);
        let Some(at) = self.all.iter().position(|watch| watch.id == id) else {
            return;
        };
        if expression.is_empty() {
            self.remove(id);
        } else if self.all[at].expression != expression {
            self.next_id += 1;
            self.version += 1;
            self.all[at].id = self.next_id;
            self.all[at].expression = expression;
        }
    }

    pub fn remove(&mut self, id: u64) {
        self.keep(|watch| watch.id != id);
    }

    pub fn clear(&mut self) {
        self.keep(|_| false);
    }

    /// A place up or down.
    pub fn shift(&mut self, id: u64, is_down: bool) {
        let Some(at) = self.all.iter().position(|watch| watch.id == id) else {
            return;
        };
        let to = match is_down {
            true => Some(at + 1).filter(|to| *to < self.all.len()),
            false => at.checked_sub(1),
        };
        if let Some(to) = to {
            self.all.swap(at, to);
            self.version += 1;
        }
    }

    fn keep(&mut self, is_kept: impl Fn(&Watch) -> bool) {
        let before = self.all.len();
        self.all.retain(is_kept);
        self.version += u64::from(self.all.len() != before);
    }

    // The files, as the breakpoints have them.

    pub fn edited(&mut self, path: &str, edits: &[TextEdit]) {
        let before = self.all.clone();
        self.all.retain_mut(|watch| {
            let Some((_, line)) = watch.at.as_mut().filter(|(own, _)| own == path) else {
                return true;
            };
            edits.iter().all(|edit| {
                let to = moved(*line, edit);
                *line = to.unwrap_or(*line);
                to.is_some()
            })
        });
        self.version += u64::from(self.all != before);
    }

    pub fn renamed(&mut self, new: impl Fn(&str) -> Option<String>) {
        for watch in &mut self.all {
            if let Some((own, _)) = &mut watch.at
                && let Some(path) = new(own)
            {
                *own = path;
                self.version += 1;
            }
        }
    }

    /// What stood in a file that is gone is still worked out in the window.
    pub fn deleted(&mut self, is_gone: impl Fn(&str) -> bool) {
        for watch in &mut self.all {
            if watch.at.take_if(|(own, _)| is_gone(own)).is_some() {
                self.version += 1;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use webcyclone_core::api::text::{Position, Range};

    use super::*;

    fn said(watches: &Watches) -> Vec<String> {
        let all = watches.all().iter();
        all.map(|watch| match &watch.at {
            Some((path, line)) => format!("{} {path}:{line}", watch.expression),
            None => watch.expression.clone(),
        })
        .collect()
    }

    /// R21, RN-49: they are added, corrected, put in another order and taken away.
    #[test]
    fn r21_rn49_the_watches() {
        let mut watches = Watches::default();
        assert_eq!(watches.add(" a.b ", None), Some(1));
        assert_eq!(watches.add("c", None), Some(2));
        let version = watches.version();
        assert_eq!(watches.add("a.b", None), Some(1), "it is there");
        assert_eq!(watches.add(" ", None), None);
        watches.shift(1, false);
        watches.shift(2, true);
        watches.set(2, "c");
        assert_eq!(watches.version(), version, "nothing changed");
        watches.shift(1, true);
        assert_eq!(said(&watches), ["c", "a.b"]);
        watches.set(1, "a.c");
        assert_eq!(said(&watches), ["c", "a.c"]);
        assert_eq!(
            watches.all()[1].id,
            3,
            "another expression has another value"
        );
        watches.set(2, "");
        assert_eq!(said(&watches), ["a.c"]);
        watches.pause(true);
        assert!(watches.is_paused());
        watches.clear();
        assert!(watches.all().is_empty() && watches.version() > version);
    }

    /// RN-58: one that stands in the code goes with its line and away with it; without its file it is in the window only.
    #[test]
    fn r21_rn58_a_watch_in_the_code() {
        let mut watches = Watches::default();
        watches.add("a", Some(("src/a.ts".into(), 5)));
        watches.add("a", None);
        watches.add("b", Some(("src/a.ts".into(), 7)));
        let edit = |start: u32, end: u32, text: &str| {
            let range = Range::new(Position::new(start, 0), Position::new(end, 0));
            TextEdit::new(range, text)
        };
        watches.edited("src/a.ts", &[edit(0, 0, "x\n")]);
        watches.edited("b.ts", &[edit(0, 0, "x\n")]);
        assert_eq!(said(&watches), ["a src/a.ts:6", "a", "b src/a.ts:8"]);
        watches.edited("src/a.ts", &[edit(6, 7, "")]);
        assert_eq!(said(&watches), ["a", "b src/a.ts:7"]);
        watches.renamed(|path| path.strip_prefix("src/").map(str::to_owned));
        assert_eq!(said(&watches), ["a", "b a.ts:7"]);
        watches.deleted(|path| path == "a.ts");
        assert_eq!(said(&watches), ["a", "b"]);
    }

    /// The ones of the last run come before what the person has added by then.
    #[test]
    fn r21_the_watches_of_the_last_run_come_later() {
        let mut watches = Watches::default();
        watches.add("new", None);
        watches.add("old", None);
        let mut kept = Watches::default();
        kept.add("old", None);
        watches.put_back(kept);
        assert_eq!(said(&watches), ["old", "new"]);
        let ids: Vec<u64> = watches.all().iter().map(|watch| watch.id).collect();
        assert_eq!(ids, [1, 2]);
    }
}

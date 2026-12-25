//! The breakpoints of a project (R8, RN-37, RN-38, RN-39, docs/decisions/0203): lines of files where a debugged program
//! stops or writes something. Nothing here draws or asks anybody.

use webcyclone_core::{
    api::text::TextEdit,
    debugger::{self, Spot},
};

use super::watches::Watches;
use crate::editor::bookmarks::model::moved;

/// How many breakpoints a project has at most.
pub const LIMIT: usize = 2000;
/// How many of the ones that were taken away can come back.
const REMEMBERED: usize = 100;
/// How many characters an expression has at most.
pub const LENGTH: usize = 4000;

/// A breakpoint of a line.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Breakpoint {
    pub id: u64,
    /// As the documents name it.
    pub path: String,
    /// From zero.
    pub line: u32,
    /// The first statement of a function inside of the line (RN-40), in UTF-16; `None`: the whole line.
    pub column: Option<u32>,
    /// It counts; one that is off stays for later.
    pub is_on: bool,
    /// The program stops at it. One that does not only writes.
    pub suspends: bool,
    /// Empty: it always counts.
    pub condition: String,
    /// It writes that the program came to it, and the stack of the calls.
    pub says_hit: bool,
    pub says_stack: bool,
    /// Empty: no value is written.
    pub expression: String,
    /// It goes when the program has stopped at it.
    pub is_once: bool,
}

impl Breakpoint {
    pub fn new(path: &str, line: u32) -> Self {
        Self {
            path: path.to_owned(),
            line,
            is_on: true,
            suspends: true,
            ..Self::default()
        }
    }

    /// One that writes and does not stop the program (RN-39).
    pub fn logging(path: &str, line: u32, expression: &str) -> Self {
        Self {
            suspends: false,
            // Without a value it says at least that the program was there.
            says_hit: expression.trim().is_empty(),
            expression: short(expression),
            ..Self::new(path, line)
        }
    }

    pub fn writes(&self) -> bool {
        self.says_hit || self.says_stack || !self.expression.is_empty()
    }

    /// As the program gets it: the file from the root of the disk.
    pub fn for_the_program(&self, root: &std::path::Path) -> debugger::Breakpoint {
        let text = |text: &str| Some(text.to_owned()).filter(|text| !text.is_empty());
        debugger::Breakpoint {
            id: self.id,
            file: root.join(&self.path),
            at: Spot::new(self.line, self.column.unwrap_or_default()),
            is_on: self.is_on,
            condition: text(&self.condition),
            log: self.writes().then(|| debugger::Log {
                message: self.says_hit,
                stack: self.says_stack,
                expression: text(&self.expression),
            }),
            suspends: self.suspends,
        }
    }
}

pub(super) fn short(text: &str) -> String {
    text.trim().chars().take(LENGTH).collect()
}

/// Where a breakpoint inside of a line is after an edit that ends before it in the line: an Enter there takes it to the next
/// one. `None`: the edit is elsewhere, or the breakpoint is of the whole line.
fn moved_in_its_line((line, column): (u32, Option<u32>), edit: &TextEdit) -> Option<(u32, u32)> {
    let (start, end) = (edit.range.start, edit.range.end);
    let column = column.filter(|column| end.line == line && end.character <= *column)?;
    let last = edit.new_text.rsplit('\n').next().unwrap_or_default();
    let added = u32::try_from(edit.new_text.matches('\n').count()).ok()?;
    let before = if added > 0 { 0 } else { start.character };
    let typed = u32::try_from(last.encode_utf16().count()).ok()?;
    let to = before + typed + (column - end.character);
    Some((start.line + added, to))
}

/// What a person changes of a breakpoint by itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Turned {
    On,
    Suspends,
    SaysHit,
    SaysStack,
    Once,
}

#[derive(Clone, Debug, Default)]
pub struct Breakpoints {
    /// In the order the person set them.
    all: Vec<Breakpoint>,
    next_id: u64,
    /// All of them are off for now, each keeps its own state (RN-45).
    is_muted: bool,
    /// The ones that were taken away, the last one at the end.
    removed: Vec<Breakpoint>,
    /// The expressions that are worked out at every stop (R21): they are kept with the breakpoints and follow the same
    /// edits.
    pub watches: Watches,
    /// Grows with each change of what is kept or shown.
    version: u64,
}

impl Breakpoints {
    /// The ones of the last run. Ids are given anew.
    pub fn of(all: impl IntoIterator<Item = Breakpoint>) -> Self {
        let mut breakpoints = Self::default();
        for breakpoint in all {
            breakpoints.add(breakpoint);
        }
        breakpoints
    }

    /// The ones of the last run come; what the person set in this one before that stays.
    pub fn put_back(&mut self, kept: Self) {
        let own = std::mem::replace(self, kept);
        self.version += own.version + 1;
        self.is_muted |= own.is_muted;
        self.watches.put_back(own.watches);
        for breakpoint in own.all {
            self.add(breakpoint);
        }
    }

    pub fn version(&self) -> u64 {
        self.version + self.watches.version()
    }

    pub fn all(&self) -> &[Breakpoint] {
        &self.all
    }

    pub fn is_muted(&self) -> bool {
        self.is_muted
    }

    pub fn mute(&mut self, is_muted: bool) {
        self.version += u64::from(self.is_muted != is_muted);
        self.is_muted = is_muted;
    }

    pub fn get(&self, id: u64) -> Option<&Breakpoint> {
        self.all.iter().find(|breakpoint| breakpoint.id == id)
    }

    /// The one of a line, or the first one inside of it.
    pub fn at(&self, path: &str, line: u32) -> Option<&Breakpoint> {
        let there = self.in_file(path);
        let there = there.filter(|breakpoint| breakpoint.line == line);
        there.min_by_key(|breakpoint| breakpoint.column)
    }

    /// The one that is exactly there.
    pub fn exactly(&self, path: &str, line: u32, column: Option<u32>) -> Option<&Breakpoint> {
        let mut there = self.in_file(path);
        there.find(|breakpoint| (breakpoint.line, breakpoint.column) == (line, column))
    }

    pub fn in_file(&self, path: &str) -> impl Iterator<Item = &Breakpoint> {
        let all = self.all.iter();
        all.filter(move |breakpoint| breakpoint.path == path)
    }

    /// A new breakpoint; `None`: the line has one, or there are too many.
    pub fn add(&mut self, breakpoint: Breakpoint) -> Option<u64> {
        let Breakpoint {
            path, line, column, ..
        } = &breakpoint;
        let is_taken = self.exactly(path, *line, *column).is_some();
        if is_taken || self.all.len() >= LIMIT {
            return None;
        }
        self.next_id += 1;
        self.version += 1;
        self.all.push(Breakpoint {
            id: self.next_id,
            ..breakpoint
        });
        Some(self.next_id)
    }

    /// Cmd+F8, a click: a line gets a breakpoint, or loses the one it has.
    pub fn toggle(&mut self, path: &str, line: u32) {
        match self.at(path, line).map(|breakpoint| breakpoint.id) {
            Some(id) => self.remove(id),
            None => drop(self.add(Breakpoint::new(path, line))),
        }
    }

    pub fn remove(&mut self, id: u64) {
        self.take_away(|breakpoint| breakpoint.id == id);
    }

    fn take_away(&mut self, is_one: impl Fn(&Breakpoint) -> bool) {
        let before = self.all.len();
        self.removed
            .extend(self.all.extract_if(.., |it| is_one(it)));
        self.version += u64::from(self.all.len() != before);
        let too_many = self.removed.len().saturating_sub(REMEMBERED);
        self.removed.drain(..too_many);
    }

    /// The one that was taken away last is there again, with all it had (RN-45); a line that has another one by now keeps
    /// it.
    pub fn restore(&mut self) {
        while let Some(breakpoint) = self.removed.pop() {
            if self.add(breakpoint).is_some() {
                return;
            }
        }
    }

    /// All of them, or the ones of a file.
    pub fn clear(&mut self, path: Option<&str>) {
        self.take_away(|breakpoint| path.is_none_or(|path| breakpoint.path == path));
    }

    fn change(&mut self, id: u64, change: impl FnOnce(&mut Breakpoint)) {
        let there = self.all.iter_mut().find(|breakpoint| breakpoint.id == id);
        if let Some(breakpoint) = there {
            let before = breakpoint.clone();
            change(breakpoint);
            self.version += u64::from(*breakpoint != before);
        }
    }

    pub fn turn(&mut self, id: u64, what: Turned) {
        self.change(id, |breakpoint| {
            let turned = match what {
                Turned::On => &mut breakpoint.is_on,
                Turned::Suspends => &mut breakpoint.suspends,
                Turned::SaysHit => &mut breakpoint.says_hit,
                Turned::SaysStack => &mut breakpoint.says_stack,
                Turned::Once => &mut breakpoint.is_once,
            };
            *turned = !*turned;
        });
    }

    pub fn set_condition(&mut self, id: u64, condition: &str) {
        self.change(id, |breakpoint| breakpoint.condition = short(condition));
    }

    pub fn set_expression(&mut self, id: u64, expression: &str) {
        self.change(id, |breakpoint| breakpoint.expression = short(expression));
    }

    /// The person moved it to another line, or put a copy there (RN-37). A line that has one keeps it. The moved one has
    /// another id: for a program that runs it is another place, not the old one after an edit.
    pub fn put_at(&mut self, id: u64, line: u32, is_copy: bool) {
        let Some(breakpoint) = self.get(id).cloned() else {
            return;
        };
        if self.at(&breakpoint.path, line).is_some() {
            return;
        }
        if !is_copy {
            self.remove(id);
        }
        // The function inside of the old line is not there.
        self.add(Breakpoint {
            line,
            column: None,
            ..breakpoint
        });
    }

    // The files.

    /// The text of a file changed: its breakpoints go with their lines. One whose line is deleted goes away; of two that
    /// come to one line the older one stays.
    pub fn edited(&mut self, path: &str, edits: &[TextEdit]) {
        self.watches.edited(path, edits);
        if edits.is_empty() || self.in_file(path).next().is_none() {
            return;
        }
        let before = self.all.clone();
        let mut taken = Vec::new();
        self.all.retain_mut(|breakpoint| {
            if breakpoint.path != path {
                return true;
            }
            for edit in edits {
                let place = (breakpoint.line, breakpoint.column);
                if let Some((line, column)) = moved_in_its_line(place, edit) {
                    (breakpoint.line, breakpoint.column) = (line, Some(column));
                    continue;
                }
                match moved(breakpoint.line, edit) {
                    Some(line) => breakpoint.line = line,
                    None => return false,
                }
            }
            let place = (breakpoint.line, breakpoint.column);
            let is_new = !taken.contains(&place);
            taken.push(place);
            is_new
        });
        self.version += u64::from(self.all != before);
    }

    /// Files have other names; `new` says the one of a path that has one.
    pub fn renamed(&mut self, new: impl Fn(&str) -> Option<String>) {
        self.watches.renamed(&new);
        for breakpoint in &mut self.all {
            if let Some(path) = new(&breakpoint.path) {
                breakpoint.path = path;
                self.version += 1;
            }
        }
    }

    pub fn deleted(&mut self, is_gone: impl Fn(&str) -> bool) {
        self.watches.deleted(&is_gone);
        let before = self.all.len();
        self.all.retain(|breakpoint| !is_gone(&breakpoint.path));
        self.version += u64::from(self.all.len() != before);
    }
}

#[cfg(test)]
mod tests {
    use webcyclone_core::api::text::{Position, Range};

    use super::*;

    fn lines(breakpoints: &Breakpoints) -> Vec<(&str, u32)> {
        let all = breakpoints.all().iter();
        all.map(|it| (it.path.as_str(), it.line)).collect()
    }

    /// R8, RN-37: a line has one breakpoint or none; the same command sets it and takes it away.
    #[test]
    fn r8_rn37_a_line_has_a_breakpoint_or_none() {
        let mut breakpoints = Breakpoints::default();
        breakpoints.toggle("a.ts", 3);
        breakpoints.toggle("a.ts", 5);
        breakpoints.toggle("b.ts", 3);
        assert_eq!(breakpoints.add(Breakpoint::new("a.ts", 5)), None);
        breakpoints.toggle("a.ts", 3);
        assert_eq!(lines(&breakpoints), [("a.ts", 5), ("b.ts", 3)]);
        breakpoints.clear(Some("a.ts"));
        assert_eq!(lines(&breakpoints), [("b.ts", 3)]);
        let version = breakpoints.version();
        breakpoints.clear(Some("a.ts"));
        breakpoints.remove(99);
        assert_eq!(breakpoints.version(), version, "nothing changed");
        breakpoints.clear(None);
        assert!(lines(&breakpoints).is_empty());
        assert_ne!(breakpoints.version(), version);
    }

    /// R8: a breakpoint goes with its line and away with it; two never stand on one line.
    #[test]
    fn r8_a_breakpoint_follows_the_edits() {
        let edit = |start: (u32, u32), end: (u32, u32), text: &str| {
            let range = Range::new(Position::new(start.0, start.1), Position::new(end.0, end.1));
            TextEdit::new(range, text)
        };
        let mut breakpoints = Breakpoints::default();
        breakpoints.toggle("a.ts", 5);
        breakpoints.toggle("a.ts", 8);
        breakpoints.edited("a.ts", &[edit((0, 0), (0, 0), "x\n")]);
        breakpoints.edited("b.ts", &[edit((0, 0), (0, 0), "x\n")]);
        assert_eq!(lines(&breakpoints), [("a.ts", 6), ("a.ts", 9)]);
        breakpoints.edited("a.ts", &[edit((6, 0), (7, 0), "")]);
        assert_eq!(lines(&breakpoints), [("a.ts", 8)]);
        breakpoints.toggle("a.ts", 9);
        breakpoints.edited("a.ts", &[edit((8, 4), (9, 0), " ")]);
        assert_eq!(lines(&breakpoints), [("a.ts", 8)]);
        assert_eq!(breakpoints.all()[0].id, 2, "the older one stays");
    }

    #[test]
    fn r8_a_breakpoint_follows_its_file() {
        let mut breakpoints = Breakpoints::default();
        breakpoints.toggle("src/a.ts", 1);
        breakpoints.toggle("b.ts", 1);
        breakpoints.renamed(|path| path.strip_prefix("src/").map(|name| format!("lib/{name}")));
        assert_eq!(lines(&breakpoints), [("lib/a.ts", 1), ("b.ts", 1)]);
        breakpoints.deleted(|path| path.starts_with("lib/"));
        assert_eq!(lines(&breakpoints), [("b.ts", 1)]);
    }

    /// R22, RN-40: a line has one breakpoint of its own and one in each function inside of it, which go with what is typed
    /// before them.
    #[test]
    fn r22_rn40_a_breakpoint_inside_of_a_line() {
        let mut breakpoints = Breakpoints::default();
        let inside = |column: u32| Breakpoint {
            column: Some(column),
            ..Breakpoint::new("a.ts", 3)
        };
        assert!(breakpoints.add(inside(20)).is_some());
        assert_eq!(breakpoints.add(inside(20)), None);
        breakpoints.add(inside(9));
        assert_eq!(breakpoints.at("a.ts", 3).unwrap().column, Some(9));
        breakpoints.add(Breakpoint::new("a.ts", 3));
        assert_eq!(
            breakpoints.at("a.ts", 3).unwrap().column,
            None,
            "the line first"
        );
        let edit = |start: (u32, u32), end: (u32, u32), text: &str| {
            let range = Range::new(Position::new(start.0, start.1), Position::new(end.0, end.1));
            TextEdit::new(range, text)
        };
        let places = |breakpoints: &Breakpoints| -> Vec<(u32, Option<u32>)> {
            let all = breakpoints.all().iter();
            all.map(|it| (it.line, it.column)).collect()
        };
        breakpoints.edited("a.ts", &[edit((3, 10), (3, 12), "яяя")]);
        assert_eq!(
            places(&breakpoints),
            [(3, Some(21)), (3, Some(9)), (3, None)]
        );
        breakpoints.edited("a.ts", &[edit((3, 4), (3, 4), "\n  ")]);
        assert_eq!(places(&breakpoints)[..2], [(4, Some(19)), (4, Some(7))]);
        breakpoints.edited("a.ts", &[edit((2, 5), (4, 0), "")]);
        assert_eq!(places(&breakpoints)[0], (2, Some(24)));
        let of_the_program = breakpoints.all()[0].for_the_program(std::path::Path::new("/w"));
        assert_eq!(of_the_program.at, Spot::new(2, 24));
    }

    /// R22, RN-45: the last one that was taken away comes back with all it had, then the one before it.
    #[test]
    fn r22_rn45_a_breakpoint_comes_back() {
        let mut breakpoints = Breakpoints::default();
        breakpoints.toggle("a.ts", 1);
        breakpoints.toggle("a.ts", 2);
        breakpoints.set_condition(2, "x");
        breakpoints.toggle("a.ts", 2);
        breakpoints.clear(None);
        breakpoints.restore();
        assert_eq!(lines(&breakpoints), [("a.ts", 1)]);
        breakpoints.toggle("a.ts", 2);
        breakpoints.restore();
        assert_eq!(
            lines(&breakpoints),
            [("a.ts", 1), ("a.ts", 2)],
            "the line has one"
        );
        breakpoints.remove(4);
        breakpoints.remove(3);
        breakpoints.restore();
        breakpoints.restore();
        breakpoints.restore();
        assert_eq!(breakpoints.all().len(), 2);
    }

    /// R8, RN-37: moved to another line it is there with all it has, copied it is on both.
    #[test]
    fn r8_rn37_a_breakpoint_is_moved_and_copied() {
        let mut breakpoints = Breakpoints::default();
        breakpoints.toggle("a.ts", 1);
        breakpoints.set_condition(1, " x > 1 ");
        breakpoints.put_at(1, 4, false);
        assert_eq!(breakpoints.at("a.ts", 4).unwrap().id, 2);
        breakpoints.put_at(2, 6, true);
        let copy = breakpoints.at("a.ts", 6).unwrap();
        assert_eq!((copy.id, copy.condition.as_str()), (3, "x > 1"));
        breakpoints.put_at(2, 6, false);
        assert_eq!(lines(&breakpoints), [("a.ts", 4), ("a.ts", 6)]);
    }

    /// R8, RN-38, RN-39: what the program gets of a breakpoint.
    #[test]
    fn r8_rn39_a_breakpoint_for_the_program() {
        let root = std::path::Path::new("/work");
        let plain = Breakpoint::new("src/a.ts", 4).for_the_program(root);
        let mut expected = debugger::Breakpoint::new(0, "/work/src/a.ts".into(), Spot::new(4, 0));
        assert_eq!(plain, expected);
        let logging = Breakpoint::logging("src/a.ts", 4, " cart.total ").for_the_program(root);
        expected.suspends = false;
        expected.log = Some(debugger::Log {
            expression: Some("cart.total".into()),
            ..debugger::Log::default()
        });
        assert_eq!(logging, expected);
        assert!(Breakpoint::logging("a.ts", 1, " ").says_hit);
        let elsewhere = Breakpoint::new("/lib/i.js", 0).for_the_program(root);
        assert_eq!(elsewhere.file, std::path::Path::new("/lib/i.js"));
    }

    /// R8: the ones of the last run come after what the person has set by then.
    #[test]
    fn r8_the_breakpoints_of_the_last_run_come_later() {
        let mut breakpoints = Breakpoints::default();
        breakpoints.toggle("a.ts", 1);
        breakpoints.toggle("a.ts", 2);
        let version = breakpoints.version();
        let off = Breakpoint {
            is_on: false,
            ..Breakpoint::new("a.ts", 1)
        };
        breakpoints.put_back(Breakpoints::of([off, Breakpoint::new("b.ts", 7)]));
        assert_eq!(lines(&breakpoints), [("a.ts", 1), ("b.ts", 7), ("a.ts", 2)]);
        assert!(!breakpoints.all()[0].is_on, "the line had it already");
        let ids: Vec<u64> = breakpoints.all().iter().map(|it| it.id).collect();
        assert_eq!(ids, [1, 2, 3]);
        assert!(breakpoints.version() > version);
        breakpoints.turn(1, Turned::On);
        breakpoints.turn(2, Turned::Suspends);
        breakpoints.mute(true);
        assert!(breakpoints.all()[0].is_on && !breakpoints.all()[1].suspends);
        assert!(breakpoints.is_muted());
    }
}

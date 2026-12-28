//! Folding of the code (ED-4, E35, docs/decisions/0180): what folds is read from the text on a thread of the core
//! ([`regions`]), what is folded is a tree that moves with the text ([`folds`]), what the commands fold are the rules of
//! `main` ([`choice`]). The field of Rune shows a placeholder for each fold that is seen; copying, searching and undo
//! have the whole text.
//!
//! What must hold for every change of the caret and of the text by a program: Rune moves a caret that is put behind a
//! placeholder to its edge, and a selection there grows to the whole of it. So a place is unfolded before the caret goes
//! there ([`Folding::reveal`]) and before an edit there ([`reveal_edits`]).

pub mod choice;
pub mod folds;
pub mod regions;
pub mod view;

#[cfg(test)]
mod tests;

use std::ops::Range;

use rune::{Caret, TextEdit};

use self::{
    choice::Choice,
    folds::{Change, Folds},
    regions::{Kind, Region, placeholder, regions},
};
use crate::editor::{Editor, Tab, code_view::reading, follow_the_front, text};

/// A text with fewer lines is read in the keystroke that needs it and when it opens; a longer one on a thread, and a
/// command works with what was read last.
pub const READ_AT_ONCE: usize = 10_000;

/// The commands of the part, with their names in the strings and what each does.
pub const COMMANDS: [(&str, &str, Command); 7] = [
    (
        "editor.fold",
        "editor.code_view.commands.fold",
        Command::Fold,
    ),
    (
        "editor.unfold",
        "editor.code_view.commands.unfold",
        Command::Unfold,
    ),
    (
        "editor.fold-all",
        "editor.code_view.commands.fold_all",
        Command::FoldAll,
    ),
    (
        "editor.unfold-all",
        "editor.code_view.commands.unfold_all",
        Command::UnfoldAll,
    ),
    (
        "editor.fold-recursively",
        "editor.code_view.commands.fold_recursively",
        Command::FoldRecursively,
    ),
    (
        "editor.unfold-recursively",
        "editor.code_view.commands.unfold_recursively",
        Command::UnfoldRecursively,
    ),
    (
        "editor.toggle-fold",
        "editor.code_view.commands.toggle_fold",
        Command::Toggle,
    ),
];

/// What is folded by itself when a file opens (ED-81).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AtFirst {
    pub imports: bool,
    /// The comment a file begins with.
    pub header: bool,
    pub documentation: bool,
    pub functions: bool,
    pub customs: bool,
}

impl AtFirst {
    fn folds(self, region: &Region, text: &str) -> bool {
        match region.kind {
            Kind::Imports => self.imports,
            Kind::Comment | Kind::Documentation if is_a_header(region, text) => self.header,
            Kind::Documentation => self.documentation,
            Kind::Body => self.functions,
            Kind::Custom => self.customs,
            _ => false,
        }
    }
}

/// Whether a comment is about the file: nothing but blanks and the line for the shell stands before it, and what comes
/// after it is no declaration it could be about, but an empty line or an import. A comment alone in its file is the
/// text a person opened it for.
fn is_a_header(region: &Region, text: &str) -> bool {
    let before = &text[..region.hidden.start];
    let before = match before.strip_prefix("#!") {
        Some(shell) => shell.split_once('\n').map_or("", |(_, rest)| rest),
        None => before,
    };
    let after = &text[region.hidden.end..];
    let next = after.split_once('\n').map_or("", |(_, next)| next);
    let next_line = next.split('\n').next().unwrap_or("").trim();
    let is_apart = match next_line {
        "" => !next.trim().is_empty(),
        line => ["import ", "import{", "'use ", "\"use "]
            .iter()
            .any(|start| line.starts_with(start)),
    };
    before.trim().is_empty() && is_apart
}

/// A version of the text of a tab.
#[derive(Clone, Copy)]
pub struct Document<'a> {
    pub language: &'a str,
    pub text: &'a str,
    pub version: u32,
    pub lines: usize,
}

/// The rooms that the field keeps before letters for what is drawn there and is no part of the text ([`hints`](super::hints)):
/// the byte of each letter and how many cells there are, in the order of the text.
pub type Rooms = Vec<(usize, usize)>;

/// Whether what the field shows in place of a part of the text is a room with its letter: no placeholder begins with a
/// blank.
fn is_a_room(shown: &str) -> bool {
    shown.starts_with(' ')
}

/// The folding of a tab, whose field of Rune shows it: the two are changed together.
#[derive(Default)]
pub struct Folding {
    /// What folds, as the text was read last, moved by the edits since.
    regions: Vec<Region>,
    /// The version of the text it was read from.
    read: Option<u32>,
    /// The version a thread reads now.
    asked: Option<u32>,
    /// What was read holds no more though the text is the same: the grammar that said what folds is gone.
    is_stale: bool,
    folds: Folds,
    /// The field has one list for the placeholders and the rooms.
    rooms: Rooms,
}

/// A command of the folding.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    Fold,
    Unfold,
    Toggle,
    FoldRecursively,
    UnfoldRecursively,
    FoldAll,
    UnfoldAll,
}

impl Folding {
    /// Whether the text of the version has to be read, and no thread does.
    pub fn is_behind(&self, version: u32) -> bool {
        (self.is_stale || self.read != Some(version)) && self.asked != Some(version)
    }

    /// Whether the text was never read.
    pub fn is_new(&self) -> bool {
        self.read.is_none()
    }

    /// A thread reads the text of the version now.
    pub fn asked(&mut self, version: u32) {
        self.asked = Some(version);
    }

    /// What the thread read is of no use: the text has to be read once more.
    pub fn not_heard(&mut self) {
        self.asked = None;
    }

    pub fn folds(&self) -> &Folds {
        &self.folds
    }

    /// The rooms the field is to keep; [`show_in_the_field`] does it.
    pub fn keep_rooms(&mut self, rooms: Rooms) {
        self.rooms = rooms;
    }

    pub fn rooms(&self) -> &[(usize, usize)] {
        &self.rooms
    }

    /// What the field shows in place of parts of a text: the placeholders of the folds, and the letters with a room before
    /// them, but the ones that a fold hides and the ends of the lines.
    fn shown(&self, text: &str) -> Vec<(Range<usize>, String)> {
        let mut shown = self.folds.placeholders();
        let rooms = self.rooms.iter().filter(|(at, _)| !self.folds.hides(*at));
        let rooms = rooms.filter_map(|(at, cells)| {
            let letter = text.get(*at..)?.chars().next()?;
            let has_a_room = !matches!(letter, '\n' | '\r');
            let room = format!("{}{letter}", " ".repeat(*cells));
            has_a_room.then(|| (*at..*at + letter.len_utf8(), room))
        });
        let folded = shown.len();
        shown.extend(rooms);
        if folded > 0 {
            shown.sort_by_key(|(hidden, _)| hidden.start);
        }
        shown
    }

    /// The field shows the folds and the rooms, and a caret behind a placeholder goes to the start of it.
    fn show(&self, field: &mut TextEdit) {
        let placeholders = self.shown(&field.text);
        let out = |at: usize| {
            let after = placeholders.partition_point(|(hidden, _)| hidden.start < at);
            match placeholders[..after].last() {
                Some((hidden, _)) if at < hidden.end => hidden.start,
                _ => at,
            }
        };
        let before = field.carets();
        let carets: Vec<Caret> = before
            .iter()
            .map(|caret| Caret::selection(out(caret.anchor), out(caret.focus)))
            .collect();
        field.set_replacements(placeholders.iter().cloned());
        if carets == before {
            return;
        }
        match carets.as_slice() {
            [caret] => field.set_selection(caret.anchor, caret.focus),
            [caret, others @ ..] => field.set_carets(*caret, others.iter().copied()),
            [] => {}
        }
    }

    /// The regions of the text, in the order of their starts.
    pub fn regions(&self) -> &[Region] {
        &self.regions
    }

    /// The region whose arrow a line has, and whether it is folded.
    pub fn arrow_of(&self, line: usize) -> Option<(&Region, bool)> {
        let is_folded = |region: &Region| self.folds.has(&region.hidden);
        let choice = Choice {
            regions: &self.regions,
            is_folded: &is_folded,
        };
        let region = &self.regions[choice.of_the_arrow(line)?];
        Some((region, is_folded(region)))
    }

    /// What was read from the text of the version `version`. A region that is folded and is there still stays folded, one
    /// that grew too; the first time what a person wants folded folds. Whether the field shows something else.
    fn found(&mut self, regions: Vec<Region>, version: u32, text: &str, at_first: AtFirst) -> bool {
        let is_the_first = self.read.replace(version).is_none();
        self.asked = None;
        self.is_stale = false;
        if is_the_first {
            self.regions = regions;
            let wanted = self.regions.iter();
            let wanted: Vec<_> = wanted
                .filter(|of| at_first.folds(of, text))
                .cloned()
                .collect();
            for region in &wanted {
                self.fold(region, text);
            }
            return !wanted.is_empty();
        }
        self.take(regions, text)
    }

    /// Other regions of the same text or of a newer one: what is folded and is there still stays folded. Whether the field
    /// shows something else.
    fn take(&mut self, regions: Vec<Region>, text: &str) -> bool {
        self.regions = regions;
        let mut differs = false;
        for folded in self.folds.all() {
            let from = self
                .regions
                .partition_point(|region| region.hidden.start < folded.hidden.start);
            let begin_there = self.regions[from..].iter();
            let mut begin_there =
                begin_there.take_while(|region| region.hidden.start == folded.hidden.start);
            let now = begin_there
                .find(|region| region.kind == folded.kind)
                .cloned();
            if now.as_ref().is_some_and(|now| now.hidden == folded.hidden) {
                continue;
            }
            differs = true;
            self.folds.unfold(&folded.hidden);
            if let Some(now) = now {
                self.fold(&now, text);
            }
        }
        differs
    }

    fn fold(&mut self, region: &Region, text: &str) {
        self.folds.fold(region.clone(), placeholder(region, text));
    }

    /// Does a command for a line. Whether something was folded or unfolded.
    fn choose(&mut self, command: Command, line: usize, text: &str) -> bool {
        let is_folded = |region: &Region| self.folds.has(&region.hidden);
        let choice = Choice {
            regions: &self.regions,
            is_folded: &is_folded,
        };
        let all = || (0..self.regions.len()).collect::<Vec<_>>();
        let (chosen, folds) = match command {
            Command::Fold => (choice.to_fold(line).into_iter().collect(), true),
            Command::Unfold => (choice.to_unfold(line).into_iter().collect(), false),
            Command::Toggle => match choice.of_the_arrow(line) {
                Some(at) => (vec![at], !is_folded(&self.regions[at])),
                None => match choice.to_unfold(line) {
                    Some(at) => (vec![at], false),
                    None => (choice.to_fold(line).into_iter().collect(), true),
                },
            },
            Command::FoldRecursively => (choice.to_fold_recursively(line), true),
            Command::UnfoldRecursively => (choice.to_unfold_recursively(line), false),
            Command::FoldAll => (all(), true),
            Command::UnfoldAll => {
                let had = !self.folds.is_empty();
                self.folds.clear();
                return had;
            }
        };
        let regions: Vec<Region> = chosen
            .into_iter()
            .map(|at| self.regions[at].clone())
            .collect();
        for region in &regions {
            match folds {
                true => self.fold(region, text),
                false => {
                    self.folds.unfold(&region.hidden);
                }
            }
        }
        !regions.is_empty()
    }

    /// What a thread read from the text of the version `version`: nothing of another one is of use. Whether the tab looks
    /// another way.
    pub fn heard(
        &mut self,
        version: u32,
        found: Vec<Region>,
        now: Document,
        at_first: AtFirst,
        field: &mut TextEdit,
    ) -> bool {
        if now.version != version {
            self.asked = None;
            return false;
        }
        let is_the_first = self.is_new();
        if self.found(found, version, now.text, at_first) {
            if is_the_first {
                // The place a file is opened at is seen.
                self.folds.reveal(field.anchor);
                self.folds.reveal(field.focus);
            }
            self.show(field);
        }
        true
    }

    /// Reads the text here and now.
    pub fn read(&mut self, now: Document, at_first: AtFirst, field: &mut TextEdit) {
        let found = regions(now.language, now.text);
        self.heard(now.version, found, now, at_first, field);
    }

    /// The text is another version, `text`: the folds and the arrows go with it, until it is read again.
    pub fn edited(&mut self, change: &text::Change, text: &str, field: &TextEdit) {
        let change = Change::from(change);
        folds::move_regions(&mut self.regions, &change);
        if !self.folds.is_empty() {
            let shown = field.replacements().iter();
            let shown = shown.filter(|(_, shown)| !is_a_room(shown)).cloned();
            self.folds.follow(&shown.collect::<Vec<_>>(), &change, text);
        }
    }

    /// Does a command for a line: the one of the caret, or the one whose arrow was pressed. Whether something was folded
    /// or unfolded.
    pub fn run(
        &mut self,
        command: Command,
        line: usize,
        now: Document,
        field: &mut TextEdit,
    ) -> bool {
        if self.read != Some(now.version) && now.lines < READ_AT_ONCE {
            self.read(now, AtFirst::default(), field);
        }
        let differs = self.choose(command, line, now.text);
        if differs {
            self.show(field);
        }
        differs
    }

    /// Unfolds a region: its placeholder was pressed.
    pub fn unfold(&mut self, hidden: &Range<usize>, field: &mut TextEdit) {
        if self.folds.unfold(hidden) {
            self.show(field);
        }
    }

    /// Unfolds what hides an end of a selection that a program is going to make, or all of it.
    pub fn reveal(&mut self, anchor: usize, focus: usize, field: &mut TextEdit) {
        let folds = &mut self.folds;
        if folds.is_empty() {
            return;
        }
        let mut revealed = folds.reveal(anchor) | folds.reveal(focus);
        if anchor != focus {
            // The whole of a region, selected: a placeholder would be all that is seen of it.
            revealed |= folds.unfold(&(anchor.min(focus)..anchor.max(focus)));
        }
        if revealed {
            self.show(field);
        }
    }

    /// Backspace or Delete beside a placeholder: the field would take the whole hidden text in one press, so the region
    /// unfolds first and the key takes a character, as in the reference. Whether it unfolded.
    pub fn unfold_beside(&mut self, field: &mut TextEdit, forward: bool) -> bool {
        let carets = field.carets();
        if carets.iter().any(|caret| caret.anchor != caret.focus) {
            return false;
        }
        let is_beside = |hidden: &Range<usize>| {
            let edge = if forward { hidden.start } else { hidden.end };
            carets.iter().any(|caret| caret.focus == edge)
        };
        let seen = self.folds.seen().iter();
        let beside: Vec<_> = seen
            .map(|fold| fold.region.hidden.clone())
            .filter(is_beside)
            .collect();
        for hidden in &beside {
            self.folds.unfold(hidden);
        }
        if !beside.is_empty() {
            self.show(field);
        }
        !beside.is_empty()
    }
}

/// The grammar of the language of a tab says something else of what folds, or there is none any more: then the text is read
/// once more on a thread. Before a text was read the first time there is nothing to do: that asks the grammar too.
pub(in crate::editor) fn read_again(tab: &mut Tab) {
    let regions = tab.parts.grammars.regions();
    let (folding, field, now) = of(tab);
    if folding.is_new() {
        return;
    }
    match regions {
        Some(regions) => {
            if folding.take(regions, now.text) {
                folding.show(field);
            }
        }
        None => folding.is_stale = true,
    }
}

/// The grammar has read the text that a thread read without it: the thread reads it once more, with its strings and its
/// comments.
pub(in crate::editor) fn read_with_the_grammar(tab: &mut Tab) {
    let is_read = tab.structure().map(|structure| structure.is_by_a_grammar);
    if is_read == Some(false) {
        tab.parts.code_view.folding.is_stale = true;
    }
}

/// The folding of a tab with its field, and the text both are of.
pub(super) fn of(tab: &mut Tab) -> (&mut Folding, &mut TextEdit, Document<'_>) {
    let now = Document {
        language: &tab.language,
        text: &tab.snapshot,
        version: tab.version,
        lines: tab.lines,
    };
    (&mut tab.parts.code_view.folding, &mut tab.edit, now)
}

/// Does a command for a line of a tab, whose text is a version. Whether something was folded or unfolded.
pub fn run(editor: &mut Editor, id: u64, command: Command, line: usize) -> bool {
    let at_first = editor.link.as_ref();
    let at_first = at_first.map_or_else(AtFirst::default, |link| view::at_first(&link.settings));
    let Some(tab) = editor.tab_mut(id) else {
        return false;
    };
    if tab.lines < READ_AT_ONCE {
        reading::read_now(tab, at_first);
    }
    let (folding, field, now) = of(tab);
    let differs = folding.run(command, line, now, field);
    if differs {
        editor.touched();
    }
    differs
}

/// The arrow of the line was pressed.
fn press_an_arrow(editor: &mut Editor, id: u64, line: usize, command: Command) {
    if editor.dirty {
        follow_the_front(editor);
    }
    run(editor, id, command, line);
}

/// The field of the tab shows the folds and the rooms of the tab. When the person goes over to another split of the document, the field goes
/// there with the text, and the folds stay with the split. Whether it showed others.
pub fn show_in_the_field(tab: &mut Tab) -> bool {
    let (folding, field, _) = of(tab);
    let folds = folding.folds.seen();
    let shown = field.replacements();
    // Without a room there is nothing to put together, and a text may have thousands of folds.
    let is_shown = match folding.rooms.is_empty() {
        true => {
            shown.len() == folds.len()
                && shown
                    .iter()
                    .zip(folds)
                    .all(|((hidden, placeholder), fold)| {
                        *hidden == fold.region.hidden && *placeholder == fold.placeholder
                    })
        }
        false => *shown == *folding.shown(&field.text),
    };
    if !is_shown {
        folding.show(field);
        // The lines were measured with what the field showed before.
        tab.parts.code_view.wraps.measure_again();
    }
    !is_shown
}

/// A placeholder was pressed: it unfolds, the caret stays where it is.
fn press_a_placeholder(editor: &mut Editor, id: u64, hidden: &Range<usize>) {
    if editor.dirty {
        follow_the_front(editor);
    }
    editor.parts.code_view.peek = None;
    if let Some(tab) = editor.tab_mut(id) {
        let (folding, field, _) = of(tab);
        folding.unfold(hidden, field);
        editor.touched();
    }
}

/// Two fields with the same text show each what the other one did. It comes before their carets change places: Rune moves
/// a caret out of what a placeholder hides, and there it would be one of the other split.
pub fn change_places(field: &mut TextEdit, other: &mut TextEdit) {
    let (here, there) = (field.replacements().to_vec(), other.replacements().to_vec());
    if here != there {
        field.set_replacements(there);
        other.set_replacements(here);
    }
}

/// Unfolds in the field what edits go into, before they are made: Rune selects the range of an edit, and a selection
/// behind a placeholder grows to the whole of it — the edit would replace all of the hidden text. The folds of the tab
/// follow the field with the next version of the text ([`Folding::edited`]). A room has one letter, and there is no place
/// inside of it.
pub fn reveal_edits(field: &mut TextEdit, edits: &[(Range<usize>, String)]) {
    let is_edited = |(hidden, shown): &(Range<usize>, String)| {
        let mut edits = edits.iter();
        !is_a_room(shown)
            && edits.any(|(range, _)| range.start < hidden.end && hidden.start < range.end)
    };
    let shown = field.replacements();
    if shown.iter().any(is_edited) {
        let left = shown.iter().filter(|shown| !is_edited(shown));
        let left: Vec<_> = left.cloned().collect();
        field.set_replacements(left);
    }
}

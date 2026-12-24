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

use rune::{Caret, TextEdit, Tx};

use self::{
    choice::Choice,
    folds::{Change, Folds},
    regions::{Kind, Region, placeholder, regions},
};
use crate::{
    bell::Bell,
    editor::{Editor, Tab, follow_the_front, language::ask::Questions, text},
};

/// A text with fewer lines is read in the keystroke that needs it and when it opens; a longer one on a thread, and a
/// command works with what was read last.
pub const READ_AT_ONCE: usize = 10_000;

/// How long after an edit the text is read again, in seconds.
const PAUSE: f64 = 0.06;

/// The commands of the part, with their names in the strings and what each does.
pub const COMMANDS: [(&str, &str, Command); 7] = [
    ("editor.fold", "fold", Command::Fold),
    ("editor.unfold", "unfold", Command::Unfold),
    ("editor.fold-all", "fold_all", Command::FoldAll),
    ("editor.unfold-all", "unfold_all", Command::UnfoldAll),
    (
        "editor.fold-recursively",
        "fold_recursively",
        Command::FoldRecursively,
    ),
    (
        "editor.unfold-recursively",
        "unfold_recursively",
        Command::UnfoldRecursively,
    ),
    ("editor.toggle-fold", "toggle_fold", Command::Toggle),
];

/// What the threads read: the regions of a version of the text of a tab.
pub type Reading = Questions<(u64, u32, Vec<Region>)>;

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

/// Whether nothing but blanks and the line for the shell stands before a comment.
fn is_a_header(region: &Region, text: &str) -> bool {
    let before = &text[..region.hidden.start];
    let before = match before.strip_prefix("#!") {
        Some(shell) => shell.split_once('\n').map_or("", |(_, rest)| rest),
        None => before,
    };
    before.trim().is_empty()
}

/// A version of the text of a tab.
#[derive(Clone, Copy)]
pub struct Document<'a> {
    pub language: &'a str,
    pub text: &'a str,
    pub version: u32,
    pub lines: usize,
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
    folds: Folds,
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
        self.read != Some(version) && self.asked != Some(version)
    }

    /// Whether the text was never read.
    pub fn is_new(&self) -> bool {
        self.read.is_none()
    }

    /// A thread reads the text of the version now.
    pub fn asked(&mut self, version: u32) {
        self.asked = Some(version);
    }

    pub fn folds(&self) -> &Folds {
        &self.folds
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
        self.regions = regions;
        if is_the_first {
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
            show(&self.folds, field);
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
            self.folds.follow(field.replacements(), &change, text);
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
            show(&self.folds, field);
        }
        differs
    }

    /// Unfolds a region: its placeholder was pressed.
    pub fn unfold(&mut self, hidden: &Range<usize>, field: &mut TextEdit) {
        if self.folds.unfold(hidden) {
            show(&self.folds, field);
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
            show(folds, field);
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
            show(&self.folds, field);
        }
        !beside.is_empty()
    }
}

/// The folding of a tab with its field, and the text both are of.
fn of(tab: &mut Tab) -> (&mut Folding, &mut TextEdit, Document<'_>) {
    let now = Document {
        language: &tab.language,
        text: &tab.snapshot,
        version: tab.version,
        lines: tab.lines,
    };
    (&mut tab.parts.code_view.folding, &mut tab.edit, now)
}

/// The start of a frame: what the threads read is heard, and a text that is behind is read — one that was never read in
/// this frame, so that it is not seen unfolded first, another one on a thread, a while after the last edit. Only the tab
/// in front: the others when they come there. Whether the tab in front looks another way.
pub fn poll(editor: &mut Editor, bell: &Bell, now: f64, tx: &mut Tx) -> bool {
    let Editor {
        tabs,
        parts,
        link: Some(link),
        front: Some(front),
        dirty,
        ..
    } = editor
    else {
        return false;
    };
    let reading = parts.code_view.reading.get_or_insert_with(|| {
        // The runtime of the project: the thread ends with it.
        Questions::new(link.runtime.clone(), bell)
    });
    let mut changed = false;
    for (_, (id, version, found)) in reading.drain() {
        let Some(tab) = tabs.iter_mut().find(|tab| tab.id == id) else {
            continue;
        };
        let (folding, field, text) = of(tab);
        if *dirty && id == *front {
            // The field may be newer than the version that was read: once more, after the edit is a version.
            folding.asked = None;
            continue;
        }
        changed |= folding.heard(version, found, text, view::at_first(&link.settings), field);
    }
    let Some(tab) = tabs.iter_mut().find(|tab| tab.id == *front) else {
        return changed;
    };
    let (folding, field, text) = of(tab);
    if !folding.is_behind(text.version) {
        return changed;
    }
    let is_new = folding.is_new();
    if is_new && text.lines < READ_AT_ONCE && field.text == text.text {
        folding.read(text, view::at_first(&link.settings), field);
        return true;
    }
    let pause = if is_new { 0. } else { PAUSE };
    let at = *tab.parts.code_view.read_at.get_or_insert(now + pause);
    if now < at || *dirty {
        tx.wake_at(at.max(now));
        return changed;
    }
    let (id, version) = (tab.id, tab.version);
    let (language, text) = (tab.language.clone(), tab.snapshot.clone());
    let question =
        reading.ask(move |_| async move { (id, version, regions::regions(&language, &text)) });
    tab.parts.code_view.question = Some(question);
    tab.parts.code_view.folding.asked(version);
    changed
}

/// Does a command for a line of a tab, whose text is a version. Whether something was folded or unfolded.
pub fn run(editor: &mut Editor, id: u64, command: Command, line: usize) -> bool {
    let at_first = editor.link.as_ref();
    let at_first = at_first.map_or_else(AtFirst::default, |link| view::at_first(&link.settings));
    let Some(tab) = editor.tab_mut(id) else {
        return false;
    };
    let (folding, field, now) = of(tab);
    if folding.is_new() && now.lines < READ_AT_ONCE {
        folding.read(now, at_first, field);
    }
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

/// The field shows the folds, and a caret behind a placeholder goes to the start of it.
fn show(folds: &Folds, field: &mut TextEdit) {
    let placeholders = folds.placeholders();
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

/// Unfolds in the field what edits go into, before they are made: Rune selects the range of an edit, and a selection
/// behind a placeholder grows to the whole of it — the edit would replace all of the hidden text. The folds of the tab
/// follow the field with the next version of the text ([`Folding::edited`]).
pub fn reveal_edits(field: &mut TextEdit, edits: &[(Range<usize>, String)]) {
    let is_edited = |hidden: &Range<usize>| {
        let mut edits = edits.iter();
        edits.any(|(range, _)| range.start < hidden.end && hidden.start < range.end)
    };
    let shown = field.replacements();
    if shown.iter().any(|(hidden, _)| is_edited(hidden)) {
        let left: Vec<_> = shown
            .iter()
            .filter(|(hidden, _)| !is_edited(hidden))
            .cloned()
            .collect();
        field.set_replacements(left);
    }
}

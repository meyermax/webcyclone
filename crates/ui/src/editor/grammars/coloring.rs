//! The colors a grammar gave a text, as data (PL-11, AR-4, docs/decisions/0080, 0215): the runs go with the edits until the
//! grammar answers for the new text, and an answer replaces only the regions it speaks of. Nothing here waits.

use std::{collections::BTreeMap, ops::Range, sync::Arc};

use rune_kit::syntax::Syntax;

use super::{Colors, TextChange, kinds::kind_of};

/// Bytes of the text with one color, in the order of the text and apart.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Run {
    pub start: usize,
    pub end: usize,
    pub kind: Syntax,
    /// What the word is a part of, such as an escape of its string.
    pub of: Option<Whole>,
}

/// What brackets do not count in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Whole {
    String,
    Comment,
}

/// What the captures over a word say it is a part of: code between the words of a string is no string.
fn whole_of<'a>(captures: impl Iterator<Item = &'a str>) -> Option<Whole> {
    captures.fold(None, |whole, name| {
        match name.split('.').next().unwrap_or_default() {
            "string" | "character" => Some(Whole::String),
            "comment" => Some(Whole::Comment),
            "embedded" | "interpolation" | "none" => None,
            _ => whole,
        }
    })
}

/// What a grammar said of a text, with the kinds of the words in the place of the captures of its query.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Answer {
    regions: Vec<Range<usize>>,
    runs: Vec<Run>,
    folds: Option<Vec<(usize, usize)>>,
}

impl Answer {
    /// The grammar is code of somebody else: a run that ends inside of a letter is cut to whole letters, and one of a list
    /// that is not there is left out.
    pub fn of(colors: Colors, text: &str) -> Self {
        let captures: Vec<Option<Syntax>> =
            colors.captures.iter().map(|name| kind_of(name)).collect();
        // Where captures overlap the last one that has a color wins.
        let kind_of_a_list = |list: &Vec<u32>| {
            let mut names = list.iter().rev();
            names.find_map(|capture| captures.get(*capture as usize).copied().flatten())
        };
        let whole_of_a_list = |list: &Vec<u32>| {
            let names = list.iter();
            let names = names.filter_map(|capture| colors.captures.get(*capture as usize));
            whole_of(names.map(String::as_str))
        };
        let lists = colors.lists.iter();
        let kinds: Vec<(Option<Syntax>, Option<Whole>)> = lists
            .map(|list| (kind_of_a_list(list), whole_of_a_list(list)))
            .collect();
        let whole = |at: usize| text.floor_char_boundary(at.min(text.len()));
        let runs = colors.runs.iter().filter_map(|(start, end, list)| {
            let (kind, of) = *kinds.get(*list as usize)?;
            let (start, end, kind) = (whole(*start), whole(*end), kind?);
            (start < end).then_some(Run {
                start,
                end,
                kind,
                of,
            })
        });
        Self {
            runs: runs.collect(),
            regions: colors.regions,
            folds: colors.folds,
        }
    }

    #[cfg(test)]
    pub fn runs(&self) -> &[Run] {
        &self.runs
    }
}

/// The pieces of a text that are written in other languages, in its order and apart, with the colors of those languages.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Pieces {
    pub ranges: Vec<Range<usize>>,
    pub runs: Vec<Run>,
}

/// The colors of the text of a tab, moved by its edits.
#[derive(Default)]
pub struct Coloring {
    runs: Vec<Run>,
    pieces: Pieces,
    /// The runs with the ones of the pieces in their places; `None`: there are no pieces.
    painted: Option<Vec<Run>>,
    /// The lines that fold, the first and the last; `None`: the grammar does not say what folds.
    folds: Option<Vec<(usize, usize)>>,
    /// The text the runs are of now.
    text: Arc<str>,
    /// The edits the grammar was not told of yet.
    pending: Vec<TextChange>,
    /// The grammar has not seen the text these edits are of: the next request is the whole text as a new one.
    is_fresh: bool,
    /// While the grammar reads: the edits made since it was asked.
    since: Option<Vec<TextChange>>,
}

impl Coloring {
    pub fn new(text: Arc<str>) -> Self {
        Self {
            text,
            is_fresh: true,
            ..Self::default()
        }
    }

    pub fn text(&self) -> &Arc<str> {
        &self.text
    }

    /// What the grammar of the text itself has found.
    pub fn runs(&self) -> &[Run] {
        &self.runs
    }

    /// What is painted: a piece in another language has the colors of that one.
    pub fn painted(&self) -> &[Run] {
        self.painted.as_ref().unwrap_or(&self.runs)
    }

    /// The pieces of the text as it is now.
    pub fn has_pieces(&mut self, pieces: Pieces) {
        self.pieces = pieces;
        self.paint();
    }

    fn paint(&mut self) {
        let Pieces { ranges, runs } = &self.pieces;
        self.painted = (!ranges.is_empty()).then(|| with(self.runs.clone(), ranges, runs.clone()));
    }

    pub fn folds(&self) -> Option<&[(usize, usize)]> {
        self.folds.as_deref()
    }

    /// Whether the colors are the ones of the text as it is, not of an older one.
    pub fn is_of_now(&self) -> bool {
        !self.is_fresh && self.since.is_none() && self.pending.is_empty()
    }

    /// The text is another one, by one edit: the colors go with it.
    pub fn edited(&mut self, change: TextChange, text: Arc<str>) {
        self.text = text;
        self.runs = moved_runs(std::mem::take(&mut self.runs), &change);
        self.pieces.runs = moved_runs(std::mem::take(&mut self.pieces.runs), &change);
        for range in &mut self.pieces.ranges {
            *range = change.moved(range.start, false)..change.moved(range.end, true);
        }
        self.pieces.ranges.retain(|range| !range.is_empty());
        self.paint();
        if let Some(folds) = &mut self.folds {
            for (first, last) in folds.iter_mut() {
                *first = change.moved_line(*first);
                *last = change.moved_line(*last);
            }
            // One of a single line is no fold any more.
            folds.retain(|(first, last)| first < last);
        }
        if let Some(since) = &mut self.since {
            since.push(change);
        }
        self.pending.push(change);
    }

    /// The text is another one, and nobody said what changed.
    pub fn replaced(&mut self, text: Arc<str>) {
        let since = self.since.take().map(|_| Vec::new());
        *self = Self {
            since,
            ..Self::new(text)
        };
    }

    /// What to ask the grammar now: the edits and the text after them; no edits for a new text. `None`: it still reads, or
    /// it knows everything.
    pub fn request(&mut self) -> Option<(Vec<TextChange>, Arc<str>)> {
        if self.since.is_some() || !self.is_fresh && self.pending.is_empty() {
            return None;
        }
        let edits = std::mem::take(&mut self.pending);
        let edits = match std::mem::take(&mut self.is_fresh) {
            true => Vec::new(),
            false => edits,
        };
        self.since = Some(Vec::new());
        Some((edits, self.text.clone()))
    }

    /// The answer to the last request, moved by the edits made since; one of a text that was replaced meanwhile says nothing.
    /// Whether other lines fold now.
    pub fn answered(&mut self, answer: Answer) -> bool {
        let since = self.since.take().unwrap_or_default();
        if self.is_fresh {
            return false;
        }
        let Answer {
            mut regions,
            mut runs,
            folds,
        } = answer;
        for change in &since {
            for region in &mut regions {
                *region = change.moved(region.start, false)..change.moved(region.end, true);
            }
            runs = moved_runs(runs, change);
        }
        self.runs = with(std::mem::take(&mut self.runs), &regions, runs);
        self.paint();
        let Some(folds) = folds else {
            return self.folds.take().is_some();
        };
        // The folds of the nodes that touch the regions: they stand for the ones that begin on the lines of the regions, and
        // for one that begins on the same line as a new one, such as a block whose end is another now.
        let new: BTreeMap<usize, usize> = folds
            .into_iter()
            .rev()
            .map(|(first, last)| {
                let moved = |line| {
                    since
                        .iter()
                        .fold(line, |line, change| change.moved_line(line))
                };
                let first = moved(first);
                (first, moved(last))
            })
            .filter(|(first, last)| first < last)
            .collect();
        let lines = lines_of(&self.text, &regions);
        let is_read = |line: usize| {
            lines
                .iter()
                .any(|(first, last)| (*first..=*last).contains(&line))
        };
        let before = self.folds.take();
        let kept = before.iter().flatten().copied();
        let mut all: BTreeMap<usize, usize> = kept.filter(|(first, _)| !is_read(*first)).collect();
        all.extend(new);
        let all = all.into_iter().collect();
        self.folds = Some(all);
        self.folds != before
    }

    /// The grammar failed: the text has no colors and folds by itself again. Whether other lines fold now.
    pub fn failed(&mut self) -> bool {
        self.runs = Vec::new();
        self.has_pieces(Pieces::default());
        self.pending = Vec::new();
        self.since = None;
        self.folds.take().is_some()
    }
}

/// The first and the last line of each range, which are in the order of the text.
fn lines_of(text: &str, ranges: &[Range<usize>]) -> Vec<(usize, usize)> {
    let bytes = text.as_bytes();
    let (mut at, mut line) = (0, 0);
    let mut line_of = |offset: usize| {
        let offset = offset.clamp(at, bytes.len());
        line += crate::editor::text::count_line_feeds(&bytes[at..offset]);
        at = offset;
        line
    };
    let ranges = ranges.iter();
    ranges
        .map(|range| {
            let first = line_of(range.start);
            (first, line_of(range.end.saturating_sub(1).max(range.start)))
        })
        .collect()
}

fn moved_runs(runs: Vec<Run>, change: &TextChange) -> Vec<Run> {
    let moved = runs.into_iter().map(|run| Run {
        start: change.moved(run.start, false),
        end: change.moved(run.end, true),
        ..run
    });
    moved.filter(|run| run.start < run.end).collect()
}

/// The runs of `old` outside of `regions`, with `new` inside of them; all in the order of the text and apart.
fn with(old: Vec<Run>, regions: &[Range<usize>], new: Vec<Run>) -> Vec<Run> {
    let mut kept = Vec::with_capacity(old.len() + new.len());
    let mut first = 0;
    for run in old {
        // The regions that end before this run end before the next ones too.
        while regions
            .get(first)
            .is_some_and(|region| region.end <= run.start)
        {
            first += 1;
        }
        let mut start = run.start;
        for region in regions[first..]
            .iter()
            .take_while(|region| region.start < run.end)
        {
            if start < region.start {
                kept.push(Run {
                    start,
                    end: region.start,
                    ..run
                });
            }
            start = start.max(region.end);
        }
        if start < run.end {
            kept.push(Run { start, ..run });
        }
    }
    kept.extend(new);
    kept.sort_by_key(|run| run.start);
    kept
}

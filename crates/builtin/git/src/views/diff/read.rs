//! The threads of the tab of a difference (AR-4, docs/decisions/0163): one reads the sides, compares them and dresses the
//! lines with their colors and changed words; one hears what changes the list of the files, the flags of the commit and
//! the file the tab shows. The main thread takes what they made in its next frame.

use std::{future::Future, ops::Range, pin::Pin, sync::Arc, thread};

use webcyclone_view_api::{CodeColors, CodeKinds};

use super::{
    Data,
    authors::Authors,
    words::{self, Precision},
};
use crate::{
    diff::{
        DiffKey, DiffSource, Difference, Either, Highlighting, Options, Problem, Sides, first_of,
    },
    views::shared::{Shared, wait_while},
};

/// The largest side whose code is colored, in bytes: the lexer reads the whole text.
const LARGEST_COLORED: usize = 8 * 1024 * 1024;

/// The most bytes of a line that are drawn.
pub(super) const LONGEST_DRAWN: usize = 10_000;

/// The text of a side as it is drawn: a file that is not in UTF-8 with the signs that stand for its bytes.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Text {
    text: String,
    /// Where each line begins, and the length at the end.
    starts: Vec<usize>,
    /// The signs of the longest line.
    pub longest: usize,
}

impl Text {
    fn of(difference: &Difference, old: bool) -> Self {
        let mut made = Self::default();
        for line in difference.lines(old, 0..difference.line_count(old)) {
            made.push(line);
        }
        made.starts.push(made.text.len());
        made
    }

    /// The text of a side that is not compared with another one alone ([`crate::views::three`]).
    pub fn of_bytes(bytes: &[u8]) -> Self {
        let mut made = Self::default();
        for line in bytes.split_inclusive(|byte| *byte == b'\n') {
            made.push(line);
        }
        made.starts.push(made.text.len());
        made
    }

    fn push(&mut self, line: &[u8]) {
        self.starts.push(self.text.len());
        let line = String::from_utf8_lossy(line);
        self.longest = self.longest.max(line.chars().count());
        self.text.push_str(&line);
    }

    /// How many lines it has.
    pub fn count(&self) -> usize {
        self.starts.len().saturating_sub(1)
    }

    /// The kinds of its tokens, by its bytes.
    pub fn kinds(&self, language: &str, colors: Option<CodeColors>) -> CodeKinds {
        match colors {
            Some(colors) if self.text.len() <= LARGEST_COLORED => {
                (colors.kinds)(language, &self.text)
            }
            _ => Vec::new(),
        }
    }

    /// The bytes of a line in the text, without its line break.
    pub fn range(&self, line: usize) -> Range<usize> {
        let (Some(start), Some(end)) = (self.starts.get(line), self.starts.get(line + 1)) else {
            return 0..0;
        };
        let text = &self.text[*start..*end];
        let text = text.strip_suffix('\n').unwrap_or(text);
        let text = text.strip_suffix('\r').unwrap_or(text);
        *start..start + text.len()
    }

    pub fn line(&self, line: usize) -> &str {
        &self.text[self.range(line)]
    }

    /// What is drawn of a line: a line of a minified file is one text of a megabyte.
    pub fn drawn(&self, line: usize) -> &str {
        let text = self.line(line);
        &text[..text.floor_char_boundary(LONGEST_DRAWN)]
    }
}

/// Sides that were compared.
#[derive(Clone, Debug)]
pub struct Compared {
    pub sides: Sides,
    /// What the person chose for the differences when they were compared.
    pub options: Options,
    pub difference: Arc<Difference>,
    pub old: Arc<Text>,
    pub new: Arc<Text>,
}

impl Compared {
    pub fn of(sides: Sides, options: Options) -> Self {
        let (old, new) = (sides.old.clone(), sides.new.clone());
        let mut difference = Difference::by(old, new, &sides.language, options.ignore);
        if options.highlighting == Highlighting::Split {
            difference.cut(words::cut);
        }
        let (old, new) = match difference.is_binary() {
            true => Default::default(),
            false => (Text::of(&difference, true), Text::of(&difference, false)),
        };
        Self {
            sides,
            options,
            difference: Arc::new(difference),
            old: Arc::new(old),
            new: Arc::new(new),
        }
    }
}

/// The kinds of the tokens of a line, by the bytes of the line: `kinds` are the ones of the text, `line` its bytes in it.
pub fn kinds_of(kinds: &CodeKinds, line: Range<usize>) -> impl Iterator<Item = (Range<usize>, u8)> {
    let first = kinds.partition_point(|(range, _)| range.end <= line.start);
    let inside = kinds[first..].iter();
    inside
        .take_while(move |(range, _)| range.start < line.end)
        .map(move |(range, kind)| {
            let start = range.start.max(line.start) - line.start;
            (start..range.end.min(line.end) - line.start, *kind)
        })
}

/// What the lines are dressed with: the colors of the code and the changed words. Comes after the lines.
#[derive(Debug, Default)]
pub struct Dress {
    old: CodeKinds,
    new: CodeKinds,
    /// The changed words of each group.
    words: Vec<Option<words::Words>>,
}

impl Dress {
    pub(super) fn of(compared: &Compared, colors: Option<CodeColors>) -> Self {
        let kinds = |text: &Text| text.kinds(&compared.sides.language, colors);
        let precision = Precision::of(&compared.options);
        let groups = compared.difference.groups().iter();
        let words = groups.map(|group| {
            let precision = precision?;
            let old: Vec<&str> = group
                .old
                .clone()
                .map(|line| compared.old.line(line))
                .collect();
            let new: Vec<&str> = group
                .new
                .clone()
                .map(|line| compared.new.line(line))
                .collect();
            words::changed(&old, &new, precision)
        });
        Self {
            words: words.collect(),
            old: kinds(&compared.old),
            new: kinds(&compared.new),
        }
    }

    /// Whether it was made: a difference without groups has no lines to dress.
    pub(super) fn is_made(&self) -> bool {
        !self.words.is_empty()
    }

    /// The kinds of the tokens of a line, by the bytes of the line.
    pub fn kinds(&self, old: bool, line: Range<usize>) -> impl Iterator<Item = (Range<usize>, u8)> {
        kinds_of(if old { &self.old } else { &self.new }, line)
    }

    /// The changed words of a line of a group, `at` its place among the lines of its side in the group.
    pub fn words(&self, old: bool, group: usize, at: usize) -> &[Range<usize>] {
        let words = self.words.get(group).and_then(Option::as_ref);
        let marks = words.map(|words| if old { &words.old } else { &words.new });
        marks
            .and_then(|marks| marks.get(at))
            .map_or(&[], Vec::as_slice)
    }
}

/// Reads the sides of `key` now and again after every change of them, until the view is gone or shows another file
/// (`epoch`). A reading that a newer change makes stale is dropped, with the work of git it waited for.
pub(super) fn read_sides(
    shared: &Shared<Data>,
    source: &dyn DiffSource,
    key: &DiffKey,
    epoch: u64,
    colors: Option<CodeColors>,
) {
    let mut paths = vec![key.path.clone()];
    paths.extend(key.old_path.clone());
    let watch = source.changes().watch(paths);
    let alive = || shared.alive() && shared.data().epoch == epoch;
    let mut seen = watch.seen();
    while alive() {
        shared.data().is_reading = true;
        let reading = source.read(key);
        let options = source.options();
        let compared = async { Ok(Compared::of(reading.await?, options)) };
        let read: Result<Compared, Problem> =
            match wait_while(&alive, first_of(compared, watch.after(seen))) {
                None => return,
                Some(Either::First(read)) => read,
                Some(Either::Second(newer)) => {
                    seen = newer;
                    continue;
                }
            };
        let compared = read.as_ref().ok().cloned();
        shared.change(|data| {
            if data.epoch == epoch {
                data.read = Some(read);
                data.readings += 1;
                data.is_reading = false;
            }
        });
        // The lines are on the screen; their colors and words come when they are made, unless the sides changed.
        if let Some(compared) = compared
            && watch.seen() == seen
        {
            let dress = Dress::of(&compared, colors);
            shared.change(|data| data.dress = Some((compared.difference, dress)));
        }
        match wait_while(&alive, watch.after(seen)) {
            None => return,
            Some(newer) => seen = newer,
        }
    }
}

/// Reads who last changed the lines of `key` (G47).
pub(super) fn annotate(shared: &Shared<Data>, source: &dyn DiffSource, key: &DiffKey, epoch: u64) {
    let alive = || shared.alive() && shared.data().epoch == epoch;
    if let Some(Ok([old, new])) = wait_while(&alive, source.annotations(key)) {
        shared.change(|data| {
            if data.epoch == epoch {
                data.authors = Some(Authors { old, new });
            }
        });
    }
}

/// Reads the list the difference of `key` was opened from (UI-28).
pub(super) fn list_files(
    shared: &Shared<Data>,
    source: &dyn DiffSource,
    key: &DiffKey,
    epoch: u64,
) {
    let alive = || shared.alive() && shared.data().epoch == epoch;
    if let Some(files) = wait_while(&alive, source.files(key)) {
        shared.change(|data| {
            if data.epoch == epoch {
                data.files = Some(files);
            }
        });
    }
}

type Heard<'a> = Pin<Box<dyn Future<Output = u64> + Send + 'a>>;

/// Hears what is chosen for the commit, in a tab of a commit, and which file the plugin tells the tab to show
/// (`DiffTabs`), until the view is gone. What both have said was looked at when the tab was made: a word that came before
/// the thread is not lost.
pub(super) fn follow(
    shared: &Shared<Data>,
    source: &dyn DiffSource,
    tab: &str,
    (mut commit_seen, mut tabs_seen): (u64, u64),
) {
    let commit = source.commit();
    let tabs = source.tabs();
    while shared.alive() {
        let of_commit = shared.data().key.for_commit;
        let choice: Heard<'_> = match &commit {
            Some(commit) => Box::pin(commit.signal().after(commit_seen)),
            None => Box::pin(std::future::pending()),
        };
        let wanted: Heard<'_> = match &tabs {
            Some(tabs) => Box::pin(tabs.after(tabs_seen)),
            None => Box::pin(std::future::pending()),
        };
        match shared.wait_while(first_of(choice, wanted)) {
            None => return,
            Some(Either::First(seen)) => {
                commit_seen = seen;
                if of_commit {
                    let (key, epoch) = {
                        let data = shared.data();
                        (data.key.clone(), data.epoch)
                    };
                    list_files(shared, source, &key, epoch);
                    // The flags of the groups and of the file.
                    shared.change(|_| {});
                }
            }
            Some(Either::Second(seen)) => {
                tabs_seen = seen;
                if let Some(key) = tabs.as_ref().and_then(|tabs| tabs.take_wanted(tab)) {
                    shared.change(|data| data.wanted = Some(key));
                }
            }
        }
    }
}

/// Runs what a button or a command asked for on a thread of its own; why it did not happen goes to the bar.
pub(super) fn act(
    shared: &Arc<Shared<Data>>,
    failed: &'static str,
    acting: webcyclone_plugin_api::BoxFuture<
        'static,
        Result<(), webcyclone_plugin_api::errors::ApiError>,
    >,
) {
    let shared = shared.clone();
    let acting = move || {
        if let Some(Err(error)) = shared.wait_while(acting) {
            shared.change(|data| data.failed = Some((failed, error.message)));
        }
    };
    thread::Builder::new()
        .name("git.view.diff-act".into())
        .spawn(acting)
        .expect("a thread for the difference");
}

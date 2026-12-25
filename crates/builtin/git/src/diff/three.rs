//! Three texts beside each other (U19, UI-164, docs/decisions/0193): three files a person chose in the window Project, or
//! three texts that are pasted. The middle one is what the other two are compared with, as in the reference. No GPUI: the
//! view is `views::three`.
//!
//! `git.compare-three` opens the tab of `left`, `middle` and `right`; `git.diff-three-sides` of a tab of two pasted texts
//! goes on with three.

use std::{
    collections::HashMap,
    ops::Range,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
};

use webcyclone_plugin_api::{BoxFuture, errors::ApiError};

use super::{
    Changes, Content, Difference, Group, Problem, Revision, Side,
    key::{escaped, unescaped},
    sides::name_of_side,
};
use crate::Git;

/// The tab: the `editor-view` and its factory.
pub const VIEW: &str = "git.three-sides";
pub const COMPARE_THREE: &str = "git.compare-three";
/// In a tab of two pasted texts.
pub const THREE_SIDES: &str = "git.diff-three-sides";
pub const LEFT: &str = "left";
pub const MIDDLE: &str = "middle";
pub const RIGHT: &str = "right";

/// The place of the middle text among the sides.
const CENTER: usize = 1;

/// What a tab compares: the key of `native-views.open`.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum ThreeKey {
    /// Files as the documents name them, from the left.
    Files([String; 3]),
    /// Texts that the person pastes, in the tab of this number.
    Pasted(usize),
}

impl ThreeKey {
    pub fn encode(&self) -> String {
        match self {
            Self::Files(files) => {
                let files: Vec<String> = files.iter().map(|file| escaped(file)).collect();
                format!("FILES {}", files.join(" "))
            }
            Self::Pasted(number) => format!("PASTED {number}"),
        }
    }

    /// The key of [`Self::encode`]; `None` for a text that is not one.
    pub fn decode(key: &str) -> Option<Self> {
        if let Some(number) = key.strip_prefix("PASTED ") {
            return number.parse().ok().map(Self::Pasted);
        }
        let files = key.strip_prefix("FILES ")?.split(' ').map(unescaped);
        let files: Vec<String> = files.collect::<Option<_>>()?;
        let files: [String; 3] = files.try_into().ok()?;
        let is_whole = files.iter().all(|file| !file.is_empty());
        is_whole.then_some(Self::Files(files))
    }

    /// What tells the tab that a side changed ([`Changes`]).
    pub fn watched(&self) -> Vec<String> {
        match self {
            Self::Files(files) => files.to_vec(),
            Self::Pasted(_) => vec![self.encode()],
        }
    }
}

/// A side as it was read: its text and the language of it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Shown {
    pub side: Side,
    pub language: String,
}

/// Who differs from the middle text at a place.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Who {
    Left,
    Right,
    /// Both, in the same way.
    Same,
    /// Both, each in its own way.
    Each,
}

/// A place where the texts differ: its lines on each side, some of them may be none.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Place {
    pub lines: [Range<usize>; 3],
    pub who: Who,
    /// The first of its rows.
    pub row: usize,
}

/// A row: the line of each side, none where the others have more of them, and the place it is of.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Row {
    pub lines: [Option<usize>; 3],
    pub place: Option<usize>,
}

/// Three sides with their lines beside each other. Made in the background, as [`Difference`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Three {
    pub sides: [Shown; 3],
    pub places: Vec<Place>,
    pub rows: Vec<Row>,
    /// A side is no text: nothing is compared.
    pub is_binary: bool,
}

impl Three {
    pub fn new(sides: [Shown; 3]) -> Self {
        let against =
            |side: usize| Difference::new(sides[CENTER].side.clone(), sides[side].side.clone());
        let differences = [against(0), against(2)];
        if differences.iter().any(Difference::is_binary) {
            return Self {
                sides,
                places: Vec::new(),
                rows: Vec::new(),
                is_binary: true,
            };
        }
        let [left, right] = &differences;
        let counts = [
            left.line_count(false),
            left.line_count(true),
            right.line_count(false),
        ];
        let mut places = Vec::new();
        for (lines, [by_left, by_right]) in together([left.groups(), right.groups()]) {
            let of = |difference: &Difference, side: usize| {
                let lines = difference.lines(false, lines[side].clone());
                lines.concat()
            };
            let who = match (by_left, by_right) {
                (true, false) => Who::Left,
                (false, _) => Who::Right,
                (true, true) if of(left, 0) == of(right, 2) => Who::Same,
                (true, true) => Who::Each,
            };
            places.push(Place { lines, who, row: 0 });
        }
        let rows = rows(&mut places, counts);
        Self {
            sides,
            places,
            rows,
            is_binary: false,
        }
    }
}

/// The places where a side differs from the middle: the groups of both sides that overlap or touch are one place. For each
/// its lines on the left, in the middle and on the right, and which of the two sides differ there.
fn together(groups: [&[Group]; 2]) -> Vec<([Range<usize>; 3], [bool; 2])> {
    let mut places = Vec::new();
    let mut next = [0; 2];
    // The line of a side that is beside a line of the middle, after the groups so far: how much further it is.
    let mut ahead = [0_isize; 2];
    let first = |next: &[usize; 2]| {
        let starts = [0, 1].map(|side| Some(groups[side].get(next[side])?.old.start));
        starts.into_iter().flatten().min()
    };
    while let Some(start) = first(&next) {
        let (before, mut end, mut differs) = (ahead, start, [false; 2]);
        while first(&next).is_some_and(|start| start <= end) {
            for side in [0, 1] {
                let Some(group) = groups[side].get(next[side]) else {
                    continue;
                };
                if group.old.start <= end {
                    end = end.max(group.old.end);
                    ahead[side] = group.new.end as isize - group.old.end as isize;
                    differs[side] = true;
                    next[side] += 1;
                }
            }
        }
        let beside = |line: usize, ahead: isize| line.saturating_add_signed(ahead);
        let [left, right] =
            [0, 1].map(|side| beside(start, before[side])..beside(end, ahead[side]));
        places.push(([left, start..end, right], differs));
    }
    places
}

/// The rows of the sides: the same lines beside each other; at a place where they differ as many rows as the side with the
/// most lines there needs. Tells the places where they begin.
fn rows(places: &mut [Place], counts: [usize; 3]) -> Vec<Row> {
    let mut rows = Vec::with_capacity(counts.into_iter().max().unwrap_or_default());
    let mut at = [0; 3];
    let same = |rows: &mut Vec<Row>, at: [usize; 3], count: usize| {
        rows.extend((0..count).map(|line| Row {
            lines: at.map(|at| Some(at + line)),
            place: None,
        }));
    };
    for (index, place) in places.iter_mut().enumerate() {
        same(&mut rows, at, place.lines[CENTER].start - at[CENTER]);
        place.row = rows.len();
        let most = place.lines.iter().map(ExactSizeIterator::len).max();
        rows.extend((0..most.unwrap_or_default()).map(|line| Row {
            lines: [0, 1, 2].map(|side| {
                let lines = &place.lines[side];
                (line < lines.len()).then(|| lines.start + line)
            }),
            place: Some(index),
        }));
        at = [0, 1, 2].map(|side| place.lines[side].end);
    }
    same(&mut rows, at, counts[CENTER] - at[CENTER]);
    rows
}

/// What the view reads through: the plugin, or a source of a test.
pub trait ThreeSource: Send + Sync + 'static {
    /// The sides as they are now, from the left.
    fn read(&self, key: &ThreeKey) -> BoxFuture<'static, Result<[Shown; 3], Problem>>;

    fn changes(&self) -> &Arc<Changes>;

    /// Puts the text of the clipboard into a side of a tab of pasted texts.
    fn paste(&self, key: &ThreeKey, side: usize) -> BoxFuture<'static, Result<(), ApiError>>;

    /// The tab is gone.
    fn closed(&self, key: &ThreeKey);
}

/// The pasted texts by the numbers of their tabs, as long as the tabs are there.
#[derive(Default)]
pub struct Pasted(Mutex<HashMap<usize, [Arc<str>; 3]>>);

impl Pasted {
    fn lock(&self) -> MutexGuard<'_, HashMap<usize, [Arc<str>; 3]>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// A new tab with these texts.
    fn begin(&self, texts: [Arc<str>; 3]) -> ThreeKey {
        let mut all = self.lock();
        let mut numbers = 1..;
        let number = numbers.find(|number| !all.contains_key(number));
        let number = number.expect("a number");
        all.insert(number, texts);
        ThreeKey::Pasted(number)
    }

    /// The texts of a tab; one that is opened again after its texts went has empty ones.
    fn of(&self, number: usize) -> [Arc<str>; 3] {
        self.lock().get(&number).cloned().unwrap_or_default()
    }

    fn put(&self, number: usize, side: usize, text: Arc<str>) {
        let mut all = self.lock();
        let texts = all.entry(number).or_default();
        texts[side] = text;
    }
}

struct Source(Arc<Git>);

/// The source of the plugin: the documents of the core and the pasted texts.
pub fn source(git: &Arc<Git>) -> Arc<dyn ThreeSource> {
    Arc::new(Source(git.clone()))
}

impl ThreeSource for Source {
    fn read(&self, key: &ThreeKey) -> BoxFuture<'static, Result<[Shown; 3], Problem>> {
        let (git, key) = (self.0.clone(), key.clone());
        Box::pin(async move {
            let files = match &key {
                ThreeKey::Pasted(number) => {
                    return Ok(git.pasted.of(*number).map(|text| Shown {
                        side: Side::new(
                            "",
                            name_of_side(&Revision::Pasted, ""),
                            Content::Bytes(text.as_bytes().into()),
                        ),
                        language: "plaintext".into(),
                    }));
                }
                ThreeKey::Files(files) => files,
            };
            let mut sides = Vec::with_capacity(files.len());
            for file in files {
                let (content, _, language) = git.working_side(file).await?;
                let side = Side::new(file.as_str(), name_of_side(&Revision::File, file), content);
                sides.push(Shown { side, language });
            }
            Ok(sides.try_into().expect("a side for each file"))
        })
    }

    fn changes(&self) -> &Arc<Changes> {
        &self.0.changes
    }

    fn paste(&self, key: &ThreeKey, side: usize) -> BoxFuture<'static, Result<(), ApiError>> {
        let (git, key) = (self.0.clone(), key.clone());
        Box::pin(async move {
            if let ThreeKey::Pasted(number) = &key
                && let Some(text) = git.clipboard_to_compare().await?
            {
                git.pasted.put(*number, side, text);
                git.changes.file(&key.encode());
            }
            Ok(())
        })
    }

    fn closed(&self, key: &ThreeKey) {
        if let ThreeKey::Pasted(number) = key {
            self.0.pasted.lock().remove(number);
        }
    }
}

impl Git {
    pub(crate) fn open_three(&self, key: &ThreeKey) -> Result<(), ApiError> {
        self.host.native_views.open(VIEW.into(), key.encode(), true)
    }

    /// Three-Side Viewer of a tab of two pasted texts: they are the outer ones of a new tab, which waits for the middle one.
    pub(crate) fn go_on_with_three(&self, [left, right]: [Arc<str>; 2]) -> Result<(), ApiError> {
        let key = self.pasted.begin([left, Arc::default(), right]);
        self.open_three(&key)
    }
}

#[cfg(test)]
mod tests {
    use webcyclone_plugin_api::texts::Message;

    use super::*;

    fn three(texts: [&str; 3]) -> Three {
        Three::new(texts.map(|text| Shown {
            side: Side::bytes("a", Message::new("side"), text.as_bytes()),
            language: String::new(),
        }))
    }

    /// The rows as a person reads them: the line of each side, `.` where there is none, and the place.
    fn read(texts: [&str; 3]) -> Vec<String> {
        let three = three(texts);
        let lines = texts.map(|text| text.lines().collect::<Vec<_>>());
        let rows = three.rows.iter().map(|row| {
            let sides = [0, 1, 2].map(|side| row.lines[side].map_or(".", |line| lines[side][line]));
            match row.place {
                Some(place) => format!("{} {:?}", sides.join(" "), three.places[place].who),
                None => sides.join(" "),
            }
        });
        rows.collect()
    }

    /// U19: each key comes back from its text; another text is no key.
    #[test]
    fn u19_the_key_of_three_comes_back() {
        let files = ["a b.ts", "100%.ts", "/tmp/c.ts"].map(str::to_owned);
        for key in [ThreeKey::Files(files), ThreeKey::Pasted(3)] {
            assert_eq!(ThreeKey::decode(&key.encode()), Some(key));
        }
        for text in [
            "",
            "FILES a b",
            "FILES a b c d",
            "FILES a  c",
            "PASTED x",
            "a b c",
        ] {
            assert_eq!(ThreeKey::decode(text), None, "{text}");
        }
    }

    /// UI-164: the same lines are beside each other, and who differs from the middle text is said: one side, both in the
    /// same way, each in its own.
    #[test]
    fn u19_ui164_the_lines_of_three_texts_are_beside_each_other() {
        assert_eq!(
            read(["a\nL\nc\nd\ne\n", "a\nb\nc\nd\ne\n", "a\nb\nc\nR\ne\n"]),
            ["a a a", "L b b Left", "c c c", "d d R Right", "e e e"]
        );
        assert_eq!(
            read(["a\nx\nc\n", "a\nb\nc\n", "a\nx\nc\n"]),
            ["a a a", "x b x Same", "c c c"]
        );
        assert_eq!(
            read(["a\nx\nc\n", "a\nb\nc\n", "a\ny\nc\n"]),
            ["a a a", "x b y Each", "c c c"]
        );
    }

    /// UI-164: a side with fewer lines at a place has none beside the others, and the lines after it are beside each other
    /// again, on every side.
    #[test]
    fn u19_ui164_lines_that_a_side_has_not() {
        assert_eq!(
            read(["a\n1\n2\nb\nc\n", "a\nb\nc\n", "a\nb\n"]),
            ["a a a", "1 . . Left", "2 . . Left", "b b b", "c c . Right"]
        );
        // The end of one group is the start of the other one: one place.
        assert_eq!(
            read(["x\nb\nc\n", "a\nb\nc\n", "a\ny\nz\nc\n"]),
            ["x a a Each", "b b y Each", ". . z Each", "c c c"]
        );
        assert_eq!(read(["a\n", "", "a\nb\n"]), ["a . a Each", ". . b Each"]);
        assert!(read(["", "", ""]).is_empty());
    }

    /// Two groups of a side in one group of the other, and what is after them.
    #[test]
    fn u19_groups_that_overlap_are_one_place() {
        let read = read(["A\nb\nC\nd\ne\n", "a\nb\nc\nd\ne\n", "1\ne\n"]);
        assert_eq!(
            read,
            [
                "A a 1 Each",
                "b b . Each",
                "C c . Each",
                "d d . Each",
                "e e e"
            ]
        );
    }

    /// A side that is no text: nothing is compared.
    #[test]
    fn u19_a_binary_side_is_not_compared() {
        for binary in 0..3 {
            let mut texts = ["a\n", "b\n", "c\n"];
            texts[binary] = "b\0\n";
            let three = three(texts);
            assert!(three.is_binary, "the side {binary}");
            assert!(three.rows.is_empty() && three.places.is_empty());
        }
    }

    /// The pasted texts of a tab are its own; the number of a closed one is free.
    #[test]
    fn u19_each_tab_of_three_has_its_texts() {
        let pasted = Pasted::default();
        let one = pasted.begin(["l".into(), Arc::default(), "r".into()]);
        let two = pasted.begin(Default::default());
        assert_eq!([&one, &two], [&ThreeKey::Pasted(1), &ThreeKey::Pasted(2)]);
        pasted.put(1, 1, "m".into());
        assert_eq!(pasted.of(1).map(|text| text.to_string()), ["l", "m", "r"]);
        assert_eq!(pasted.of(2).map(|text| text.to_string()), ["", "", ""]);
        pasted.lock().remove(&1);
        assert_eq!(pasted.begin(Default::default()), ThreeKey::Pasted(1));
    }
}

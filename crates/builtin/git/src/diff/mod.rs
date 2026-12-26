//! The difference of a file (GIT-3, and the ground of GIT-2 and GIT-6), without GPUI: two sides, the groups of
//! changed lines between them and the patch that the view of gpui-kit is made of (docs/decisions/0050,
//! 0056). The view is in `crate::views`; this is what it shows and what the next steps take as it is:
//!
//! - [`DiffKey`]: what a tab compares, for the three cases of the stage: the working file against HEAD (step
//!   5), the index against HEAD and what is chosen for a commit (step 6), a file of a commit against its
//!   parent (step 8);
//! - [`Side`]: the bytes of one side, or that it is not there or not text, and what the user reads about it;
//! - [`Difference`]: the groups ([`Group`]) by Myers with the heuristics of git, the patch, the text of the
//!   new side with some groups only (a commit of chosen groups) and the edit that reverts a group;
//! - [`Changes`]: what tells an open difference that one of its sides changed.

use std::{borrow::Cow, ops::Range, sync::Arc};

use gix::diff::blob::{Algorithm, InternedInput, diff_with_slider_heuristics};
use webcyclone_plugin_api::{BoxFuture, errors::ApiError, texts::Message, vcs::Annotation};

use crate::review::{ReviewState, detail::Say, lines::Talk, server::Trouble};

pub mod changes;
pub mod commands;
pub mod compare;
pub(crate) mod files;
pub mod ignore;
pub mod key;
mod lines;
pub mod options;
mod patch;
pub(crate) mod sides;
pub mod tabs;
pub mod texts;
pub mod three;

use ignore::{Rule, Told};

pub use changes::{Changes, Either, Watch, first_of};
pub use key::{DiffKey, Revision};
pub use lines::{Lines, Takes};
pub use options::{Highlighting, Ignore, Options};
pub use tabs::DiffTabs;

/// Question 5 of docs/decisions/0050, by its recommendation, and the only place of it: a file of up to this
/// many lines is whole in the patch, so that every unchanged line can be shown and the highlighting of a
/// line sees all that is before it; a bigger one has its groups with [`CONTEXT_LINES`] around them. The
/// highlighting keeps a style for every piece of every line of the patch: the whole file of 100 thousand
/// lines took the process up by 0.5 GiB in the probe of step 1.
pub const WHOLE_FILE_LINES: usize = 20_000;

/// The unchanged lines around a group in the patch of a file bigger than [`WHOLE_FILE_LINES`], as `git diff`
/// has them.
pub const CONTEXT_LINES: usize = 3;

/// git calls a file binary when it has a zero byte in its first 8000 bytes (`buffer_is_binary`).
const BINARY_PROBE: usize = 8000;

/// What one side of a difference has.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Content {
    /// The file is not there: the old side of a file that is new, the new side of one that is deleted.
    Absent,
    /// The bytes of the file. They are binary with a zero byte in the first 8000 of them, as git says.
    Bytes(Arc<[u8]>),
    /// A file that is known not to be text, whose bytes were not read.
    Binary,
}

/// One side of a difference.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Side {
    /// Of the repository or of the project, `/` between the names: what the header of the patch says.
    pub path: String,
    /// What the user reads about this side, `HEAD 1a2b3c4` or `Working Tree`: a text of the resources of the
    /// plugin (QA-4) with the revision as data.
    pub label: Message,
    /// Whose the revision is, when and why, under the pointer (GT-142); nothing for a side that is no commit.
    pub about: Option<Message>,
    pub content: Content,
}

impl Side {
    pub fn new(path: impl Into<String>, label: Message, content: Content) -> Self {
        Self {
            path: path.into(),
            label,
            about: None,
            content,
        }
    }

    /// A side with these bytes.
    pub fn bytes(path: impl Into<String>, label: Message, bytes: &[u8]) -> Self {
        Self::new(path, label, Content::Bytes(bytes.into()))
    }

    pub fn is_absent(&self) -> bool {
        self.content == Content::Absent
    }

    fn is_binary(&self) -> bool {
        match &self.content {
            Content::Absent => false,
            Content::Bytes(bytes) => is_binary(bytes),
            Content::Binary => true,
        }
    }

    fn text(&self) -> &[u8] {
        match &self.content {
            Content::Bytes(bytes) => bytes,
            Content::Absent | Content::Binary => &[],
        }
    }
}

/// git's rule: a zero byte in the first 8000 bytes.
pub fn is_binary(bytes: &[u8]) -> bool {
    bytes[..bytes.len().min(BINARY_PROBE)].contains(&0)
}

/// A run of changed lines: the lines of the old side that go and the lines of the new side that come, from
/// zero, the end not included. An empty range is the place where the lines of the other side are: before
/// its line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Group {
    pub old: Range<usize>,
    pub new: Range<usize>,
}

/// How the file changed, as the status of git says it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Change {
    /// There is no old side.
    Added,
    /// There is no new side.
    Deleted,
    /// The old side has another path.
    Renamed,
    Modified,
    /// The same bytes on both sides.
    Unchanged,
}

/// The edit of the new side that takes a group back: its lines `lines` are replaced with `text`, the lines of
/// the old side. Lines from zero, the end not included; an empty range inserts before its line, and a line
/// past the last one is the end of the text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Revert {
    pub lines: Range<usize>,
    pub text: String,
    /// The text of the new side that the lines were counted in: a file that has another text now is not
    /// edited (review A, finding 5). `None` when the new side had no text.
    pub on: Option<Arc<[u8]>>,
}

/// What a view of a difference reads its sides through, and what it changes: the plugin reads git and the
/// documents (`sides`), a test gives what it wants. Nothing here waits in the thread that calls it: the
/// futures run where the view awaits them, the work that blocks on a thread of the plugin (AR-4).
pub trait DiffSource: Send + Sync + 'static {
    /// The two sides of `key` as they are now. Dropping the future stops the reading.
    fn read(&self, key: &DiffKey) -> BoxFuture<'static, Result<Sides, Problem>>;

    /// What tells the view that it should read its sides again.
    fn changes(&self) -> &Arc<Changes>;

    /// Takes a group of the working file back (GIT-3): the edit of the open document of `version`, one step
    /// of undo, or of the file on the disk when `version` is `None`.
    fn revert(
        &self,
        path: &str,
        version: Option<u32>,
        revert: Revert,
    ) -> BoxFuture<'static, Result<(), ApiError>>;

    /// The line of the new side that "Show Diff" of an editor asked for, once (`git.show-diff`).
    fn take_line(&self, key: &DiffKey) -> Option<usize>;

    /// Whether a difference opens side by side, else in one column: what the last switch chose.
    fn split(&self) -> bool;

    fn set_split(&self, split: bool);

    /// What is chosen for the next commit (step 6): a tab of [`DiffKey::for_commit`] shows a flag for each group
    /// and changes it there. `None`: a source without commits, such as the one of a test of step 5.
    fn commit(&self) -> Option<Arc<crate::commit::Commit>> {
        None
    }

    /// The files of the list the difference of `key` was opened from, in the order the list shows them, `key` among
    /// them: the tab goes to the previous and the next one in place (UI-28, decision 62 of `docs/plans/stage-6b.md`).
    /// `None` for a difference of one file, such as Show Diff of an editor. The list of a tab of a commit follows the
    /// window Commit: the view asks again when what is chosen changes.
    fn files(&self, _key: &DiffKey) -> BoxFuture<'static, Option<Vec<DiffKey>>> {
        Box::pin(std::future::ready(None))
    }

    /// Which tab shows which file: the plugin asks it which tab to open for a file (`Git::open_diff`). `None`: a source
    /// without it, such as the one of a test of step 5.
    fn tabs(&self) -> Option<Arc<DiffTabs>> {
        None
    }

    /// Jump to Source (UI-28): opens the working file of `key` in the editor at the line of its new side, from zero;
    /// for a new side that is a revision, at the line of the working file that is there now
    /// ([`Difference::line_on_new`]).
    fn jump(&self, _key: &DiffKey, _line: usize) -> BoxFuture<'static, Result<(), ApiError>> {
        Box::pin(std::future::ready(Ok(())))
    }

    /// Edit (G18): opens the working file of `key` in the editor at the line of its new side, from zero, with its old
    /// version beside it.
    fn edit(&self, _key: &DiffKey, _line: usize) -> BoxFuture<'static, Result<(), ApiError>> {
        Box::pin(std::future::ready(Ok(())))
    }

    /// Whether the differences have who last changed their lines (G47, GT-133): what the last switch chose.
    fn annotated(&self) -> bool {
        false
    }

    fn set_annotated(&self, _annotated: bool) {}

    /// Opens all the files of the list of `key` in one tab (G49), and one of them in a tab of its own.
    fn open_all(&self, _key: &DiffKey) -> Result<(), ApiError> {
        Ok(())
    }

    fn open_one(&self, _key: &DiffKey) -> Result<(), ApiError> {
        Ok(())
    }

    /// Who last changed the lines of the old side and of the new one. A side that is no revision has none: the view takes
    /// the ones of the old side for the lines that did not change.
    fn annotations(
        &self,
        _key: &DiffKey,
    ) -> BoxFuture<'static, Result<[Vec<Annotation>; 2], ApiError>> {
        Box::pin(std::future::ready(Ok(Default::default())))
    }

    /// What is said at the lines of the reviews (G29): of a difference that is of one, `ReviewState::talk_of` has it.
    fn reviews(&self) -> Option<Arc<ReviewState>> {
        None
    }

    /// Says something there. Other people see it, but a draft.
    fn say(&self, _talk: &Talk, _say: Say) -> BoxFuture<'static, Result<(), Trouble>> {
        Box::pin(std::future::ready(Ok(())))
    }

    /// Whether an agent reads the notes that the person writes at the lines of their changes (L37).
    fn has_an_agent(&self) -> bool {
        false
    }

    /// Gives it all of them.
    fn send_the_notes(&self) -> Result<(), ApiError> {
        Ok(())
    }

    /// Shows a commit of a line in the log.
    fn show_commit(
        &self,
        _key: &DiffKey,
        _revision: &str,
    ) -> BoxFuture<'static, Result<(), ApiError>> {
        Box::pin(std::future::ready(Ok(())))
    }

    /// Opens the difference that a commit made to the file, with its annotations (GT-131).
    fn annotate_before(
        &self,
        _key: &DiffKey,
        _revision: &str,
    ) -> BoxFuture<'static, Result<(), ApiError>> {
        Box::pin(std::future::ready(Ok(())))
    }

    /// Swap Sides (U19): the key of the same comparison with its sides in the places of each other, whose texts are kept
    /// for it. `None`: nothing to swap.
    fn swap(&self, _key: &DiffKey) -> Option<DiffKey> {
        None
    }

    /// Puts the text of the clipboard into a side of a tab of pasted texts (U19).
    fn paste(&self, _key: &DiffKey, _old: bool) -> BoxFuture<'static, Result<(), ApiError>> {
        Box::pin(std::future::ready(Ok(())))
    }

    /// Goes on with three sides in a tab of its own (U19): the pasted texts of `key` are the outer ones.
    fn three_sides(&self, _key: &DiffKey) -> BoxFuture<'static, Result<(), ApiError>> {
        Box::pin(std::future::ready(Ok(())))
    }

    /// Whether the unchanged lines far from a change are folded: what the last switch chose (UI-28).
    fn collapsed(&self) -> bool {
        true
    }

    fn set_collapsed(&self, _collapsed: bool) {}

    /// What a person chose for all the differences (G19, G48): asked at every reading.
    fn options(&self) -> Options {
        Options::default()
    }

    /// Whether the lines of a tab of a commit have a flag each: what the last switch chose (G5).
    fn by_lines(&self) -> bool {
        false
    }

    fn set_by_lines(&self, _by_lines: bool) {}
}

/// The source of the differences of the plugin: its repository and the documents of the core. For the next
/// steps (the window Commit may draw a difference of its own, `views::DiffView`) and for the tests.
pub fn source(git: &Arc<crate::Git>) -> Arc<dyn DiffSource> {
    Arc::new(sides::GitSource(git.clone()))
}

/// The sides of a difference as they were read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sides {
    pub old: Side,
    pub new: Side,
    /// The version of the open document on the new side: a revert edits that version.
    pub version: Option<u32>,
    /// The language of the file (`documents.wit`), for the highlighting.
    pub language: String,
    /// The file is in no revision of the repository and not in the index: not "added" but untracked.
    pub untracked: bool,
}

/// Why there is no difference to show.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Problem {
    /// The project is not in a repository of git.
    NoRepository,
    /// The file is outside of the working tree of the repository.
    OutsideOfTheRepository,
    /// A revision that the repository does not have, such as a commit of a key of another repository.
    UnknownRevision,
    /// The text that came with the command is not kept any more ([`texts`]).
    GoneText,
    /// The server of a merge request did not give the file, and why (G28).
    OfTheServer(Message),
    /// Something went wrong: the words of the error, as they are.
    Unreadable(String),
}

impl Problem {
    /// What the tab says.
    pub fn message(&self) -> Message {
        match self {
            Self::NoRepository => Message::new("diff.problem.no-repository"),
            Self::OutsideOfTheRepository => Message::new("diff.problem.outside"),
            Self::UnknownRevision => Message::new("diff.problem.unknown-revision"),
            Self::GoneText => Message::new("diff.problem.gone-text"),
            Self::OfTheServer(why) => why.clone(),
            Self::Unreadable(reason) => {
                Message::new("diff.problem.unreadable").with("reason", reason.as_str())
            }
        }
    }
}

/// Two sides and the groups of changed lines between them. Made in the background: the comparison of a file
/// of 100 thousand lines takes milliseconds (docs/plans/stage-3/report-step-1-editor.md).
#[derive(Clone, Debug)]
pub struct Difference {
    old: Side,
    new: Side,
    binary: bool,
    /// The groups of git: what a commit takes.
    exact: Vec<Group>,
    /// What is shown of them.
    told: Told,
    /// Where each line begins, and the length of the text at the end.
    old_lines: Vec<usize>,
    new_lines: Vec<usize>,
}

impl Difference {
    /// Compares the sides. A side that is binary makes the whole difference binary: no groups.
    pub fn new(old: Side, new: Side) -> Self {
        Self::by(old, new, "", Ignore::Nothing)
    }

    /// Compares the sides without what `ignore` says is no difference (G19). The language is the one of the code, as
    /// `documents.wit` names it.
    pub fn by(old: Side, new: Side, language: &str, ignore: Ignore) -> Self {
        let binary = old.is_binary() || new.is_binary();
        let (exact, old_lines, new_lines) = match binary {
            true => (Vec::new(), vec![0], vec![0]),
            false => (
                groups(old.text(), new.text()),
                line_starts(old.text()),
                line_starts(new.text()),
            ),
        };
        let mut made = Self {
            old,
            new,
            binary,
            told: Told::all(&exact),
            exact,
            old_lines,
            new_lines,
        };
        if ignore != Ignore::Nothing && !made.exact.is_empty() {
            let told = {
                let (old, new) = (made.line_count(true), made.line_count(false));
                let (old, new) = (made.texts(true, 0..old), made.texts(false, 0..new));
                let (old, new) = (strs(&old), strs(&new));
                Told::new(&made.exact, &Rule::new(ignore, (&old, &new), language))
            };
            made.told = told;
        }
        made
    }

    /// The lines of a side as they are read, without their line breaks.
    pub fn texts(&self, old: bool, lines: Range<usize>) -> Vec<Cow<'_, str>> {
        let lines = self.lines(old, lines).into_iter().map(|line| {
            let line = line.strip_suffix(b"\n").unwrap_or(line);
            String::from_utf8_lossy(line.strip_suffix(b"\r").unwrap_or(line))
        });
        lines.collect()
    }

    /// Cuts the changes into smaller ones: `cut` is given the lines of the two sides of one and says its pieces, the
    /// lines counted from its start.
    pub fn cut(&mut self, cut: impl Fn(&[&str], &[&str]) -> Vec<Group>) {
        let mut told = std::mem::take(&mut self.told);
        told.cut(|group| {
            let old = self.texts(true, group.old.clone());
            let new = self.texts(false, group.new.clone());
            cut(&strs(&old), &strs(&new))
        });
        self.told = told;
    }

    pub fn old(&self) -> &Side {
        &self.old
    }

    pub fn new_side(&self) -> &Side {
        &self.new
    }

    pub fn is_binary(&self) -> bool {
        self.binary
    }

    /// The changes that are shown: the groups of git, or their parts when some of the changes are ignored.
    pub fn groups(&self) -> &[Group] {
        &self.told.groups
    }

    /// The lines that are other ones and are no difference, where a side has more of them than the other.
    pub fn quiet(&self) -> &[Group] {
        &self.told.quiet
    }

    /// The groups of git.
    pub fn exact(&self) -> &[Group] {
        &self.exact
    }

    /// The group of git that a shown one is of.
    pub fn exact_of(&self, group: usize) -> usize {
        self.told.of.get(group).copied().unwrap_or(group)
    }

    pub fn change(&self) -> Change {
        match (&self.old.content, &self.new.content) {
            (Content::Absent, _) => Change::Added,
            (_, Content::Absent) => Change::Deleted,
            _ if self.old.path != self.new.path => Change::Renamed,
            (Content::Bytes(old), Content::Bytes(new)) if old == new => Change::Unchanged,
            _ => Change::Modified,
        }
    }

    /// How many lines a side has; the empty text after the last line break is not one.
    pub fn line_count(&self, old: bool) -> usize {
        let starts = match old {
            true => &self.old_lines,
            false => &self.new_lines,
        };
        starts.len() - 1
    }

    /// The lines of a side, each with its line break, the last one maybe without.
    pub fn lines(&self, old: bool, lines: Range<usize>) -> Vec<&[u8]> {
        let (text, starts) = match old {
            true => (self.old.text(), &self.old_lines),
            false => (self.new.text(), &self.new_lines),
        };
        lines
            .map(|line| &text[starts[line]..starts[line + 1]])
            .collect()
    }

    fn bytes_of(&self, old: bool, lines: Range<usize>) -> &[u8] {
        let (text, starts) = match old {
            true => (self.old.text(), &self.old_lines),
            false => (self.new.text(), &self.new_lines),
        };
        &text[starts[lines.start]..starts[lines.end]]
    }

    /// The patch that `DiffFile::parse` of gpui-kit reads: the whole file up to [`WHOLE_FILE_LINES`] lines,
    /// the groups with [`CONTEXT_LINES`] around them above that.
    pub fn patch(&self) -> String {
        patch::write(self)
    }

    /// Whether the patch has the whole file or the groups with their context.
    pub fn is_whole_in_the_patch(&self) -> bool {
        self.line_count(true).max(self.line_count(false)) <= WHOLE_FILE_LINES
    }

    /// The edit of the new side that takes the group back (GIT-3), `None` for a group that is not there.
    pub fn revert(&self, group: usize) -> Option<Revert> {
        let group = self.told.groups.get(group)?;
        let text = String::from_utf8_lossy(self.bytes_of(true, group.old.clone()));
        let on = match &self.new.content {
            Content::Bytes(bytes) => Some(bytes.clone()),
            Content::Absent | Content::Binary => None,
        };
        Some(Revert {
            lines: group.new.clone(),
            text: text.into_owned(),
            on,
        })
    }

    /// The group whose new lines have `line`, else the first one after it, else the last one: where "Show
    /// Diff" of a line of the editor goes.
    pub fn group_at(&self, line: usize) -> Option<usize> {
        // A group that is not all before the line; one without new lines is at the line before which the old
        // ones were.
        let after = (self.groups().iter())
            .position(|group| group.new.end > line || group.new.start >= line);
        after.or_else(|| self.groups().len().checked_sub(1))
    }

    /// The lines of the old side that some lines of the new side came from; `None` when all of them are new.
    pub fn lines_on_old(&self, lines: Range<usize>) -> Option<Range<usize>> {
        let mut old: Option<Range<usize>> = None;
        let mut add = |range: Range<usize>| {
            if !range.is_empty() {
                let start = old.as_ref().map_or(range.start, |old| old.start);
                old = Some(start..range.end);
            }
        };
        let (mut at_old, mut at_new) = (0, 0);
        let end = Group {
            old: self.line_count(true)..self.line_count(true),
            new: self.line_count(false)..self.line_count(false),
        };
        for group in self.exact.iter().chain([&end]) {
            // The lines that did not change before the group, then the ones the group came from.
            let first = lines.start.max(at_new);
            let last = lines.end.min(group.new.start);
            if first < last {
                add(at_old + first - at_new..at_old + last - at_new);
            }
            if group.new.start < lines.end && group.new.end > lines.start {
                add(group.old.clone());
            }
            (at_old, at_new) = (group.old.end, group.new.end);
        }
        old
    }

    /// The line of the new side, from zero, where a line of the old side is: the first line of its group when it is
    /// in one, else as far past the group before it as on the old side (UI-28: Jump to Source of a side that is a
    /// revision goes to the line of the working file that is there now). Never past the last line of the new side.
    pub fn line_on_new(&self, old_line: usize) -> usize {
        let mut line = old_line;
        for group in &self.exact {
            if old_line < group.old.start {
                break;
            }
            if old_line < group.old.end {
                line = group.new.start;
                break;
            }
            line = group.new.end + (old_line - group.old.end);
        }
        line.min(self.line_count(false).saturating_sub(1))
    }
}

fn strs<'a>(texts: &'a [Cow<'_, str>]) -> Vec<&'a str> {
    texts.iter().map(AsRef::as_ref).collect()
}

/// The groups of changed lines: Myers with the heuristics of git that move a group to where a reader expects
/// it (`gix::diff::blob`, the copy of imara-diff in gitoxide, docs/decisions/0050).
fn groups(old: &[u8], new: &[u8]) -> Vec<Group> {
    let input = InternedInput::new(old, new);
    let diff = diff_with_slider_heuristics(Algorithm::Myers, &input);
    let mut groups: Vec<Group> = Vec::new();
    for hunk in diff.hunks() {
        let old = hunk.before.start as usize..hunk.before.end as usize;
        let new = hunk.after.start as usize..hunk.after.end as usize;
        match groups.last_mut() {
            Some(last) if last.old.end == old.start && last.new.end == new.start => {
                last.old.end = old.end;
                last.new.end = new.end;
            }
            _ => groups.push(Group { old, new }),
        }
    }
    groups
}

/// Where each line begins, `\n` ending a line as for git and the diff, and the length at the end.
fn line_starts(text: &[u8]) -> Vec<usize> {
    let mut starts = vec![0];
    starts.extend(
        text.iter()
            .enumerate()
            .filter(|(_, byte)| **byte == b'\n')
            .map(|(at, _)| at + 1),
    );
    if starts.last() != Some(&text.len()) {
        starts.push(text.len());
    }
    starts
}

#[cfg(test)]
mod tests {
    use super::*;

    fn side(path: &str, text: &str) -> Side {
        Side::bytes(path, Message::new("side"), text.as_bytes())
    }

    fn difference(old: &str, new: &str) -> Difference {
        Difference::new(side("a.ts", old), side("a.ts", new))
    }

    fn ranges(difference: &Difference) -> Vec<(Range<usize>, Range<usize>)> {
        let groups = difference.groups().iter();
        groups
            .map(|group| (group.old.clone(), group.new.clone()))
            .collect()
    }

    /// GIT-3: the groups of git, as `git diff --no-index` gives them: a function added between two others is the
    /// function and the empty line after it; a block added between two of its kind is the whole block (the
    /// heuristics of git move it); a changed line and a removed one are a group each.
    #[test]
    fn git3_the_groups_are_the_ones_of_git() {
        let old = "function a() {\n  return 1;\n}\n\nfunction c() {\n  return 3;\n}\n";
        let new = "function a() {\n  return 1;\n}\n\nfunction b() {\n  return 2;\n}\n\nfunction c() {\n  return 3;\n}\n";
        assert_eq!(ranges(&difference(old, new)), [(4..4, 4..8)]);
        // A block between two of its kind: Myers alone puts it one line lower, `{ b }` there would be
        // `} {`; git and the heuristics give the whole block.
        let old = "  {\n    a\n  }\n  {\n    c\n  }\n";
        let new = "  {\n    a\n  }\n  {\n    b\n  }\n  {\n    c\n  }\n";
        assert_eq!(ranges(&difference(old, new)), [(3..3, 3..6)]);
        let old = "one\ntwo\nthree\nfour\nfive\n";
        let new = "one\nTWO\nthree\nfive\nsix\n";
        assert_eq!(
            ranges(&difference(old, new)),
            [(1..2, 1..2), (3..4, 3..3), (5..5, 4..5)]
        );
        assert!(difference(old, old).groups().is_empty());
        assert_eq!(difference(old, old).change(), Change::Unchanged);
    }

    /// GIT-3: a change of the line break only is a change, CRLF stays in the lines, the last line without a
    /// line break is not the same as one with it.
    #[test]
    fn git3_line_breaks_are_a_part_of_the_lines() {
        let crlf = difference("a\r\nb\r\n", "a\nb\r\n");
        assert_eq!(ranges(&crlf), [(0..1, 0..1)]);
        assert_eq!(crlf.lines(true, 0..2), [b"a\r\n".as_slice(), b"b\r\n"]);
        let last = difference("a\nb\n", "a\nb");
        assert_eq!(ranges(&last), [(1..2, 1..2)]);
        assert_eq!(last.line_count(false), 2);
        assert_eq!(difference("", "").line_count(true), 0);
        assert_eq!(difference("x", "").line_count(true), 1);
    }

    /// GIT-3: a zero byte in the first 8000 makes a side binary, and then the whole difference: no groups, no
    /// lines.
    #[test]
    fn git3_a_binary_side_makes_a_binary_difference() {
        let png = Side::bytes(
            "logo.png",
            Message::new("head"),
            b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR",
        );
        let text = side("logo.png", "text\n");
        let binary = Difference::new(png.clone(), text);
        assert!(binary.is_binary());
        assert!(binary.groups().is_empty());
        let unread = Side::new("logo.png", Message::new("working"), Content::Binary);
        assert!(Difference::new(png, unread).is_binary());
        let mut late = vec![b'a'; BINARY_PROBE];
        late.push(0);
        assert!(!is_binary(&late));
    }

    /// GIT-3: added, deleted, renamed, modified by the sides.
    #[test]
    fn git3_how_the_file_changed() {
        let absent = |path: &str| Side::new(path, Message::new("none"), Content::Absent);
        let added = Difference::new(absent("a.ts"), side("a.ts", "x\n"));
        assert_eq!(added.change(), Change::Added);
        assert_eq!(ranges(&added), [(0..0, 0..1)]);
        let deleted = Difference::new(side("a.ts", "x\n"), absent("a.ts"));
        assert_eq!(deleted.change(), Change::Deleted);
        assert_eq!(ranges(&deleted), [(0..1, 0..0)]);
        let renamed = Difference::new(side("old.ts", "x\n"), side("new.ts", "x\n"));
        assert_eq!(renamed.change(), Change::Renamed);
        assert_eq!(difference("x\n", "y\n").change(), Change::Modified);
    }

    /// GIT-3: the edit of a group gives back the old lines: a changed group, an added one, a removed one, at
    /// the start, at the end without a line break; the text with every group reverted is the old one.
    #[test]
    fn git3_a_reverted_group_has_its_old_lines() {
        let old = "first\nтwo\nthree\nfour\nlast";
        let new = "zero\nfirst\nTWO\nthree\nlast\n";
        let difference = difference(old, new);
        assert_eq!(
            ranges(&difference),
            [(0..0, 0..1), (1..2, 2..3), (3..5, 4..5)]
        );
        let reverts: Vec<_> = (0..3).map(|ix| difference.revert(ix).unwrap()).collect();
        let shown = |revert: &Revert| (revert.lines.clone(), revert.text.clone());
        assert_eq!(shown(&reverts[0]), (0..1, String::new()));
        assert_eq!(shown(&reverts[1]), (2..3, "тwo\n".into()));
        assert_eq!(shown(&reverts[2]), (4..5, "four\nlast".into()));
        assert_eq!(
            reverts[0].on.as_deref(),
            Some(new.as_bytes()),
            "the text the lines were counted in"
        );
        assert_eq!(difference.revert(3), None);
        // Applied from the last, each one to the text the one after left.
        let mut lines: Vec<String> = new.split_inclusive('\n').map(str::to_owned).collect();
        for revert in reverts.iter().rev() {
            lines.splice(revert.lines.clone(), [revert.text.clone()]);
        }
        assert_eq!(lines.concat(), old);
    }

    /// GIT-2 (step 6): the new side with the chosen groups only.
    #[test]
    fn git2_the_chosen_groups_only() {
        use Takes::{All, Nothing};

        let old = "a\nb\nc\nd\n";
        let new = "A\nb\nc\nD\ne\n";
        let difference = difference(old, new);
        assert_eq!(ranges(&difference), [(0..1, 0..1), (3..4, 3..5)]);
        assert_eq!(difference.partial(&[All, Nothing]), b"A\nb\nc\nd\n");
        assert_eq!(difference.partial(&[Nothing, All]), b"a\nb\nc\nD\ne\n");
        assert_eq!(difference.partial(&[]), old.as_bytes());
        assert_eq!(difference.partial(&[All, All]), new.as_bytes());
    }

    /// GIT-3: "Show Diff" at a line goes to the group there, else to the next one, else to the last one.
    #[test]
    fn git3_the_group_at_a_line() {
        let difference = difference("a\nb\nc\nd\ne\n", "a\nB\nc\nd\nE\n");
        assert_eq!(difference.group_at(0), Some(0));
        assert_eq!(difference.group_at(1), Some(0));
        assert_eq!(difference.group_at(2), Some(1));
        assert_eq!(difference.group_at(4), Some(1));
        assert_eq!(difference.group_at(9), Some(1));
        let removed = self::difference("a\nb\nc\n", "a\nc\n");
        assert_eq!(removed.group_at(1), Some(0));
        assert_eq!(self::difference("a\n", "a\n").group_at(0), None);
    }

    /// UI-28: a line of the old side is found on the new one past the groups before it; a line of a group at the
    /// start of its group; a line past the end at the last line.
    #[test]
    fn ui28_a_line_of_the_old_side_on_the_new_one() {
        // Two lines come after `a`, `c` goes, `e` changes.
        let difference = difference("a\nb\nc\nd\ne\nf\n", "a\nx\ny\nb\nd\nE\nf\n");
        assert_eq!(
            ranges(&difference),
            [(1..1, 1..3), (2..3, 4..4), (4..5, 5..6)]
        );
        let on_new: Vec<usize> = (0..7).map(|line| difference.line_on_new(line)).collect();
        assert_eq!(on_new, [0, 3, 4, 4, 5, 6, 6]);
        assert_eq!(self::difference("a\n", "").line_on_new(0), 0);
    }
    /// GT-123: the selected lines in the last commit: the ones that did not change, and what a changed one was; new lines
    /// alone were nothing.
    #[test]
    fn g47_gt123_the_lines_of_the_document_in_the_last_commit() {
        // Two lines come after `a`, `c` goes, `e` changes.
        let difference = difference("a\nb\nc\nd\ne\nf\n", "a\nx\ny\nb\nd\nE\nf\n");
        let on_old = |lines| difference.lines_on_old(lines);
        assert_eq!(on_old(0..1), Some(0..1));
        assert_eq!(on_old(1..3), None);
        assert_eq!(on_old(2..4), Some(1..2));
        assert_eq!(
            on_old(3..5),
            Some(1..4),
            "with the one that went between them"
        );
        assert_eq!(on_old(5..6), Some(4..5));
        assert_eq!(on_old(6..7), Some(5..6));
        assert_eq!(on_old(0..7), Some(0..6));
    }
}

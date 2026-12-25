//! When the file of the set is written (REL-3, docs/decisions/0041, 0044, 0047): plain decisions with the time given to
//! them, so the tests need no clock. The set is looked at every [`INTERVAL`] while something happens; what changed is
//! written at the next look, the carets and the scroll of the tabs and the places of the history alone at most every
//! [`CARETS_INTERVAL`]; after a write that failed the next try waits a pause that doubles from one look to
//! [`LONGEST_PAUSE`] looks.

use std::time::Duration;

use webcyclone_core::api::text::Position;

use super::file::{self, Saved, TabPlace};

/// How often the projects are looked at, and so how late the file has what changed: the caret moves many times a second,
/// a write a second would be one for every step of the person. Two seconds lose little after a crash.
pub const INTERVAL: Duration = Duration::from_secs(2);

/// The carets and the scroll of the tabs alone are written at most this often: they change at every step of the person,
/// and every write makes a file and renames it onto the set. What else changes is written at the next look, with the
/// carets as they are then; so is everything when the program quits, and at the first look after it went behind other
/// applications.
pub const CARETS_INTERVAL: Duration = Duration::from_secs(60);

/// The longest pause between two tries of a write that fails, in looks of [`INTERVAL`]: a minute. A try costs a call of
/// the system, and a program that protects the machine may count the refused ones (docs/decisions/0047).
pub const LONGEST_PAUSE: u32 = 30;

/// What was written and what failed.
#[derive(Debug)]
pub(crate) struct Writer {
    /// What was written last, not to write the same again.
    written: Option<String>,
    /// The same without the carets and the scroll of the tabs, and when it was written.
    shape: Option<String>,
    written_at: Option<Duration>,
    /// The number of the last write, and the one of the newest that ended.
    number: u64,
    ended: u64,
    /// The last write failed: the next one is tried once.
    failing: bool,
    /// Not before this time after a failure, and how many looks the next pause has.
    not_before: Option<Duration>,
    pause: u32,
}

impl Default for Writer {
    fn default() -> Self {
        Self {
            written: None,
            shape: None,
            written_at: None,
            number: 0,
            ended: 0,
            failing: false,
            not_before: None,
            pause: 1,
        }
    }
}

/// What a look at the set gives.
#[derive(Debug, PartialEq)]
pub(crate) enum Next {
    /// The file says it already.
    Nothing,
    /// The number of the write and its text; `once`: the last one failed, or the program quits.
    Write {
        number: u64,
        text: String,
        once: bool,
    },
    /// Look again at this time.
    Later(Duration),
}

impl Writer {
    /// What to do about the set as it is `now`. `at_once`: the program quits or is behind other applications, which the
    /// carets do not wait for; `at_quit`: nor does it wait for the pause of a failure.
    pub(crate) fn look(
        &mut self,
        saved: Saved,
        now: Duration,
        at_once: bool,
        at_quit: bool,
    ) -> Next {
        let text = file::text(&saved);
        // At the end a write that is still on its way is done again: nobody waits for its thread.
        let is_on_its_way = self.ended < self.number;
        if self.written.as_deref() == Some(text.as_str()) && !(at_quit && is_on_its_way) {
            return Next::Nothing;
        }
        if let Some(not_before) = self.not_before
            && now < not_before
            && !at_quit
        {
            return Next::Later(not_before);
        }
        let shape = file::text(&without_carets(saved));
        let carets_only = self.shape.as_deref() == Some(shape.as_str());
        let carets_at = self.written_at.map(|at| at + CARETS_INTERVAL);
        if let Some(carets_at) = carets_at
            && carets_only
            && now < carets_at
            && !at_once
            && !at_quit
        {
            return Next::Later(carets_at);
        }
        self.written = Some(text.clone());
        self.shape = Some(shape);
        self.written_at = Some(now);
        self.number += 1;
        Next::Write {
            number: self.number,
            text,
            once: at_quit || self.failing,
        }
    }

    /// The last write failed: the next one is tried when the pause is over.
    pub(crate) fn tries_again(&self) -> bool {
        self.failing
    }

    /// The write with this number ended; only the newest one says how the file is. Whether the set is to be looked at
    /// again, at the time that is returned.
    pub(crate) fn ended(&mut self, number: u64, worked: bool, now: Duration) -> Option<Duration> {
        if number != self.number {
            return None;
        }
        self.ended = number;
        if worked {
            self.failing = false;
            self.not_before = None;
            self.pause = 1;
            return None;
        }
        // What is open is written again after the pause, the carets too.
        self.failing = true;
        self.written = None;
        self.shape = None;
        let not_before = now + INTERVAL * self.pause;
        self.not_before = Some(not_before);
        self.pause = (self.pause * 2).min(LONGEST_PAUSE);
        self.not_before
    }
}

/// The set without the carets and the scroll of the tabs: what it is about besides where the person looks.
fn without_carets(mut saved: Saved) -> Saved {
    for project in &mut saved.projects {
        let mut without = |tab: &mut TabPlace| {
            tab.caret = Position::new(0, 0);
            tab.scroll = (0., 0.);
        };
        project.tabs.tabs.iter_mut().for_each(&mut without);
        if let Some(splits) = &mut project.tabs.splits {
            splits.each(&mut without);
        }
        // The caret of the file in front goes with the person, and the others with the edits (N3).
        let history = &mut project.history;
        let recent = history.recent.iter_mut().map(|file| &mut file.caret);
        let ways = history.back.iter_mut().chain(&mut history.forward);
        let ways = ways.chain(&mut history.here).map(|at| &mut at.position);
        let spots = history.spots.iter_mut().map(|it| &mut it.place.position);
        for position in recent.chain(ways).chain(spots) {
            *position = Position::new(0, 0);
        }
    }
    saved
}

#[cfg(test)]
mod tests {
    use super::super::file::ProjectState;
    use super::*;
    use crate::editor::history::{KeptHistory, places::Place, recent::RecentFile, spots::Spot};

    fn saved(line: u32, tabs: usize) -> Saved {
        let mut state = ProjectState::new("/work/a".into());
        state.tabs.tabs = (0..tabs)
            .map(|at| TabPlace {
                path: format!("{at}.ts"),
                caret: Position::new(line, 0),
                scroll: (0., 0.),
                is_pinned: false,
            })
            .collect();
        Saved {
            open: vec!["/work/a".into()],
            active: None,
            projects: vec![state],
            ..Saved::default()
        }
    }

    fn at(seconds: u64) -> Duration {
        Duration::from_secs(seconds)
    }

    fn number(next: &Next) -> Option<(u64, bool)> {
        match next {
            Next::Write { number, once, .. } => Some((*number, *once)),
            _ => None,
        }
    }

    /// REL-3 (docs/decisions/0047): what changed is written at the next look, the same is not written again, the carets
    /// alone once a minute — at once when the program goes behind others or quits.
    #[test]
    fn rs3_rel3_the_carets_alone_are_written_once_a_minute() {
        let mut writer = Writer::default();
        let next = writer.look(saved(0, 1), at(0), false, false);
        assert_eq!(number(&next), Some((1, false)));
        assert_eq!(writer.look(saved(0, 1), at(2), false, false), Next::Nothing);
        // The caret moved: at the end of the minute.
        let later = writer.look(saved(1, 1), at(4), false, false);
        assert_eq!(later, Next::Later(at(60)));
        let next = writer.look(saved(1, 1), at(60), false, false);
        assert_eq!(number(&next), Some((2, false)));
        // A tab came: at the next look, with the caret.
        let next = writer.look(saved(2, 2), at(62), false, false);
        assert_eq!(number(&next), Some((3, false)));
        // Behind other applications, and at the end.
        let next = writer.look(saved(3, 2), at(64), true, false);
        assert_eq!(number(&next), Some((4, false)));
        let next = writer.look(saved(4, 2), at(66), false, true);
        assert_eq!(number(&next), Some((5, true)), "once at the end");
    }

    /// N3 (docs/decisions/0185): the places of Recent Files, of Back and Forward wait as the carets do; a new one is
    /// written at the next look.
    #[test]
    fn n3_rel3_the_places_of_the_history_are_written_with_the_carets() {
        let at = |line| Place::new("a.ts", Position::new(line, 0));
        let recent = |line| RecentFile {
            path: "a.ts".into(),
            caret: Position::new(line, 0),
            is_edited: false,
        };
        let spot = |line| Spot {
            place: at(line),
            is_edited: false,
        };
        let with = |history: KeptHistory| {
            let mut saved = saved(0, 1);
            saved.projects[0].history = history;
            saved
        };
        let history = |[file, back, forward, spots, here]: [u32; 5]| KeptHistory {
            recent: vec![recent(file)],
            back: vec![at(back)],
            forward: vec![at(forward)],
            spots: vec![spot(spots)],
            here: Some(at(here)),
        };
        let second = Duration::from_secs(1);
        for moved in 0..5 {
            let mut writer = Writer::default();
            writer.look(with(history([1; 5])), second, false, false);
            let mut lines = [1; 5];
            lines[moved] = 2;
            let next = writer.look(with(history(lines)), second * 3, false, false);
            assert_eq!(next, Next::Later(second + CARETS_INTERVAL), "{moved}");
            let mut one_more = history(lines);
            one_more.back.push(at(9));
            let next = writer.look(with(one_more), second * 5, false, false);
            assert_eq!(number(&next), Some((2, false)), "{moved}");
        }
    }

    /// REL-3 (docs/decisions/0044, 0047): after a write that failed the next one waits for a pause that doubles up to a
    /// minute; the end of the program does not wait; a write that works starts anew; an old write says nothing.
    #[test]
    fn rs3_rel3_a_write_that_fails_is_tried_again_after_a_pause_that_grows() {
        let mut writer = Writer::default();
        let mut now = 0;
        let mut pauses = Vec::new();
        for _ in 0..7 {
            let next = writer.look(saved(0, 1), at(now), false, false);
            let (write, once) = number(&next).expect("a write");
            assert_eq!(once, write > 1, "after a failure once");
            let again = writer.ended(write, false, at(now)).unwrap();
            pauses.push(again.as_secs() - now);
            // Nothing before the pause is over, whatever changed.
            let next = writer.look(saved(5, 3), again - at(1), true, false);
            assert_eq!(next, Next::Later(again));
            now = again.as_secs();
        }
        assert_eq!(pauses, [2, 4, 8, 16, 32, 60, 60]);
        let next = writer.look(saved(0, 1), at(now), false, false);
        let (write, _) = number(&next).unwrap();
        assert_eq!(writer.ended(write - 1, true, at(now)), None);
        assert!(writer.failing, "an older write says nothing");
        writer.ended(write, false, at(now));
        let next = writer.look(saved(0, 1), at(now), false, true);
        let (write, _) = number(&next).expect("the end does not wait");
        assert_eq!(writer.ended(write, true, at(now)), None);
        let next = writer.look(saved(0, 2), at(now), false, false);
        assert_eq!(number(&next), Some((write + 1, false)), "it works again");
    }
}

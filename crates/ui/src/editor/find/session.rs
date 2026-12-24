//! The search in the text of one tab (E13, E14, E34), without a window: what is searched for, what was found, and what the
//! commands do with it.
//!
//! The text is searched on a thread of the core, with the text of that moment (AR-4): [`Session::next_job`] says what
//! there is to search, [`Job::run`] searches, [`Session::heard`] takes the answer. An answer is about one text and one
//! query. What needs the matches of the text as it is now waits for them ([`Session::ask`]); what is drawn meanwhile are
//! the matches of the last search, moved with the edits.

use std::{
    ops::Range,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

use super::query::{BadExpression, Matcher, Moved, Query, next_match, number_of, previous_match};

/// What a command asked for that needs the matches of the text as it is now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pending {
    /// The query was typed: the first match at or after the place the search began at.
    Typed,
    Next,
    Previous,
    /// Replace: the selected match, then the next one is selected; without a selected match the next one is.
    Replace,
    ReplaceAll,
    /// Add Selection for Next Occurrence: the next match is selected too.
    AddNext,
    /// Exclude: Replace All leaves the selected match alone, or takes it again; the next one is selected.
    Exclude,
    /// Select All Occurrences of the panel: a caret at each match.
    SelectAll,
}

/// What is to be done with the text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Act {
    /// Nothing is selected any more, the caret goes there.
    Caret(usize),
    Select(Range<usize>),
    /// One more selection, the primary one now.
    Add(Range<usize>),
    /// The first one is the primary selection.
    SelectAll(Vec<Range<usize>>),
    /// The edits in the order of the text, as one step of undo.
    Replace(Vec<(Range<usize>, String)>),
}

/// What the panel says of the number of matches.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Counter {
    /// Nothing is searched for, or it is not known yet.
    Nothing,
    /// The expression cannot be read.
    Wrong,
    Count(usize),
    /// The number of the selected match, from 1, and of all of them.
    Of(usize, usize),
}

/// A match to draw.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Shown {
    pub range: Range<usize>,
    pub is_selected: bool,
    pub is_excluded: bool,
}

/// What a search is about.
#[derive(Clone, Debug)]
struct About {
    query: Query,
    scopes: Vec<Range<usize>>,
    text: Arc<str>,
}

impl About {
    fn is(&self, query: &Query, scopes: &[Range<usize>], text: &Arc<str>) -> bool {
        self.query == *query && self.scopes == scopes && Arc::ptr_eq(&self.text, text)
    }
}

/// A search that runs apart from the window.
pub struct Job {
    about: About,
    matcher: Matcher,
    cancelled: Arc<AtomicBool>,
}

/// The matches of one text.
#[derive(Debug)]
pub struct Found {
    about: About,
    matches: Vec<Range<usize>>,
}

impl Job {
    /// `None` when a newer search took its place.
    pub fn run(self) -> Option<Found> {
        let Self {
            about,
            matcher,
            cancelled,
        } = self;
        let matches = matcher.find_all(&about.text, &about.scopes, &cancelled)?;
        Some(Found { about, matches })
    }
}

/// The search of one tab.
#[derive(Default)]
pub struct Session {
    query: Query,
    /// What searches for the query; `None` when there is nothing to search for.
    matcher: Option<Matcher>,
    /// Why the query cannot be searched for.
    wrong: Option<BadExpression>,
    /// Searched within these parts of the text only; everywhere when there are none.
    scopes: Vec<Range<usize>>,
    /// The text the places of `scopes` and `excluded` are of.
    text: Option<Arc<str>>,
    /// Where the search began: typing the query looks from there each time.
    from: usize,
    found: Option<Found>,
    /// What became of the text since it was searched.
    moved: Moved,
    running: Option<(About, Arc<AtomicBool>)>,
    pending: Option<Pending>,
    /// The matches Replace All leaves alone, in the order of the text.
    excluded: Vec<Range<usize>>,
    /// The case of a match is kept in its replacement.
    pub preserve_case: bool,
}

impl Session {
    pub fn query(&self) -> &Query {
        &self.query
    }

    /// Searches for something else: the matches that were left alone are of the query before.
    pub fn set_query(&mut self, query: Query) {
        if self.query == query {
            return;
        }
        (self.matcher, self.wrong) = match query.matcher() {
            Ok(matcher) => (matcher, None),
            Err(wrong) => (None, Some(wrong)),
        };
        self.query = query;
        self.excluded.clear();
        self.found = None;
    }

    /// What is wrong with the expression that is searched for.
    pub fn wrong(&self) -> Option<&str> {
        self.wrong.as_ref().map(|wrong| wrong.0.as_str())
    }

    /// Whether `new` says nothing as a replacement of the expression: it has a group that is not there.
    pub fn is_wrong_replacement(&self, new: &str) -> bool {
        let matcher = self.matcher.as_ref();
        matcher.is_some_and(|matcher| matcher.read(new).is_err())
    }

    pub fn is_in_selection(&self) -> bool {
        !self.scopes.is_empty()
    }

    /// Search in Selection Only: within these parts of `text`, or everywhere without one that has a text.
    pub fn set_scopes(&mut self, mut scopes: Vec<Range<usize>>, text: &Arc<str>) {
        self.follow(text);
        scopes.retain(|scope| !scope.is_empty());
        scopes.sort_unstable_by_key(|scope| scope.start);
        if self.scopes != scopes {
            self.scopes = scopes;
            self.found = None;
        }
    }

    pub fn scopes(&self) -> &[Range<usize>] {
        &self.scopes
    }

    /// The place the typed query is looked for from: where the caret was when the panel opened, or the match the person
    /// went to since.
    pub fn begin_at(&mut self, offset: usize) {
        self.from = offset;
    }

    /// The panel closed: nothing runs and nothing waits; the query stays for Find Next.
    pub fn end(&mut self) {
        self.cancel();
        self.pending = None;
        self.scopes.clear();
        self.excluded.clear();
        self.found = None;
    }

    fn cancel(&mut self) {
        if let Some((_, cancelled)) = self.running.take() {
            cancelled.store(true, Ordering::Relaxed);
        }
    }

    /// Whether an answer is on its way or something waits for one.
    pub fn is_searching(&self) -> bool {
        self.running.is_some() || self.pending.is_some()
    }

    /// Whether a command waits for the matches.
    pub fn is_awaited(&self) -> bool {
        self.pending.is_some()
    }

    /// The text may be another one: what is known by places moves with the edits.
    pub fn follow(&mut self, text: &Arc<str>) {
        let Some(before) = self.text.replace(text.clone()) else {
            return;
        };
        if Arc::ptr_eq(&before, text) {
            return;
        }
        let moved = Moved::between(&before, text);
        for scope in &mut self.scopes {
            // One whose text is gone stays, with nothing in it: the search does not go everywhere by itself.
            *scope = moved.part(scope);
        }
        self.excluded = std::mem::take(&mut self.excluded)
            .iter()
            .filter_map(|range| moved.place(range))
            .collect();
        self.from = moved.part(&(self.from..self.from)).start.min(text.len());
        if let Some(found) = &self.found {
            self.moved = Moved::between(&found.about.text, text);
        }
    }

    /// The search there is to run now: `None` when the matches of `text` are known or being looked for, or there is
    /// nothing to look for. The search before is cancelled.
    pub fn next_job(&mut self, text: &Arc<str>) -> Option<Job> {
        self.follow(text);
        let is_this = |about: &About| about.is(&self.query, &self.scopes, text);
        let is_found = self
            .found
            .as_ref()
            .is_some_and(|found| is_this(&found.about));
        let is_running = self
            .running
            .as_ref()
            .is_some_and(|(about, _)| is_this(about));
        if is_found || is_running {
            return None;
        }
        self.cancel();
        let Some(matcher) = self.matcher.clone() else {
            self.found = None;
            return None;
        };
        let about = About {
            query: self.query.clone(),
            scopes: self.scopes.clone(),
            text: text.clone(),
        };
        let cancelled = Arc::new(AtomicBool::new(false));
        self.running = Some((about.clone(), cancelled.clone()));
        Some(Job {
            about,
            matcher,
            cancelled,
        })
    }

    /// The answer of a search. One that is about another query is dropped.
    pub fn heard(&mut self, found: Found) {
        let About {
            query,
            scopes,
            text,
        } = &found.about;
        let is_awaited = self
            .running
            .as_ref()
            .is_some_and(|(about, _)| about.is(query, scopes, text));
        if !is_awaited {
            return;
        }
        self.running = None;
        self.moved = match &self.text {
            Some(now) if !Arc::ptr_eq(now, text) => Moved::between(text, now),
            _ => Moved::default(),
        };
        self.found = Some(found);
    }

    /// The matches of `text`, if they are known.
    pub fn matches(&self, text: &Arc<str>) -> Option<&[Range<usize>]> {
        let found = self.found.as_ref()?;
        let is_this = found.about.is(&self.query, &self.scopes, text);
        is_this.then_some(found.matches.as_slice())
    }

    /// Nothing is asked for any more; what was found stays.
    pub fn forget(&mut self) {
        self.pending = None;
    }

    /// Asks for something that [`Self::act`] does as soon as the matches of the text are known.
    pub fn ask(&mut self, pending: Pending) {
        self.pending = Some(pending);
    }

    /// Does what was asked, when the matches of `text` are known. `selected` is the primary selection, `new` the text of
    /// the replacement.
    pub fn act(&mut self, text: &Arc<str>, selected: Range<usize>, new: &str) -> Option<Act> {
        let pending = self.pending?;
        if self.matcher.is_none() {
            self.pending = None;
            // The query was deleted, or it is an expression that is not written to its end: back to where the search began.
            return (pending == Pending::Typed && !selected.is_empty())
                .then_some(Act::Caret(self.from));
        }
        self.matches(text)?;
        self.pending = None;
        let matches = self.found.as_ref()?.matches.as_slice();
        let number = number_of(matches, &selected);
        let matcher = self.matcher.as_ref()?;
        let count = matches.len();
        // By the number and not by the end of the match: one of `$` ends where it begins.
        let next = || {
            let next = match number {
                Some(number) => Some((number + 1) % count),
                None => next_match(matches, selected.start),
            };
            next.map(|number| matches[number].clone())
        };
        let previous = || {
            let previous = match number {
                Some(number) => Some((number + count - 1) % count),
                None => previous_match(matches, selected.start),
            };
            previous.map(|number| matches[number].clone())
        };
        let went_to = |place: Option<Range<usize>>| place.map(Act::Select);
        let act = match pending {
            Pending::Typed => match next_match(matches, self.from) {
                Some(number) => Some(Act::Select(matches[number].clone())),
                None => (!selected.is_empty()).then_some(Act::Caret(self.from)),
            },
            Pending::Next => went_to(next()),
            Pending::AddNext if number.is_some() => next().map(Act::Add),
            Pending::AddNext => went_to(next()),
            Pending::Previous => went_to(previous()),
            Pending::Exclude => {
                if number.is_some() {
                    let next = next();
                    match self
                        .excluded
                        .binary_search_by_key(&selected.start, |range| range.start)
                    {
                        Ok(at) => drop(self.excluded.remove(at)),
                        Err(at) => self.excluded.insert(at, selected),
                    }
                    went_to(next)
                } else {
                    went_to(next())
                }
            }
            Pending::Replace if number.is_some() => {
                let new = matcher.read(new).ok()?;
                let keeps = self.preserve_case;
                let new = matcher.replacement(text, &self.scopes, &selected, &new, keeps);
                // The next match is looked for in the text after it, from the end of what is new.
                self.pending = Some(Pending::Next);
                Some(Act::Replace(vec![(selected, new)]))
            }
            Pending::Replace => went_to(next()),
            Pending::ReplaceAll => {
                let new = matcher.read(new).ok()?;
                let is_taken = |range: &&Range<usize>| {
                    let found = self
                        .excluded
                        .binary_search_by_key(&range.start, |range| range.start);
                    found.is_err()
                };
                let edits: Vec<_> = matches
                    .iter()
                    .filter(is_taken)
                    .map(|range| {
                        let keeps = self.preserve_case;
                        let new = matcher.replacement(text, &self.scopes, range, &new, keeps);
                        (range.clone(), new)
                    })
                    .collect();
                (!edits.is_empty()).then_some(Act::Replace(edits))
            }
            Pending::SelectAll => {
                let first = number.or_else(|| next_match(matches, selected.start));
                first.map(|first| {
                    let mut all = vec![matches[first].clone()];
                    all.extend_from_slice(&matches[..first]);
                    all.extend_from_slice(&matches[first + 1..]);
                    Act::SelectAll(all)
                })
            }
        };
        if let (Some(Act::Select(range)), true) = (&act, pending != Pending::Typed) {
            self.from = range.start;
        }
        act
    }

    /// What the counter says; the last known count while a search runs.
    pub fn counter(&self, selected: &Range<usize>) -> Counter {
        if self.wrong.is_some() {
            return Counter::Wrong;
        }
        let Some(found) = self.found.as_ref() else {
            return Counter::Nothing;
        };
        let count = found.matches.len();
        let number = found
            .matches
            .partition_point(|range| match self.moved.place(range) {
                Some(place) => place.start < selected.start,
                None => range.start < selected.start,
            });
        let is_selected = found
            .matches
            .get(number)
            .and_then(|range| self.moved.place(range))
            .is_some_and(|place| place == *selected);
        match is_selected {
            true => Counter::Of(number + 1, count),
            false => Counter::Count(count),
        }
    }

    /// Whether Replace All leaves the match alone.
    pub fn is_excluded(&self, range: &Range<usize>) -> bool {
        number_of(&self.excluded, range).is_some()
    }

    /// The matches within the bytes `seen` of the text now.
    pub fn shown(&self, seen: &Range<usize>, selected: &Range<usize>) -> Vec<Shown> {
        let Some(found) = self.found.as_ref() else {
            return Vec::new();
        };
        let places = self.moved.within(&found.matches, seen).into_iter();
        let shown = places.map(|range| Shown {
            is_selected: range == *selected,
            is_excluded: self.is_excluded(&range),
            range,
        });
        shown.collect()
    }
}

/// The queries, or the replacements, the person used: the last one first.
#[derive(Debug, Default)]
pub struct Used(Vec<String>);

/// How many of them are kept.
const KEPT: usize = 30;

impl Used {
    pub fn add(&mut self, text: &str) {
        if text.is_empty() || self.0.first().is_some_and(|last| last == text) {
            return;
        }
        self.0.retain(|used| used != text);
        self.0.insert(0, text.to_owned());
        self.0.truncate(KEPT);
    }

    pub fn all(&self) -> &[String] {
        &self.0
    }
}

#[cfg(test)]
// Single ranges are what is found.
#[allow(clippy::single_range_in_vec_init)]
mod tests {
    use super::*;

    /// A text, its selection and the search of it: what the window does with them, at once.
    struct Page {
        text: Arc<str>,
        selected: Range<usize>,
        session: Session,
        new: String,
    }

    impl Page {
        fn new(text: &str, query: &str) -> Self {
            let mut page = Self {
                text: Arc::from(text),
                selected: 0..0,
                session: Session::default(),
                new: String::new(),
            };
            page.session.set_query(Query {
                text: query.into(),
                ..Query::default()
            });
            page
        }

        /// Runs the search there is to run, and does what waits for it.
        fn settle(&mut self) {
            for _ in 0..4 {
                if let Some(job) = self.session.next_job(&self.text) {
                    self.session.heard(job.run().unwrap());
                }
                let act = self
                    .session
                    .act(&self.text, self.selected.clone(), &self.new);
                match act {
                    None => {}
                    Some(Act::Caret(at)) => self.selected = at..at,
                    Some(Act::Select(range) | Act::Add(range)) => self.selected = range,
                    Some(Act::SelectAll(all)) => self.selected = all[0].clone(),
                    Some(Act::Replace(edits)) => {
                        let mut text = self.text.to_string();
                        for (range, new) in edits.iter().rev() {
                            text.replace_range(range.clone(), new);
                        }
                        let (range, new) = &edits[0];
                        let end = range.start + new.len();
                        self.selected = end..end;
                        self.text = Arc::from(text);
                    }
                }
            }
        }

        fn ask(&mut self, pending: Pending) -> Range<usize> {
            self.session.ask(pending);
            self.settle();
            self.selected.clone()
        }

        fn counter(&self) -> Counter {
            self.session.counter(&self.selected)
        }
    }

    /// ED-3, E13: next and previous go round the text; the counter says which match is selected.
    #[test]
    fn e13_ed3_next_and_previous_select_the_matches_round_the_text() {
        let mut page = Page::new("ab x ab x ab", "ab");
        page.settle();
        assert_eq!(page.counter(), Counter::Count(3));
        assert_eq!(page.ask(Pending::Next), 0..2, "the one at the caret");
        assert_eq!(page.counter(), Counter::Of(1, 3));
        assert_eq!(page.ask(Pending::Next), 5..7);
        assert_eq!(page.ask(Pending::Next), 10..12);
        assert_eq!(page.counter(), Counter::Of(3, 3));
        assert_eq!(page.ask(Pending::Next), 0..2);
        assert_eq!(page.ask(Pending::Previous), 10..12);
        assert_eq!(page.ask(Pending::Previous), 5..7);
    }

    /// E13: the typed query is looked for from where the search began, not from the match of the letters before; a query
    /// that is nowhere, or deleted, gives the place back.
    #[test]
    fn e13_typing_goes_to_the_first_match_after_the_place_of_the_caret() {
        let mut page = Page::new("abc . abd abc abd", "a");
        page.selected = 4..4;
        page.session.begin_at(4);
        assert_eq!(page.ask(Pending::Typed), 6..7);
        let mut typed = |query: &str| {
            page.session.set_query(Query::exact(query, false));
            page.ask(Pending::Typed)
        };
        assert_eq!(typed("abc"), 10..13);
        assert_eq!(typed("ab"), 6..8);
        assert_eq!(typed("abx"), 4..4);
        assert_eq!(typed("abd"), 6..9);
        assert_eq!(typed(""), 4..4);
        // After Find Next the search goes on from there.
        typed("abd");
        assert_eq!(page.ask(Pending::Next), 14..17);
        page.session.set_query(Query::exact("ab", false));
        assert_eq!(page.ask(Pending::Typed), 14..16);
    }

    /// E13, AR-4: one search runs for a text and a query; a new query cancels it, and a late answer is dropped.
    #[test]
    fn e13_ar4_a_new_search_cancels_the_one_before() {
        let mut page = Page::new("ab abc", "ab");
        let text = page.text.clone();
        let first = page.session.next_job(&text).unwrap();
        assert!(page.session.next_job(&text).is_none(), "it runs already");
        page.session.set_query(Query::exact("abc", false));
        let second = page.session.next_job(&text).unwrap();
        assert!(first.cancelled.load(Ordering::Relaxed));
        first.cancelled.store(false, Ordering::Relaxed);
        page.session.heard(first.run().unwrap());
        assert_eq!(page.session.matches(&text), None, "of another query");
        assert_eq!(page.counter(), Counter::Nothing);
        page.session.heard(second.run().unwrap());
        assert_eq!(page.session.matches(&text), Some([3..6].as_slice()));
        assert!(page.session.next_job(&text).is_none(), "known already");
        // The same text of another version is searched again.
        let other: Arc<str> = Arc::from(&*text);
        assert!(page.session.next_job(&other).is_some());
        page.session.end();
        assert!(!page.session.is_searching());
    }

    /// E13: until a changed text is searched again its matches are drawn where they are now, and commands wait.
    #[test]
    fn e13_the_matches_go_with_the_text_until_it_is_searched_again() {
        let mut page = Page::new("ab ab ab", "ab");
        page.ask(Pending::Next);
        page.text = Arc::from("ab ab-- ab");
        page.session.follow(&page.text.clone());
        let shown = |page: &Page, seen: Range<usize>| {
            let shown = page.session.shown(&seen, &page.selected).into_iter();
            shown
                .map(|shown| (shown.range, shown.is_selected))
                .collect()
        };
        let all: Vec<_> = shown(&page, 0..10);
        assert_eq!(all, [(0..2, true), (3..5, false), (8..10, false)]);
        let seen: Vec<_> = shown(&page, 6..10);
        assert_eq!(seen, [(8..10, false)], "only what is seen");
        assert_eq!(page.counter(), Counter::Of(1, 3));
        page.session.ask(Pending::Next);
        let text = page.text.clone();
        assert_eq!(page.session.act(&text, 0..2, ""), None, "not known yet");
        page.settle();
        assert_eq!(page.selected, 3..5);
    }

    /// ED-3, E14: Replace replaces the selected match and goes to the next one, past what is new; without a selected match
    /// it only goes there.
    #[test]
    fn e14_ed3_replace_goes_from_match_to_match() {
        let mut page = Page::new("ab ab ab", "ab");
        page.new = "abab".into();
        assert_eq!(page.ask(Pending::Replace), 0..2, "selected first");
        assert_eq!(&*page.text, "ab ab ab");
        assert_eq!(page.ask(Pending::Replace), 5..7);
        assert_eq!(&*page.text, "abab ab ab");
        page.ask(Pending::Replace);
        assert_eq!(&*page.text, "abab abab ab");
    }

    /// E14: Replace All leaves the excluded matches alone, in the case of each match when asked; Exclude again takes a
    /// match back.
    #[test]
    fn e14_replace_all_leaves_the_excluded_matches_alone() {
        let mut page = Page::new("user User USER user", "user");
        page.new = "client".into();
        page.session.preserve_case = true;
        page.ask(Pending::Next);
        assert_eq!(page.ask(Pending::Exclude), 5..9, "goes to the next one");
        assert_eq!(page.ask(Pending::Exclude), 10..14);
        page.ask(Pending::Previous);
        assert_eq!(page.ask(Pending::Exclude), 10..14, "taken back");
        let excluded: Vec<_> = page
            .session
            .shown(&(0..19), &page.selected)
            .iter()
            .map(|shown| shown.is_excluded)
            .collect();
        assert_eq!(excluded, [true, false, false, false]);
        // The excluded match goes with the text.
        page.text = Arc::from("- user User USER user");
        page.ask(Pending::ReplaceAll);
        assert_eq!(&*page.text, "- user Client CLIENT client");
        // Another query has no excluded matches.
        page.session.set_query(Query::exact("user", false));
        page.ask(Pending::ReplaceAll);
        assert_eq!(&*page.text, "- client Client CLIENT client");
    }

    /// E34: only the selected parts are searched and replaced in, and they go with the edits.
    #[test]
    fn e34_the_search_stays_in_the_selection() {
        let mut page = Page::new("ab ab ab ab", "ab");
        page.new = "x".into();
        let text = page.text.clone();
        page.session.set_scopes(vec![6..8, 3..5, 9..9], &text);
        page.settle();
        assert!(page.session.is_in_selection());
        assert_eq!(page.counter(), Counter::Count(2));
        page.text = Arc::from("- ab ab ab ab");
        page.ask(Pending::ReplaceAll);
        assert_eq!(&*page.text, "- ab x x ab");
        let text = page.text.clone();
        page.session.set_scopes(Vec::new(), &text);
        page.settle();
        assert_eq!(page.counter(), Counter::Count(2), "everywhere again");
        page.session.set_scopes(vec![3..3], &text);
        assert!(!page.session.is_in_selection(), "nothing is selected");
    }

    /// E34: when the text that is searched in is deleted, nothing is found and nothing else is replaced.
    #[test]
    fn e34_a_deleted_selection_does_not_become_the_whole_text() {
        let mut page = Page::new("ab ab ab", "ab");
        page.new = "x".into();
        let text = page.text.clone();
        page.session.set_scopes(vec![3..5], &text);
        page.settle();
        page.text = Arc::from("ab  ab");
        page.ask(Pending::ReplaceAll);
        assert_eq!(&*page.text, "ab  ab");
        assert!(page.session.is_in_selection());
        assert_eq!(page.counter(), Counter::Count(0));
    }

    /// E34: a caret at each match, the selected one first.
    #[test]
    fn e34_every_match_is_selected_at_once() {
        let mut page = Page::new("ab ab ab", "ab");
        page.settle();
        page.session.ask(Pending::SelectAll);
        let text = page.text.clone();
        let act = page.session.act(&text, 3..5, "");
        assert_eq!(act, Some(Act::SelectAll(vec![3..5, 0..2, 6..8])));
        page.session.ask(Pending::SelectAll);
        let act = page.session.act(&text, 5..5, "");
        assert_eq!(act, Some(Act::SelectAll(vec![6..8, 0..2, 3..5])));
    }

    /// E11, E34: the next match is added to the ones that are selected; when none is, it is selected as Find Next does.
    #[test]
    fn e34_the_next_match_is_selected_besides() {
        let mut page = Page::new("ab ab ab", "ab");
        page.settle();
        let text = page.text.clone();
        let mut add = |selected: Range<usize>| {
            page.session.ask(Pending::AddNext);
            page.session.act(&text, selected, "")
        };
        assert_eq!(add(3..5), Some(Act::Add(6..8)));
        assert_eq!(add(6..8), Some(Act::Add(0..2)), "round the text");
        assert_eq!(add(1..1), Some(Act::Select(3..5)));
    }

    fn expression(page: &mut Page, text: &str) {
        page.session.set_query(Query {
            text: text.into(),
            is_regex: true,
            ..Query::default()
        });
        page.settle();
    }

    /// E13, ED-69: from one end of a line to the next one and back, though the match has nothing in it; the end that was
    /// written after is not taken again.
    #[test]
    fn e13_ed69_the_ends_of_lines_are_gone_through_and_replaced() {
        let mut page = Page::new("a\nb\nc", "x");
        expression(&mut page, "$");
        assert_eq!(page.ask(Pending::Next), 1..1);
        assert_eq!(page.counter(), Counter::Of(1, 3));
        assert_eq!(page.ask(Pending::Next), 3..3);
        assert_eq!(page.ask(Pending::Previous), 1..1);
        assert_eq!(page.ask(Pending::Previous), 5..5, "round the text");
        assert_eq!(page.ask(Pending::Next), 1..1);
        page.new = ";".into();
        assert_eq!(page.ask(Pending::Replace), 4..4);
        assert_eq!(&*page.text, "a;\nb\nc");
        page.ask(Pending::ReplaceAll);
        assert_eq!(&*page.text, "a;;\nb;\nc;");
    }

    /// E14, ED-71: a replacement with a group that is not there changes nothing, and waits for nothing.
    #[test]
    fn e14_ed71_a_wrong_replacement_changes_nothing() {
        let mut page = Page::new("ab ab", "x");
        expression(&mut page, "(a)b");
        for (new, is_wrong) in [("$2", true), ("$1", false)] {
            assert_eq!(page.session.is_wrong_replacement(new), is_wrong, "{new}");
        }
        page.ask(Pending::Next);
        page.new = "$2".into();
        page.ask(Pending::Replace);
        assert!(!page.session.is_awaited());
        page.ask(Pending::ReplaceAll);
        assert_eq!(&*page.text, "ab ab");
        page.new = r"\U$1".into();
        page.ask(Pending::ReplaceAll);
        assert_eq!(&*page.text, "A A");
    }

    /// E14, ED-70, ED-72: one match and all of them are replaced in their case, and by their groups within the selection
    /// that is searched in.
    #[test]
    fn e14_a_replacement_is_about_the_match_as_it_was_found() {
        let mut page = Page::new("Ab ab ab", "ab");
        page.session.preserve_case = true;
        page.new = "cd".into();
        page.settle();
        page.ask(Pending::Next);
        page.ask(Pending::Replace);
        assert_eq!(&*page.text, "Cd ab ab");
        page.session.preserve_case = false;
        expression(&mut page, "(a.*)");
        let text = page.text.clone();
        page.session.set_scopes(vec![3..5], &text);
        page.new = "<$1>".into();
        page.ask(Pending::ReplaceAll);
        assert_eq!(&*page.text, "Cd <ab> ab");
    }

    /// E13, ED-69: an expression that is not written to its end finds nothing, says why and takes the caret back; the next
    /// one is searched for as ever.
    #[test]
    fn e13_ed69_an_unfinished_expression_finds_nothing() {
        let mut page = Page::new("ab (ab", "x");
        expression(&mut page, "a");
        assert_eq!(page.ask(Pending::Typed), 0..1);
        assert_eq!(page.session.wrong(), None);
        expression(&mut page, "a(");
        assert_eq!(page.ask(Pending::Typed), 0..0);
        assert_eq!(page.counter(), Counter::Wrong);
        assert_eq!(page.session.wrong(), Some("unclosed group"));
        assert!(!page.session.is_wrong_replacement("$9"));
        assert!(!page.session.is_searching());
        expression(&mut page, r"\(a");
        assert_eq!(page.ask(Pending::Typed), 3..5);
        assert_eq!(page.counter(), Counter::Of(1, 1));
    }

    /// E34: the last query is the first one of the history, once; the oldest ones go.
    #[test]
    fn e34_the_history_has_each_query_once() {
        let mut used = Used::default();
        for query in ["a", "b", "", "a", "a"] {
            used.add(query);
        }
        assert_eq!(used.all(), ["a", "b"]);
        for number in 0..KEPT {
            used.add(&number.to_string());
        }
        assert_eq!(used.all().len(), KEPT);
        assert_eq!(used.all()[0], (KEPT - 1).to_string());
    }

    /// E13, E26: what was asked for before the person went to another split is not done behind them.
    #[test]
    fn e13_what_is_forgotten_is_not_done() {
        let mut page = Page::new("ab ab", "ab");
        page.session.ask(Pending::Next);
        page.session.forget();
        page.settle();
        assert_eq!(page.selected, 0..0);
        assert_eq!(page.session.matches(&page.text).map(<[_]>::len), Some(2));
    }
}

//! The usages of a name once more (N6): asked from the place where the person asked before, without the caret there. The
//! file has to be open: a server of a language answers only about the texts it was given.

use webcyclone_core::{
    Answer, Calls, Request,
    api::{
        documents::Document,
        errors::ApiError,
        languages::{Location, Target},
        text::{Position, Range},
    },
};

use super::{Found, What, options::Options};
use crate::{
    bell::{Inbox, answer_of},
    editor::{
        language::{self, completion::is_part_of_a_name, tools},
        tab::Tab,
        text,
    },
    window::State,
};

/// How the usages of a search are asked for again.
pub enum Again {
    /// The answer comes to the window of the project.
    Asked(Inbox<Found>),
    /// The file is not open: it has to be opened first.
    NotOpen,
    /// The name is not in the file any more.
    Gone,
}

/// Where the name is now: the word of the place where it was, or the nearest one of the same name. The text may have
/// changed since.
fn nearest(text: &str, name: &str, was: usize) -> Option<usize> {
    let is_word = |at: usize| {
        let before = text[..at].chars().next_back();
        let after = text[at + name.len()..].chars().next();
        let is_open = |sign: Option<char>| !sign.is_some_and(is_part_of_a_name);
        is_open(before) && is_open(after)
    };
    let words = text.match_indices(name).map(|(at, _)| at);
    let words = words.filter(|at| !name.is_empty() && is_word(*at));
    words.min_by_key(|at| match was < *at {
        true => at - was,
        // Within the word it is at the place itself.
        false => (was - at).saturating_sub(name.len()),
    })
}

/// Where to ask in the open file.
fn place_in(tab: &Tab, name: &str, at: &Location) -> Option<Position> {
    let was = text::offset(&tab.snapshot, at.range.start);
    let now = nearest(&tab.snapshot, name, was)?;
    Some(text::position(&tab.snapshot, now))
}

/// Moves a place in a name to its beginning, if its file is open: the same name is one search wherever the caret was.
pub fn to_the_beginning(s: &State, name: &str, at: &mut Location) {
    let open = s.editor.named(&at.path);
    if let Some(start) = open.and_then(|tab| place_in(tab, name, at)) {
        at.range = Range::new(start, start);
    }
}

/// The name at the caret of the text in front, and where it begins.
pub fn name_at_the_caret(s: &State) -> Option<(String, Location)> {
    let tab = s.editor.front()?;
    let content = &tab.snapshot;
    let caret = content.floor_char_boundary(tab.edit.focus);
    let word = language::word_start(content, caret)..language::word_end(content, caret);
    let at = super::caret(&tab.name, text::position(content, word.start));
    let name = &content[word];
    let is_a_name = name.chars().any(is_part_of_a_name);
    is_a_name.then(|| (name.to_owned(), at))
}

/// Asks for the usages of `name` from a place where it was.
pub fn ask(s: &State, name: &str, at: &Location) -> Again {
    let Some(open) = s.editor.named(&at.path) else {
        return Again::NotOpen;
    };
    let Some(position) = place_in(open, name, at) else {
        return Again::Gone;
    };
    let Some(project) = &s.project else {
        return Again::Gone;
    };
    let question = Question::new(&project.calls, &open.record(), position, name);
    Again::Asked(answer_of(project, &s.bell, question.found()))
}

type Places = Request<Option<Answer<Vec<Location>>>>;

/// A question about the usages of a name, on its way.
pub struct Question {
    what: What,
    usages: Result<Places, ApiError>,
    declared: Result<Places, ApiError>,
}

impl Question {
    /// Asked now, in the order of the events of documents, not when the answer is awaited.
    pub fn new(calls: &Calls, record: &Document, position: Position, name: &str) -> Self {
        Self {
            what: What::Usages {
                name: name.to_owned(),
                at: Some(super::caret(&record.path, position)),
                options: Options::default(),
            },
            usages: calls.locate(record, position, Target::Usages),
            declared: calls.locate(record, position, Target::Declaration),
        }
    }

    /// The usages in a file with the declaration (N32): the ones to see in its text.
    pub async fn found_in(self, path: String) -> Vec<Range> {
        let mut found = Vec::new();
        for asked in [self.usages, self.declared].into_iter().flatten() {
            let answer = asked.await.ok().flatten();
            found.extend(answer.into_iter().flat_map(|answer| answer.value));
        }
        let here = found.into_iter().filter(|place| place.path == path);
        let mut here: Vec<Range> = here.map(|place| place.range).collect();
        here.sort_by_key(|range| range.start);
        here.dedup();
        here
    }

    /// The usages without the declaration (docs/decisions/0037), or why there are none.
    pub async fn found(self) -> Found {
        let answer = match self.usages {
            Ok(usages) => usages.await,
            Err(error) => Err(error),
        };
        match answer {
            Ok(answer) => {
                let mut places = answer.map(|answer| answer.value).unwrap_or_default();
                tools::without_declarations(&mut places, self.declared.ok()).await;
                Found::of(self.what, places)
            }
            Err(error) => {
                let mut found = Found::of(self.what, Vec::new());
                found.error = Some(error.message);
                found
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::nearest;

    /// N6: the name is where it was, or at the nearest place it is at now; a part of a longer name is not it.
    #[test]
    fn n6_the_name_is_found_where_it_moved_to() {
        let text = "users; user; user2; user";
        assert_eq!(nearest(text, "user", 7), Some(7));
        assert_eq!(nearest(text, "user", 11), Some(7), "at its end");
        assert_eq!(nearest(text, "user", 0), Some(7), "not a part of users");
        assert_eq!(nearest(text, "user", 19), Some(20));
        // One is a sign before the place, the other five after it.
        assert_eq!(nearest("user; gap user", "user", 5), Some(0));
        assert_eq!(nearest(text, "gone", 3), None);
        assert_eq!(nearest(text, "", 3), None);
    }
}

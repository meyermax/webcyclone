//! The usages of a name once more (N6): asked from the place where the person asked before, without the caret there. The
//! file has to be open: a server of a language answers only about the texts it was given.

use webcyclone_core::{
    Target,
    api::{languages::Location, text::Position},
};

use super::{Found, What};
use crate::{
    editor::{
        language::{completion::is_part_of_a_name, tools},
        tab::Tab,
        text,
    },
    window::State,
};

/// How the usages of a search are asked for again.
pub enum Again {
    /// The answer comes to the tab.
    Asked,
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

/// Asks for the usages of `name` again; the answer takes the place of what the tab `tab` shows, or gets a tab of its
/// own without one.
pub fn ask(s: &State, name: &str, at: &Location, tab: Option<u64>) -> Again {
    let Some(open) = s.editor.named(&at.path) else {
        return Again::NotOpen;
    };
    let Some(position) = place_in(open, name, at) else {
        return Again::Gone;
    };
    let Some(shared) = s.project.as_ref().and_then(|it| it.language.shared()) else {
        return Again::Gone;
    };
    let record = open.record();
    let usages = shared.calls.locate(&record, position, Target::Usages);
    let declared = shared.calls.locate(&record, position, Target::Declaration);
    let what = What::Usages {
        name: name.to_owned(),
        at: Some(super::caret(&at.path, position)),
    };
    let runtime = shared.runtime.clone();
    runtime.spawn(Box::pin(async move {
        let answer = match usages {
            Ok(usages) => usages.await,
            Err(error) => Err(error),
        };
        let mut found = Found::of(what, Vec::new());
        match answer {
            Ok(answer) => {
                let mut places = answer.map(|answer| answer.value).unwrap_or_default();
                tools::without_declarations(&mut places, declared.ok()).await;
                found = Found::of(found.what, places);
            }
            Err(error) => found.error = Some(error.message),
        }
        match tab {
            Some(tab) => {
                shared.find.again(tab, found);
            }
            None => {
                shared.find.show(found);
            }
        }
    }));
    Again::Asked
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
        assert_eq!(nearest(text, "gone", 3), None);
        assert_eq!(nearest(text, "", 3), None);
    }
}

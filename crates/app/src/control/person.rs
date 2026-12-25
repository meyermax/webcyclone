//! What the command `webcyclone` of a terminal asks (U20, U49, docs/decisions/0190): not of an agent. The handlers only
//! leave word with the set of the windows, which does it later: nothing here runs as a part of what an agent does.

use std::{
    collections::HashMap,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::Instant,
};

use webcyclone_control_api::{
    Handlers,
    person::{
        EditIsAnswered, OpenPath, OpenPaths, OpenPathsAnswer, ProposeEdit, ProposeEditAnswer,
        VisitAnswer, VisitLasts,
    },
};
use webcyclone_core::api::text::Position;
use webcyclone_ui::{
    State,
    editor::visits::{Visit, Watch},
    projects::{self, Outside},
};

use crate::agent_edits;

/// The visits that a command of a terminal waits for, by their numbers.
#[derive(Default)]
struct Visits(Mutex<(u64, HashMap<u64, Watch>)>);

impl Visits {
    fn lock(&self) -> MutexGuard<'_, (u64, HashMap<u64, Watch>)> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn begin(&self) -> (Visit, u64) {
        let (visit, watch) = Visit::new();
        let mut visits = self.lock();
        visits.0 += 1;
        let number = visits.0;
        visits.1.insert(number, watch);
        (visit, number)
    }

    /// The end is told once: then nobody asks again.
    fn look(&self, number: u64) -> VisitAnswer {
        let mut visits = self.lock();
        if visits.1.get(&number).is_some_and(Watch::lasts) {
            return VisitAnswer {
                lasts: true,
                failed: None,
            };
        }
        let ended = visits.1.remove(&number);
        let failed = ended.as_ref().and_then(Watch::failed);
        VisitAnswer {
            lasts: false,
            failed: failed.map(|error| format!("{}; {}", error.message, error.fix)),
        }
    }
}

pub(super) fn register(handlers: &mut Handlers<State>) {
    let visits = Arc::new(Visits::default());
    let looked = visits.clone();
    handlers.main::<OpenPaths>(move |cx, _, input| {
        let (visit, number) = match input.waits {
            true => {
                let (visit, number) = visits.begin();
                (Some(visit), Some(number))
            }
            false => (None, None),
        };
        let paths = input.paths.into_iter().map(|it| Outside {
            place: place_of(&it),
            path: it.path.into(),
            against: it.against.map(Into::into),
            middle: it.middle.map(Into::into),
            is_in_conflict: it.is_in_conflict,
            near: input.near.clone().map(Into::into),
            visit: visit.clone(),
            is_single: false,
        });
        projects::open_from_outside(cx, paths.collect());
        Ok(OpenPathsAnswer { visit: number })
    });
    handlers.server::<VisitLasts>(move |_, input| Ok(looked.look(input.visit)));
    // The edits of Claude Code (L11, docs/decisions/0212).
    handlers.main::<ProposeEdit>(|cx, _, input| {
        let edit = agent_edits::propose(cx, input);
        Ok(ProposeEditAnswer { edit })
    });
    handlers.server::<EditIsAnswered>(|_, input| {
        Ok(agent_edits::EDITS.look(input.edit, Instant::now()))
    });
}

/// Where the caret goes: a person counts lines and columns from one.
fn place_of(path: &OpenPath) -> Option<Position> {
    let from_zero = |number: u32| number.saturating_sub(1);
    let column = path.column.map_or(0, from_zero);
    path.line.map(|line| Position::new(from_zero(line), column))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// U20: lines and columns are counted from one, as compilers print them; without a line the caret stays.
    #[test]
    fn u20_the_place_is_counted_from_one() {
        let place = |line, column| {
            place_of(&OpenPath {
                line,
                column,
                ..OpenPath::default()
            })
        };
        assert_eq!(place(Some(12), Some(3)), Some(Position::new(11, 2)));
        assert_eq!(place(Some(12), None), Some(Position::new(11, 0)));
        assert_eq!(place(Some(0), Some(0)), Some(Position::new(0, 0)));
        assert_eq!(place(None, Some(3)), None);
    }

    /// U49: a visit lasts until its last tab goes, its end is told with the reason why something did not open, and one
    /// that nobody knows is over.
    #[test]
    fn u49_the_end_of_a_visit_is_told_once() {
        let visits = Visits::default();
        let ended = VisitAnswer::default();
        assert_eq!(visits.look(1), ended);
        let (first, number) = visits.begin();
        let (second, other) = visits.begin();
        assert_ne!(number, other);
        assert!(visits.look(number).lasts && visits.look(other).lasts);
        drop(first);
        assert_eq!(visits.look(number), ended);
        assert!(visits.look(other).lasts);
        second.failed(
            &webcyclone_core::ErrorCode::ProjectNotADirectory.error("p", "gone", "e", "look"),
        );
        assert!(visits.look(other).lasts, "another file of it may be open");
        drop(second);
        assert_eq!(visits.look(other).failed.as_deref(), Some("gone; look"));
        assert_eq!(visits.look(other), ended);
    }
}

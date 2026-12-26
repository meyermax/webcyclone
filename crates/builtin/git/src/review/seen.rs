//! Which reviews of a project are new to the person (GT-182, docs/decisions/0200): the ones that changed since the person
//! opened them here last, and, of the ones never opened, since the project was first looked at. The times are the ones of
//! the server, so its clock and the one of the person need not agree.

use std::collections::BTreeMap;

use serde_json::{Value, json};

use super::model::{Review, Stage, Time};

/// How many reviews are remembered as opened: the oldest ones are forgotten and are not new any more.
const REMEMBERED: usize = 1000;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Seen {
    /// The last change of the first list that the person saw; nothing before it is new.
    since: Option<Time>,
    /// The last change of a review when it was opened, by its number.
    opened: BTreeMap<u64, Time>,
}

impl Seen {
    pub(crate) fn of(kept: &str) -> Self {
        let kept: Value = serde_json::from_str(kept).unwrap_or_default();
        let opened = kept["opened"].as_object().into_iter().flatten();
        Self {
            since: kept["since"].as_i64(),
            opened: opened
                .filter_map(|(number, time)| Some((number.parse().ok()?, time.as_i64()?)))
                .collect(),
        }
    }

    pub(crate) fn kept(&self) -> String {
        let opened = self.opened.iter();
        let opened: serde_json::Map<String, Value> = opened
            .map(|(number, time)| (number.to_string(), (*time).into()))
            .collect();
        json!({"since": self.since, "opened": opened}).to_string()
    }

    /// Marks the new ones of a list; `true`: it was the first list, what is kept is another one now.
    pub(crate) fn mark(&mut self, reviews: &mut [Review]) -> bool {
        let is_first = self.since.is_none();
        if is_first {
            self.since = reviews.iter().map(|review| review.updated).max();
        }
        let since = self.since.unwrap_or(Time::MAX);
        for review in reviews {
            let opened = self.opened.get(&review.number).copied();
            let last = opened.unwrap_or(since).max(since);
            review.is_new = review.stage == Stage::Open && review.updated > last;
        }
        is_first && self.since.is_some()
    }

    /// The person opened a review that changed last at a time.
    pub(crate) fn open(&mut self, number: u64, updated: Time) {
        self.opened.insert(number, updated);
        while self.opened.len() > REMEMBERED {
            let oldest = self.opened.iter().min_by_key(|(_, time)| **time);
            let Some((number, time)) = oldest.map(|(number, time)| (*number, *time)) else {
                return;
            };
            self.opened.remove(&number);
            self.since = self.since.max(Some(time));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn list(changes: &[(u64, Time)]) -> Vec<Review> {
        let reviews = changes.iter().map(|(number, updated)| Review {
            number: *number,
            updated: *updated,
            ..Review::default()
        });
        reviews.collect()
    }

    fn new_of(seen: &mut Seen, changes: &[(u64, Time)]) -> Vec<u64> {
        let mut reviews = list(changes);
        seen.mark(&mut reviews);
        let new = reviews.iter().filter(|review| review.is_new);
        new.map(|review| review.number).collect()
    }

    #[test]
    fn g27_gt182_new_is_what_changed_since_it_was_opened() {
        let mut seen = Seen::default();
        assert!(!seen.mark(&mut []), "an empty list says nothing");
        assert!(seen.mark(&mut list(&[(1, 10), (2, 20)])));
        assert!(
            !seen.mark(&mut list(&[(3, 30)])),
            "only the first one is kept"
        );
        let none: [u64; 0] = [];
        assert_eq!(new_of(&mut seen, &[(1, 10), (2, 20)]), none);
        assert_eq!(new_of(&mut seen, &[(1, 21), (2, 20), (3, 30)]), [1, 3]);
        seen.open(1, 21);
        assert_eq!(new_of(&mut seen, &[(1, 21), (3, 30)]), [3]);
        assert_eq!(new_of(&mut seen, &[(1, 22), (3, 30)]), [1, 3]);
        let mut merged = list(&[(3, 30)]);
        merged[0].stage = Stage::Merged;
        seen.mark(&mut merged);
        assert!(!merged[0].is_new, "nothing is asked of the person there");
        assert_eq!(Seen::of(&seen.kept()), seen);
        assert_eq!(Seen::of("[]"), Seen::default());
    }

    #[test]
    fn g27_gt182_the_oldest_ones_are_forgotten() {
        let mut seen = Seen::default();
        seen.mark(&mut list(&[(1, 10)]));
        for number in 0..=REMEMBERED as u64 {
            seen.open(number + 2, 20 + number as Time);
        }
        assert_eq!(seen.opened.len(), REMEMBERED);
        assert_eq!(new_of(&mut seen, &[(2, 20), (3, 21), (1, 21)]), [1]);
    }
}

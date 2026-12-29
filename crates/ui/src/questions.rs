//! Questions that wait in a window for the answer of the person, each with buttons of its own: what an agent asks
//! ([`crate::agent_questions`]) and what WebCyclone itself asks ([`crate::consents`]).
//!
//! They are cards of their own and no notifications. The buttons of a notification run commands that do not say which
//! question they answer, and an old one stays in the window Notifications: a press there could agree to something that was
//! asked since. Here every button knows the number of its question ([`Questions::answer`]).

use std::{
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::{Duration, Instant},
};

use crate::bell::Bell;

/// A question that has just come to the front is not agreed to: the press was meant for what stood there before.
pub const TOO_EARLY: Duration = Duration::from_millis(500);

struct Asked<Q, A> {
    number: u64,
    question: Arc<Q>,
    told: async_channel::Sender<A>,
}

struct List<Q, A> {
    last: u64,
    asked: Vec<Asked<Q, A>>,
}

/// The questions of a project, the one that the person sees first. A clone is the same list.
pub struct Questions<Q, A>(Arc<Mutex<List<Q, A>>>);

impl<Q, A> Clone for Questions<Q, A> {
    fn clone(&self) -> Self {
        Self(self.0.clone())
    }
}

impl<Q, A> Default for Questions<Q, A> {
    fn default() -> Self {
        let list = List {
            last: 0,
            asked: Vec::new(),
        };
        Self(Arc::new(Mutex::new(list)))
    }
}

impl<Q, A> Questions<Q, A> {
    fn lock(&self) -> MutexGuard<'_, List<Q, A>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The question is there, after the ones that wait, until what comes back is dropped; `bell` wakes the window.
    pub fn ask(&self, question: Q, bell: Bell) -> Waiting<Q, A> {
        self.put(question, bell, false)
    }

    /// The same, before the ones that wait: the person has just asked for it.
    pub fn ask_first(&self, question: Q, bell: Bell) -> Waiting<Q, A> {
        self.put(question, bell, true)
    }

    fn put(&self, question: Q, bell: Bell, is_first: bool) -> Waiting<Q, A> {
        let (told, answer) = async_channel::bounded(1);
        let number = {
            let mut list = self.lock();
            list.last += 1;
            let number = list.last;
            let asked = Asked {
                number,
                question: Arc::new(question),
                told,
            };
            let at = if is_first { 0 } else { list.asked.len() };
            list.asked.insert(at, asked);
            number
        };
        bell.ring();
        Waiting {
            number,
            answer,
            questions: self.clone(),
            bell,
        }
    }

    /// Whether a question that `is_it` waits already; it is the first one from now on.
    pub fn raise(&self, is_it: impl Fn(&Q) -> bool) -> bool {
        let mut list = self.lock();
        let at = list.asked.iter().position(|asked| is_it(&asked.question));
        if let Some(at) = at {
            list.asked[..=at].rotate_right(1);
        }
        at.is_some()
    }

    /// The one that the person sees, with its number.
    pub fn front(&self) -> Option<(u64, Arc<Q>)> {
        let list = self.lock();
        let first = list.asked.first()?;
        Some((first.number, first.question.clone()))
    }

    pub fn is_empty(&self) -> bool {
        self.lock().asked.is_empty()
    }

    /// Answers one question; the one that is not there any more has no answer.
    pub fn answer(&self, number: u64, answer: A) {
        if let Some(asked) = self.take(number) {
            let _ = asked.told.try_send(answer);
        }
    }

    /// The person closed the question: whoever waits hears that there is no answer.
    pub fn close(&self, number: u64) {
        self.take(number);
    }

    fn take(&self, number: u64) -> Option<Asked<Q, A>> {
        let mut list = self.lock();
        let at = list.asked.iter().position(|asked| asked.number == number)?;
        Some(list.asked.remove(at))
    }
}

/// Whoever waits for an answer.
pub struct Waiting<Q, A> {
    number: u64,
    answer: async_channel::Receiver<A>,
    questions: Questions<Q, A>,
    bell: Bell,
}

impl<Q, A> Waiting<Q, A> {
    /// `None`: the person closed the question, or the project is closed.
    pub async fn answer(&self) -> Option<A> {
        self.answer.recv().await.ok()
    }

    #[cfg(test)]
    pub(crate) fn number(&self) -> u64 {
        self.number
    }
}

impl<Q, A> Drop for Waiting<Q, A> {
    /// Nobody waits any more.
    fn drop(&mut self) {
        self.questions.take(self.number);
        self.bell.ring();
    }
}

/// The question that the window shows, and since when.
#[derive(Debug)]
pub struct Front<Q> {
    pub number: u64,
    pub question: Arc<Q>,
    pub since: Instant,
}

impl<Q> Clone for Front<Q> {
    fn clone(&self) -> Self {
        Self {
            number: self.number,
            question: self.question.clone(),
            since: self.since,
        }
    }
}

impl<Q> Front<Q> {
    /// The question that is in front now; the one that was there already keeps its time.
    pub fn next<A>(
        before: Option<&Self>,
        questions: &Questions<Q, A>,
        now: Instant,
    ) -> Option<Self> {
        let (number, question) = questions.front()?;
        let since = before.filter(|before| before.number == number);
        Some(Self {
            number,
            question,
            since: since.map_or(now, |before| before.since),
        })
    }

    pub fn is_too_early(&self, now: Instant) -> bool {
        now.saturating_duration_since(self.since) < TOO_EARLY
    }
}

#[cfg(test)]
mod tests {
    use futures_lite::future::{block_on, poll_once};

    use super::*;

    /// S7, PL-15: what the person asked for comes before what waits, once; what they closed has no answer.
    #[test]
    fn s7_pl15_a_question_comes_to_the_front_and_goes_without_an_answer() {
        let questions = Questions::<&str, bool>::default();
        let front = || questions.front().map(|(_, question)| *question);
        let first = questions.ask_first("first", Bell::default());
        let second = questions.ask_first("second", Bell::default());
        let third = questions.ask_first("third", Bell::default());
        assert_eq!(front(), Some("third"));
        assert!(questions.raise(|asked| *asked == "first"));
        assert_eq!(front(), Some("first"));
        assert!(!questions.raise(|asked| *asked == "fourth"));
        questions.close(first.number);
        assert_eq!(block_on(first.answer()), None);
        assert_eq!(front(), Some("third"), "the order of the others stays");
        questions.answer(third.number, true);
        assert_eq!(block_on(third.answer()), Some(true));
        assert_eq!(block_on(poll_once(second.answer())), None, "it waits");
    }
}

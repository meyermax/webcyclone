//! What an agent asks the person before it changes the code of the project or runs one of its programs (L13,
//! docs/decisions/0212, section 10). Each call of the control API that does such a thing is one question in the window of
//! its project; nothing is remembered, so the next call asks again.
//!
//! The question is a card of its own and no notification. The buttons of a notification run commands that do not say which
//! question they answer, and an old one stays in the window Notifications: a press there could agree to something that was
//! asked since. Here every button knows the number of its question ([`Questions::answer`]).

use std::{
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::{Duration, Instant},
};

use webcyclone_core::shown_line;

use crate::bell::Bell;

/// A question that has just come to the front is not agreed to: the press was meant for what stood there before.
pub const TOO_EARLY: Duration = Duration::from_millis(500);
/// So many lines of a question are drawn; the last one says how many more there are.
pub const LINES: usize = 200;
/// The longest name of an agent, and the longest sentence, in characters.
const LONGEST_NAME: usize = 64;
const LONGEST_SENTENCE: usize = 400;
/// The longest line. Nobody asks with a longer one: a person would agree to what is not seen.
pub const LONGEST_LINE: usize = 4000;

/// The texts before and after, side by side.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Difference {
    pub old: String,
    pub new: String,
    /// The language of both.
    pub language: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Question {
    /// How the agent calls itself.
    who: String,
    /// What it wants to do, a sentence.
    what: String,
    /// The files, or the whole command with what belongs to it.
    lines: Vec<String>,
    difference: Option<Difference>,
}

/// What cannot be shown to a person as it is: the number of the line that is too long.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TooLong(pub usize);

impl Question {
    /// Signs that are not seen become visible ones.
    pub fn new(who: &str, what: &str, lines: Vec<String>) -> Result<Self, TooLong> {
        let is_long = |line: &String| line.chars().count() > LONGEST_LINE;
        if let Some(at) = lines.iter().position(is_long) {
            return Err(TooLong(at));
        }
        let lines = lines.iter().map(|line| shown_line(line, LONGEST_LINE));
        Ok(Self {
            who: shown_line(who, LONGEST_NAME),
            what: shown_line(what, LONGEST_SENTENCE),
            lines: lines.collect(),
            difference: None,
        })
    }

    pub fn with(mut self, difference: Difference) -> Self {
        self.difference = Some(difference);
        self
    }

    pub fn who(&self) -> &str {
        &self.who
    }

    pub fn what(&self) -> &str {
        &self.what
    }

    pub fn lines(&self) -> &[String] {
        &self.lines
    }

    pub fn difference(&self) -> Option<&Difference> {
        self.difference.as_ref()
    }
}

struct Asked {
    number: u64,
    question: Arc<Question>,
    told: async_channel::Sender<bool>,
}

/// The questions of a project, the oldest first: the person answers them one after another. A clone is the same list.
#[derive(Clone, Default)]
pub struct Questions(Arc<Mutex<(u64, Vec<Asked>)>>);

impl Questions {
    fn lock(&self) -> MutexGuard<'_, (u64, Vec<Asked>)> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The question is there until what comes back is dropped; `bell` wakes the window.
    pub fn ask(&self, question: Question, bell: Bell) -> Waiting {
        let (told, answer) = async_channel::bounded(1);
        let number = {
            let mut asked = self.lock();
            asked.0 += 1;
            let number = asked.0;
            asked.1.push(Asked {
                number,
                question: Arc::new(question),
                told,
            });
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

    /// The one that the person sees, with its number.
    pub fn front(&self) -> Option<(u64, Arc<Question>)> {
        let asked = self.lock();
        let first = asked.1.first()?;
        Some((first.number, first.question.clone()))
    }

    pub fn is_empty(&self) -> bool {
        self.lock().1.is_empty()
    }

    /// Answers one question; the one that is not there any more has no answer.
    pub fn answer(&self, number: u64, is_allowed: bool) {
        let mut asked = self.lock();
        if let Some(at) = asked.1.iter().position(|asked| asked.number == number) {
            let _ = asked.1.remove(at).told.try_send(is_allowed);
        }
    }
}

/// Whoever waits for an answer.
pub struct Waiting {
    number: u64,
    answer: async_channel::Receiver<bool>,
    questions: Questions,
    bell: Bell,
}

impl Waiting {
    /// `None`: the project is closed.
    pub async fn answer(&self) -> Option<bool> {
        self.answer.recv().await.ok()
    }
}

impl Drop for Waiting {
    /// Nobody waits: the agent gave up, or the time is over.
    fn drop(&mut self) {
        self.questions
            .lock()
            .1
            .retain(|asked| asked.number != self.number);
        self.bell.ring();
    }
}

/// The question that the window shows, and since when.
#[derive(Clone, Debug)]
pub struct Front {
    pub number: u64,
    pub question: Arc<Question>,
    pub since: Instant,
}

impl Front {
    /// The question that is in front now; the one that was there already keeps its time.
    pub fn next(before: Option<&Self>, questions: &Questions, now: Instant) -> Option<Self> {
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

    fn question(what: &str) -> Question {
        Question::new("claude", what, Vec::new()).unwrap()
    }

    fn front(questions: &Questions) -> Option<String> {
        let (_, question) = questions.front()?;
        Some(question.what().to_owned())
    }

    /// L13: each question has its own answer, whatever was asked before it; one that nobody waits for is gone.
    #[test]
    fn l13_lg146_each_question_has_its_answer() {
        let questions = Questions::default();
        let ask = |what: &str| questions.ask(question(what), Bell::default());
        let (first, second, third) = (ask("first"), ask("second"), ask("third"));
        assert_eq!(front(&questions).as_deref(), Some("first"));
        questions.answer(second.number, true);
        assert_eq!(block_on(poll_once(first.answer())), None, "it still waits");
        assert_eq!(block_on(second.answer()), Some(true));
        questions.answer(first.number, false);
        assert_eq!(block_on(first.answer()), Some(false));
        assert_eq!(front(&questions).as_deref(), Some("third"));
        // An old button answers nothing.
        questions.answer(first.number, true);
        questions.answer(second.number, true);
        assert_eq!(block_on(poll_once(third.answer())), None);
        drop(third);
        assert!(questions.is_empty());
    }

    /// L13: what came to the front a moment ago is not agreed to by a press that was meant for the one before it.
    #[test]
    fn l13_a_question_that_has_just_come_is_not_agreed_to() {
        let questions = Questions::default();
        let now = Instant::now();
        assert!(Front::next(None, &questions, now).is_none());
        let first = questions.ask(question("first"), Bell::default());
        let _second = questions.ask(question("second"), Bell::default());
        let shown = Front::next(None, &questions, now).unwrap();
        let later = now + TOO_EARLY;
        let shown = Front::next(Some(&shown), &questions, later).unwrap();
        assert!(!shown.is_too_early(later), "it is the same one");
        questions.answer(first.number, true);
        let shown = Front::next(Some(&shown), &questions, later).unwrap();
        assert_eq!(shown.question.what(), "second");
        assert!(shown.is_too_early(later) && !shown.is_too_early(later + TOO_EARLY));
    }

    /// L13: a person sees all of what they agree to: a line is not cut, and a sign that is not seen is.
    #[test]
    fn l13_a_question_hides_nothing() {
        let long = "a".repeat(LONGEST_LINE + 1);
        let refused = Question::new("claude", "run it", vec!["npm test".into(), long]);
        assert_eq!(refused, Err(TooLong(1)));
        let lines = vec!["rm\u{202e}x\n-rf".to_owned()];
        let shown = Question::new("cla\u{200b}ude", "a\nb", lines).unwrap();
        for text in [shown.who(), shown.what(), &shown.lines()[0]] {
            assert!(webcyclone_core::is_shown_text(text), "{text:?}");
        }
    }
}

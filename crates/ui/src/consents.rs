//! What WebCyclone itself asks the person before a plugin gets something of theirs, before a plugin is installed or
//! removed, and before a large download (PL-15, AG-13, docs/decisions/0214): who asks, each thing with a check box of its
//! own, and the answers. Nobody else asks here: a plugin has the dialogs of its own, which say whose they are.
//!
//! The question comes when the person asked for it. It does not take the keyboard, a consent is not taken in the first
//! half a second ([`crate::questions::TOO_EARLY`]), and closing it is no answer.

use std::time::Instant;

use webcyclone_core::shown_line;

use crate::questions;

/// The longest text of the program that asks, and of the words of a plugin about one thing, in characters.
const LONGEST_LINE: usize = 4000;
const LONGEST_WORDS: usize = 200;

/// How far a thing reaches: what reaches everything does not look like what reaches one directory.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Risk {
    #[default]
    Ordinary,
    /// It leaves the project, or changes something of the person.
    Caution,
    /// It can do whatever the person can: a program that runs with their rights.
    High,
}

/// One thing the person agrees to, or not.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Choice {
    text: String,
    words: Option<String>,
    /// Short words after it: "New", "Caution".
    pub marks: Vec<String>,
    pub risk: Risk,
    pub is_ticked: bool,
    /// The number of another choice that gives this one too.
    pub comes_with: Option<usize>,
}

impl Choice {
    /// Signs that are not seen become visible ones: a part of the text is of whoever made the plugin.
    pub fn new(text: &str) -> Self {
        Self {
            text: shown_line(text, LONGEST_LINE),
            ..Self::default()
        }
    }

    /// What the plugin says it is for. It is shown as its words, never as the ones of WebCyclone.
    pub fn with_words(mut self, words: Option<&str>) -> Self {
        let words = words.map(str::trim).filter(|words| !words.is_empty());
        self.words = words.map(|words| shown_line(words, LONGEST_WORDS));
        self
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn words(&self) -> Option<&str> {
        self.words.as_deref()
    }
}

/// A question.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Consent {
    /// What it is about: a question about the same thing is not asked twice.
    pub about: String,
    pub title: String,
    /// Who asks and where it is from, a line each.
    pub who: Vec<String>,
    pub choices: Vec<Choice>,
    /// Files, addresses: what belongs to the question, a line each.
    pub lines: Vec<String>,
    /// What follows from the answer.
    pub note: String,
    /// The words of the check box that makes the answer hold for longer, and whether it is ticked.
    pub keeps: Option<(String, bool)>,
    pub allow: String,
    pub refuse: String,
    /// It cannot be agreed to now: a line says why.
    pub is_impossible: bool,
}

impl Consent {
    /// Every line as it can be shown.
    fn shown(mut self) -> Self {
        let shown = |line: &mut String| *line = shown_line(line, LONGEST_LINE);
        self.who.iter_mut().for_each(shown);
        self.lines.iter_mut().for_each(shown);
        shown(&mut self.title);
        self
    }

    /// All its words, as a screen reader says them.
    pub fn label(&self) -> String {
        let title = std::iter::once(&self.title);
        let lines = title.chain(&self.who).chain(&self.lines);
        let lines = lines.chain(std::iter::once(&self.note));
        let lines: Vec<&str> = lines.map(String::as_str).collect();
        lines.join("\n")
    }
}

/// What the person agreed to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Given {
    /// Of each choice, whether it is given.
    pub choices: Vec<bool>,
    pub keeps: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Answer {
    Allowed(Given),
    Refused,
}

/// The questions of a project.
#[derive(Clone, Default)]
pub struct Consents(pub(crate) questions::Questions<Consent, Answer>);

/// Whoever waits for an answer.
pub type Waiting = questions::Waiting<Consent, Answer>;

impl Consents {
    /// Asks now, in front of what waits.
    pub fn ask(&self, consent: Consent, bell: crate::bell::Bell) -> Waiting {
        self.0.ask_first(consent.shown(), bell)
    }

    /// Whether a question about this waits already; it is in front from now on.
    pub fn raise(&self, about: &str) -> bool {
        self.0.raise(|consent| consent.about == about)
    }
}

/// The question that the window shows, with what is ticked in it.
#[derive(Clone, Debug)]
pub struct Shown {
    pub front: questions::Front<Consent>,
    ticked: Vec<bool>,
    keeps: bool,
}

impl Shown {
    /// The question in front now; the one that was there keeps its time and its ticks.
    pub fn next(before: Option<&Self>, consents: &Consents, now: Instant) -> Option<Self> {
        let front = before.map(|before| &before.front);
        let front = questions::Front::next(front, &consents.0, now)?;
        if let Some(before) = before.filter(|before| before.front.number == front.number) {
            return Some(before.clone());
        }
        let consent = &front.question;
        Some(Self {
            ticked: consent.choices.iter().map(|it| it.is_ticked).collect(),
            keeps: consent.keeps.as_ref().is_some_and(|(_, is_on)| *is_on),
            front,
        })
    }

    /// Whether the choice is given: by its own tick, or with another one.
    pub fn is_given(&self, at: usize) -> bool {
        let choice = self.front.question.choices.get(at);
        let is_ticked = |at: usize| self.ticked.get(at).copied().unwrap_or_default();
        is_ticked(at)
            || choice
                .and_then(|choice| choice.comes_with)
                .is_some_and(is_ticked)
    }

    /// Whether another choice gives it: its own tick changes nothing then.
    pub fn is_held(&self, at: usize) -> bool {
        let choice = self.front.question.choices.get(at);
        let with = choice.and_then(|choice| choice.comes_with);
        with.is_some_and(|with| self.ticked.get(with) == Some(&true))
    }

    pub fn keeps(&self) -> bool {
        self.keeps
    }

    /// Whether there is something to agree to.
    pub fn has_something(&self) -> bool {
        let is_ticked = self.ticked.is_empty() || self.ticked.contains(&true);
        is_ticked && !self.front.question.is_impossible
    }

    /// A press on the check box of a choice. Not in the first moment: the press was meant for something else.
    pub fn turn(&mut self, at: usize, now: Instant) {
        if self.front.is_too_early(now) || self.is_held(at) {
            return;
        }
        if let Some(ticked) = self.ticked.get_mut(at) {
            *ticked = !*ticked;
        }
    }

    pub fn turn_keeps(&mut self, now: Instant) {
        self.keeps ^= !self.front.is_too_early(now);
    }

    /// What a press on the button that agrees says; `None`: nothing yet.
    pub fn agreed(&self, now: Instant) -> Option<Answer> {
        let may = self.has_something() && !self.front.is_too_early(now);
        may.then(|| {
            Answer::Allowed(Given {
                choices: (0..self.ticked.len()).map(|at| self.is_given(at)).collect(),
                keeps: self.keeps,
            })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{bell::Bell, questions::TOO_EARLY};

    fn consent(choices: Vec<Choice>) -> Consent {
        Consent {
            about: "acme.asker".into(),
            title: "Allow Asker\u{202e} to do this?".into(),
            choices,
            keeps: Some(("later too".into(), false)),
            ..Consent::default()
        }
    }

    /// PL-15 (docs/decisions/0214): nothing is agreed to that is not ticked, and nothing in the first half a second; what
    /// comes with another choice goes with it.
    #[test]
    fn s7_pl15_only_what_is_ticked_is_agreed_to() {
        let consents = Consents::default();
        let mut read = Choice::new("read");
        read.comes_with = Some(1);
        let choices = vec![read, Choice::new("write"), Choice::new("run")];
        let _waiting = consents.ask(consent(choices), Bell::default());
        let came = Instant::now();
        let mut shown = Shown::next(None, &consents, came).unwrap();
        assert!(shown.front.question.title.contains('\u{fffd}'));
        shown.turn(2, came);
        shown.turn_keeps(came);
        assert_eq!(shown.agreed(came + TOO_EARLY), None, "nothing is ticked");
        let later = came + TOO_EARLY;
        shown.turn(1, later);
        assert!(shown.is_given(0) && shown.is_held(0) && !shown.is_held(1));
        shown.turn(0, later);
        assert_eq!(shown.agreed(came), None, "too early");
        let given = |choices: [bool; 3], keeps| {
            let choices = choices.to_vec();
            Some(Answer::Allowed(Given { choices, keeps }))
        };
        assert_eq!(shown.agreed(later), given([true, true, false], false));
        // Another look at the same question keeps its ticks.
        let mut shown = Shown::next(Some(&shown), &consents, later).unwrap();
        shown.turn(1, later);
        shown.turn(0, later);
        shown.turn_keeps(later);
        assert_eq!(shown.agreed(later), given([true, false, false], true));

        assert!(consents.raise("acme.asker") && !consents.raise("acme.other"));
        // A question without choices is agreed to as it is.
        let _other = consents.ask(consent(Vec::new()), Bell::default());
        let shown = Shown::next(Some(&shown), &consents, later).unwrap();
        assert!(shown.has_something() && shown.agreed(later).is_none());
        assert!(shown.agreed(later + TOO_EARLY).is_some());
        let mut impossible = consent(Vec::new());
        impossible.is_impossible = true;
        let _third = consents.ask(impossible, Bell::default());
        let shown = Shown::next(Some(&shown), &consents, later).unwrap();
        assert!(!shown.has_something() && shown.agreed(later + TOO_EARLY).is_none());
    }

    /// SEC-1: the words of a plugin are cut and show what is not seen.
    #[test]
    fn s7_sec1_the_words_of_a_plugin_are_only_words() {
        let words = |words: &str| {
            let choice = Choice::new("read").with_words(Some(words));
            choice.words().map(str::to_owned)
        };
        assert_eq!(words("  \n "), None);
        assert_eq!(words("a\nb").as_deref(), Some("a\u{fffd}b"));
        let cut = words(&"a".repeat(LONGEST_WORDS + 1)).unwrap();
        assert_eq!(cut.chars().count(), LONGEST_WORDS + 1);
        assert!(cut.ends_with('…'));
    }
}

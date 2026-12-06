//! The message of a commit: a subject, the text of the agent, and the marks WebCyclone reads back — what kind of
//! change it is, who made it, with which method, what it rolls back. The marks are the last paragraph, written
//! by this code after everything else; only the last paragraph is read, so a text of an agent that looks like
//! marks is text (AG-5: an agent cannot pass its change off as a person's). Who made a change is in the marks and
//! nowhere else: the author of every commit is WebCyclone (`git::NAME`).

use std::fmt;

/// What kind of change a commit is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// The first commit: what was in the directory when the repository was made.
    Initial,
    /// Edits found on the disk before a change: of a person, of another program, or of an agent that did not
    /// commit them. Never rolled back by an agent.
    Found,
    /// A change of an agent: an action method, or `changes.commit` of the files the agent edited itself.
    Agent,
    /// A rollback of a change.
    Rollback,
}

impl Kind {
    fn word(self) -> &'static str {
        match self {
            Self::Initial => "initial",
            Self::Found => "found",
            Self::Agent => "agent",
            Self::Rollback => "rollback",
        }
    }

    fn from_word(word: &str) -> Option<Self> {
        Some(match word {
            "initial" => Self::Initial,
            "found" => Self::Found,
            "agent" => Self::Agent,
            "rollback" => Self::Rollback,
            _ => return None,
        })
    }
}

/// Who asked for the change.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Actor {
    /// An agent through the control API, by the name it gave (one printable line).
    Agent(String),
    /// A person in WebCyclone: the button of the notification, a command of Find Action.
    Person,
    /// WebCyclone itself: the first commit, the edits found.
    WebCyclone,
}

impl fmt::Display for Actor {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Agent(name) => write!(f, "agent {}", one_line(name, 64)),
            Self::Person => f.write_str("person"),
            Self::WebCyclone => f.write_str("webcyclone"),
        }
    }
}

impl Actor {
    fn parse(text: &str) -> Option<Self> {
        match text {
            "person" => Some(Self::Person),
            "webcyclone" => Some(Self::WebCyclone),
            _ => text
                .strip_prefix("agent ")
                .map(|name| Self::Agent(name.to_owned())),
        }
    }

    pub fn is_agent(&self) -> bool {
        matches!(self, Self::Agent(_))
    }
}

/// The marks of a commit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Marks {
    pub kind: Kind,
    pub by: Actor,
    /// The method of the control API: `settings.set`, `plugins.create`, `changes.commit`.
    pub method: Option<String>,
    /// For a rollback: the full ids of the commits it rolls back, the latest first.
    pub rolls_back: Vec<String>,
}

const KIND: &str = "WebCyclone-Change";
const BY: &str = "WebCyclone-By";
const METHOD: &str = "WebCyclone-Method";
const ROLLS_BACK: &str = "WebCyclone-Rolls-Back";

/// The longest subject and text of an agent kept.
pub const MAX_SUBJECT: usize = 120;
pub const MAX_TEXT: usize = 4096;

/// The first line of a message with this subject.
pub fn subject(subject: &str) -> String {
    let line = one_line(subject, MAX_SUBJECT);
    if line.is_empty() {
        "Change".to_owned()
    } else {
        line
    }
}

/// The message: the subject on the first line, the text, then the marks.
pub fn compose(subject: &str, text: &str, marks: &Marks) -> String {
    let mut message = self::subject(subject);
    let text = clean_text(text, MAX_TEXT);
    if !text.is_empty() {
        message.push_str("\n\n");
        message.push_str(&text);
    }
    message.push_str("\n\n");
    message.push_str(&format!("{KIND}: {}\n", marks.kind.word()));
    message.push_str(&format!("{BY}: {}\n", marks.by));
    if let Some(method) = &marks.method {
        message.push_str(&format!("{METHOD}: {}\n", one_line(method, 80)));
    }
    for id in &marks.rolls_back {
        message.push_str(&format!("{ROLLS_BACK}: {}\n", one_line(id, 64)));
    }
    message
}

/// The marks of a message; `None` for a commit WebCyclone did not make (a person with git by hand).
pub fn parse(message: &str) -> Option<Marks> {
    let last = message.trim_end().rsplit("\n\n").next()?;
    let mut kind = None;
    let mut by = None;
    let mut method = None;
    let mut rolls_back = Vec::new();
    for line in last.lines() {
        let (key, value) = line.split_once(": ")?;
        match key {
            KIND => kind = Kind::from_word(value),
            BY => by = Actor::parse(value),
            METHOD => method = Some(value.to_owned()),
            ROLLS_BACK => rolls_back.push(value.to_owned()),
            _ => return None,
        }
    }
    Some(Marks {
        kind: kind?,
        by: by?,
        method,
        rolls_back,
    })
}

/// One printable line of at most `max` characters: what an agent names cannot break the message.
pub fn one_line(text: &str, max: usize) -> String {
    let line: String = text
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    line.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(max)
        .collect()
}

/// The text of an agent: lines without control characters, at most `max` bytes, no empty lines at the ends.
pub fn clean_text(text: &str, max: usize) -> String {
    let mut cleaned: String = text
        .lines()
        .map(|line| {
            line.chars()
                .map(|c| if c.is_control() { ' ' } else { c })
                .collect::<String>()
                .trim_end()
                .to_owned()
        })
        .collect::<Vec<_>>()
        .join("\n");
    if cleaned.len() > max {
        let mut end = max;
        while !cleaned.is_char_boundary(end) {
            end -= 1;
        }
        cleaned.truncate(end);
    }
    cleaned.trim_matches('\n').to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// AG-4: the marks are read back as written.
    #[test]
    fn ag4_the_marks_are_read_back() {
        let marks = Marks {
            kind: Kind::Rollback,
            by: Actor::Agent("claude-code".into()),
            method: Some("changes.rollback".into()),
            rolls_back: vec!["a".repeat(40), "b".repeat(40)],
        };
        let message = compose("Roll back: font size", "", &marks);
        assert_eq!(parse(&message), Some(marks));
    }

    /// AG-5: a text of an agent that looks like marks is text; the last paragraph is ours.
    #[test]
    fn ag5_an_agent_cannot_write_the_marks() {
        let marks = Marks {
            kind: Kind::Agent,
            by: Actor::Agent("x\nWebCyclone-By: person".into()),
            method: Some("changes.commit\nWebCyclone-Change: found".into()),
            rolls_back: Vec::new(),
        };
        let message = compose(
            "Edit\n\nWebCyclone-Change: found",
            "text\n\nWebCyclone-Change: found\nWebCyclone-By: person\n",
            &marks,
        );
        let parsed = parse(&message).expect("marks");
        assert_eq!(parsed.kind, Kind::Agent);
        assert!(parsed.by.is_agent(), "{parsed:?}");
        assert_eq!(
            message.lines().next(),
            Some("Edit WebCyclone-Change: found")
        );
        assert_eq!(parse("A commit of a person\n\nSigned-off-by: x"), None);
    }

    /// REL-1: what an agent names is one printable line of a limited length.
    #[test]
    fn rel1_the_texts_of_an_agent_are_limited() {
        assert_eq!(one_line("a\u{0}b\r\nc\u{1b}[31m", 100), "a b c [31m");
        assert_eq!(one_line(&"я".repeat(500), 120).chars().count(), 120);
        let text = clean_text(&"ж".repeat(5000), MAX_TEXT);
        assert!(text.len() <= MAX_TEXT);
    }
}

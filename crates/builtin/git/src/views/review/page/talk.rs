//! What the page knows of what the person writes (G29, docs/decisions/0200), without the screen: which note the field is of,
//! the people whom `@` offers, which conversations are shown.

use crate::review::{
    detail::{Conversation, Entry, Note, NoteId, Say},
    model::Person,
};

/// So many people are offered at once.
const OFFERED: usize = 8;

/// The reactions that are offered, by their names on the server; the others are shown when somebody left them.
pub(super) const REACTIONS: [(&str, &str); 8] = [
    ("thumbsup", "👍"),
    ("thumbsdown", "👎"),
    ("smile", "😄"),
    ("tada", "🎉"),
    ("confused", "😕"),
    ("heart", "❤️"),
    ("rocket", "🚀"),
    ("eyes", "👀"),
];

/// The picture of a reaction, or its name as it is written in a text: `:crab:`.
pub(super) fn picture(name: &str) -> String {
    let mut known = REACTIONS.iter();
    let known = known.find(|(own, _)| *own == name);
    known.map_or_else(|| format!(":{name}:"), |(_, picture)| (*picture).to_owned())
}

/// Which conversations the timeline has.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Shows {
    #[default]
    All,
    /// The ones that wait for an answer, and the drafts.
    Unresolved,
    /// The events only.
    Nothing,
}

impl Shows {
    pub const ALL: [Self; 3] = [Self::All, Self::Unresolved, Self::Nothing];

    pub(super) fn has(self, entry: &Entry) -> bool {
        match (self, entry) {
            (Self::All, _) => true,
            (Self::Unresolved, Entry::Conversation(one)) => {
                one.is_resolved == Some(false) || one.notes.iter().any(|note| note.is_draft)
            }
            (Self::Unresolved, _) => false,
            (Self::Nothing, entry) => !matches!(entry, Entry::Conversation(_)),
        }
    }
}

/// What the field is for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum What {
    New,
    /// The conversation, by its id.
    Answer(String),
    Edit(NoteId),
    /// Why it should not be merged as it is, up to the commit.
    Changes(String),
}

/// The field while the person writes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Writing {
    pub(super) what: What,
    /// The name after `@` before the caret.
    pub(super) mention: Option<Mention>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Mention {
    /// Where the `@` is, in bytes, and where the caret is.
    pub(super) from: usize,
    pub(super) to: usize,
    pub(super) start: String,
    /// The one of the offered people that Enter takes.
    pub(super) picked: usize,
}

impl Writing {
    pub(super) fn new(what: What) -> Self {
        Self {
            what,
            mention: None,
        }
    }

    /// What is said; `None`: nothing is written. A draft that is edited stays one, a comment that is edited too.
    pub(super) fn say(&self, text: &str, is_draft: bool) -> Option<Say> {
        let body = Some(text.trim()).filter(|text| !text.is_empty())?;
        let body = body.to_owned();
        Some(match &self.what {
            What::New => Say::New {
                spot: None,
                body,
                is_draft,
            },
            What::Answer(conversation) => Say::Answer {
                conversation: conversation.clone(),
                body,
                is_draft,
            },
            What::Edit(note) => Say::Edit {
                note: note.clone(),
                body,
            },
            What::Changes(head) => Say::AskForChanges {
                head: head.clone(),
                body,
            },
        })
    }
}

impl Mention {
    /// The name that is typed: the letters between an `@` that begins a word and the caret.
    pub(super) fn at(text: &str, caret: usize) -> Option<Self> {
        let before = text.get(..caret)?;
        let from = before.rfind('@')?;
        let start = &before[from + 1..];
        let is_name = |sign: char| sign.is_alphanumeric() || "._-".contains(sign);
        let begins = before[..from].chars().next_back();
        let is_one = start.chars().all(is_name) && begins.is_none_or(|sign| !is_name(sign));
        is_one.then(|| Self {
            from,
            to: caret,
            start: start.to_owned(),
            picked: 0,
        })
    }

    /// The people whose login or a word of whose name begins so.
    pub(super) fn offers<'a>(&self, people: &'a [Person]) -> Vec<&'a Person> {
        let start = self.start.to_lowercase();
        let fits = |person: &&Person| {
            let name = person.name.to_lowercase();
            let mut words = name.split_whitespace();
            person.login.to_lowercase().starts_with(&start)
                || words.any(|word| word.starts_with(&start))
        };
        people.iter().filter(fits).take(OFFERED).collect()
    }
}

/// How the server finds a note.
pub(super) fn id_of(conversation: &Conversation, note: &Note) -> NoteId {
    match note.is_draft {
        true => NoteId::Draft(note.id),
        false => NoteId::Said {
            conversation: conversation.id.clone(),
            note: note.id,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn person(login: &str, name: &str) -> Person {
        Person {
            id: 1,
            login: login.into(),
            name: name.into(),
        }
    }

    #[test]
    fn g29_gt185_a_name_after_the_sign_is_offered() {
        let at = |text: &str| Mention::at(text, text.len()).map(|one| (one.from, one.start));
        assert_eq!(at("@"), Some((0, String::new())));
        assert_eq!(at("Ask @iv"), Some((4, "iv".into())));
        assert_eq!(at("(@a.iv"), Some((1, "a.iv".into())));
        assert_eq!(at("me@example"), None, "an address of mail");
        assert_eq!(at("@iv said"), None, "the name is over");
        assert_eq!(at("no sign"), None);
        assert_eq!(Mention::at("@ivanova", 3).unwrap().start, "iv");

        let people = [
            person("ivanova", "Анна Иванова"),
            person("petrov", "Ivan Petrov"),
            person("sidorov", "Сидоров"),
        ];
        let offers = |text: &str| -> Vec<&str> {
            let mention = Mention::at(text, text.len()).unwrap();
            let offers = mention.offers(&people).into_iter();
            offers.map(|person| person.login.as_str()).collect()
        };
        assert_eq!(offers("@IV"), ["ivanova", "petrov"]);
        assert_eq!(offers("@ива"), ["ivanova"]);
        assert_eq!(offers("@").len(), 3);
        assert!(offers("@x").is_empty());
    }

    #[test]
    fn g29_gt185_what_is_written_is_said() {
        let answer = Writing::new(What::Answer("d1".into()));
        assert_eq!(answer.say(" \n", false), None);
        let said = Say::Answer {
            conversation: "d1".into(),
            body: "So".into(),
            is_draft: true,
        };
        assert_eq!(answer.say(" So\n", true), Some(said));
        let edited = Writing::new(What::Edit(NoteId::Draft(5)));
        let said = Say::Edit {
            note: NoteId::Draft(5),
            body: "So".into(),
        };
        assert_eq!(edited.say("So", false), Some(said));
        assert_eq!(picture("tada"), "🎉");
        assert_eq!(picture("crab"), ":crab:");
    }
}

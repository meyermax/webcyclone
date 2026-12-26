//! What the person writes for an agent at the lines of their changes (L37, LG-141, docs/decisions/0212): notes under the lines of
//! a difference with the working file, kept until they go to Claude Code as one message, which the person sends there with
//! Enter. Nobody else sees them, and they end with the project.

use webcyclone_plugin_api::{
    commands::{Argument, Command},
    diagnostics::Severity,
    errors::ApiError,
    manifest::Contribution,
    notifications::Notification,
};

use super::{ReviewState, lines::Chosen};
use crate::{Git, operations::Told};

/// Gives all of them to the agent.
pub const SEND: &str = "git.send-notes-to-the-agent";
const NO_NOTES: &str = "git.no-notes-for-the-agent";
/// The setting of the plugin `agent`: without the plugin nobody reads the notes.
const AGENT: &str = "agent.claude-path";
/// The command of the plugin `agent` that says words in the session that runs, or in a new one.
const TELL: &str = "agent.tell";

const WORDS: &str = "My notes on the changes, do them one by one and say what you did for each:";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NoteForAgent {
    pub id: u64,
    /// The file in the project.
    pub path: String,
    /// The lines it is about, from zero, the last one too.
    pub lines: Chosen,
    /// The text of the last one: where lines came or went over it, the note goes with it.
    pub text: String,
    pub body: String,
}

impl NoteForAgent {
    /// The same where its line is in a text of now, the nearest one of the same words. The old side does not change.
    pub fn in_text(mut self, lines: &[impl AsRef<str>]) -> Self {
        let (first, last) = (self.lines.first, self.lines.last);
        if self.lines.old {
            return self;
        }
        let is_it = |at: &usize| lines[*at].as_ref() == self.text;
        let found = (0..lines.len()).filter(is_it);
        let found = found.min_by_key(|at| at.abs_diff(last));
        let now = found.unwrap_or_else(|| last.min(lines.len().saturating_sub(1)));
        self.lines.last = now;
        self.lines.first = now.saturating_sub(last - first);
        self
    }

    /// The place as Claude Code reads it, and the words on one line: a break would send the message in the terminal.
    fn words(&self) -> String {
        let path = match self.path.contains(char::is_whitespace) {
            true => format!("\"{}\"", self.path),
            false => self.path.clone(),
        };
        let (first, last) = (self.lines.first + 1, self.lines.last + 1);
        let lines = match first == last {
            true => format!("L{first}"),
            false => format!("L{first}-{last}"),
        };
        let place = match self.lines.old {
            true => format!("@{path}, the old {lines} `{}`:", self.text.trim()),
            false => format!("@{path}#{lines}"),
        };
        let words = self.body.split(|sign: char| {
            // What is no text in a terminal is a key there.
            sign.is_whitespace() || sign.is_control()
        });
        let words: Vec<&str> = words.filter(|word| !word.is_empty()).collect();
        format!("{place} {}", words.join(" "))
    }
}

fn message(notes: &[NoteForAgent]) -> String {
    let notes = notes.iter().enumerate();
    let notes = notes.map(|(at, note)| format!(" ({}) {}", at + 1, note.words()));
    format!("{WORDS}{}", notes.collect::<String>())
}

impl ReviewState {
    /// In the order they were written.
    pub fn notes(&self) -> Vec<NoteForAgent> {
        self.lock().notes.1.clone()
    }

    pub fn add_note(&self, path: &str, lines: Chosen, text: &str, body: &str) {
        self.change(|inner, _| {
            let (count, notes) = &mut inner.notes;
            *count += 1;
            notes.push(NoteForAgent {
                id: *count,
                path: path.to_owned(),
                lines,
                text: text.to_owned(),
                body: body.to_owned(),
            });
        });
    }

    pub fn forget_notes(&self, ids: &[u64]) {
        self.change(|inner, _| inner.notes.1.retain(|note| !ids.contains(&note.id)));
    }
}

pub(super) fn contributions() -> [Contribution; 2] {
    [
        Command {
            id: SEND.into(),
            title_key: "commands.send-notes-to-the-agent".into(),
            condition: None,
            parameters: Vec::new(),
        }
        .into(),
        Notification {
            id: NO_NOTES.into(),
            severity: Severity::Information,
            text_key: "diff.no-notes".into(),
            actions: Vec::new(),
        }
        .into(),
    ]
}

impl Git {
    /// Whether somebody reads the notes.
    pub(crate) fn has_an_agent(&self) -> bool {
        self.host.settings.get(AGENT.into()).is_ok()
    }

    pub(super) async fn send_the_notes(&self) -> Result<(), ApiError> {
        let documents = &self.host.documents;
        let mut notes = Vec::new();
        for note in self.reviews.notes() {
            let text = match documents.text(note.path.clone()) {
                Some(document) => Some(document.text),
                None => documents.read(note.path.clone()).await.ok(),
            };
            notes.push(match text {
                Some(text) => note.in_text(&text.lines().collect::<Vec<_>>()),
                // The file is gone, and its lines are the ones of then.
                None => note,
            });
        }
        if notes.is_empty() {
            self.tell(Told::new(NO_NOTES));
            return Ok(());
        }
        let words = vec![Argument::new("text", message(&notes))];
        self.host.commands.execute(TELL.into(), words)?;
        // Where the project is not trusted no session begins, and the agent says so.
        if self.host.project.is_trusted() {
            let ids: Vec<u64> = notes.iter().map(|note| note.id).collect();
            self.reviews.forget_notes(&ids);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn note(old: bool, first: usize, last: usize, body: &str) -> NoteForAgent {
        NoteForAgent {
            id: 1,
            path: "src/a.ts".into(),
            lines: Chosen { old, first, last },
            text: "  let b;".into(),
            body: body.into(),
        }
    }

    #[test]
    fn l37_lg141_a_note_goes_with_its_line() {
        let at = |lines: &[&str]| {
            let note = note(false, 1, 2, "").in_text(lines);
            (note.lines.first, note.lines.last)
        };
        assert_eq!(at(&["x", "y", "  let b;"]), (1, 2));
        assert_eq!(at(&["new", "x", "y", "  let b;"]), (2, 3));
        assert_eq!(
            at(&["  let b;", "x", "y", "  let b;"]),
            (2, 3),
            "the nearest"
        );
        assert_eq!(at(&["  let b;"]), (0, 0));
        // The line is another one now, or there is none.
        assert_eq!(at(&["x", "y", "const b;", "z"]), (1, 2));
        assert_eq!(at(&["x"]), (0, 0));
        assert_eq!(at(&[]), (0, 0));
        let old = note(true, 4, 5, "").in_text(&["x"]);
        assert_eq!((old.lines.first, old.lines.last), (4, 5));
    }

    #[test]
    fn l37_lg141_the_notes_are_one_line() {
        let mut spaced = note(false, 0, 0, "Fine");
        spaced.path = "my files/a.ts".into();
        let notes = [
            note(false, 2, 2, "Rename it\n\tto \u{1b}sum"),
            note(false, 2, 4, "Why?"),
            note(true, 8, 8, "Bring it back"),
            spaced,
        ];
        let expected = format!(
            "{WORDS} (1) @src/a.ts#L3 Rename it to sum (2) @src/a.ts#L3-5 Why? \
             (3) @src/a.ts, the old L9 `let b;`: Bring it back (4) @\"my files/a.ts\"#L1 Fine"
        );
        assert_eq!(message(&notes), expected);
    }

    #[test]
    fn l37_lg141_the_notes_until_they_are_sent() {
        let state = ReviewState::default();
        let lines = Chosen {
            old: false,
            first: 0,
            last: 0,
        };
        let seen = state.seen();
        state.add_note("a", lines, "x", "One");
        state.add_note("b", lines, "x", "Two");
        assert!(state.seen() > seen, "the tabs hear of them");
        state.forget_notes(&[1]);
        state.add_note("a", lines, "x", "Three");
        let bodies = state.notes().into_iter().map(|note| (note.id, note.body));
        let left = [(2, "Two".to_owned()), (3, "Three".to_owned())];
        assert_eq!(bodies.collect::<Vec<_>>(), left);
    }
}

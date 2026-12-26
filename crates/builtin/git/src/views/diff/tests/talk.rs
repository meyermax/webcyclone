//! The conversations at the lines of a difference of a merge request (G29, GT-185, docs/decisions/0200).

use rune::{KeyEvent, Mods};
use webcyclone_plugin_api::hosting::Kind as Hosting;

use super::*;
use crate::{
    diff::commands::COMMENT_LINE,
    review::{
        Project, ReviewState,
        accounts::Account,
        detail::{Conversation, Entry, Line, LineKind, Lines, Note, Revisions, Say, Spot},
        lines::Talk,
        model::Person,
        server::Trouble,
    },
    views::diff::talk::{
        COMMENT, FEWER, LEAVE, MORE, NEW, SAY, SAY_LATER, SEND_NOTES, TROUBLE, answer_key, note_id,
        number_key, remove_key, resolve_key, resolved_key, talk_key,
    },
};

const OLD: &str = "a\nb\nc\nd\ne\n";
const AFTER: &str = "a\nB\nc\nd\ne\n";

fn key() -> DiffKey {
    DiffKey::between("base", "head", PATH, None)
}

fn revisions() -> Revisions {
    Revisions {
        base: "base".into(),
        start: "start".into(),
        head: "head".into(),
    }
}

fn person(id: u64, name: &str) -> Person {
    Person {
        id,
        login: name.to_lowercase(),
        name: name.into(),
    }
}

/// A conversation under a line of the new side.
fn at(line: usize, id: &str, bodies: &[&str], is_resolved: Option<bool>) -> Entry {
    let notes = bodies.iter().enumerate().map(|(at, body)| Note {
        id: at as u64 + 1,
        author: person(2, "Bob"),
        body: (*body).into(),
        created: 1_700_000_000,
        is_edited: false,
        is_draft: false,
        reactions: Vec::new(),
    });
    Entry::Conversation(Conversation {
        id: id.into(),
        notes: notes.collect(),
        spot: Some(Spot {
            path: PATH.into(),
            old_path: PATH.into(),
            old_line: None,
            new_line: Some(line),
            revisions: revisions(),
        }),
        is_resolved,
    })
}

fn talk(kind: Hosting, entries: &[Entry]) -> Talk {
    let project = Project {
        account: Account {
            kind,
            address: "http://localhost".into(),
            person: person(1, "Ann"),
        },
        path: "team/shop".into(),
    };
    Talk::of(&project, 12, &revisions(), entries)
}

struct Tab {
    rt: Runtime<Stage>,
    source: Arc<Fake>,
    reviews: Arc<ReviewState>,
}

/// The tab of the file, with these conversations.
fn tab_of(kind: Hosting, entries: &[Entry]) -> Tab {
    let source = Fake::new(OLD, AFTER);
    let reviews = Arc::new(ReviewState::default());
    reviews.keep_talk(talk(kind, entries));
    *source.reviews.lock().unwrap() = Some(reviews.clone());
    // The test keeps no view: the field takes what is typed from the only one.
    let (mut rt, view, _) = open(&source, &key());
    drop(view);
    settle(&mut rt, 6);
    Tab {
        rt,
        source,
        reviews,
    }
}

fn tab(entries: &[Entry]) -> Tab {
    tab_of(Hosting::GitLab, entries)
}

impl Tab {
    fn click(&mut self, key: &str) {
        click(&mut self.rt, key);
        settle(&mut self.rt, 4);
    }

    fn type_text(&mut self, text: &str) {
        for sign in text.chars() {
            press(&mut self.rt, Key::Text(sign.to_string()));
        }
    }

    fn said(&self) -> Vec<Say> {
        std::mem::take(&mut *self.source.said.lock().unwrap())
    }

    fn has(&self, key: &str) -> bool {
        found(&self.rt, key).is_some()
    }

    /// The top and the bottom of a conversation.
    fn block(&self, id: &str) -> (f32, f32) {
        let [_, top, _, height] = element(&self.rt, &talk_key(id)).rect;
        (top, top + height)
    }

    /// The top of a line of the new side.
    fn line(&self, text: &str) -> f32 {
        let lines = code(&self.rt, "code-new");
        let line = lines.iter().find(|(_, own)| own == text);
        line.unwrap_or_else(|| panic!("{text}: {lines:?}")).0
    }
}

fn line(old: usize, new: usize, kind: LineKind) -> Line {
    Line { old, new, kind }
}

fn new_at(first: Line, last: Line, body: &str, is_draft: bool) -> Say {
    Say::New {
        spot: Some(Lines {
            path: PATH.into(),
            old_path: PATH.into(),
            first,
            last,
            revisions: revisions(),
        }),
        body: body.into(),
        is_draft,
    }
}

/// GT-185: a conversation stands under its line on both sides, and the lines after it make room; a resolved one is one line
/// until it is opened.
#[test]
fn g29_gt185_the_conversations_stand_under_their_lines() {
    let mut tab = tab(&[
        at(1, "d1", &["Why?", "Because\nof the sum"], Some(false)),
        at(3, "d2", &["Fine\nas it is"], Some(true)),
    ]);
    let (top, bottom) = tab.block("d1");
    assert!(top >= tab.line("B") + LINE - 1., "under the line: {top}");
    assert!(bottom <= tab.line("c") + 1., "it has room: {bottom}");
    assert!(bottom - top > 3. * LINE, "all of it: {top} {bottom}");
    let old = code(&tab.rt, "code-old");
    let c = old.iter().find(|(_, text)| text == "c").unwrap().0;
    assert_eq!(c, tab.line("c"), "the sides stay beside each other");

    let resolved = label(&tab.rt, &resolved_key("d2")).unwrap();
    assert_eq!(resolved, "Resolved Bob: Fine");
    assert!(!tab.has(&answer_key("d2")));
    let is_open = |tab: &Tab| element(&tab.rt, &resolved_key("d2")).expanded;
    assert_eq!(is_open(&tab), Some(false));
    let (top, closed) = tab.block("d2");
    tab.click(&resolved_key("d2"));
    let opened = tab.block("d2").1;
    assert!(
        opened > closed + LINE && opened <= tab.line("e") + 1.,
        "{top}"
    );
    assert!(tab.has(&answer_key("d2")));
    assert_eq!(is_open(&tab), Some(true));
    tab.click(&resolved_key("d2"));
    assert!(!tab.has(&answer_key("d2")));
}

/// GT-185: a press on the number of a line begins a conversation there, about more lines when the person wants; it is said at
/// once or as a draft, and the field goes.
#[test]
fn g29_gt185_a_comment_at_a_line() {
    let mut tab = tab(&[]);
    tab.click(&number_key(false, 1));
    assert!(element(&tab.rt, COMMENT).focused);
    assert!(!tab.has(FEWER));
    tab.click(SAY);
    assert_eq!(tab.said(), [], "nothing is written");
    tab.type_text("Why");
    tab.click(MORE);
    assert_eq!(element(&tab.rt, COMMENT).text.as_deref(), Some("Why"));
    assert!(!tab.has(MORE) && tab.has(FEWER), "from the first line");
    tab.click(SAY_LATER);
    let first = line(0, 0, LineKind::Same);
    let last = line(2, 1, LineKind::Added);
    assert_eq!(tab.said(), [new_at(first, last, "Why", true)]);
    assert!(!tab.has(&talk_key(NEW)), "it is said");
    assert!(element(&tab.rt, ROOT).focused);

    // A line that goes, by the keyboard; the field is empty again.
    tab.click(&number_key(true, 1));
    assert_eq!(
        element(&tab.rt, COMMENT).text.unwrap_or_default(),
        "",
        "not what was said before"
    );
    tab.type_text("No");
    let mods = Mods {
        cmd: true,
        ..Mods::default()
    };
    tab.rt.key(KeyEvent {
        key: Key::Enter,
        mods,
    });
    settle(&mut tab.rt, 4);
    let gone = line(1, 1, LineKind::Removed);
    assert_eq!(tab.said(), [new_at(gone, gone, "No", false)]);

    // An unchanged line is one line whichever number is pressed.
    tab.click(&number_key(true, 2));
    tab.type_text("x");
    press(&mut tab.rt, Key::Escape);
    settle(&mut tab.rt, 4);
    assert!(!tab.has(&talk_key(NEW)) && tab.said().is_empty());
    tab.click(&number_key(true, 2));
    tab.type_text("Ok");
    tab.click(SAY);
    let same = line(2, 2, LineKind::Same);
    assert_eq!(tab.said(), [new_at(same, same, "Ok", false)]);
    // So what is above it is of the new side, also from the number of the old one.
    tab.click(&number_key(true, 2));
    tab.type_text("Both");
    tab.click(MORE);
    tab.click(SAY);
    let above = line(2, 1, LineKind::Added);
    assert_eq!(tab.said(), [new_at(above, same, "Both", false)]);
}

/// GT-185: an answer and the end of a conversation; what the server refuses stays in the field with the reason, and what it
/// says next is shown in place.
#[test]
fn g29_gt185_an_answer_at_a_line_and_its_end() {
    let mut tab = tab(&[at(1, "d1", &["Why?"], Some(false))]);
    tab.click(&answer_key("d1"));
    assert!(element(&tab.rt, COMMENT).focused);
    tab.type_text("So");
    *tab.source.refused.lock().unwrap() = Some(Trouble::Forbidden("locked".into()));
    tab.click(SAY);
    assert!(label(&tab.rt, TROUBLE).unwrap().contains("locked"));
    assert_eq!(element(&tab.rt, COMMENT).text.as_deref(), Some("So"));
    let answer = Say::Answer {
        conversation: "d1".into(),
        body: "So".into(),
        is_draft: false,
    };
    assert_eq!(tab.said(), std::slice::from_ref(&answer));
    *tab.source.refused.lock().unwrap() = None;
    tab.click(SAY);
    assert_eq!(tab.said(), [answer]);
    assert!(!tab.has(COMMENT) && !tab.has(TROUBLE));

    tab.click(&resolve_key("d1"));
    let resolve = Say::Resolve {
        conversation: "d1".into(),
        is_resolved: true,
    };
    assert_eq!(tab.said(), [resolve]);
    let now = [at(1, "d1", &["Why?", "So"], Some(true))];
    tab.reviews.keep_talk(talk(Hosting::GitLab, &now));
    settle(&mut tab.rt, 6);
    assert!(tab.has(&resolved_key("d1")) && !tab.has(&answer_key("d1")));
}

/// G29: the command begins a conversation at the lines of the current difference; GitHub has no drafts one by one. Without a
/// merge request the numbers are numbers and the command does nothing.
#[test]
fn g29_the_command_and_a_difference_of_no_review() {
    let mut tab = tab_of(Hosting::GitHub, &[]);
    run(&mut tab.rt, COMMENT_LINE);
    settle(&mut tab.rt, 4);
    assert!(element(&tab.rt, COMMENT).focused);
    assert!(tab.has(SAY) && !tab.has(SAY_LATER));
    let top = tab.block(NEW).0;
    assert!(top >= tab.line("B") + LINE - 1. && top < tab.line("c"));
    tab.click(LEAVE);
    assert!(!tab.has(COMMENT));

    let source = Fake::new(OLD, AFTER);
    *source.reviews.lock().unwrap() = Some(tab.reviews.clone());
    let (mut rt, _view, _) = open(&source, &DiffKey::working(PATH));
    run(&mut rt, COMMENT_LINE);
    settle(&mut rt, 4);
    assert!(found(&rt, COMMENT).is_none());
    assert!(found(&rt, &number_key(false, 1)).is_none());
}

/// L37, LG-141: at the lines of the changes of the person the field writes a note for the agent. It stands under its line, goes
/// with it when the file changes, and nothing goes to a server.
#[test]
fn l37_lg141_a_note_for_the_agent() {
    let source = Fake::new(OLD, AFTER);
    source.has_an_agent.store(true, Ordering::SeqCst);
    let reviews = Arc::new(ReviewState::default());
    *source.reviews.lock().unwrap() = Some(reviews.clone());
    let key = DiffKey::working(PATH);
    let (mut rt, view, _) = open(&source, &key);
    drop(view);
    settle(&mut rt, 6);
    let mut tab = Tab {
        rt,
        source,
        reviews,
    };
    tab.click(&number_key(false, 1));
    assert!(tab.has(SAY) && !tab.has(SAY_LATER), "nobody keeps drafts");
    tab.type_text("Why");
    tab.click(SAY);
    let notes = tab.reviews.notes();
    let [note] = &notes[..] else {
        panic!("one note: {notes:?}");
    };
    assert_eq!((note.path.as_str(), note.lines.last), (PATH, 1));
    assert_eq!((note.text.as_str(), note.body.as_str()), ("B", "Why"));
    assert!(!tab.has(COMMENT) && tab.said().is_empty());
    let id = note_id(note.id);
    let under = |tab: &Tab, line: &str, next: &str| {
        let (top, bottom) = tab.block(&id);
        top >= tab.line(line) + LINE - 1. && bottom <= tab.line(next) + 1.
    };
    assert!(under(&tab, "B", "c"));

    // Another line over it.
    tab.source.set(Ok(sides(OLD, "new\na\nB\nc\nd\ne\n")));
    settle(&mut tab.rt, 6);
    assert!(under(&tab, "B", "c"));

    tab.click(&format!("{SEND_NOTES}-{}", note.id));
    assert_eq!(tab.source.sent.load(Ordering::SeqCst), 1);
    tab.click(&remove_key(note.id));
    assert!(!tab.has(&talk_key(&id)) && tab.reviews.notes().is_empty());
}

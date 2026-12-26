//! What people say at the lines of a difference of a merge request (G29, GT-185, docs/decisions/0200): each conversation is a
//! block under its line, over the columns of the code, and the rows have room for it. A press on the number of a line begins
//! one; it is said at once or kept as a draft. A resolved conversation is one line until the person opens it.
//!
//! At the lines of the changes of the person the same block is a note for an agent (L37, docs/decisions/0212): nothing goes
//! to a server, and all the notes go to Claude Code as one message ([`crate::review::notes`]).
//!
//! What the server said comes from the page of the merge request ([`crate::review::ReviewState::keep_talk`]); what the person
//! says here goes to the server through the source of the tab, which reads it again.

use std::{
    cell::{Cell, RefCell},
    collections::{HashMap, HashSet},
    pin::pin,
    rc::Rc,
    sync::Arc,
};

use rune::{
    El, Key, KeyEvent, KeyHandler, ScrollSpec, TextEdit, TextStyle, Tx, TxHandler, col, row, text,
    text_input,
};
use webcyclone_plugin_api::{BoxFuture, hosting::Kind, texts::Message, themes::ColorRole};
use webcyclone_view_api::{
    Look, UI_TEXT_SIZE,
    controls::{self, Face},
};

use super::{
    Core, Inner,
    draw::ROOT,
    rows::{Anchor, Row},
};
use crate::{
    diff::DiffKey,
    log::Zone,
    review::{
        ReviewState,
        detail::{Conversation, Note, Say},
        lines::{Chosen, Talk},
        notes::NoteForAgent,
        said,
        server::Trouble,
    },
    views::{
        alarm::Alarm,
        log::write_date,
        parts::{Given, ring, small},
        review::{plate, pressed},
    },
};

/// The field, and its buttons.
pub const COMMENT: &str = "git-diff-comment";
pub const SAY: &str = "git-diff-say";
pub const SAY_LATER: &str = "git-diff-say-later";
pub const LEAVE: &str = "git-diff-leave";
/// A new conversation takes one line more above, or one less.
pub const MORE: &str = "git-diff-one-line-more";
pub const FEWER: &str = "git-diff-one-line-less";
/// All the notes for the agent go to it.
pub const SEND_NOTES: &str = "git-diff-send-notes";
/// Why the server did not take what was said.
pub const TROUBLE: &str = "git-diff-talk-trouble";

/// The key of a conversation, by its id; the one that is begun is [`NEW`].
pub fn talk_key(id: &str) -> String {
    format!("git-diff-talk:{id}")
}
pub fn answer_key(id: &str) -> String {
    format!("git-diff-answer:{id}")
}
pub fn resolve_key(id: &str) -> String {
    format!("git-diff-resolve:{id}")
}
/// The key of a resolved conversation, which a press opens and closes.
pub fn resolved_key(id: &str) -> String {
    format!("git-diff-resolved:{id}")
}
/// The id of a note for the agent among the conversations.
pub fn note_id(id: u64) -> String {
    format!("note-{id}")
}
pub fn remove_key(id: u64) -> String {
    format!("git-diff-remove-note-{id}")
}
/// The key of the number of a line, which begins a conversation, from zero.
pub fn number_key(old: bool, line: usize) -> String {
    match old {
        true => format!("git-diff-number-old-{line}"),
        false => format!("git-diff-number-new-{line}"),
    }
}

/// The id of the conversation that the person begins.
pub const NEW: &str = "new";

/// How wide a conversation may be, and the room around it.
const WIDEST: f32 = 720.;
const ROOM: f32 = 6.;
const FIELD: f32 = 88.;
/// A block that was not drawn yet has so many rows.
const FIRST_GUESS: usize = 5;
/// Over the columns with the signs and the words of the folds.
const OVER_THE_COLUMNS: i16 = 2;

/// What the field is for.
#[derive(Clone, Debug, PartialEq, Eq)]
enum What {
    New(Chosen),
    /// The conversation, by its id.
    Answer(String),
}

impl What {
    /// The block that the field is in.
    fn block(&self) -> &str {
        match self {
            Self::New(_) => NEW,
            Self::Answer(id) => id,
        }
    }
}

/// What a handler asks of the view, which has the field.
#[derive(Clone, Copy, Debug)]
enum Wants {
    Say { is_draft: bool },
}

/// What the server is asked to do.
struct Saying {
    block: String,
    /// The text of the field, when it is what is said.
    text: Option<String>,
    asked: BoxFuture<'static, Result<(), Trouble>>,
}

#[derive(Default)]
struct State {
    talk: Option<Arc<Talk>>,
    /// The notes for the agent at the lines of now; `None`: the difference takes none.
    notes: Option<Vec<NoteForAgent>>,
    writing: Option<What>,
    /// The resolved conversations that the person opened.
    opened: HashSet<String>,
    saying: Option<Saying>,
    /// Why the last thing was not done, and at which block.
    trouble: Option<(String, Trouble)>,
    /// How high the blocks are, once they were drawn.
    heights: HashMap<String, f32>,
}

/// What a tab keeps of the conversations.
#[derive(Default)]
pub(super) struct Talks {
    alarm: Arc<Alarm>,
    /// The news of the reviews after which the alarm is asked to ring.
    asked: Cell<Option<u64>>,
    state: RefCell<State>,
    wants: Cell<Option<Wants>>,
    /// The element that gets the focus in the next frame.
    focus: Cell<Option<&'static str>>,
    /// Grows when the field is for something else: it is empty then.
    fields: Cell<u64>,
}

/// A conversation in the rows: its id and the line it is under.
struct Block {
    id: String,
    under: Anchor,
}

fn anchor(old: bool, line: usize) -> Anchor {
    match old {
        true => Anchor::Old(line),
        false => Anchor::New(line),
    }
}

impl State {
    fn blocks(&self, key: &DiffKey) -> Vec<Block> {
        let said = self.talk.iter().flat_map(|talk| talk.of_the_file(key));
        let said = said.map(|(one, old, line)| Block {
            id: one.id.clone(),
            under: anchor(old, line),
        });
        let notes = self.notes.iter().flatten().map(|note| Block {
            id: note_id(note.id),
            under: anchor(note.lines.old, note.lines.last),
        });
        let new = match &self.writing {
            Some(What::New(chosen)) => Some(Block {
                id: NEW.to_owned(),
                under: anchor(chosen.old, chosen.last),
            }),
            _ => None,
        };
        said.chain(notes).chain(new).collect()
    }
}

impl Talks {
    pub(super) fn connect(&self, window: rune::Waker) {
        self.alarm.connect(window);
    }

    /// Whether the person may say something here.
    pub(super) fn are_there(&self) -> bool {
        let state = self.state.borrow();
        state.talk.is_some() || state.notes.is_some()
    }

    /// Whether it is for an agent, not for people.
    fn is_for_an_agent(&self) -> bool {
        self.state.borrow().notes.is_some()
    }

    /// Takes the element that gets the focus.
    pub(super) fn focus(&self) -> Option<&'static str> {
        self.focus.take()
    }
}

impl Core {
    /// Looks at what came since the last frame, and does what the handlers asked for; whether there was something.
    pub(super) fn poll_the_talk(&self, comment: &RefCell<TextEdit>) -> bool {
        let talks = &self.talks;
        if !talks.alarm.take() {
            return false;
        }
        if let Some(Wants::Say { is_draft }) = talks.wants.take() {
            let written = comment.borrow().text.clone();
            match written.trim().is_empty() {
                true => talks.focus.set(Some(COMMENT)),
                false => self.say_what_is_written(written, is_draft),
            }
        }
        self.hear_the_reviews();
        self.look_at_the_answer(&comment.borrow().text);
        true
    }

    /// Rings with the next news of the reviews.
    fn hear_the_reviews(&self) {
        let Some(reviews) = self.source.reviews() else {
            return;
        };
        loop {
            let seen = reviews.seen();
            if self.talks.asked.replace(Some(seen)) == Some(seen) {
                return;
            }
            let after = pin!(reviews.after(seen));
            if self.talks.alarm.look(after).is_none() {
                return;
            }
        }
    }

    fn look_at_the_answer(&self, written: &str) {
        let mut state = self.talks.state.borrow_mut();
        let Some(saying) = &mut state.saying else {
            return;
        };
        let Some(answer) = self.talks.alarm.look(saying.asked.as_mut()) else {
            return;
        };
        let Some(Saying { block, text, .. }) = state.saying.take() else {
            return;
        };
        if let Err(trouble) = answer {
            state.trouble = Some((block, trouble));
            return;
        }
        // What the person has written since stays, and so does the field for something else.
        let is_said = state
            .writing
            .as_ref()
            .is_some_and(|what| what.block() == block)
            && text.as_deref() == Some(written);
        if is_said {
            state.writing = None;
            self.talks.focus.set(Some(ROOT));
        }
    }

    /// Add a Review Comment of an editor (G52): the field under the line it asked for, once the file is shown.
    fn begin_what_the_editor_asked(&self) {
        let (key, is_shown) = {
            let inner = self.inner.borrow();
            (inner.key.clone(), inner.compared().is_some())
        };
        let reviews = self.source.reviews().filter(|_| is_shown);
        let Some(line) = reviews.and_then(|reviews| reviews.take_comment(&key)) else {
            return;
        };
        self.comment_on(false, line);
        self.inner.borrow_mut().go_to_the_line(line);
    }

    /// The rows have room for the conversations of the shown file, as high as they were drawn.
    pub(super) fn place_the_talk(&self) {
        self.begin_what_the_editor_asked();
        let key = self.inner.borrow().key.clone();
        let line = self.line.get();
        let rooms: Vec<(Anchor, usize)> = {
            let mut state = self.talks.state.borrow_mut();
            let reviews = self.source.reviews();
            state.talk = reviews.as_ref().and_then(|reviews| reviews.talk_of(&key));
            state.notes = reviews.and_then(|reviews| self.notes_in_the_text(&reviews));
            let blocks = state.blocks(&key).into_iter();
            let rooms = blocks.map(|block| {
                let height = state.heights.get(&block.id).filter(|_| line > 0.);
                let rows = height.map_or(FIRST_GUESS, |height| (height / line).ceil() as usize);
                (block.under, rows)
            });
            rooms.collect()
        };
        if self.inner.borrow().rooms != rooms {
            self.keeping_the_place(|inner| inner.rooms = rooms);
        }
        // What stands in the rows is drawn anew.
        self.inner.borrow_mut().version += 1;
    }

    /// The notes of the shown file where their lines are now; `None`: nobody reads notes about this difference.
    fn notes_in_the_text(&self, reviews: &ReviewState) -> Option<Vec<NoteForAgent>> {
        let inner = self.inner.borrow();
        let key = &inner.key;
        let is_of_the_person = key.is_working() && !key.is_of_two() && self.source.has_an_agent();
        let compared = inner.compared().filter(|_| is_of_the_person)?;
        let mut notes = reviews.notes();
        notes.retain(|note| note.path == key.path);
        if notes.is_empty() {
            return Some(notes);
        }
        let difference = &compared.difference;
        let lines = difference.lines(false, 0..difference.line_count(false));
        let lines: Vec<String> = lines.into_iter().map(without_break).collect();
        let notes = notes.into_iter().map(|note| note.in_text(&lines));
        Some(notes.collect())
    }

    /// Another file is shown: what was begun was about a line of the one before.
    pub(super) fn leave_the_talk(&self) {
        let mut state = self.talks.state.borrow_mut();
        (state.writing, state.trouble) = (None, None);
        self.talks.alarm.ring();
    }

    fn write(&self, what: What) {
        let talks = &self.talks;
        let mut state = talks.state.borrow_mut();
        // A new conversation goes to another line with what is written.
        let goes_on = matches!((&state.writing, &what), (Some(What::New(_)), What::New(_)));
        if !goes_on && state.writing.as_ref() != Some(&what) {
            talks.fields.set(talks.fields.get() + 1);
        }
        (state.writing, state.trouble) = (Some(what), None);
        talks.focus.set(Some(COMMENT));
        talks.alarm.ring();
    }

    /// Begins a conversation under a line.
    fn comment_on(&self, old: bool, line: usize) {
        self.write(What::New(Chosen {
            old,
            first: line,
            last: line,
        }));
    }

    /// The same by the command: under the current group, the first one when the person went to none.
    pub(super) fn comment_on_the_current(&self) {
        let chosen = {
            let inner = self.inner.borrow();
            let group = inner.groups().get(inner.current.unwrap_or(0));
            let Some(group) = group.filter(|_| self.talks.are_there()) else {
                return;
            };
            let old = group.new.is_empty();
            let lines = if old { &group.old } else { &group.new };
            Chosen {
                old,
                first: lines.start,
                last: lines.end - 1,
            }
        };
        self.write(What::New(chosen));
    }

    /// The new conversation is about one line more above, or one less.
    fn stretch(&self, more: bool) {
        let mut state = self.talks.state.borrow_mut();
        if let Some(What::New(chosen)) = &mut state.writing {
            chosen.first = match more {
                true => chosen.first.saturating_sub(1),
                false => (chosen.first + 1).min(chosen.last),
            };
        }
        self.talks.alarm.ring();
    }

    pub(super) fn leave_the_field(&self) {
        self.talks.state.borrow_mut().writing = None;
        self.talks.focus.set(Some(ROOT));
        self.talks.alarm.ring();
    }

    fn say_what_is_written(&self, written: String, is_draft: bool) {
        let body = written.trim().to_owned();
        if self.talks.is_for_an_agent() {
            return self.keep_the_note(&body);
        }
        let state = self.talks.state.borrow();
        let (Some(talk), Some(what)) = (&state.talk, &state.writing) else {
            return;
        };
        let say = match what {
            What::Answer(conversation) => Say::Answer {
                conversation: conversation.clone(),
                body,
                is_draft,
            },
            What::New(chosen) => {
                let inner = self.inner.borrow();
                let Some(compared) = inner.compared() else {
                    return;
                };
                let lines = talk.lines(&inner.key, *chosen, compared.difference.exact());
                Say::New {
                    spot: Some(lines),
                    body,
                    is_draft,
                }
            }
        };
        let block = what.block().to_owned();
        drop(state);
        self.say(block, Some(written), say);
    }

    /// What is written is a note for the agent under its line.
    fn keep_the_note(&self, body: &str) {
        let Some(What::New(chosen)) = self.talks.state.borrow().writing.clone() else {
            return;
        };
        let (path, text) = {
            let inner = self.inner.borrow();
            let Some(compared) = inner.compared() else {
                return;
            };
            let line = chosen.last..chosen.last + 1;
            let text = compared.difference.lines(chosen.old, line);
            let text = text.first().map(|line| without_break(line));
            (inner.key.path.clone(), text.unwrap_or_default())
        };
        if let Some(reviews) = self.source.reviews() {
            reviews.add_note(&path, chosen, &text, body);
        }
        self.leave_the_field();
    }

    /// Asks the server, one thing at a time.
    fn say(&self, block: String, text: Option<String>, say: Say) {
        let mut state = self.talks.state.borrow_mut();
        let Some(talk) = state.talk.clone().filter(|_| state.saying.is_none()) else {
            return;
        };
        state.trouble = None;
        state.saying = Some(Saying {
            block,
            text,
            asked: self.source.say(&talk, say),
        });
        self.talks.alarm.ring();
    }

    /// A block is so high: the rows make room for it.
    fn is_so_high(&self, id: &str, height: f32) {
        let mut state = self.talks.state.borrow_mut();
        if state.heights.get(id) != Some(&height) {
            state.heights.insert(id.to_owned(), height);
            self.talks.alarm.ring();
        }
    }
}

fn without_break(line: &[u8]) -> String {
    let line = String::from_utf8_lossy(line);
    line.trim_end_matches(['\n', '\r']).to_owned()
}

/// The field is empty when it is for something else than in the last frame; `filled`: what it was for.
pub(super) fn fill_the_field(talks: &Talks, filled: &Cell<u64>, comment: &RefCell<TextEdit>) {
    if filled.replace(talks.fields.get()) != talks.fields.get() {
        *comment.borrow_mut() = TextEdit::default();
    }
}

/// The conversations of the shown file, each at its rows.
pub(super) fn blocks(core: &Rc<Core>, inner: &Inner, comment: &TextEdit, look: &Look) -> Vec<El> {
    let state = core.talks.state.borrow();
    let drawing = Drawing {
        core,
        given: &inner.given,
        state: &state,
        comment,
        look,
        zone: Zone::try_system().ok(),
    };
    let blocks = state.blocks(&inner.key).into_iter().enumerate();
    let shown = blocks.filter_map(|(at, block)| {
        let first = inner.rows.of_block(at)?;
        // Under a fold the line itself is not in sight.
        let is_folded = first
            .checked_sub(1)
            .and_then(|above| inner.rows.get(above))
            .is_some_and(|row| matches!(row, Row::Fold { .. }));
        let content = drawing.block(&block, is_folded)?;
        let (measured, id) = (core.clone(), block.id.clone());
        let content = col()
            .key(talk_key(&block.id))
            .w_full()
            .max_w(WIDEST)
            .py(ROOM)
            .child(content)
            .on_layout_any(move |[_, _, _, height], _tx: &mut Tx| {
                measured.is_so_high(&id, height);
            });
        let place = row()
            .pin(
                Some(0.),
                Some(first as f32 * look.code_line),
                Some(0.),
                None,
            )
            .px(ROOM)
            .paint_order(OVER_THE_COLUMNS);
        // Beside each other the sides have their conversations under them.
        let is_new = matches!(block.under, Anchor::New(_));
        let place = match inner.is_split() && is_new {
            true => place.justify_end(),
            false => place,
        };
        Some(place.child(content))
    });
    shown.collect()
}

struct Drawing<'a> {
    core: &'a Rc<Core>,
    given: &'a Given,
    state: &'a State,
    comment: &'a TextEdit,
    look: &'a Look,
    zone: Option<Zone>,
}

impl Drawing<'_> {
    fn block(&self, block: &Block, is_folded: bool) -> Option<El> {
        if block.id == NEW {
            return Some(self.new_one());
        }
        let place = is_folded.then(|| {
            let (Anchor::Old(line) | Anchor::New(line)) = block.under;
            let words = Message::new("diff.talk-line").with("line", (line + 1).to_string());
            small(self.given.message(&words), self.look.muted()).shrink_by(0.)
        });
        let mut notes = self.state.notes.iter().flatten();
        if let Some(note) = notes.find(|note| note_id(note.id) == block.id) {
            return Some(self.for_the_agent(note, place));
        }
        let talk = self.state.talk.as_ref()?;
        let mut all = talk.conversations.iter();
        let conversation = all.find(|one| one.id == block.id)?;
        Some(self.conversation(conversation, place))
    }

    /// A note for the agent, and all of them on their way to it.
    fn for_the_agent(&self, note: &NoteForAgent, place: Option<El>) -> El {
        let (given, look) = (self.given, self.look);
        let title = text(given.text("diff.note-for-the-agent"))
            .font(TextStyle::new(UI_TEXT_SIZE, 600.))
            .color(look.text());
        let head = row().w_full().gap(8.).center_y().child(title);
        let reviews = self.core.source.reviews();
        let count = reviews.map_or(0, |reviews| reviews.notes().len());
        let send = Message::new("diff.send-notes").with("count", count.to_string());
        let id = note.id;
        let remove = self.does(
            remove_key(id),
            given.text("diff.remove-note"),
            move |core| {
                if let Some(reviews) = core.source.reviews() {
                    reviews.forget_notes(&[id]);
                }
            },
        );
        // One button for all of them has a key of its own under each.
        let send_key = format!("{SEND_NOTES}-{id}");
        let send = self.does(send_key, given.message(&send), |core| {
            // The command says why nothing goes.
            let _ = core.source.send_the_notes();
        });
        self.card()
            .child(head.children(place))
            .child(self.words(&note.body))
            .child(row().w_full().gap(4.).center_y().child(send).child(remove))
    }

    /// What was written, as it is.
    fn words(&self, body: &str) -> El {
        text(body.trim().to_owned())
            .font(TextStyle::new(UI_TEXT_SIZE, 400.))
            .color(self.look.text())
            .w_full()
            .wrap()
            .selectable(true)
    }

    fn card(&self) -> El {
        col()
            .role("group")
            .label(self.given.text("diff.conversation"))
            .w_full()
            .min_w(0.)
            .padding(10.)
            .gap(8.)
            .radius(6.)
            .fill(self.look.editor_card())
            .border(1., self.look.border())
    }

    fn does(&self, key: String, title: String, press: impl Fn(&Core) + 'static) -> El {
        let core = self.core.clone();
        pressed(key, self.look)
            .label(title.clone())
            .shrink_by(0.)
            .child(small(title, self.look.accent()).a11y_hidden())
            .on_press(TxHandler::any(move |_tx: &mut Tx| press(&core)))
    }

    /// The first note and the answers under it, and what the person does with it.
    fn conversation(&self, one: &Conversation, place: Option<El>) -> El {
        let (given, look) = (self.given, self.look);
        let is_opened = self.state.opened.contains(&one.id);
        let mut card = self.card();
        if one.is_resolved == Some(true) {
            card = card.child(self.resolved(one, place, is_opened));
            if !is_opened {
                return card.padding(4.);
            }
        } else if let Some(place) = place {
            card = card.child(place);
        }
        let notes = one.notes.iter().enumerate();
        card = card.children(notes.map(|(at, note)| match at {
            0 => self.note(note),
            _ => self.note(note).pl(16.),
        }));
        let trouble = self.trouble(&one.id);
        // A draft of one's own is not answered.
        if one.is_draft() {
            return card.children(trouble);
        }
        if self.state.writing == Some(What::Answer(one.id.clone())) {
            return card.child(self.field().pl(16.)).children(trouble);
        }
        let answers = What::Answer(one.id.clone());
        let answer = self.does(
            answer_key(&one.id),
            given.text("review.answer"),
            move |core| core.write(answers.clone()),
        );
        let mut line = row().w_full().gap(4.).center_y().child(answer);
        if let Some(is_resolved) = one.is_resolved {
            let title = match is_resolved {
                true => "review.unresolve",
                false => "review.resolve-it",
            };
            let (id, say) = (
                one.id.clone(),
                Say::Resolve {
                    conversation: one.id.clone(),
                    is_resolved: !is_resolved,
                },
            );
            let title = given.text(title);
            line = line.child(self.does(resolve_key(&one.id), title, move |core| {
                core.say(id.clone(), None, say.clone());
            }));
        }
        if self.is_asking(&one.id) {
            let words = small(given.text("diff.talk-sends"), look.muted());
            line = line.child(words.role("status"));
        }
        card.child(line).children(trouble)
    }

    /// The line of a resolved conversation: who began it and how.
    fn resolved(&self, one: &Conversation, place: Option<El>, is_opened: bool) -> El {
        let (given, look) = (self.given, self.look);
        let first = one.notes.first();
        let begins = first.map_or_else(String::new, |note| {
            let line = note.body.trim().lines().next().unwrap_or_default();
            format!("{}: {line}", note.author.shown())
        });
        let (core, id) = (self.core.clone(), one.id.clone());
        let words = given.text("review.resolved");
        pressed(resolved_key(&one.id), look)
            .label(format!("{words} {begins}"))
            .expanded(is_opened)
            .w_full()
            .min_w(0.)
            .gap(8.)
            .children(place)
            .child(plate(words, look.muted()).shrink_by(0.).a11y_hidden())
            .child(
                small(begins, look.muted())
                    .truncate()
                    .min_w(0.)
                    .shrink()
                    .a11y_hidden(),
            )
            .on_press(TxHandler::any(move |_tx: &mut Tx| {
                let opened = &mut core.talks.state.borrow_mut().opened;
                if !opened.remove(&id) {
                    opened.insert(id.clone());
                }
                core.talks.alarm.ring();
            }))
    }

    fn note(&self, note: &Note) -> El {
        let (given, look) = (self.given, self.look);
        // A draft is of the person, whose name the server does not say again.
        let own = self.state.talk.as_ref().filter(|_| note.is_draft);
        let author = own.map_or(&note.author, |talk| &talk.project.account.person);
        let name = text(author.shown().to_owned()).font(TextStyle::new(UI_TEXT_SIZE, 600.));
        let when = match note.is_draft {
            true => plate(given.text("reviews.draft"), look.accent()),
            false => {
                let date = write_date(note.created, self.zone.as_ref(), given, None);
                small(date, look.muted())
            }
        };
        let head = row()
            .w_full()
            .min_w(0.)
            .gap(8.)
            .center_y()
            .child(name.color(look.text()).truncate().min_w(0.).shrink())
            .child(when.shrink_by(0.));
        let body = self.words(&note.body);
        col().w_full().min_w(0.).gap(4.).child(head).child(body)
    }

    fn new_one(&self) -> El {
        let (given, look) = (self.given, self.look);
        let Some(What::New(chosen)) = &self.state.writing else {
            return self.card();
        };
        let words = match chosen.first == chosen.last {
            true => Message::new("diff.talk-line").with("line", (chosen.last + 1).to_string()),
            false => Message::new("diff.talk-lines")
                .with("first", (chosen.first + 1).to_string())
                .with("last", (chosen.last + 1).to_string()),
        };
        let mut line = row()
            .w_full()
            .gap(8.)
            .center_y()
            .child(small(given.message(&words), look.muted()).shrink_by(0.));
        if chosen.first > 0 {
            let title = given.text("diff.talk-one-line-more");
            line = line.child(self.does(MORE.to_owned(), title, |core| core.stretch(true)));
        }
        if chosen.first < chosen.last {
            let title = given.text("diff.talk-one-line-less");
            line = line.child(self.does(FEWER.to_owned(), title, |core| core.stretch(false)));
        }
        self.card()
            .child(line)
            .child(self.field())
            .children(self.trouble(NEW))
    }

    fn is_asking(&self, block: &str) -> bool {
        let saying = self.state.saying.as_ref();
        saying.is_some_and(|saying| saying.block == block)
    }

    fn trouble(&self, block: &str) -> Option<El> {
        let (of, trouble) = self.state.trouble.as_ref()?;
        let words = self.given.message(&said(trouble));
        let words = small(words, self.look.color(ColorRole::Error));
        (of == block).then(|| words.key(TROUBLE).role("alert").w_full().wrap())
    }

    /// The field with its buttons. Cmd+Enter says it, Escape leaves it.
    fn field(&self) -> El {
        let (given, look) = (self.given, self.look);
        let (label, hint) = match self.state.notes {
            Some(_) => ("diff.note-for-the-agent", "diff.note-hint"),
            None => ("review.comment-label", "review.comment-hint"),
        };
        let input = text_input(self.comment, controls::TEXT)
            .key(COMMENT)
            .label(given.text(label))
            .placeholder(given.text(hint), look.muted())
            .return_inserts_newline(true)
            .w_full()
            .min_h(FIELD - 2.)
            .px(10.)
            .py(8.)
            .color(look.text());
        let input = match &given.host {
            Some(host) => host.field(COMMENT, input),
            None => input,
        };
        let keys = self.core.clone();
        let on_key = move |event: &KeyEvent, _tx: &mut Tx| match event.key {
            Key::Enter if event.mods.cmd || event.mods.ctrl => {
                keys.ask_to_say(false);
                true
            }
            Key::Escape => {
                keys.leave_the_field();
                true
            }
            _ => false,
        };
        let place = col()
            .key("git-diff-comment-place")
            .w_full()
            .h(FIELD)
            .radius(controls::RADIUS)
            .clip_rounded(controls::RADIUS)
            .fill(look.field())
            .border(1., look.field_border())
            .focus_within_ring(2., 0., ring(look))
            .scroll(ScrollSpec::default())
            .child(input.on_input_key_handler(KeyHandler::any(on_key)));
        col()
            .w_full()
            .min_w(0.)
            .gap(6.)
            .child(given.scroll_bar(place, false, look))
            .child(self.buttons())
    }

    fn buttons(&self) -> El {
        let (given, look) = (self.given, self.look);
        let is_busy = self.state.saying.is_some();
        let button = |key: &str, title: &str, face, press: fn(&Core)| {
            let title = given.text(title);
            let core = self.core.clone();
            // The focus stays in the field: what the server refuses is changed and said again.
            controls::small(match is_busy {
                true => controls::idle_button(key, title, face, look),
                false => {
                    let press = TxHandler::any(move |_tx: &mut Tx| press(&core));
                    controls::button(key, title, face, look, press)
                        .keyboard_focus_only()
                        .preserve_focus_on_press(true)
                }
            })
        };
        let mut line = row().w_full().min_w(0.).gap(6.).center_y().flex_wrap();
        let title = match self.state.notes {
            Some(_) => "diff.add-note",
            None => "review.comment-now",
        };
        line = line.child(button(SAY, title, Face::Main, |core| {
            core.ask_to_say(false);
        }));
        // GitHub keeps no drafts one by one.
        let talk = self.state.talk.as_ref();
        if talk.is_some_and(|talk| talk.project.account.kind == Kind::GitLab) {
            let later = |core: &Core| core.ask_to_say(true);
            line = line.child(button(
                SAY_LATER,
                "review.save-as-draft",
                Face::Plain,
                later,
            ));
        }
        line.child(button(LEAVE, "reviews.cancel", Face::Plain, |core| {
            core.leave_the_field();
        }))
    }
}

impl Core {
    fn ask_to_say(&self, is_draft: bool) {
        self.talks.wants.set(Some(Wants::Say { is_draft }));
        self.talks.alarm.ring();
    }
}

/// The number of a line begins a conversation when it is pressed; `number` is what the lane has there, first the side and the
/// line it is of, then the ones that the conversation is about.
pub(super) fn on_a_number(
    core: &Rc<Core>,
    number: El,
    ((is_old, number_of), (old, line)): ((bool, usize), (bool, usize)),
    given: &Given,
    look: &Look,
) -> El {
    let title = match core.talks.is_for_an_agent() {
        true => "diff.note-on-line",
        false => "diff.comment-on-line",
    };
    let title = Message::new(title).with("line", (line + 1).to_string());
    let title = given.message(&title);
    let core = core.clone();
    number
        .key(number_key(is_old, number_of))
        .role("button")
        .label(title.clone())
        .help(title)
        .hover(look.hover())
        .on_press(TxHandler::any(move |_tx: &mut Tx| {
            core.comment_on(old, line)
        }))
}

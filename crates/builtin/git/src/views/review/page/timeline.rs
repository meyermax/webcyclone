//! The conversation of a merge request (G28, G29, GT-183, GT-185): its description, what happened with it and what people
//! said, the oldest first; what the person says there. The texts are shown as they are written: the views of the plugins
//! have no Markdown.

use std::rc::Rc;

use rune::{Color, El, Key, KeyEvent, TextEdit, TextStyle, Tx, TxHandler, col, row, text};
use webcyclone_plugin_api::{texts::Message, themes::ColorRole};
use webcyclone_view_api::{Look, Says as _, UI_TEXT_SIZE, controls::Face};

use super::{
    super::{
        super::{
            log::write_date,
            parts::{Given, small},
            rows::List,
        },
        draw::{plate, pressed},
    },
    Core,
    model::Model,
    talk::{REACTIONS, Shows, What, id_of, picture},
    writing,
};
use crate::review::{
    commands::{SEND_DRAFTS, WRITE},
    detail::{Conversation, Detail, Entry, Note, Say, Spot},
    model::{Person, Stage, Time},
    said,
};

/// The conversation: it takes the focus.
pub const TIMELINE: &str = "git-review-timeline";
/// Shows the entries before the last ones.
pub const EARLIER: &str = "git-review-earlier";

/// Begins a conversation about the whole merge request.
pub const ADD: &str = "git-review-add";

/// The keys of what is done with a conversation, by its id, and with a note.
pub fn answer_key(conversation: &str) -> String {
    format!("git-review-answer:{conversation}")
}
pub fn resolve_key(conversation: &str) -> String {
    format!("git-review-resolve:{conversation}")
}
pub fn spot_key(conversation: &str) -> String {
    format!("git-review-spot:{conversation}")
}
pub fn note_key(note: u64) -> String {
    format!("git-review-note-{note}")
}
pub fn edit_key(note: u64) -> String {
    format!("git-review-edit-{note}")
}
pub fn delete_key(note: u64) -> String {
    format!("git-review-delete-{note}")
}
/// The key of a reaction under a note, there or offered, and of the button that offers them.
pub fn react_key(note: u64, name: &str) -> String {
    format!("git-review-react-{note}:{name}")
}
pub fn react_menu_key(note: u64) -> String {
    format!("git-review-react-{note}")
}
/// The key of the button that chooses which conversations are shown.
pub fn shows_key(shows: Shows) -> String {
    format!("git-review-shows:{}", title_of(shows))
}

fn title_of(shows: Shows) -> &'static str {
    match shows {
        Shows::All => "review.show-all",
        Shows::Unresolved => "review.show-unresolved",
        Shows::Nothing => "review.show-nothing",
    }
}

/// So many of the last entries are shown by themselves: every one of them is laid out, in sight or not.
pub(super) const LAST: usize = 100;
/// How far the arrows scroll.
const STEP: f32 = 40.;

pub(super) fn view(
    core: &Rc<Core>,
    given: &Given,
    model: &Model,
    detail: &Detail,
    comment: &TextEdit,
    look: &Look,
) -> El {
    let drawing = Drawing {
        core,
        given,
        model,
        comment,
        look,
    };
    let mut content = col().w_full().padding(12.).gap(12.);
    let description = detail.description.trim();
    content = content.child(match description.is_empty() {
        true => small(given.text("review.no-description"), look.muted()),
        false => words(description, look).key("git-review-description"),
    });
    match (model.timeline.get(), model.timeline.trouble()) {
        (Some(entries), _) => {
            let entries: Vec<(usize, &Entry)> = entries
                .iter()
                .enumerate()
                .filter(|(_, entry)| model.shows.has(entry))
                .collect();
            if entries.is_empty() && model.shows == Shows::Unresolved {
                content = content.child(small(given.text("review.all-resolved"), look.muted()));
            }
            let hidden = match model.shows_all {
                true => 0,
                false => entries.len().saturating_sub(LAST),
            };
            if hidden > 0 {
                content = content.child(earlier(core, given, hidden, look));
            }
            let shown = entries.into_iter().skip(hidden);
            content =
                content.children(shown.map(|(at, entry)| drawing.entry(entry).key(entry_key(at))));
        }
        (None, Some(trouble)) => {
            let why = text(given.message(&said(trouble))).role("alert").wrap();
            content = content.child(why.color(look.color(ColorRole::Error)));
        }
        (None, None) => {
            let reading = small(given.text("reviews.reading"), look.muted());
            content = content.child(reading.role("status"));
        }
    }
    let content = content.child(match &model.writing {
        Some(new) if matches!(new.what, What::New | What::Changes(_)) => {
            writing::view(core, given, model, new, comment, look)
        }
        _ => {
            let title = "commands.review-comment";
            row().child(super::draw::act(core, given, look, WRITE, title, Face::Plain).key(ADD))
        }
    });
    let list = List {
        key: TIMELINE,
        role: "list",
        label: given.text("review.timeline"),
        contexts: Vec::new(),
        place: &core.timeline,
        look,
    };
    let keys = core.clone();
    let on_key = move |event: &KeyEvent, tx: &mut Tx| scroll(&keys, event, tx);
    given.scroll_bar(list.around(content, on_key), false, look)
}

fn entry_key(at: usize) -> String {
    format!("git-review-entry-{at}")
}

fn scroll(core: &Core, event: &KeyEvent, tx: &mut Tx) -> bool {
    if event.mods.cmd || event.mods.ctrl || event.mods.alt || event.mods.shift {
        return false;
    }
    let (offset, height) = core.timeline.sight();
    let to = match event.key {
        Key::Up => offset - STEP,
        Key::Down => offset + STEP,
        Key::PageUp => offset - height,
        Key::PageDown => offset + height,
        Key::Home => 0.,
        Key::End => f32::MAX,
        _ => return false,
    };
    tx.scroll_to_y(TIMELINE, to.max(0.));
    true
}

fn earlier(core: &Rc<Core>, given: &Given, hidden: usize, look: &Look) -> El {
    let title = Message::new("review.earlier").with("count", hidden.to_string());
    let title = given.message(&title);
    let show = core.clone();
    row().child(
        pressed(EARLIER.to_owned(), look)
            .label(title.clone())
            .child(small(title, look.accent()).a11y_hidden())
            .on_press(TxHandler::any(move |_tx: &mut Tx| {
                show.model.borrow_mut().shows_all = true;
            })),
    )
}

fn words(words: &str, look: &Look) -> El {
    text(words.to_owned())
        .font(TextStyle::new(UI_TEXT_SIZE, 400.))
        .color(look.text())
        .w_full()
        .wrap()
        .selectable(true)
}

/// What stands at the right of the bar: which conversations are shown, and the drafts that wait to be sent.
pub(super) fn bar(core: &Rc<Core>, given: &Given, model: &Model, look: &Look) -> Vec<El> {
    let mut bar = Vec::new();
    let drafts = model.drafts();
    if drafts > 0 {
        let title = Message::new("review.send-drafts").with("count", drafts.to_string());
        let title = given.message(&title);
        let button = pressed(super::button_key(SEND_DRAFTS), look)
            .label(title.clone())
            .help(given.tooltip(&title, SEND_DRAFTS))
            .shrink_by(0.)
            .child(small(title, look.accent()).a11y_hidden())
            .on_press(core.command(SEND_DRAFTS));
        bar.push(button);
    }
    bar.extend(Shows::ALL.map(|shows| {
        let is_on = model.shows == shows;
        let title = given.text(title_of(shows));
        let choose = core.clone();
        let button = pressed(shows_key(shows), look)
            .role("radio")
            .label(title.clone())
            .says_checked(is_on)
            .shrink_by(0.)
            .child(small(title, look.text()).a11y_hidden())
            .on_press(TxHandler::any(move |_tx: &mut Tx| {
                choose.model.borrow_mut().shows = shows;
            }));
        match is_on {
            true => button.fill(look.selected_row()),
            false => button,
        }
    }));
    bar
}

struct Drawing<'a> {
    core: &'a Rc<Core>,
    given: &'a Given,
    model: &'a Model,
    comment: &'a TextEdit,
    look: &'a Look,
}

impl Drawing<'_> {
    fn date(&self, time: Time) -> String {
        write_date(time, self.core.zone.as_ref(), self.given, None)
    }

    fn entry(&self, entry: &Entry) -> El {
        let event = |person: &Person, what: String, time: Time| {
            let line = format!("{} {what}  {}", person.shown(), self.date(time));
            let line = small(line, self.look.muted()).w_full().wrap();
            line.selectable(true).role("listitem")
        };
        match entry {
            Entry::Event { by, what, time } => event(by, what.clone(), *time),
            Entry::Did { by, did, time } => event(by, self.given.message(did), *time),
            Entry::Stage { by, stage, time } => {
                let what = match stage {
                    Stage::Open => "review.reopened",
                    Stage::Merged => "review.merged",
                    Stage::Closed => "review.closed",
                };
                event(by, self.given.text(what), *time)
            }
            Entry::Conversation(conversation) => self.conversation(conversation),
        }
    }

    /// Words that do something, beside what they are about.
    fn does(&self, key: String, title: &str, color: Color, press: impl Fn(&Core) + 'static) -> El {
        let title = self.given.text(title);
        let core = self.core.clone();
        pressed(key, self.look)
            .label(title.clone())
            .shrink_by(0.)
            .child(small(title, color).a11y_hidden())
            .on_press(TxHandler::any(move |_tx: &mut Tx| press(&core)))
    }

    /// A conversation: where it is, whether it is resolved, the first note and the answers under it, and what the person
    /// does with it.
    fn conversation(&self, conversation: &Conversation) -> El {
        let (given, look) = (self.given, self.look);
        let mut block = col()
            .role("listitem")
            .w_full()
            .min_w(0.)
            .padding(10.)
            .gap(8.)
            .radius(6.)
            .border(1., look.border());
        let resolved = conversation
            .is_resolved
            .map(|is_resolved| match is_resolved {
                true => ("review.resolved", look.muted()),
                false => ("review.unresolved", look.color(ColorRole::Warning)),
            });
        let resolved = resolved.map(|(words, color)| plate(given.text(words), color).shrink_by(0.));
        let spot = conversation.spot.as_ref();
        let place = spot.map(|spot| self.place(&conversation.id, spot));
        if place.is_some() || resolved.is_some() {
            let line = row().w_full().min_w(0.).gap(8.).center_y();
            block = block.child(line.children(place).children(resolved));
        }
        let notes = conversation.notes.iter().enumerate();
        block = block.children(notes.map(|(at, note)| {
            let own = self.note(conversation, note).key(note_key(note.id));
            match at {
                0 => own,
                _ => own.pl(16.),
            }
        }));
        // A draft of one's own is edited, not answered.
        if conversation.is_draft() {
            return block;
        }
        let answers = What::Answer(conversation.id.clone());
        if let Some(own) = self
            .model
            .writing
            .as_ref()
            .filter(|own| own.what == answers)
        {
            let field = writing::view(self.core, given, self.model, own, self.comment, look);
            return block.child(field.pl(16.));
        }
        let mut line = row().w_full().gap(4.).center_y().child(self.does(
            answer_key(&conversation.id),
            "review.answer",
            look.accent(),
            move |core| core.write(answers.clone()),
        ));
        if let Some(is_resolved) = conversation.is_resolved {
            let title = match is_resolved {
                true => "review.unresolve",
                false => "review.resolve-it",
            };
            let say = Say::Resolve {
                conversation: conversation.id.clone(),
                is_resolved: !is_resolved,
            };
            let key = resolve_key(&conversation.id);
            line = line.child(self.does(key, title, look.accent(), move |core| {
                core.say(say.clone());
            }));
        }
        block.child(line)
    }

    /// Where a conversation is: a press opens the difference of the file.
    fn place(&self, conversation: &str, spot: &Spot) -> El {
        let words = place_of(spot);
        let (core, path) = (self.core.clone(), spot.path.clone());
        pressed(spot_key(conversation), self.look)
            .label(words.clone())
            .help(self.given.text("review.show-the-difference"))
            .min_w(0.)
            .shrink()
            .child(
                small(words, self.look.accent())
                    .truncate()
                    .min_w(0.)
                    .a11y_hidden(),
            )
            .on_press(TxHandler::any(move |_tx: &mut Tx| {
                let mut model = core.model.borrow_mut();
                model.open_the_file(&*core.source, &path);
            }))
    }

    /// Who and when, what they said, the reactions, and what the person does with a note of their own.
    fn note(&self, conversation: &Conversation, note: &Note) -> El {
        let (given, look, model) = (self.given, self.look, self.model);
        let me = model.project().map(|project| &project.account.person);
        let author = match note.is_draft {
            true => me.unwrap_or(&note.author),
            false => &note.author,
        };
        let id = id_of(conversation, note);
        // The words of a review of GitHub are not changed by a program.
        let is_a_review = conversation.id.starts_with("review-");
        let is_mine = note.is_draft || (model.is_me(note.author.id) && !is_a_review);
        let name = text(author.shown().to_owned()).font(TextStyle::new(UI_TEXT_SIZE, 600.));
        let mut head = row()
            .w_full()
            .min_w(0.)
            .gap(8.)
            .center_y()
            .child(name.truncate().min_w(0.).shrink());
        head = head.child(match note.is_draft {
            true => plate(given.text("reviews.draft"), look.accent()).shrink_by(0.),
            false => small(self.date(note.created), look.muted()).shrink_by(0.),
        });
        if note.is_edited {
            head = head.child(small(given.text("review.edited"), look.muted()).shrink_by(0.));
        }
        let edits = What::Edit(id.clone());
        let mut block = col().w_full().min_w(0.).gap(4.);
        if let Some(own) = model.writing.as_ref().filter(|own| own.what == edits) {
            let field = writing::view(self.core, given, model, own, self.comment, look);
            return block.child(head).child(field);
        }
        if is_mine {
            let color = look.muted();
            head = head.child(
                self.does(edit_key(note.id), "review.edit", color, move |core| {
                    core.write(edits.clone());
                }),
            );
            let is_asked = model.deleting.as_ref() == Some(&id);
            // What is deleted does not come back: the button asks first, in its own place.
            let (title, color) = match is_asked {
                true => ("review.delete-really", look.color(ColorRole::Error)),
                false => ("review.delete", look.muted()),
            };
            head =
                head.child(self.does(
                    delete_key(note.id),
                    title,
                    color,
                    move |core| match is_asked {
                        true => core.say(Say::Delete(id.clone())),
                        false => core.model.borrow_mut().deleting = Some(id.clone()),
                    },
                ));
        }
        block = block.child(head).child(words(note.body.trim(), look));
        match note.is_draft || is_a_review {
            true => block,
            false => block.child(self.reactions(&conversation.id, note)),
        }
    }

    /// The reactions that are there with how many people left them, and the button that offers the others.
    fn reactions(&self, conversation: &str, note: &Note) -> El {
        let (given, look) = (self.given, self.look);
        let is_offering = self.model.reacting == Some(note.id);
        let mut line = row().w_full().min_w(0.).gap(4.).center_y().flex_wrap();
        for reaction in &note.reactions {
            let who = reaction.by.iter().map(Person::shown);
            let who: Vec<&str> = who.filter(|name| !name.is_empty()).collect();
            let words = format!("{} {}", picture(&reaction.name), reaction.by.len());
            let is_mine = reaction.by.iter().any(|by| self.model.is_me(by.id));
            let spoken = Message::new("review.reaction")
                .with("name", reaction.name.as_str())
                .with("people", who.join(", "));
            let chip = self.reaction(
                conversation,
                note,
                &reaction.name,
                (words, given.message(&spoken)),
            );
            let chip = chip.says_checked(is_mine).border(1., look.border());
            line = line.child(match is_mine {
                true => chip.fill(look.selected_row()),
                false => chip,
            });
        }
        if is_offering {
            let is_there = |name: &str| note.reactions.iter().any(|one| one.name == name);
            let others = REACTIONS.iter().filter(|(name, _)| !is_there(name));
            return line.children(others.map(|(name, picture)| {
                let words = ((*picture).to_owned(), (*name).to_owned());
                self.reaction(conversation, note, name, words)
            }));
        }
        let id = note.id;
        line.child(self.does(
            react_menu_key(id),
            "review.react",
            look.muted(),
            move |core| core.model.borrow_mut().reacting = Some(id),
        ))
    }

    fn reaction(
        &self,
        conversation: &str,
        note: &Note,
        name: &str,
        (words, spoken): (String, String),
    ) -> El {
        let say = self.model.react(conversation, note, name);
        let core = self.core.clone();
        pressed(react_key(note.id, name), self.look)
            .label(spoken.clone())
            .help(spoken)
            .shrink_by(0.)
            .child(small(words, self.look.text()).a11y_hidden())
            .on_press(TxHandler::any(move |_tx: &mut Tx| {
                if let Some(say) = say.clone() {
                    core.say(say);
                }
            }))
    }
}

/// `src/pay.ts:12`, the line as a person counts them.
fn place_of(spot: &Spot) -> String {
    let (path, line) = match (spot.new_line, spot.old_line) {
        (Some(line), _) => (&spot.path, Some(line)),
        (None, line) => (&spot.old_path, line),
    };
    match line {
        Some(line) => format!("{path}:{}", line + 1),
        None => path.clone(),
    }
}

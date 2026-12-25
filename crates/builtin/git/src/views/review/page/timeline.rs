//! The conversation of a merge request (G28, GT-183): its description, what happened with it and what people said, the
//! oldest first. The texts are shown as they are written: the views of the plugins have no Markdown.

use std::rc::Rc;

use rune::{El, Key, KeyEvent, TextStyle, Tx, TxHandler, col, row, text};
use webcyclone_plugin_api::{texts::Message, themes::ColorRole};
use webcyclone_view_api::{Look, UI_TEXT_SIZE};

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
};
use crate::review::{
    detail::{Conversation, Detail, Entry, Note, Spot},
    model::{Person, Stage, Time},
    said,
};

/// The conversation: it takes the focus.
pub const TIMELINE: &str = "git-review-timeline";
/// Shows the entries before the last ones.
pub const EARLIER: &str = "git-review-earlier";

/// So many of the last entries are shown by themselves: every one of them is laid out, in sight or not.
pub(super) const LAST: usize = 100;
/// How far the arrows scroll.
const STEP: f32 = 40.;

pub(super) fn view(
    core: &Rc<Core>,
    given: &Given,
    model: &Model,
    detail: &Detail,
    look: &Look,
) -> El {
    let mut content = col().w_full().padding(12.).gap(12.);
    let description = detail.description.trim();
    content = content.child(match description.is_empty() {
        true => small(given.text("review.no-description"), look.muted()),
        false => words(description, look).key("git-review-description"),
    });
    match (model.timeline.get(), model.timeline.trouble()) {
        (Some(entries), _) => {
            let hidden = match model.shows_all {
                true => 0,
                false => entries.len().saturating_sub(LAST),
            };
            if hidden > 0 {
                content = content.child(earlier(core, given, hidden, look));
            }
            let shown = entries.iter().skip(hidden).enumerate();
            content = content.children(
                shown.map(|(at, entry)| one(core, given, entry, look).key(entry_key(hidden + at))),
            );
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
    let list = List {
        key: TIMELINE,
        role: "list",
        label: given.text("review.timeline"),
        contexts: Vec::new(),
        place: &core.timeline,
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

/// Who and when, over what they said or did.
fn by(core: &Core, given: &Given, person: &Person, time: Time, look: &Look) -> El {
    let date = write_date(time, core.zone.as_ref(), given, None);
    let name = text(person.shown().to_owned()).font(TextStyle::new(UI_TEXT_SIZE, 600.));
    row()
        .w_full()
        .min_w(0.)
        .gap(8.)
        .center_y()
        .child(name.truncate().min_w(0.).shrink())
        .child(small(date, look.muted()).shrink_by(0.))
}

fn one(core: &Rc<Core>, given: &Given, entry: &Entry, look: &Look) -> El {
    let event = |person: &Person, what: String, time: Time| {
        let date = write_date(time, core.zone.as_ref(), given, None);
        let line = format!("{} {what}  {date}", person.shown());
        let line = small(line, look.muted()).w_full().wrap().selectable(true);
        line.role("listitem")
    };
    match entry {
        Entry::Event { by, what, time } => event(by, what.clone(), *time),
        Entry::Stage { by, stage, time } => {
            let what = match stage {
                Stage::Open => "review.reopened",
                Stage::Merged => "review.merged",
                Stage::Closed => "review.closed",
            };
            event(by, given.text(what), *time)
        }
        Entry::Conversation(conversation) => said_by_people(core, given, conversation, look),
    }
}

/// A conversation: where it is, whether it is resolved, the first note and the answers under it.
fn said_by_people(core: &Rc<Core>, given: &Given, conversation: &Conversation, look: &Look) -> El {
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
    let place = conversation.spot.as_ref().map(|spot| {
        let place = small(place_of(spot), look.muted()).selectable(true);
        place.truncate().min_w(0.).shrink()
    });
    if place.is_some() || resolved.is_some() {
        let line = row().w_full().min_w(0.).gap(8.).center_y();
        block = block.child(line.children(place).children(resolved));
    }
    let notes = conversation.notes.iter().enumerate();
    block.children(notes.map(|(at, note)| {
        let own = said_by(core, given, note, look);
        match at {
            0 => own,
            _ => own.pl(16.),
        }
    }))
}

fn said_by(core: &Core, given: &Given, note: &Note, look: &Look) -> El {
    let mut head = by(core, given, &note.author, note.created, look);
    if note.is_edited {
        head = head.child(small(given.text("review.edited"), look.muted()).shrink_by(0.));
    }
    let body = words(note.body.trim(), look);
    col().w_full().min_w(0.).gap(4.).child(head).child(body)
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

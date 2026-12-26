//! The field where the person writes a comment (G29, GT-185): at the end of the timeline for a new conversation, under a
//! conversation for an answer, in the place of a note that is edited. `@` offers the people of the project.
//!
//! Keys: Cmd+Enter says it, Escape leaves the field; while people are offered Up and Down go through them, Enter and Tab take
//! one, Escape hides them.

use std::rc::Rc;

use rune::{
    El, Key, KeyEvent, KeyHandler, ScrollSpec, TextEdit, Tx, TxHandler, col, row, text_input,
};
use webcyclone_plugin_api::hosting::Kind;
use webcyclone_view_api::{
    Look, Says as _,
    controls::{self, Face},
};

use super::{
    super::super::parts::{Given, ring, small},
    Core, Wants,
    model::Model,
    talk::{What, Writing},
};
use crate::review::{commands::ATTACH, model::Person};

/// The field, and its buttons.
pub const COMMENT: &str = "git-review-comment";
pub const SAY: &str = "git-review-say";
pub const SAY_LATER: &str = "git-review-say-later";
pub const LEAVE: &str = "git-review-leave";

/// The key of a person whom `@` offers.
pub fn offer_key(at: usize) -> String {
    format!("git-review-offer-{at}")
}

const FIELD: f32 = 88.;
const OFFER: f32 = 24.;

pub(super) fn view(
    core: &Rc<Core>,
    given: &Given,
    model: &Model,
    writing: &Writing,
    comment: &TextEdit,
    look: &Look,
) -> El {
    let input = text_input(comment, controls::TEXT)
        .key(COMMENT)
        .label(given.text("review.comment-label"))
        .placeholder(given.text("review.comment-hint"), look.muted())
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
    let keys = core.clone();
    let input =
        input.on_input_key_handler(KeyHandler::any(move |event: &KeyEvent, _tx: &mut Tx| {
            on_key(&keys, event)
        }));
    let place = col()
        .key("git-review-comment-place")
        .w_full()
        .h(FIELD)
        .radius(controls::RADIUS)
        .clip_rounded(controls::RADIUS)
        .fill(look.field())
        .border(1., look.field_border())
        .focus_within_ring(2., 0., ring(look))
        .scroll(ScrollSpec::default())
        .child(input);
    let offered = model.offered_people();
    let mut block = col()
        .w_full()
        .min_w(0.)
        .gap(6.)
        .child(given.scroll_bar(place, false, look));
    if !offered.is_empty() {
        let picked = writing.mention.as_ref().map_or(0, |mention| mention.picked);
        block = block.child(people(core, given, &offered, picked, look));
    }
    block.child(buttons(core, given, model, writing, look))
}

fn on_key(core: &Core, event: &KeyEvent) -> bool {
    let mods = &event.mods;
    let is_offering = !core.model.borrow().offered_people().is_empty();
    match event.key {
        Key::Enter if mods.cmd || mods.ctrl => core.ask(Wants::Say { is_draft: false }),
        Key::Enter | Key::Tab if is_offering && !mods.shift => core.ask(Wants::Mention),
        Key::Down if is_offering => core.pick(true),
        Key::Up if is_offering => core.pick(false),
        Key::Escape if is_offering => core.hide_the_offers(),
        Key::Escape => core.leave_the_field(),
        _ => return false,
    }
    true
}

fn people(core: &Rc<Core>, given: &Given, offered: &[&Person], picked: usize, look: &Look) -> El {
    let rows = offered.iter().enumerate().map(|(at, person)| {
        let words = format!("{}  @{}", person.shown(), person.login);
        let take = core.clone();
        let line = row()
            .key(offer_key(at))
            .role("option")
            .label(words.clone())
            .says_selected(at == picked)
            .w_full()
            .h(OFFER)
            .px(8.)
            .center_y()
            .radius(4.)
            .child(small(words, look.text()).truncate().min_w(0.).a11y_hidden())
            .on_press(TxHandler::any(move |_tx: &mut Tx| take.take_offer(at)));
        match at == picked {
            true => line.fill(look.selected_row()),
            false => line.hover(look.hover()),
        }
    });
    col()
        .key("git-review-offers")
        .role("listbox")
        .label(given.text("review.people"))
        .w_full()
        .padding(4.)
        .radius(controls::RADIUS)
        .border(1., look.border())
        .children(rows)
}

fn buttons(core: &Rc<Core>, given: &Given, model: &Model, writing: &Writing, look: &Look) -> El {
    let button = |key: &str, title: &str, face, wants| {
        let title = given.text(title);
        let core = core.clone();
        let press = TxHandler::any(move |_tx: &mut Tx| core.ask(wants));
        // The focus stays in the field: what the server refuses is changed and said again.
        controls::small(match model.is_acting() {
            true => controls::idle_button(key, title, face, look),
            false => controls::button(key, title, face, look, press)
                .keyboard_focus_only()
                .preserve_focus_on_press(true),
        })
    };
    let say = |is_draft| Wants::Say { is_draft };
    // GitHub keeps no drafts one by one, and takes no files from a program.
    let is_gitlab = model.kind() == Kind::GitLab;
    let (main, has_a_draft) = match &writing.what {
        What::New | What::Answer(_) => ("review.comment-now", is_gitlab),
        What::Edit(_) => ("review.save", false),
        What::Changes(_) => ("review.ask-for-changes", false),
    };
    let mut line = row()
        .w_full()
        .min_w(0.)
        .gap(6.)
        .center_y()
        .flex_wrap()
        .child(button(SAY, main, Face::Main, say(false)));
    if has_a_draft {
        line = line.child(button(
            SAY_LATER,
            "review.save-as-draft",
            Face::Plain,
            say(true),
        ));
    }
    line = line.child(button(LEAVE, "reviews.cancel", Face::Plain, Wants::Leave));
    match model.is_uploading() {
        _ if !is_gitlab => line,
        true => {
            let words = small(given.text("review.uploading"), look.muted());
            line.child(words.role("status"))
        }
        false => {
            let title = "commands.review-attach";
            line.child(super::draw::act(
                core,
                given,
                look,
                ATTACH,
                title,
                Face::Ghost,
            ))
        }
    }
}

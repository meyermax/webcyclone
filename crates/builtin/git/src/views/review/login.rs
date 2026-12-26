//! The login of the window Merge Requests (G27, GT-181, docs/decisions/0200): the address of the server, which comes from
//! the remote of the project, and a token that the person makes on a page of the server.

use std::rc::Rc;

use rune::{
    El, Key, KeyEvent, KeyHandler, TextEdit, TextStyle, Tx, TxHandler, col, row, text, text_input,
};
use webcyclone_plugin_api::{hosting::Kind, texts::Message, themes::ColorRole};
use webcyclone_view_api::{
    Look, UI_TEXT_SIZE,
    controls::{self, Face},
};

use super::{
    super::parts::{Given, ring},
    Core, LIST, Wants,
    draw::Fields,
};
use crate::review::{commands::MAKE_TOKEN, said};

/// The fields of the login: the address of the server and the token.
pub const SERVER: &str = "git-reviews-server";
pub const TOKEN: &str = "git-reviews-token";
pub const LOG_IN: &str = "git-reviews-log-in";
/// Opens the page of the server where a token is made.
pub const MAKE_A_TOKEN: &str = "git-reviews-make-a-token";
/// Goes back to the list without another account.
pub const BACK: &str = "git-reviews-login-back";
/// Why the server did not take the token.
pub const REFUSAL: &str = "git-reviews-refusal";

const FIELD_HEIGHT: f32 = 28.;
/// The widest the fields get in a wide window.
const WIDTH: f32 = 420.;

pub(super) fn view(
    core: &Rc<Core>,
    given: &Given,
    fields: &Fields<'_>,
    (kind, can_leave): (Kind, bool),
    look: &Look,
) -> El {
    let model = core.model.borrow();
    let name = kind.name();
    let title = given.message(&Message::new("reviews.login-title").with("hosting", name));
    let hint = match kind {
        Kind::GitLab => "reviews.token-hint-gitlab",
        Kind::GitHub => "reviews.token-hint-github",
    };
    let plain = |key: &str| text(given.text(key)).wrap().w_full();
    let mut form = col()
        .key("git-reviews-login")
        .role("form")
        .label(title.clone())
        .w_full()
        .max_w(WIDTH)
        .padding(16.)
        .gap(8.)
        .color(look.text())
        .child(text(title).font(TextStyle::new(UI_TEXT_SIZE, 600.)))
        .child(plain("reviews.server").color(look.muted()))
        .child(field(core, given, SERVER, fields.server, look))
        .child(plain("reviews.token").color(look.muted()))
        .child(field(core, given, TOKEN, fields.token, look))
        .child(plain(hint).color(look.muted()));
    if fields.server.text.trim().starts_with("http://") {
        let warning = plain("reviews.not-encrypted").role("status");
        form = form.child(warning.color(look.color(ColorRole::Warning)));
    }
    let refusal = model.refusal.as_ref().or(model.trouble.as_ref());
    if let Some(refusal) = refusal {
        let words = text(given.message(&said(refusal))).key(REFUSAL);
        let words = words.role("alert").wrap().w_full();
        form = form.child(words.color(look.color(ColorRole::Error)));
    }
    form.child(buttons(core, given, can_leave, model.is_entering(), look))
}

fn buttons(core: &Rc<Core>, given: &Given, can_leave: bool, enters: bool, look: &Look) -> El {
    let log_in = match enters {
        true => {
            let words = given.text("reviews.logging-in");
            controls::idle_button(LOG_IN, words, Face::Main, look)
        }
        false => {
            let pressed = core.clone();
            let pressed = TxHandler::any(move |_tx: &mut Tx| pressed.ask(Wants::LogIn));
            let words = given.text("reviews.log-in");
            controls::button(LOG_IN, words, Face::Main, look, pressed)
        }
    };
    let make = given.text("commands.review-make-token");
    let make = controls::button(MAKE_A_TOKEN, make, Face::Plain, look, {
        core.command(MAKE_TOKEN)
    });
    let mut buttons = row()
        .w_full()
        .pt(4.)
        .gap(8.)
        .flex_wrap()
        .child(controls::small(log_in))
        .child(controls::small(make));
    if can_leave {
        let back = core.clone();
        let back = TxHandler::any(move |_tx: &mut Tx| leave(&back));
        let words = given.text("reviews.cancel");
        let back = controls::button(BACK, words, Face::Ghost, look, back);
        buttons = buttons.child(controls::small(back));
    }
    buttons
}

fn leave(core: &Core) {
    core.model.borrow_mut().leave_the_login();
    core.focus.set(Some(LIST));
    core.alarm.ring();
}

/// A field of the login: Enter goes on, Escape goes back to the list when there is one.
fn field(core: &Rc<Core>, given: &Given, key: &'static str, own: &TextEdit, look: &Look) -> El {
    let label = match key {
        SERVER => "reviews.server",
        _ => "reviews.token",
    };
    let input = text_input(own, TextStyle::new(UI_TEXT_SIZE, 400.))
        .key(key)
        .label(given.text(label))
        .single_line()
        .color(look.text());
    let input = match &given.host {
        Some(host) => host.field(key, input),
        None => input,
    };
    let keys = core.clone();
    let on_key = move |event: &KeyEvent, tx: &mut Tx| {
        match event.key {
            Key::Enter if key == SERVER => tx.focus(TOKEN, false),
            Key::Enter => keys.ask(Wants::LogIn),
            Key::Escape => {
                let can_leave = matches!(
                    keys.model.borrow().screen(),
                    super::Screen::Login {
                        can_leave: true,
                        ..
                    }
                );
                if can_leave {
                    leave(&keys);
                }
                return can_leave;
            }
            _ => return false,
        }
        true
    };
    let input = input.on_input_key_handler(KeyHandler::any(on_key));
    row()
        .key(format!("{key}-place"))
        .w_full()
        .h(FIELD_HEIGHT)
        .px(8.)
        .center_y()
        .radius(controls::RADIUS)
        .fill(look.field())
        .border(1., look.field_border())
        .focus_within_ring(2., 0., ring(look))
        .child(input.grow(1.).min_w(0.))
}

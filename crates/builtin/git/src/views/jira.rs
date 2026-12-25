//! The tab where the person logs in to Jira (G55, GT-202, docs/decisions/0200): the address of the server, the mail on a server
//! of Atlassian, and the token. The token is only in its field, which Rune wipes, and in the request that takes it.

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    sync::Arc,
};

use rune::{
    Color, El, Key, KeyEvent, KeyHandler, TextEdit, TextStyle, Tx, TxHandler, Waker, col, row,
    text, text_input,
};
use webcyclone_plugin_api::{
    BoxFuture, commands::Argument, errors::ApiError, texts::Message, themes::ColorRole,
};
use webcyclone_view_api::{
    Look, NativeView, NativeViews, Texts, UI_TEXT_SIZE, ViewHost,
    controls::{self, Face},
    not_open,
};

use super::{
    alarm::Alarm,
    parts::{Given, small},
    review::{plate, pressed},
};
use crate::{
    jira::{Card, JiraSource, Progress, commands::LOGIN},
    review::{said, server::Trouble},
};

#[cfg(test)]
mod tests;

pub const ROOT: &str = "git-jira-login";
pub const SERVER: &str = "git-jira-server";
pub const MAIL: &str = "git-jira-mail";
pub const TOKEN: &str = "git-jira-token";
pub const LOG_IN: &str = "git-jira-log-in";
pub const CANCEL: &str = "git-jira-cancel";
pub const REFUSAL: &str = "git-jira-refusal";

/// What a tab of a login has: the one of Jira, and the one of SonarQube, whose token says who the person is.
pub(super) struct Form {
    pub(super) root: &'static str,
    pub(super) server: &'static str,
    pub(super) mail: Option<&'static str>,
    pub(super) token: &'static str,
    pub(super) log_in: &'static str,
    pub(super) cancel: &'static str,
    pub(super) refusal: &'static str,
    /// The texts: the title and what is said under the token.
    pub(super) title: &'static str,
    pub(super) hint: &'static str,
}

static JIRA: Form = Form {
    root: ROOT,
    server: SERVER,
    mail: Some(MAIL),
    token: TOKEN,
    log_in: LOG_IN,
    cancel: CANCEL,
    refusal: REFUSAL,
    title: "jira.login",
    hint: "jira.token-hint",
};

const FIELD: f32 = 28.;
const WIDTH: f32 = 420.;

/// The factory of the tab: for the plugin and for the tests, which give a source of their own.
pub fn add_jira_with(views: &mut NativeViews, source: Arc<dyn JiraSource>) {
    NativeViews::add(views, LOGIN, move |_key: &str| {
        Box::new(JiraLogin::new(source.clone())) as Box<dyn NativeView>
    });
}

/// The words of a card for the pointer and for a reader of the screen, and the color of its status.
fn words_of(card: &Card, given: &Given, look: &Look) -> (String, Color) {
    let assignee = match card.assignee.is_empty() {
        true => given.text("jira.nobody"),
        false => card.assignee.clone(),
    };
    let words = Message::new("jira.card")
        .with("key", card.key.as_str())
        .with("title", card.title.as_str())
        .with("kind", card.kind.as_str())
        .with("status", card.status.as_str())
        .with("assignee", assignee);
    let color = match card.progress {
        Progress::ToDo => look.muted(),
        Progress::InProgress => look.accent(),
        Progress::Done => look.color(ColorRole::Success),
    };
    (given.message(&words), color)
}

/// An issue in a line (G55): its number, its title and its status; the rest stands under the pointer. A press opens it.
pub(super) fn card(card: &Card, key: String, given: &Given, look: &Look, press: TxHandler) -> El {
    let (spoken, color) = words_of(card, given, look);
    let words = format!("{} {}", card.key, card.title);
    pressed(key, look)
        .label(spoken.clone())
        .help(spoken)
        .min_w(0.)
        .shrink()
        .child(
            small(words, look.accent())
                .truncate()
                .min_w(0.)
                .shrink()
                .a11y_hidden(),
        )
        .child(
            plate(card.status.clone(), color)
                .shrink_by(0.)
                .a11y_hidden(),
        )
        .on_press(press)
}

/// What the handlers of the tab hold.
struct Core {
    form: &'static Form,
    source: Arc<dyn JiraSource>,
    alarm: Arc<Alarm>,
    given: RefCell<Given>,
    entering: RefCell<Option<BoxFuture<'static, Result<(), Trouble>>>>,
    refusal: RefCell<Option<Trouble>>,
    /// The person pressed Log In: the view has the fields.
    wants_in: Cell<bool>,
    focus: Cell<Option<&'static str>>,
}

/// The view of the tab.
pub struct JiraLogin {
    core: Rc<Core>,
    server: RefCell<TextEdit>,
    mail: RefCell<TextEdit>,
    token: RefCell<TextEdit>,
}

impl JiraLogin {
    pub fn new(source: Arc<dyn JiraSource>) -> Self {
        Self::with(&JIRA, source)
    }

    pub(super) fn with(form: &'static Form, source: Arc<dyn JiraSource>) -> Self {
        let account = source.account();
        let (server, mail) =
            account.map_or_else(Default::default, |account| (account.address, account.login));
        let first = if server.is_empty() {
            form.server
        } else {
            form.token
        };
        let core = Core {
            form,
            source,
            alarm: Alarm::new(),
            given: RefCell::default(),
            entering: RefCell::default(),
            refusal: RefCell::default(),
            wants_in: Cell::new(false),
            focus: Cell::new(Some(first)),
        };
        Self {
            core: Rc::new(core),
            server: RefCell::new(TextEdit::new(server)),
            mail: RefCell::new(TextEdit::new(mail)),
            token: RefCell::new(TextEdit::default().secure()),
        }
    }

    fn log_in(&self) {
        let core = &self.core;
        let (server, mail, token) = (
            self.server.borrow(),
            self.mail.borrow(),
            self.token.borrow(),
        );
        if core.entering.borrow().is_some() {
            return;
        }
        if server.text.trim().is_empty() {
            return core.focus.set(Some(core.form.server));
        }
        if token.text.trim().is_empty() {
            return core.focus.set(Some(core.form.token));
        }
        let entering = core.source.log_in(
            server.text.to_string(),
            mail.text.to_string(),
            token.text.to_string(),
        );
        *core.entering.borrow_mut() = Some(entering);
        *core.refusal.borrow_mut() = None;
    }
}

impl Core {
    fn enter(&self) {
        self.wants_in.set(true);
        self.alarm.ring();
    }
}

impl NativeView for JiraLogin {
    fn title(&self) -> String {
        self.core.given.borrow().text(self.core.form.title)
    }

    fn view(&self, look: &Look) -> El {
        let core = &self.core;
        let given = &core.given.borrow();
        let plain = |key: &str| text(given.text(key)).wrap().w_full().color(look.muted());
        let own = core.form;
        let mail = own.mail.map(|key| {
            let mail = self.mail.borrow();
            [plain("jira.mail"), field(core, given, key, &mail, look)]
        });
        let mut form = col()
            .key(own.root)
            .role("form")
            .label(given.text(own.title))
            .w_full()
            .max_w(WIDTH)
            .padding(16.)
            .gap(8.)
            .font(TextStyle::new(UI_TEXT_SIZE, 400.))
            .color(look.text())
            .child(plain("reviews.server"))
            .child(field(core, given, own.server, &self.server.borrow(), look))
            .children(mail.into_iter().flatten())
            .child(plain("reviews.token"))
            .child(field(core, given, own.token, &self.token.borrow(), look))
            .child(plain(own.hint));
        if self.server.borrow().text.trim().starts_with("http://") {
            let warning = plain("reviews.not-encrypted").role("status");
            let warning = warning.key(format!("{}-warning", own.root));
            form = form.child(warning.color(look.color(ColorRole::Warning)));
        }
        if let Some(refusal) = &*core.refusal.borrow() {
            let words = text(given.message(&said(refusal))).key(own.refusal);
            let words = words.role("alert").wrap().w_full();
            form = form.child(words.color(look.color(ColorRole::Error)));
        }
        let main = match core.entering.borrow().is_some() {
            true => {
                let words = given.text("reviews.logging-in");
                controls::idle_button(own.log_in, words, Face::Main, look)
            }
            false => {
                let enter = core.clone();
                let press = TxHandler::any(move |_tx: &mut Tx| enter.enter());
                controls::button(
                    own.log_in,
                    given.text("reviews.log-in"),
                    Face::Main,
                    look,
                    press,
                )
            }
        };
        let leave = core.clone();
        let leave = TxHandler::any(move |_tx: &mut Tx| leave.source.leave());
        let cancel = given.text("reviews.cancel");
        let cancel = controls::button(own.cancel, cancel, Face::Plain, look, leave);
        let buttons = row().w_full().pt(4.).gap(8.).flex_wrap();
        let buttons = buttons.key(format!("{}-buttons", own.root));
        form.child(
            buttons
                .child(controls::small(main))
                .child(controls::small(cancel)),
        )
    }

    fn poll(&self, _now: f64) -> bool {
        let core = &self.core;
        if !core.alarm.take() {
            return false;
        }
        if core.wants_in.take() {
            self.log_in();
        }
        let entered = {
            let mut entering = core.entering.borrow_mut();
            let entered = entering
                .as_mut()
                .and_then(|entering| core.alarm.look(entering.as_mut()));
            if entered.is_some() {
                *entering = None;
            }
            entered
        };
        match entered {
            Some(Ok(())) => {
                *self.token.borrow_mut() = TextEdit::default().secure();
                core.source.leave();
            }
            Some(Err(trouble)) => *core.refusal.borrow_mut() = Some(trouble),
            None => {}
        }
        true
    }

    fn settle(&self, tx: &mut Tx) {
        if let Some(key) = self.core.focus.take() {
            tx.focus_when_shown(key, false);
        }
    }

    fn run(&self, command: &str, _args: Vec<Argument>) -> Result<(), ApiError> {
        Err(not_open(command))
    }

    fn connect(&self, wake: Waker) {
        self.core.alarm.connect(wake);
    }

    fn texts(&self, texts: Texts) {
        self.core.given.borrow_mut().texts = Some(texts);
    }

    fn host(&self, host: Rc<dyn ViewHost>) {
        self.core.given.borrow_mut().host = Some(host);
    }

    fn focus_key(&self) -> Option<String> {
        Some(self.core.form.server.into())
    }

    fn field(&mut self, key: &str) -> Option<&mut TextEdit> {
        let form = self.core.form;
        if key == form.server {
            return Some(self.server.get_mut());
        }
        if key == form.token {
            return Some(self.token.get_mut());
        }
        (Some(key) == form.mail).then(|| self.mail.get_mut())
    }
}

/// A field of the login: Enter goes to the next one, and from the token on.
fn field(core: &Rc<Core>, given: &Given, key: &'static str, own: &TextEdit, look: &Look) -> El {
    let form = core.form;
    let (label, next) = match key {
        key if key == form.server => ("reviews.server", form.mail.or(Some(form.token))),
        key if Some(key) == form.mail => ("jira.mail", Some(form.token)),
        _ => ("reviews.token", None),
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
        match (&event.key, next) {
            (Key::Enter, Some(next)) => tx.focus(next, false),
            (Key::Enter, None) => keys.enter(),
            _ => return false,
        }
        true
    };
    let input = input.on_input_key_handler(KeyHandler::any(on_key));
    row()
        .key(format!("{key}-place"))
        .w_full()
        .h(FIELD)
        .px(8.)
        .center_y()
        .radius(controls::RADIUS)
        .fill(look.field())
        .border(1., look.field_border())
        .child(input.grow(1.).min_w(0.))
}

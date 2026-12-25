//! The window Merge Requests (G27, docs/decisions/0200): a login to the server of the project, and the list of its merge
//! requests with a search, quick filters and lists of filters over it.
//!
//! What the window knows is in [`model`], without the screen; [`Core`] is what the handlers of the elements hold. Nothing
//! here waits (AR-4): the futures of the source are looked at in the frame after they rang ([`super::alarm`]). The token is
//! only in its field, which Rune wipes, and in the request that takes it.

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    sync::Arc,
};

use rune::{El, TextEdit, Tx, TxHandler, Waker};
use webcyclone_plugin_api::{commands::Argument, errors::ApiError, hosting::Kind};
use webcyclone_view_api::{Look, MenuLine, NativeView, NativeViews, Texts, ViewHost, not_open};

use super::{alarm::Alarm, parts::Given, rows::Place as Scrolled};
use crate::{
    log::Zone,
    review::{
        ReviewSource,
        commands::{
            BROWSE, CHECKOUT, COPY_ADDRESS, FOCUS_SEARCH, OPEN, REFRESH, SHOW_IN_LOG, WINDOW,
        },
    },
};

mod draw;
#[cfg(test)]
mod fake;
mod login;
mod model;
pub mod new;
pub mod page;
#[cfg(test)]
mod tests;

pub use draw::{
    ACCOUNT, CLEAR_FILTERS, LIST, SEARCH, STATUS, filter_key, mine_key, reset_key, review_key,
};
pub(super) use draw::{plate, pressed};
pub use login::{BACK, LOG_IN, MAKE_A_TOKEN, REFUSAL, SERVER, TOKEN};
use model::{Model, Screen};
pub use new::{NewReviewPage, add_new_review_with};
pub use page::{ReviewPage, add_review_with};

/// The factory of the window: for the plugin and for the tests, which give a source of their own.
pub fn add_reviews_with(views: &mut NativeViews, source: Arc<dyn ReviewSource>) {
    NativeViews::add(views, WINDOW, move |_key: &str| {
        Box::new(ReviewsWindow::new(source.clone())) as Box<dyn NativeView>
    });
}

/// What a handler asks of the view, which has the fields.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Wants {
    /// The list of what the field of the search has.
    Search,
    LogIn,
}

/// What the handlers of the window hold.
struct Core {
    source: Arc<dyn ReviewSource>,
    alarm: Arc<Alarm>,
    given: RefCell<Given>,
    model: RefCell<Model>,
    list: Rc<Scrolled>,
    zone: Option<Zone>,
    wants: Cell<Option<Wants>>,
    /// The end of the list is in sight.
    wants_more: Cell<bool>,
    /// The element that gets the focus in the next frame.
    focus: Cell<Option<&'static str>>,
    /// The news of the plugin the window took last, and the ones after which the alarm is asked to ring.
    seen: Cell<u64>,
    asked: Cell<Option<u64>>,
}

/// The view of the window Merge Requests.
pub struct ReviewsWindow {
    core: Rc<Core>,
    search: RefCell<TextEdit>,
    server: RefCell<TextEdit>,
    token: RefCell<TextEdit>,
    /// The login the fields are filled for.
    filled: RefCell<Option<(Kind, String)>>,
}

impl ReviewsWindow {
    pub fn new(source: Arc<dyn ReviewSource>) -> Self {
        let filter = source.state().filter();
        let core = Core {
            seen: Cell::new(source.state().seen()),
            source,
            alarm: Alarm::new(),
            given: RefCell::default(),
            model: RefCell::default(),
            list: Rc::new(Scrolled::of_rows(draw::ROW)),
            zone: Zone::try_system().ok(),
            wants: Cell::new(None),
            wants_more: Cell::new(false),
            focus: Cell::new(None),
            asked: Cell::new(None),
        };
        Self {
            core: Rc::new(core),
            search: RefCell::new(TextEdit::new(filter.text)),
            server: RefCell::default(),
            token: RefCell::new(TextEdit::default().secure()),
            filled: RefCell::default(),
        }
    }

    /// What the handlers asked for since the last frame.
    fn do_what_is_wanted(&self) {
        let core = &self.core;
        match core.wants.take() {
            Some(Wants::Search) => {
                let text = self.search.borrow().text.trim().to_owned();
                core.source.state().set_filter(|filter| filter.text = text);
            }
            Some(Wants::LogIn) => self.log_in(),
            None => {}
        }
        if core.wants_more.take() {
            core.model.borrow_mut().read_more(&*core.source);
            core.alarm.ring();
        }
    }

    fn log_in(&self) {
        let core = &self.core;
        let mut model = core.model.borrow_mut();
        let Screen::Login { kind, .. } = model.screen() else {
            return;
        };
        if model.is_entering() {
            return;
        }
        let token = self.token.borrow();
        if token.text.trim().is_empty() {
            return core.focus.set(Some(TOKEN));
        }
        let address = self.server.borrow().text.to_string();
        let entering = core.source.log_in(kind, address, token.text.to_string());
        model.log_in(entering);
        core.alarm.ring();
    }

    /// A login that begins has the address of the server of the project, and one that ended leaves no token behind.
    fn fill_the_fields(&self) {
        let login = match self.core.model.borrow().screen() {
            Screen::Login { kind, address, .. } => Some((kind, address)),
            _ => None,
        };
        let mut filled = self.filled.borrow_mut();
        if *filled == login {
            return;
        }
        let address = login.as_ref().map(|(_, address)| address.clone());
        *self.server.borrow_mut() = TextEdit::new(address.unwrap_or_default());
        *self.token.borrow_mut() = TextEdit::default().secure();
        *filled = login;
    }

    /// The field of the search has what the list is filtered by, unless the person is typing there.
    fn follow_the_filter(&self) {
        let text = self.core.source.state().filter().text;
        if self.search.borrow().text.trim() != text {
            *self.search.borrow_mut() = TextEdit::new(text);
        }
    }
}

impl Core {
    fn take_news(&self) -> bool {
        let state = self.source.state();
        let mut is_filtered = false;
        loop {
            let news = state.news(self.seen.get());
            if news.generation > self.seen.get() {
                self.seen.set(news.generation);
                let mut model = self.model.borrow_mut();
                if news.place {
                    model.find_the_place(&*self.source);
                }
                if news.reload {
                    is_filtered = true;
                    model.read(&*self.source);
                }
                if news.login {
                    model.wants_an_account();
                    self.focus.set(Some(TOKEN));
                }
                if let Some(number) = news.opened {
                    model.opened(number);
                }
                self.alarm.ring();
            }
            // Rings with the next news; what came since the look is taken now.
            let seen = self.seen.get();
            if self.asked.replace(Some(seen)) == Some(seen) {
                return is_filtered;
            }
            let after = std::pin::pin!(state.after(seen));
            if self.alarm.look(after).is_none() {
                return is_filtered;
            }
        }
    }

    fn ask(&self, wants: Wants) {
        self.wants.set(Some(wants));
        self.alarm.ring();
    }

    fn select(&self, row: usize) {
        let mut model = self.model.borrow_mut();
        model.select(row);
        self.list.show(model.row());
        self.source.state().select(model.selected());
    }

    /// Runs a command of the registry, as its keys do.
    fn command(self: &Rc<Self>, command: &'static str) -> TxHandler {
        let core = self.clone();
        TxHandler::any(move |tx: &mut Tx| core.run(command, tx))
    }

    fn run(&self, command: &str, tx: &mut Tx) {
        // The conditions of the commands of the window ask for the focus in it.
        if !tx.focus_within(draw::ROOT) {
            tx.focus(LIST, false);
        }
        self.given.borrow().run(command);
    }

    /// Shows the page of the selected row.
    fn open(&self, tx: &mut Tx) {
        if self.model.borrow().selected().is_some() {
            self.run(OPEN, tx);
        }
    }

    /// The menu of the selected row.
    fn open_menu(&self, at: (f32, f32), tx: &mut Tx) {
        tx.focus(LIST, false);
        let given = self.given.borrow();
        let items = [
            (OPEN, "commands.review-open"),
            (CHECKOUT, "commands.review-checkout"),
            (SHOW_IN_LOG, "commands.review-show-in-log"),
            (BROWSE, "commands.review-browse"),
            (COPY_ADDRESS, "commands.review-copy-url"),
        ];
        let items = items.map(|(command, title)| MenuLine::Item {
            command: command.to_owned(),
            title: given.text(title),
            available: true,
        });
        if let Some(host) = &given.host {
            host.open_menu(at, items.into());
        }
    }
}

impl NativeView for ReviewsWindow {
    fn title(&self) -> String {
        self.core.given.borrow().text("tool_windows.merge-requests")
    }

    fn view(&self, look: &Look) -> El {
        let fields = draw::Fields {
            search: &self.search.borrow(),
            server: &self.server.borrow(),
            token: &self.token.borrow(),
        };
        draw::view(&self.core, &fields, look)
    }

    fn poll(&self, _now: f64) -> bool {
        let core = &self.core;
        if !core.alarm.take() {
            return false;
        }
        self.do_what_is_wanted();
        if core.take_news() {
            self.follow_the_filter();
        }
        let begins = core.model.borrow_mut().look(&*core.source, &core.alarm);
        if begins {
            core.list.scroll_to(core.model.borrow().row(), 0.);
        }
        core.source.state().select(core.model.borrow().selected());
        self.fill_the_fields();
        true
    }

    fn shown(&self) {
        self.core.list.come_back();
    }

    fn settle(&self, tx: &mut Tx) {
        let core = &self.core;
        if let Some(key) = core.focus.take() {
            tx.focus_when_shown(key, false);
        }
        core.list.settle(LIST, tx);
    }

    fn run(&self, command: &str, _args: Vec<Argument>) -> Result<(), ApiError> {
        let state = self.core.source.state();
        match command {
            FOCUS_SEARCH => self.core.focus.set(Some(SEARCH)),
            REFRESH => state.reload(),
            // The plugin does them with the selected row.
            OPEN | BROWSE | COPY_ADDRESS | CHECKOUT | SHOW_IN_LOG => {
                state.select(self.core.model.borrow().selected());
            }
            _ => return Err(not_open(command)),
        }
        self.core.alarm.ring();
        Ok(())
    }

    fn connect(&self, wake: Waker) {
        let core = &self.core;
        core.alarm.connect(wake);
        core.model.borrow_mut().find_the_place(&*core.source);
        core.alarm.ring();
    }

    fn texts(&self, texts: Texts) {
        self.core.given.borrow_mut().texts = Some(texts);
    }

    fn host(&self, host: Rc<dyn ViewHost>) {
        self.core.given.borrow_mut().host = Some(host);
    }

    fn focus_key(&self) -> Option<String> {
        let key = match self.core.model.borrow().screen() {
            Screen::Login { .. } => TOKEN,
            _ => LIST,
        };
        Some(key.into())
    }

    fn field(&mut self, key: &str) -> Option<&mut TextEdit> {
        match key {
            SEARCH => Some(self.search.get_mut()),
            SERVER => Some(self.server.get_mut()),
            TOKEN => Some(self.token.get_mut()),
            _ => None,
        }
    }

    fn typed(&self, _key: &str) {}
}

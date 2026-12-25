//! The tool window Git (GIT-6, UI-25, docs/decisions/0059, 0150, 0157, 0167): the log and the console of the commands of
//! `git` as the tabs of its title. The core draws the tabs and asks the view which one it shows
//! ([`NativeView::content_tabs`]); the view keeps both and draws the one in front, so the log goes on reading and the
//! console on hearing its lines while the other tab is shown.
//!
//! What the tabs wait for rings the window ([`super::alarm`]); the window asks [`NativeView::poll`] in the frame that
//! follows and builds the view again when something came. The texts of the two fields of the log are here: Rune types into
//! them ([`NativeView::field`]).

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    sync::Arc,
};

use rune::{El, TextEdit, Tx, Waker};
use webcyclone_plugin_api::{commands::Argument, errors::ApiError};
use webcyclone_view_api::{ContentTab, ContentTabs, Look, NativeView, Texts, ViewHost, not_open};

use super::{
    console::{CONSOLE, ConsoleTab},
    log::{BRANCH_SEARCH, Log, SEARCH},
};
use crate::{
    console::{CLEAR, CONSOLE_TAB, COPY, Console, LOG_TAB, SCROLL_TO_END, SOFT_WRAP},
    log::LogSource,
};

/// The tabs of the window, in their order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tab {
    Log,
    Console,
}

impl Tab {
    pub const ALL: [Self; 2] = [Self::Log, Self::Console];

    /// What the core keeps between runs and the conditions see as `tool-window-tab`.
    pub fn id(self) -> &'static str {
        match self {
            Self::Log => LOG_TAB,
            Self::Console => CONSOLE_TAB,
        }
    }

    pub fn of(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|tab| tab.id() == id)
    }

    fn label_key(self) -> &'static str {
        match self {
            Self::Log => "console.tab-log",
            Self::Console => "console.tab-console",
        }
    }
}

/// The view of the window Git.
pub struct GitWindow {
    tab: Cell<Tab>,
    log: Rc<Log>,
    console: Rc<ConsoleTab>,
    /// The field "Text or hash", and the one that searches in the branches.
    search: RefCell<TextEdit>,
    branch_search: RefCell<TextEdit>,
}

impl GitWindow {
    pub fn new(source: Arc<dyn LogSource>, console: Arc<Console>) -> Self {
        let (query, _, _) = source.state().query();
        Self {
            tab: Cell::new(Tab::Log),
            log: Log::new(source),
            console: ConsoleTab::new(console),
            search: RefCell::new(TextEdit::new(query)),
            branch_search: RefCell::default(),
        }
    }

    /// The tab in front.
    pub fn shown(&self) -> Tab {
        self.tab.get()
    }

    /// The subjects of the commits that came, for the tests.
    pub fn subjects(&self) -> Vec<String> {
        self.log.subjects()
    }

    /// Whether the log, a commit or the branches are still read, for the tests that wait.
    pub fn is_busy(&self) -> bool {
        self.log.is_busy()
    }

    fn show(&self, tab: Tab) {
        if self.tab.replace(tab) != tab && tab == Tab::Log {
            // The window keeps the elements in sight only: the lists are at their start again.
            self.log.come_back();
        }
    }
}

/// The text of a field follows what a command or a button made of it; what the person typed stays as it is.
fn follow(field: &RefCell<TextEdit>, text: String) {
    let mut field = field.borrow_mut();
    if field.text != text {
        let end = text.len();
        *field = TextEdit::new(text);
        field.set_selection(end, end);
    }
}

impl NativeView for GitWindow {
    fn title(&self) -> String {
        "Git".into()
    }

    fn view(&self, look: &Look) -> El {
        match self.tab.get() {
            Tab::Log => {
                let (search, branches) = (self.search.borrow(), self.branch_search.borrow());
                self.log.view(&search, &branches, look)
            }
            Tab::Console => self.console.view(look),
        }
    }

    fn poll(&self, _now: f64) -> bool {
        let log = self.log.poll();
        let (console, show) = self.console.poll();
        if show {
            self.show(Tab::Console);
        }
        if log {
            follow(&self.search, self.log.query());
            // The tree searches for the text without the spaces around it: they stay in the field.
            let query = self.log.branch_query();
            if self.branch_search.borrow().text.trim() != query {
                follow(&self.branch_search, query);
            }
        }
        log || console || show
    }

    fn settle(&self, tx: &mut Tx) {
        self.log.settle(self.tab.get() == Tab::Log, tx);
        self.console.settle(tx);
    }

    fn run(&self, command: &str, _args: Vec<Argument>) -> Result<(), ApiError> {
        match command {
            CLEAR | SOFT_WRAP | SCROLL_TO_END | COPY => self.console.run(command),
            _ => self.log.run(command, &mut self.search.borrow_mut()),
        }
    }

    fn connect(&self, wake: Waker) {
        self.log.connect(wake.clone());
        self.console.connect(wake);
    }

    fn texts(&self, texts: Texts) {
        let (log, console) = (texts.clone(), texts);
        self.log.give(|given| given.texts = Some(log));
        self.console.give(|given| given.texts = Some(console));
    }

    fn host(&self, host: Rc<dyn ViewHost>) {
        let (log, console) = (host.clone(), host);
        self.log.give(|given| given.host = Some(log));
        self.console.give(|given| given.host = Some(console));
    }

    fn content_tabs(&self) -> Option<ContentTabs> {
        let tabs = Tab::ALL.map(|tab| ContentTab {
            id: tab.id().into(),
            label: self.log.text(tab.label_key()),
        });
        Some(ContentTabs {
            tabs: tabs.to_vec(),
            selected: self.tab.get().id().into(),
        })
    }

    fn select_tab(&self, id: &str) -> Result<(), ApiError> {
        let tab = Tab::of(id).ok_or_else(|| not_open(&format!("tab {id}")))?;
        self.show(tab);
        Ok(())
    }

    /// The selected commit, or the branch while the tree of the branches has the focus: for the commands that take the
    /// element.
    fn element(&self) -> Option<String> {
        match self.tab.get() {
            Tab::Log => self.log.element(),
            Tab::Console => None,
        }
    }

    fn elements(&self) -> Vec<String> {
        match self.tab.get() {
            Tab::Log => self.log.elements(),
            Tab::Console => Vec::new(),
        }
    }

    fn focus_key(&self) -> Option<String> {
        let key = match self.tab.get() {
            Tab::Log => self.log.focus_key(),
            Tab::Console => CONSOLE,
        };
        Some(key.into())
    }

    fn field(&mut self, key: &str) -> Option<&mut TextEdit> {
        match key {
            SEARCH => Some(self.search.get_mut()),
            BRANCH_SEARCH => Some(self.branch_search.get_mut()),
            _ => None,
        }
    }

    fn typed(&self, key: &str) {
        match key {
            SEARCH => self.log.search(&self.search.borrow().text),
            _ => self.log.search_branches(&self.branch_search.borrow().text),
        }
    }
}

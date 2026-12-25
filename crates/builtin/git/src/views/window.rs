//! The tool window Git (GIT-6, UI-25, docs/decisions/0059, 0150, 0157, 0167): the log and the console of the commands of
//! `git` as the tabs of its title, and between them, while there are such, the history of a file (G15), the files at a commit (G43) and the plan of commits made anew (G11). The core draws the tabs and asks the view which one it shows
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

use rune::{El, TextEdit, Tx, Waker, el};
use webcyclone_plugin_api::{commands::Argument, errors::ApiError, texts::Message};
use webcyclone_view_api::{ContentTab, ContentTabs, Look, NativeView, Texts, ViewHost, not_open};

use super::{
    console::{CONSOLE, ConsoleTab},
    history::{FileTab, Preview},
    log::{BRANCH_SEARCH, Log, SEARCH},
    repository::{REPOSITORY, RepositoryTab},
    rewrite::{PLAN_MESSAGE, RewriteTab},
};
use crate::{
    console::{CLEAR, CONSOLE_TAB, COPY, Console, LOG_TAB, SCROLL_TO_END, SOFT_WRAP},
    history::{
        rewrite::REWRITE_TAB,
        show::{CLOSE, HISTORY_TAB, REPOSITORY_TAB},
    },
    log::{AskedFile, LogSource, look::Part},
};

/// The tabs of the window, in their order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tab {
    Log,
    /// The history of a file (G15): there only once a command asked for it.
    History,
    /// The files of the project at a commit (G43), the same.
    Repository,
    /// The plan of commits made anew (G11, G12), the same.
    Rewrite,
    Console,
}

impl Tab {
    pub const ALL: [Self; 5] = [
        Self::Log,
        Self::History,
        Self::Repository,
        Self::Rewrite,
        Self::Console,
    ];

    /// What the core keeps between runs and the conditions see as `tool-window-tab`.
    pub fn id(self) -> &'static str {
        match self {
            Self::Log => LOG_TAB,
            Self::History => HISTORY_TAB,
            Self::Repository => REPOSITORY_TAB,
            Self::Rewrite => REWRITE_TAB,
            Self::Console => CONSOLE_TAB,
        }
    }

    pub fn of(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|tab| tab.id() == id)
    }

    fn label_key(self) -> &'static str {
        match self {
            Self::Log => "console.tab-log",
            Self::History => "console.tab-history",
            Self::Repository => "console.tab-repository",
            Self::Rewrite => "console.tab-rewrite",
            Self::Console => "console.tab-console",
        }
    }
}

/// The view of the window Git.
pub struct GitWindow {
    tab: Cell<Tab>,
    log: Rc<Log>,
    source: Arc<dyn LogSource>,
    history: RefCell<Option<Rc<FileTab>>>,
    /// The difference beside the log, once the person asked for it (G45).
    preview: RefCell<Option<Rc<Preview>>>,
    repository: RefCell<Option<Rc<RepositoryTab>>>,
    rewrite: RefCell<Option<Rc<RewriteTab>>>,
    console: Rc<ConsoleTab>,
    window: RefCell<Option<Waker>>,
    /// A command put another tab in front: the focus goes to it in the next transaction.
    focus_comes: Cell<bool>,
    /// The field "Text or hash", and the one that searches in the branches.
    search: RefCell<TextEdit>,
    branch_search: RefCell<TextEdit>,
    /// The message of the plan.
    plan_message: RefCell<TextEdit>,
}

impl GitWindow {
    pub fn new(source: Arc<dyn LogSource>, console: Arc<Console>) -> Self {
        let (query, _, _) = source.state().query();
        Self {
            tab: Cell::new(Tab::Log),
            log: Log::new(source.clone()),
            source,
            history: RefCell::default(),
            preview: RefCell::default(),
            repository: RefCell::default(),
            rewrite: RefCell::default(),
            plan_message: RefCell::default(),
            console: ConsoleTab::new(console),
            window: RefCell::default(),
            focus_comes: Cell::new(false),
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
            || self.history().is_some_and(|history| history.log.is_busy())
            || self.repository().is_some_and(|files| files.is_busy())
    }

    /// The subjects of the commits of the history of the file, for the tests.
    pub fn subjects_of_the_file(&self) -> Vec<String> {
        self.history()
            .map_or_else(Vec::new, |history| history.log.subjects())
    }

    /// What the difference beside the history of a file is, in a line, for the tests.
    pub fn difference_beside(&self) -> Option<String> {
        Some(self.history()?.diff()?.summary())
    }

    fn history(&self) -> Option<Rc<FileTab>> {
        self.history.borrow().clone()
    }

    fn rewrite(&self) -> Option<Rc<RewriteTab>> {
        self.rewrite.borrow().clone()
    }

    fn repository(&self) -> Option<Rc<RepositoryTab>> {
        self.repository.borrow().clone()
    }

    /// The difference beside the log, made when it is wanted first.
    fn preview(&self) -> Option<Rc<Preview>> {
        if !self.log.has(Part::DiffPreview) {
            return None;
        }
        let window = self.window.borrow().clone()?;
        let mut preview = self.preview.borrow_mut();
        let preview = preview.get_or_insert_with(|| {
            let preview = Preview::new(&*self.source, window);
            preview.go_along(&self.log);
            Rc::new(preview)
        });
        Some(preview.clone())
    }

    fn show(&self, tab: Tab) {
        if self.tab.replace(tab) == tab {
            return;
        }
        // The window keeps the elements in sight only: the lists are at their start again.
        match tab {
            Tab::Log => {
                self.log.come_back();
                if let Some(preview) = self.preview() {
                    preview.come_back();
                }
            }
            Tab::History => {
                if let Some(history) = self.history() {
                    history.come_back();
                }
            }
            Tab::Repository => {
                if let Some(files) = self.repository() {
                    files.come_back();
                }
            }
            Tab::Rewrite | Tab::Console => {}
        }
    }

    /// The tab of the history of a file, the one before is replaced.
    fn open_history(&self, asked: AskedFile) {
        let (source, window) = (self.source.history_of(&asked), self.window.borrow().clone());
        if let Some((source, window)) = source.zip(window) {
            let tab = FileTab::new(source, asked, &self.log.given(), window);
            *self.history.borrow_mut() = Some(Rc::new(tab));
            self.show(Tab::History);
        }
    }

    /// What a command asked of the tabs: `true` when another one may be in front.
    fn take_asked(&self) -> bool {
        let (asked, in_front) = self.log.take_asked();
        let before = self.tab.get();
        if in_front {
            self.show(Tab::Log);
        }
        let mut is_asked = in_front || asked.is_some();
        if let Some(asked) = asked {
            self.open_history(asked);
        }
        let commit = self.log.take_asked_repository();
        if let Some((commit, window)) = commit.zip(self.window.borrow().clone()) {
            let given = self.log.given();
            let tab = RepositoryTab::new(self.source.clone(), commit, given, window);
            self.repository.replace(Some(tab));
            self.show(Tab::Repository);
            is_asked = true;
        }
        let rewrite = self.log.take_asked_rewrite();
        if let Some((rewrite, window)) = rewrite.zip(self.window.borrow().clone()) {
            let given = self.log.given();
            let tab = RewriteTab::new(self.source.clone(), rewrite, given, window);
            self.rewrite.replace(Some(tab));
            self.show(Tab::Rewrite);
            is_asked = true;
        }
        // The command brought the focus into the window, to what was in front then.
        if self.tab.get() != before {
            self.focus_comes.set(true);
        }
        is_asked
    }

    /// The key of what takes the focus in the tab in front.
    fn key_in_front(&self) -> &'static str {
        match self.tab.get() {
            Tab::Repository => REPOSITORY,
            Tab::Rewrite => self
                .rewrite()
                .map_or(CONSOLE, |rewrite| rewrite.focus_key()),
            _ => self.commits().map_or(CONSOLE, |log| log.focus_key()),
        }
    }

    /// The commits in front: of the log, or of the file.
    fn commits(&self) -> Option<Rc<Log>> {
        match self.tab.get() {
            Tab::Log => Some(self.log.clone()),
            Tab::History => Some(self.history()?.log.clone()),
            Tab::Repository | Tab::Rewrite | Tab::Console => None,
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
                let preview = self.preview().map(|preview| preview.view(look));
                self.log.view(&search, &branches, preview, look)
            }
            Tab::History => match self.history() {
                Some(history) => history.view(look),
                None => el(),
            },
            Tab::Repository => match self.repository() {
                Some(files) => files.view(look),
                None => el(),
            },
            Tab::Rewrite => match self.rewrite() {
                Some(rewrite) => rewrite.view(&self.plan_message.borrow(), look),
                None => el(),
            },
            Tab::Console => self.console.view(look),
        }
    }

    fn poll(&self, now: f64) -> bool {
        let mut log = self.log.poll();
        if let Some(preview) = self.preview() {
            if log {
                preview.go_along(&self.log);
            }
            log |= preview.poll(now);
        }
        let asked = self.take_asked();
        let history = self.history().is_some_and(|history| history.poll(now));
        let files = self.repository().is_some_and(|files| files.poll());
        let rewrite = self.rewrite().filter(|rewrite| rewrite.poll());
        if let Some(rewrite) = &rewrite {
            follow(&self.plan_message, rewrite.message().unwrap_or_default());
        }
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
        log || asked || history || files || rewrite.is_some() || console || show
    }

    fn settle(&self, tx: &mut Tx) {
        if self.focus_comes.take() {
            tx.focus(self.key_in_front(), false);
        }
        self.log.settle(self.tab.get() == Tab::Log, tx);
        if self.tab.get() == Tab::Log
            && let Some(preview) = self.preview()
        {
            preview.settle(tx);
        }
        if self.tab.get() == Tab::History
            && let Some(history) = self.history()
        {
            history.settle(tx);
        }
        if self.tab.get() == Tab::Repository
            && let Some(files) = self.repository()
        {
            files.settle(tx);
        }
        if self.tab.get() == Tab::Rewrite
            && let Some(rewrite) = self.rewrite()
        {
            rewrite.settle(tx);
        }
        self.console.settle(tx);
    }

    fn run(&self, command: &str, _args: Vec<Argument>) -> Result<(), ApiError> {
        match command {
            CLEAR | SOFT_WRAP | SCROLL_TO_END | COPY => self.console.run(command),
            CLOSE => {
                match self.tab.get() {
                    Tab::History => drop(self.history.replace(None)),
                    Tab::Repository => drop(self.repository.replace(None)),
                    Tab::Rewrite => drop(self.rewrite.replace(None)),
                    Tab::Log | Tab::Console => return Ok(()),
                }
                self.show(Tab::Log);
                Ok(())
            }
            _ if self.tab.get() == Tab::Rewrite => {
                let rewrite = self.rewrite().ok_or_else(|| not_open(command))?;
                if rewrite.run(command)? {
                    self.rewrite.replace(None);
                    self.show(Tab::Log);
                }
                Ok(())
            }
            _ => match (self.tab.get(), self.history(), self.repository()) {
                (Tab::History, Some(history), _) => history.run(command),
                (Tab::Repository, _, Some(files)) => files.run(command),
                _ => {
                    let ran = self.log.run(command, &mut self.search.borrow_mut());
                    match self.preview() {
                        Some(preview) => ran.or_else(|_| preview.run(command)),
                        None => ran,
                    }
                }
            },
        }
    }

    fn connect(&self, wake: Waker) {
        *self.window.borrow_mut() = Some(wake.clone());
        self.log.connect(wake.clone());
        self.console.connect(wake);
    }

    fn texts(&self, texts: Texts) {
        if let Some(history) = self.history() {
            history.texts(&texts);
        }
        if let Some(preview) = self.preview.borrow().as_ref() {
            preview.texts(&texts);
        }
        if let Some(files) = self.repository() {
            files.give(|given| given.texts = Some(texts.clone()));
        }
        if let Some(rewrite) = self.rewrite() {
            rewrite.give(|given| given.texts = Some(texts.clone()));
        }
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
        let (history, files) = (self.history(), self.repository());
        let tabs = Tab::ALL.into_iter().filter_map(|tab| {
            let label = Message::new(tab.label_key());
            let label = match tab {
                Tab::History => label.with("name", history.as_ref()?.name()),
                Tab::Repository => label.with("commit", files.as_ref()?.name()),
                Tab::Rewrite => self.rewrite().map(|_| label)?,
                Tab::Log | Tab::Console => label,
            };
            Some(ContentTab {
                id: tab.id().into(),
                label: self.log.given().message(&label),
            })
        });
        Some(ContentTabs {
            tabs: tabs.collect(),
            selected: self.tab.get().id().into(),
        })
    }

    fn select_tab(&self, id: &str) -> Result<(), ApiError> {
        let is_there = |tab: &Tab| match tab {
            Tab::History => self.history().is_some(),
            Tab::Repository => self.repository().is_some(),
            Tab::Rewrite => self.rewrite().is_some(),
            Tab::Log | Tab::Console => true,
        };
        let tab = Tab::of(id).filter(is_there);
        let tab = tab.ok_or_else(|| not_open(&format!("tab {id}")))?;
        self.show(tab);
        Ok(())
    }

    /// The selected commit, or the branch while the tree of the branches has the focus: for the commands that take the
    /// element.
    fn element(&self) -> Option<String> {
        self.commits()?.element()
    }

    fn elements(&self) -> Vec<String> {
        self.commits().map_or_else(Vec::new, |log| log.elements())
    }

    fn focus_key(&self) -> Option<String> {
        Some(self.key_in_front().into())
    }

    fn field(&mut self, key: &str) -> Option<&mut TextEdit> {
        match key {
            SEARCH => Some(self.search.get_mut()),
            BRANCH_SEARCH => Some(self.branch_search.get_mut()),
            PLAN_MESSAGE => Some(self.plan_message.get_mut()),
            _ => None,
        }
    }

    fn typed(&self, key: &str) {
        match key {
            SEARCH => self.log.search(&self.search.borrow().text),
            PLAN_MESSAGE => {
                if let Some(rewrite) = self.rewrite() {
                    rewrite.write(&self.plan_message.borrow().text);
                }
            }
            _ => self.log.search_branches(&self.branch_search.borrow().text),
        }
    }
}

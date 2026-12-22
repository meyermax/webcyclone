//! The tool window Git (GIT-6, UI-25, docs/decisions/0059, 0150, 0157): the log and the console of the commands of
//! `git` as the tabs of its title. The core draws the tabs and asks the view which one it shows
//! ([`NativeView::content_tabs`]); the view keeps both and draws the one in front, so the log goes on reading and the
//! console on hearing its lines while the other tab is shown.
//!
//! What the threads of the view read — the parts of the log, the branches, the details of the selected commit, the
//! lines of the console — goes to [`Shared`] and rings the window; the window asks [`NativeView::poll`] in the frame
//! that follows and builds the view again.

use std::{
    cell::RefCell,
    rc::Rc,
    sync::{
        Arc, Mutex, MutexGuard, PoisonError,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    thread,
    time::Duration,
};

use rune::{El, Waker};
use webcyclone_plugin_api::{commands::Argument, errors::ApiError};
use webcyclone_view_api::{ContentTab, ContentTabs, Look, NativeView, Texts, not_open};

use crate::{
    branch_tree::{Listing, Tree},
    console::{CLEAR, CONSOLE_TAB, Console, LOG_TAB, Line},
    log::{
        Commit, Details, Fed, LogSource, ObjectId, References, Zone,
        commands::{COLLAPSE_ALL, EXPAND_ALL},
    },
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

/// How far the reading of the log is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Status {
    /// The plugin has not looked for the repository yet.
    Waiting,
    Reading,
    Done,
    NoRepository,
    Failed(String),
}

/// What the threads of the view read, for the main thread.
#[derive(Default)]
pub(super) struct Data {
    pub(super) commits: Vec<Commit>,
    pub(super) authors: Vec<String>,
    pub(super) refs: Option<Arc<References>>,
    pub(super) zone: Option<Zone>,
    pub(super) status: Option<Status>,
    /// The branches of the tree at the left, once read.
    pub(super) branches: Option<Result<Listing, String>>,
    /// The details of the selected commit, by its id.
    pub(super) details: Option<(ObjectId, Result<Details, String>)>,
    pub(super) console: Vec<Arc<Line>>,
    /// `git.show-console` asked for the console.
    pub(super) show_console: bool,
}

/// What the threads and the main thread share.
pub(super) struct Shared {
    data: Mutex<Data>,
    /// Grows with every change of [`Data`].
    generation: AtomicU64,
    wake: Mutex<Option<Waker>>,
    /// The view is there: its threads end when it goes.
    alive: AtomicBool,
}

impl Shared {
    pub(super) fn data(&self) -> MutexGuard<'_, Data> {
        self.data.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Changes the data and rings the window.
    fn change(&self, change: impl FnOnce(&mut Data)) {
        change(&mut self.data());
        self.generation.fetch_add(1, Ordering::SeqCst);
        let wake = self
            .wake
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        if let Some(wake) = wake {
            wake();
        }
    }

    fn alive(&self) -> bool {
        self.alive.load(Ordering::SeqCst)
    }
}

/// What the main thread keeps of the window.
pub(super) struct Inner {
    pub(super) tab: Tab,
    pub(super) texts: Option<Texts>,
    /// The selected commit by its place in the list.
    pub(super) selected: Option<usize>,
    pub(super) tree: Tree,
    /// The branch whose commits the log shows; none: every branch.
    pub(super) branch: Option<String>,
    /// The generation of [`Shared`] the view was built for.
    seen: u64,
    /// Changes when the person changes something: the rows in sight are built again.
    pub(super) version: u64,
}

impl Inner {
    pub(super) fn text(&self, key: &str) -> String {
        match &self.texts {
            Some(texts) => texts(key),
            None => key.to_owned(),
        }
    }
}

/// The view of the window Git.
pub struct GitWindow {
    pub(super) source: Arc<dyn LogSource>,
    pub(super) console: Arc<Console>,
    pub(super) shared: Arc<Shared>,
    pub(super) inner: Rc<RefCell<Inner>>,
}

impl GitWindow {
    pub fn new(source: Arc<dyn LogSource>, console: Arc<Console>) -> Self {
        let shared = Arc::new(Shared {
            data: Mutex::new(Data::default()),
            generation: AtomicU64::new(0),
            wake: Mutex::new(None),
            alive: AtomicBool::new(true),
        });
        let inner = Inner {
            tab: Tab::Log,
            texts: None,
            selected: None,
            tree: Tree::new(),
            branch: None,
            seen: 0,
            version: 0,
        };
        Self {
            source,
            console,
            shared,
            inner: Rc::new(RefCell::new(inner)),
        }
    }

    /// The tab in front.
    pub fn shown(&self) -> Tab {
        self.inner.borrow().tab
    }

    /// The subjects of the commits that came, for the tests.
    pub fn subjects(&self) -> Vec<String> {
        let data = self.shared.data();
        data.commits
            .iter()
            .map(|commit| commit.subject.to_string())
            .collect()
    }

    /// Selects the commit at `index` of the list and reads its details on a thread.
    pub(super) fn select(
        inner: &Rc<RefCell<Inner>>,
        shared: &Arc<Shared>,
        source: &Arc<dyn LogSource>,
        index: usize,
    ) {
        let id = {
            let data = shared.data();
            let Some(commit) = data.commits.get(index) else {
                return;
            };
            commit.id
        };
        {
            let mut inner = inner.borrow_mut();
            inner.selected = Some(index);
            inner.version += 1;
        }
        let already = shared
            .data()
            .details
            .as_ref()
            .is_some_and(|(of, _)| *of == id);
        if already {
            return;
        }
        let (shared, source) = (shared.clone(), source.clone());
        thread::Builder::new()
            .name("git.view.details".into())
            .spawn(move || {
                let details = super::block_on(source.details(id));
                shared.change(|data| data.details = Some((id, details)));
            })
            .expect("a thread for the details");
    }

    fn start(&self, wake: Waker) {
        *self
            .shared
            .wake
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = Some(wake);
        let (shared, source) = (self.shared.clone(), self.source.clone());
        thread::Builder::new()
            .name("git.view.log".into())
            .spawn(move || read_log(&shared, &*source))
            .expect("a thread for the log");
        let (shared, console) = (self.shared.clone(), self.console.clone());
        thread::Builder::new()
            .name("git.view.console".into())
            .spawn(move || hear_console(&shared, &console))
            .expect("a thread for the console");
    }
}

impl Drop for GitWindow {
    fn drop(&mut self) {
        self.shared.alive.store(false, Ordering::SeqCst);
    }
}

/// Runs a future while the view is there; `None` once it is gone. The thread looks every half second.
fn wait_while<F: std::future::Future>(shared: &Shared, future: F) -> Option<F::Output> {
    use std::{
        pin::pin,
        task::{Context, Poll, Wake, Waker},
    };

    struct Unpark(thread::Thread);

    impl Wake for Unpark {
        fn wake(self: Arc<Self>) {
            self.0.unpark();
        }
    }

    let waker = Waker::from(Arc::new(Unpark(thread::current())));
    let mut context = Context::from_waker(&waker);
    let mut future = pin!(future);
    loop {
        if let Poll::Ready(output) = future.as_mut().poll(&mut context) {
            return Some(output);
        }
        if !shared.alive() {
            return None;
        }
        thread::park_timeout(Duration::from_millis(500));
    }
}

/// Reads the log of the filter of the plugin, and again whenever the filter or the repository changes.
fn read_log(shared: &Shared, source: &dyn LogSource) {
    let state = source.state().clone();
    while shared.alive() {
        let seen = state.seen();
        let reading = source.read(&state.filter());
        shared.change(|data| {
            data.commits.clear();
            data.authors.clear();
            data.status = Some(Status::Waiting);
        });
        while let Some(Some(fed)) = wait_while(shared, reading.next()) {
            shared.change(|data| match fed {
                Fed::Start { refs, zone, .. } => {
                    data.refs = Some(refs);
                    data.zone = Some(zone);
                    data.status = Some(Status::Reading);
                }
                Fed::Part(part) => {
                    data.commits.extend(part.commits);
                    data.authors.extend(part.authors);
                }
                Fed::Done { .. } => data.status = Some(Status::Done),
                Fed::NoRepository => data.status = Some(Status::NoRepository),
                Fed::WrongPattern(reason) | Fed::Failed(reason) => {
                    data.status = Some(Status::Failed(reason));
                }
            });
        }
        drop(reading);
        if let Some(branches) = wait_while(shared, source.branches()) {
            shared.change(|data| data.branches = branches);
        }
        // The news since the reading started; without any, the next one.
        let news = state.news(seen);
        if !(news.reload || news.repository) {
            match wait_while(shared, state.after(seen)) {
                Some(_) => {}
                None => return,
            }
        }
    }
}

/// Takes the lines of the console as they come, and the requests to show it.
fn hear_console(shared: &Shared, console: &Console) {
    let mut seen = 0;
    shared.change(|data| data.console = console.lines());
    while shared.alive() {
        let news = console.news(seen);
        if news.generation == seen {
            match wait_while(shared, console.after(seen)) {
                Some(_) => continue,
                None => return,
            }
        }
        seen = news.generation;
        shared.change(|data| {
            if news.lines {
                data.console = console.lines();
            }
            data.show_console |= news.show;
        });
    }
}

impl NativeView for GitWindow {
    fn title(&self) -> String {
        "Git".into()
    }

    fn view(&self, look: &Look) -> El {
        let tab = self.inner.borrow().tab;
        match tab {
            Tab::Log => super::log::view(self, look),
            Tab::Console => super::console::view(self, look),
        }
    }

    fn poll(&self, _now: f64) -> bool {
        let generation = self.shared.generation.load(Ordering::SeqCst);
        let mut inner = self.inner.borrow_mut();
        if generation == inner.seen {
            return false;
        }
        inner.seen = generation;
        inner.version += 1;
        let mut data = self.shared.data();
        if std::mem::take(&mut data.show_console) {
            inner.tab = Tab::Console;
        }
        if let Some(Ok(listing)) = data.branches.take() {
            inner.tree.set_refs(listing);
        }
        true
    }

    fn run(&self, command: &str, _args: Vec<Argument>) -> Result<(), ApiError> {
        match command {
            CLEAR => self.console.clear(),
            EXPAND_ALL => self.inner.borrow_mut().tree.open_all(),
            COLLAPSE_ALL => self.inner.borrow_mut().tree.close_all(),
            _ => return Err(not_open(command)),
        }
        self.inner.borrow_mut().version += 1;
        Ok(())
    }

    fn connect(&self, wake: Waker) {
        self.start(wake);
    }

    fn texts(&self, texts: Texts) {
        self.inner.borrow_mut().texts = Some(texts);
    }

    fn content_tabs(&self) -> Option<ContentTabs> {
        let inner = self.inner.borrow();
        let tabs = Tab::ALL.map(|tab| ContentTab {
            id: tab.id().into(),
            label: inner.text(tab.label_key()),
        });
        Some(ContentTabs {
            tabs: tabs.to_vec(),
            selected: inner.tab.id().into(),
        })
    }

    fn select_tab(&self, id: &str) -> Result<(), ApiError> {
        let tab = Tab::of(id).ok_or_else(|| not_open(&format!("tab {id}")))?;
        let mut inner = self.inner.borrow_mut();
        inner.tab = tab;
        inner.version += 1;
        Ok(())
    }

    /// The selected commit, for the commands of the log that take the element.
    fn element(&self) -> Option<String> {
        let index = self.inner.borrow().selected?;
        let data = self.shared.data();
        Some(data.commits.get(index)?.id.to_string())
    }

    fn focus_key(&self) -> Option<String> {
        Some(super::log::LIST.into())
    }
}

//! The tab History of the window Git (G15, docs/decisions/0197): the commits that changed a file, the message of the
//! selected one under them, and beside them what became of the file in it. The commits are the list of the log on a source
//! of one file; the difference is the view of a tab of a difference, which goes along with the selection.

use std::{
    cell::RefCell,
    rc::{Rc, Weak},
    sync::Arc,
};

use rune::{Color, El, TextEdit, Tx, Waker, col, el, row};
use webcyclone_plugin_api::{
    BoxFuture,
    errors::ApiError,
    icons::{ActionIcon, Icon},
    texts::Message,
};
use webcyclone_view_api::{
    CodeColors, Glyph, Look, MenuLine, NativeView as _, Texts, ViewHost, not_open,
};

use super::{
    diff::DiffView,
    log::Log,
    parts::{Given, Picture, Tool, bar_height, small},
};
use crate::{
    diff::{Changes, DiffKey, DiffSource, Problem, Revert, Sides},
    history::{
        show::{ALL_BRANCHES, CLOSE},
        shown,
    },
    log::{AskedFile, LogSource},
};

/// The key of the bar of the tab.
pub const HISTORY_BAR: &str = "git-history-bar";
/// The key of the path of the file in it.
pub const HISTORY_PATH: &str = "git-history-path";
const BAR: f32 = 32.;

/// The difference of the selected file beside the commits: in the history of a file, and in the log when the person asked
/// for it (G45).
pub(super) struct Preview {
    differences: Option<Arc<dyn DiffSource>>,
    diff: RefCell<Option<(DiffKey, Rc<DiffView>)>>,
    window: Waker,
}

impl Preview {
    pub(super) fn new(source: &dyn LogSource, window: Waker) -> Self {
        let differences = source.differences();
        Self {
            differences: differences.map(|it| Arc::new(Alone(it)) as Arc<dyn DiffSource>),
            diff: RefCell::default(),
            window,
        }
    }

    pub(super) fn diff(&self) -> Option<Rc<DiffView>> {
        self.diff.borrow().as_ref().map(|(_, view)| view.clone())
    }

    /// The difference is the one of what is selected in `log`. While it is read, the one before stays.
    pub(super) fn go_along(&self, log: &Log) {
        let Some(key) = log.difference() else {
            return;
        };
        let shown = self.diff.borrow().as_ref().map(|(key, _)| key.clone());
        if shown.as_ref() == Some(&key) {
            return;
        }
        if let Some((shown, view)) = &mut *self.diff.borrow_mut() {
            view.go_to(key.clone());
            *shown = key;
            return;
        }
        let Some(source) = self.differences.clone() else {
            return;
        };
        let view = Rc::new(DiffView::new(key.encode(), key.clone(), source));
        let given = log.given();
        if let Some(texts) = given.texts {
            view.texts(texts);
        }
        if let Some(host) = given.host {
            view.host(Rc::new(Beside {
                host,
                view: Rc::downgrade(&view),
            }));
        }
        view.connect(self.window.clone());
        *self.diff.borrow_mut() = Some((key, view));
    }

    pub(super) fn poll(&self, now: f64) -> bool {
        self.diff().is_some_and(|diff| diff.poll(now))
    }

    pub(super) fn settle(&self, tx: &mut Tx) {
        if let Some(diff) = self.diff() {
            diff.settle(tx);
        }
    }

    pub(super) fn come_back(&self) {
        if let Some(diff) = self.diff() {
            diff.shown();
        }
    }

    pub(super) fn texts(&self, texts: &Texts) {
        if let Some(diff) = self.diff() {
            diff.texts(texts.clone());
        }
    }

    pub(super) fn view(&self, look: &Look) -> El {
        match self.diff() {
            Some(diff) => diff.view(look),
            None => el(),
        }
    }

    /// Does a command in the difference; `Err` when there is none.
    pub(super) fn run(&self, command: &str) -> Result<(), ApiError> {
        match self.diff() {
            Some(diff) => diff.run(command, Vec::new()),
            None => Err(not_open(command)),
        }
    }
}

/// The history of one file.
pub(super) struct FileTab {
    pub(super) log: Rc<Log>,
    asked: AskedFile,
    preview: Preview,
}

impl FileTab {
    pub(super) fn new(
        source: Arc<dyn LogSource>,
        asked: AskedFile,
        given: &Given,
        window: Waker,
    ) -> Self {
        let preview = Preview::new(&*source, window.clone());
        let log = Log::new(source);
        log.give(|its| *its = given.clone());
        log.connect(window);
        Self {
            log,
            asked,
            preview,
        }
    }

    /// The name of the file, for the title of the tab.
    pub(super) fn name(&self) -> &str {
        let path = &self.asked.path;
        path.rsplit('/').next().unwrap_or(path)
    }

    pub(super) fn diff(&self) -> Option<Rc<DiffView>> {
        self.preview.diff()
    }

    /// Takes what came since the last frame; `true` when the tab is to be drawn again.
    pub(super) fn poll(&self, now: f64) -> bool {
        let log = self.log.poll();
        if log {
            self.preview.go_along(&self.log);
        }
        self.preview.poll(now) || log
    }

    /// Does a command in the commits, else in the difference beside them.
    pub(super) fn run(&self, command: &str) -> Result<(), ApiError> {
        let ran = self.log.run(command, &mut TextEdit::default());
        ran.or_else(|_| self.preview.run(command))
    }

    pub(super) fn settle(&self, tx: &mut Tx) {
        self.log.settle(true, tx);
        self.preview.settle(tx);
    }

    /// The tab is in front again.
    pub(super) fn come_back(&self) {
        self.log.come_back();
        self.preview.come_back();
    }

    pub(super) fn texts(&self, texts: &Texts) {
        self.log.give(|given| given.texts = Some(texts.clone()));
        self.preview.texts(texts);
    }

    pub(super) fn view(&self, look: &Look) -> El {
        let diff = self.preview.view(look);
        self.log.view_of_a_file(self.bar(look), diff, look)
    }

    /// The path of the file, whether the commits of every branch are there, and the end of the tab.
    fn bar(&self, look: &Look) -> El {
        let given = self.log.given();
        let button = |command: &'static str, title: &str, picture, on| {
            let title = given.text(title);
            let tool = Tool {
                key: command,
                command,
                title: &title,
                picture,
                enabled: true,
                on,
            };
            let press = self.log.command(command, None);
            tool.draw(&given, look, press).shrink_by(0.)
        };
        let is_of_all = self.log.shows_every_branch();
        let words = match (&self.asked.from, is_of_all) {
            (Some(commit), _) => {
                Message::new("history.file.up-to").with("commit", shown(&commit.to_string()))
            }
            (None, true) => Message::new("history.file.of-all-branches"),
            (None, false) => Message::new("history.file.of-the-branch"),
        };
        let branches = self.asked.from.is_none().then(|| {
            let picture = Picture::Icon(Icon::Action(ActionIcon::Branch));
            button(
                ALL_BRANCHES,
                "commands.history-all-branches",
                picture,
                Some(is_of_all),
            )
        });
        let path = small(self.asked.path.clone(), look.text()).key(HISTORY_PATH);
        row()
            .key(HISTORY_BAR)
            .role("toolbar")
            .label(given.text("history.file.bar"))
            .w_full()
            .h(bar_height(look, BAR))
            .shrink_by(0.)
            .px(8.)
            .gap(8.)
            .center_y()
            .border_sides([0., 0., 1., 0.], look.border())
            .child(path.truncate().min_w(0.).shrink())
            .child(small(given.message(&words), look.muted()).nowrap())
            .child(el().grow(1.))
            .children(branches)
            .child(button(
                CLOSE,
                "commands.history-close",
                Picture::Icon(Icon::Action(ActionIcon::Close)),
                None,
            ))
    }
}

/// The host of the difference beside the commits. Its buttons are of a view that has no conditions of its own in the
/// registry, so what they run is done by it at once.
struct Beside {
    host: Rc<dyn ViewHost>,
    view: Weak<DiffView>,
}

impl ViewHost for Beside {
    fn icon(&self, icon: &Icon, size: f32, dark: bool, tint: Option<Color>) -> El {
        self.host.icon(icon, size, dark, tint)
    }

    fn glyph(&self, glyph: Glyph, size: f32, dark: bool, tint: Option<Color>) -> El {
        self.host.glyph(glyph, size, dark, tint)
    }

    fn run(&self, command: &str) {
        if let Some(view) = self.view.upgrade() {
            // The buttons have commands of the view only.
            let _ = view.run(command, Vec::new());
        }
    }

    fn shortcut(&self, command: &str) -> Option<String> {
        self.host.shortcut(command)
    }

    fn code_colors(&self) -> CodeColors {
        self.host.code_colors()
    }

    fn field(&self, key: &str, input: El) -> El {
        self.host.field(key, input)
    }

    fn scroll_bar(&self, viewport: El, sideways: bool, look: &Look) -> El {
        self.host.scroll_bar(viewport, sideways, look)
    }

    fn open_menu(&self, at: (f32, f32), lines: Vec<MenuLine>) {
        self.host.open_menu(at, lines);
    }
}

/// The source of the difference beside the commits: it is of no tab and goes through no list.
struct Alone(Arc<dyn DiffSource>);

impl DiffSource for Alone {
    fn read(&self, key: &DiffKey) -> BoxFuture<'static, Result<Sides, Problem>> {
        self.0.read(key)
    }

    fn changes(&self) -> &Arc<Changes> {
        self.0.changes()
    }

    fn revert(
        &self,
        path: &str,
        version: Option<u32>,
        revert: Revert,
    ) -> BoxFuture<'static, Result<(), ApiError>> {
        self.0.revert(path, version, revert)
    }

    fn take_line(&self, _key: &DiffKey) -> Option<usize> {
        None
    }

    fn split(&self) -> bool {
        self.0.split()
    }

    fn set_split(&self, split: bool) {
        self.0.set_split(split);
    }

    fn jump(&self, key: &DiffKey, line: usize) -> BoxFuture<'static, Result<(), ApiError>> {
        self.0.jump(key, line)
    }

    fn collapsed(&self) -> bool {
        self.0.collapsed()
    }

    fn set_collapsed(&self, collapsed: bool) {
        self.0.set_collapsed(collapsed);
    }
}

/// The commits over the words about the selected one, and the difference at their right.
pub(super) fn laid_out(commits: El, words: Option<El>, edge: El, diff: El) -> El {
    let left = col()
        .grow(1.)
        .min_w(0.)
        .h_full()
        .min_h(0.)
        .child(row().w_full().grow(1.).min_h(0.).child(commits))
        .children(words);
    row()
        .w_full()
        .grow(1.)
        .min_h(0.)
        .child(left)
        .child(edge)
        .child(diff)
}

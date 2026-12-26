//! The tab Log of the window Git (GIT-6, UI-24, UI-26, docs/decisions/0059, 0149, 0151, 0157, 0167): the branches at the
//! left over the whole height ([`branches`]); at their right the bar of the filters ([`bar`]), under it the commits with
//! their graph ([`list`], [`graph`]) and the panel of the selected commit ([`panel`]).
//!
//! What the tab knows is in [`model`] and [`branch_state`], without the screen; [`Log`] is what the handlers of the elements hold.
//! Nothing here waits (AR-4): the threads of the plugin read, the futures are looked at in the frame after they rang
//! ([`super::alarm`]), and the rows in sight only are built.
//!
//! - **The focus.** The tab remembers which of its places had it — the commits, the files, the tree, one of the two
//!   fields — and the window brings it back there after a menu or another tab. A command acts on that place, and
//!   `element` is of it: the branch in the tree, the commit elsewhere.
//! - **The widths** of the tree and of the panel are dragged by their edges and kept in the store of the plugin. In a
//!   narrow window both give way to the commits, down to their smallest, and what is kept does not change.

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    sync::Arc,
};

use rune::{Cursor, Drag, El, Phase, TextEdit, TextStyle, Tx, TxHandler, Waker, col, el, row};
use webcyclone_plugin_api::{errors::ApiError, icons::Icon, texts::Message};
use webcyclone_view_api::{Glyph, Look, MenuLine, UI_TEXT_SIZE, not_open};

use super::{
    alarm::Alarm,
    history::laid_out,
    parts::{Given, Picture, Tool},
};
use crate::{
    branch_tree::HEAD,
    diff::DiffKey,
    history::{
        file, part,
        rewrite::Rewrite,
        show::{ALL_BRANCHES, ALL_FILES},
    },
    log::{
        AskedFile, LogSource, News, ObjectId, Zone,
        commands::{
            BRANCH_CHOSEN, COLLAPSE_ALL, COPY_PATH, COPY_REVISION, DATE_CHOSEN, EXPAND_ALL,
            FILES_KEY, FOCUS_SEARCH, JUMP_TO_SOURCE, KEY, PATHS_CHOSEN, ROOT_CHOSEN, SHOW_DIFF,
            TO_PARENTS, USER_CHOSEN,
        },
        look::{Look as Parts, Part},
    },
};

mod about;
mod bar;
mod branch_state;
mod branches;
mod graph;
mod links;
mod list;
mod model;
mod panel;
#[cfg(test)]
mod tests;
pub(super) mod tree;

pub use bar::{
    OPTIONS_BUTTON, OTHER_SIDE_BUTTON, REFRESH_BUTTON, SEARCH, STATUS, filter_key, reset_key,
};
pub use branches::{BRANCH_SEARCH, BRANCHES, STRIP, arrow_key, branch_key, strip_key};
pub use list::{LIST, author_key, commit_key, date_key, hash_key, labels_key, subject_key};
pub use panel::{COPY_ID, FILES, PANEL, file_key, panel_button_key};

/// The keys that only the tests of the tab look for.
#[cfg(test)]
use self::{
    links::commit_link,
    panel::{BRANCHES_WITH, MORE_SELECTED, SHOW_ALL, SIGNATURE, TAGS_WITH, issue_key, message_key},
};

use branch_state::BranchState;
use model::Model;

/// The key of the whole tab.
pub const LOG: &str = "git-log";
/// The keys of the edges that change the width of the branches and of the panel of the commit.
pub const BRANCHES_EDGE: &str = "git-log-branches-edge";
pub const PANEL_EDGE: &str = "git-log-panel-edge";
pub const PREVIEW_EDGE: &str = "git-log-preview-edge";

/// The bar of the filters, and the row of the field of the branches at its left, which is as high.
const BAR: f32 = 32.;
/// The height of the row of a commit, and of a file of the selected one: lines over the whole width, as in the reference.
const COMMIT_ROW: f32 = 22.;
const FILE_ROW: f32 = 20.;
/// The width of an edge that is dragged.
const EDGE: f32 = 5.;
/// The narrowest the list of the commits gets while something beside it can give way.
const LIST_MIN: f32 = 300.;
/// The key of the store of the plugin with the width of the panel of the commit, in points.
const PANEL_WIDTH_KEY: &str = "log.panel.width";
const PREVIEW_WIDTH_KEY: &str = "log.preview.width";
/// The key of what the person changed in the look of the log (G45).
const LOOK_KEY: &str = "log.look";

/// A place of the tab that takes the focus.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Spot {
    Search,
    #[default]
    Commits,
    Files,
    Branches,
    BranchSearch,
}

impl Spot {
    /// The key context of the place: a command of its button and an item of its menu are there only with it.
    fn context(self) -> &'static str {
        match self {
            Self::Files => FILES_KEY,
            Self::Branches => branches::CONTEXT,
            Self::Search | Self::Commits | Self::BranchSearch => KEY,
        }
    }
}

/// What is to be done in a transaction of the window.
#[derive(Clone, Debug, PartialEq)]
enum Wish {
    Copy(String),
    Focus(Spot),
    /// Once the focus is in the place and the conditions of the commands know it; the frames it waited.
    In(Spot, u8, Then),
}

#[derive(Clone, Debug, PartialEq)]
enum Then {
    Run(&'static str),
    Menu((f32, f32), Vec<MenuLine>),
}

/// How many frames a button and a menu wait for the focus at most: it takes one, and one more for the conditions.
const FRAMES_TO_FOCUS: u8 = 5;

/// A width that the person changes by dragging an edge.
struct Width {
    /// The key of the store of the plugin.
    kept: &'static str,
    usual: f32,
    least: f32,
    most: f32,
    /// What the person chose, and what the window had room for.
    chosen: Cell<f32>,
    drawn: Cell<f32>,
    dragging: Cell<bool>,
}

impl Width {
    fn new(kept: &'static str, [usual, least, most]: [f32; 3], source: &dyn LogSource) -> Self {
        let chosen = source.remembered(kept);
        let chosen = chosen.and_then(|width| width.parse::<f32>().ok());
        let chosen = chosen.filter(|width| width.is_finite()).unwrap_or(usual);
        Self {
            kept,
            usual,
            least,
            most,
            chosen: Cell::new(chosen.clamp(least, most)),
            drawn: Cell::new(0.),
            dragging: Cell::new(false),
        }
    }

    /// Follows the pointer from the width the panel was drawn with; `away` is the way the panel grows.
    fn drag(&self, drag: &mut Drag, away: f32, source: &dyn LogSource, tx: &mut Tx) {
        match drag.phase {
            Phase::Down => {
                drag.data = match self.drawn.get() {
                    drawn if drawn > 0. => drawn,
                    _ => self.chosen.get(),
                };
                self.dragging.set(true);
            }
            Phase::Move => {
                let width = drag.data + drag.dx * away;
                self.chosen.set(width.clamp(self.least, self.most));
                tx.instant();
            }
            Phase::Up => {
                self.dragging.set(false);
                if drag.escaped {
                    self.chosen.set(drag.data.clamp(self.least, self.most));
                    tx.instant();
                } else if drag.dx != 0. {
                    let width = self.chosen.get().round();
                    let kept = (width != self.usual).then(|| width.to_string());
                    source.remember(self.kept, kept);
                }
            }
        }
    }
}

/// What the handlers of the tab hold.
pub(super) struct Log {
    source: Arc<dyn LogSource>,
    alarm: Arc<Alarm>,
    given: RefCell<Given>,
    model: RefCell<Model>,
    refs: RefCell<BranchState>,
    /// The news of the plugin the tab took last, and the ones after which the alarm is asked to ring: once for each, so
    /// that the plugin does not keep an alarm for every frame of a long reading.
    seen: Cell<u64>,
    asked: Cell<Option<u64>>,
    spot: Cell<Spot>,
    wishes: RefCell<Vec<Wish>>,
    branches: Width,
    panel: Width,
    preview: Width,
    /// The list is too narrow for the date and the whole column of the author.
    is_narrow: Cell<bool>,
    /// What a command asked of the window: the history of a file (G15), the log in front.
    asked_file: RefCell<Option<AskedFile>>,
    asked_repository: Cell<Option<ObjectId>>,
    asked_rewrite: RefCell<Option<Rewrite>>,
    in_front: Cell<bool>,
}

impl Log {
    pub(super) fn new(source: Arc<dyn LogSource>) -> Rc<Self> {
        let alarm = Alarm::new();
        let state = source.state().clone();
        // The history of a file has its columns as they are at first, and every commit of the file.
        if source.file().is_none() {
            state.begin_with(Parts::of(source.remembered(LOOK_KEY).as_deref()));
        }
        let seen = state.seen();
        let mut model = Model::new(source.clone(), alarm.clone());
        let mut refs = BranchState::new(source.clone(), alarm.clone());
        // What was asked before the window had its view: a commit to show, the tree to open.
        let mut news = state.news(0);
        news.reload = false;
        news.repository = false;
        model.take_news(&news);
        // Hide or Show of the past is in the store already.
        news.tree = None;
        refs.take_news(&news);
        // Beside the history of a file is a difference, which needs more room.
        let panel = match source.file() {
            Some(_) => [640., 240., 2_000.],
            None => [360., 200., 800.],
        };
        Rc::new(Self {
            branches: Width::new(branch_state::WIDTH_KEY, [240., 120., 800.], &*source),
            panel: Width::new(PANEL_WIDTH_KEY, panel, &*source),
            preview: Width::new(PREVIEW_WIDTH_KEY, [480., 240., 2_000.], &*source),
            asked_file: RefCell::new(news.file),
            asked_repository: Cell::new(news.repository_at),
            asked_rewrite: RefCell::new(news.rewrite),
            in_front: Cell::new(false),
            source,
            alarm,
            given: RefCell::default(),
            model: RefCell::new(model),
            refs: RefCell::new(refs),
            seen: Cell::new(seen),
            asked: Cell::new(None),
            spot: Cell::default(),
            wishes: RefCell::default(),
            is_narrow: Cell::new(false),
        })
    }

    /// The window that hosts the view: what is read rings it from now on.
    pub(super) fn connect(&self, window: Waker) {
        self.alarm.connect(window);
    }

    pub(super) fn give(&self, change: impl FnOnce(&mut Given)) {
        change(&mut self.given.borrow_mut());
    }

    pub(super) fn given(&self) -> Given {
        self.given.borrow().clone()
    }

    /// The file whose history a command asked for since the last call (G15), and whether the log is to be in front.
    pub(super) fn take_asked(&self) -> (Option<AskedFile>, bool) {
        (self.asked_file.take(), self.in_front.take())
    }

    /// The plan of commits made anew that a command asked to show since the last call (G11).
    pub(super) fn take_asked_rewrite(&self) -> Option<Rewrite> {
        self.asked_rewrite.take()
    }

    /// The commit whose files a command asked for since the last call (G43).
    pub(super) fn take_asked_repository(&self) -> Option<ObjectId> {
        self.asked_repository.take()
    }

    // The history of one file (G15).

    /// What became of the file in the selected commits; `None` until they are read.
    pub(super) fn difference(&self) -> Option<DiffKey> {
        let model = self.model.borrow();
        Some(model.selected_combined()?.key())
    }

    pub(super) fn shows_every_branch(&self) -> bool {
        self.source.state().filter().branch.is_none()
    }

    /// Whether a part of the log is there (G45).
    pub(super) fn has(&self, part: Part) -> bool {
        self.source.state().look().has(part)
    }

    pub(super) fn is_of_a_file(&self) -> bool {
        self.source.file().is_some()
    }

    /// The commits of the file with the words about the selected one, and `diff` beside them.
    pub(super) fn view_of_a_file(self: &Rc<Self>, bar: El, diff: El, look: &Look) -> El {
        let given = self.given();
        let commits = list::view(self, &given, look);
        let words = panel::words(self, &given, look);
        let diff = col().min_w(0.).child(diff.grow(1.).min_h(0.));
        let edge = self.edge(PANEL_EDGE, look);
        let diff = self.side(PANEL_EDGE, diff);
        col()
            .key(LOG)
            .key_context(KEY)
            .w_full()
            .h_full()
            .min_h(0.)
            .fill(look.editor_card())
            .font(TextStyle::new(UI_TEXT_SIZE, 400.))
            .color(look.text())
            .child(bar)
            .child(laid_out(commits, words, edge, diff))
    }

    /// Takes what came since the last frame; `true` when the tab is to be drawn again.
    pub(super) fn poll(&self) -> bool {
        if !self.alarm.take() {
            return false;
        }
        let mut changed = self.take_news();
        changed |= self.model.borrow_mut().look();
        changed |= self.refs.borrow_mut().look();
        let goes_to = self.refs.borrow_mut().goes_to.take();
        let goes_to = goes_to.and_then(|branch| self.model.borrow().commit_of(&branch));
        if let Some(commit) = goes_to {
            self.source.state().select(commit.to_string());
        }
        // A commit that is not under the filter took the filters away: the log is read again at once.
        changed | self.take_news()
    }

    fn take_news(&self) -> bool {
        let state = self.source.state();
        let mut changed = false;
        loop {
            let news = state.news(self.seen.get());
            if news.generation > self.seen.get() {
                self.seen.set(news.generation);
                let was_hidden = self.refs.borrow().hidden;
                self.model.borrow_mut().take_news(&news);
                self.refs.borrow_mut().take_news(&news);
                self.remember_what_was_asked(&news);
                // The tree that had the focus is hidden: the commits have it.
                let hides = self.refs.borrow().hidden && !was_hidden;
                if hides && matches!(self.spot.get(), Spot::Branches | Spot::BranchSearch) {
                    self.wish(Wish::Focus(Spot::Commits));
                }
                changed = true;
            }
            // Rings with the next news; what came since the look is taken now.
            let seen = self.seen.get();
            if self.asked.replace(Some(seen)) == Some(seen) {
                return changed;
            }
            let after = std::pin::pin!(state.after(seen));
            if self.alarm.look(after).is_none() {
                return changed;
            }
        }
    }

    fn remember_what_was_asked(&self, news: &News) {
        if let Some(file) = &news.file {
            self.asked_file.replace(Some(file.clone()));
        }
        if let Some(rewrite) = &news.rewrite {
            self.asked_rewrite.replace(Some(rewrite.clone()));
        }
        if news.repository_at.is_some() {
            self.asked_repository.set(news.repository_at);
        }
        if news.in_front || news.select.is_some() {
            self.in_front.set(true);
        }
    }

    // The two fields.

    /// The text of the field "Text or hash" as the plugin has it.
    pub(super) fn query(&self) -> String {
        self.source.state().query().0
    }

    pub(super) fn branch_query(&self) -> String {
        self.refs.borrow().tree.query().to_owned()
    }

    /// The person typed: the log of the text is read, the one before stops.
    pub(super) fn search(&self, text: &str) {
        self.source.state().set_query(text);
    }

    pub(super) fn search_branches(&self, text: &str) {
        self.refs.borrow_mut().set_query(text);
    }

    /// The tab is in front again: its lists are scrolled where they were.
    pub(super) fn come_back(&self) {
        let model = self.model.borrow();
        for place in [&model.list, &model.files, &self.refs.borrow().place] {
            place.come_back();
        }
    }

    /// Whether something is still read, for the tests that wait.
    pub(super) fn is_busy(&self) -> bool {
        self.model.borrow().is_busy() || self.refs.borrow().is_busy()
    }

    /// The subjects of the commits that came, for the tests.
    pub(super) fn subjects(&self) -> Vec<String> {
        let model = self.model.borrow();
        let commits = model.rows.commits.iter();
        commits.map(|commit| commit.subject.to_string()).collect()
    }

    fn wish(&self, wish: Wish) {
        self.wishes.borrow_mut().push(wish);
        self.alarm.ring();
    }

    /// Does in the transaction of the window what the commands and what was read asked for.
    pub(super) fn settle(&self, in_front: bool, tx: &mut Tx) {
        for wish in self.wishes.take() {
            match wish {
                Wish::Copy(text) => tx.copy(text),
                // The focus and the menus are of the tab in front.
                _ if !in_front => {}
                Wish::Focus(spot) => self.go_to(spot, tx),
                Wish::In(spot, waited, then) => {
                    // Not in the first frame: what the press selected is among the conditions once it is drawn.
                    let is_there = waited > 0 && tx.focus_within(self.focus_key());
                    let is_there = is_there && tx.has_key_context(spot.context());
                    if is_there || waited == FRAMES_TO_FOCUS {
                        self.do_now(then);
                    } else {
                        self.wish(Wish::In(spot, waited + 1, then));
                    }
                }
            }
        }
        if !in_front {
            return;
        }
        let model = self.model.borrow();
        model.list.settle(LIST, tx);
        model.files.settle(FILES, tx);
        self.refs.borrow().place.settle(BRANCHES, tx);
    }

    // The focus.

    /// The place that has the focus or had it last; the files and the tree only while they are there.
    fn place(&self) -> Spot {
        match self.spot.get() {
            Spot::Files if !self.has(Part::Details) => Spot::Commits,
            Spot::Files if self.model.borrow().shown().is_none() => Spot::Commits,
            Spot::Branches | Spot::BranchSearch if self.refs.borrow().hidden => Spot::Commits,
            spot => spot,
        }
    }

    pub(super) fn focus_key(&self) -> &'static str {
        match self.place() {
            Spot::Search => SEARCH,
            Spot::Commits => LIST,
            Spot::Files => FILES,
            Spot::Branches => BRANCHES,
            Spot::BranchSearch => BRANCH_SEARCH,
        }
    }

    fn go_to(&self, spot: Spot, tx: &mut Tx) {
        self.spot.set(spot);
        tx.focus(self.focus_key(), false);
    }

    /// Remembers the place the focus came into.
    fn watch(self: &Rc<Self>, spot: Spot, place: El) -> El {
        let log = self.clone();
        place.on_focus_within_change_any(move |inside, _tx: &mut Tx| {
            if inside {
                log.spot.set(spot);
            }
        })
    }

    /// The branch of the tree, or the selected commit: what a command with the parameter `element` gets.
    pub(super) fn element(&self) -> Option<String> {
        if self.place() == Spot::Branches {
            return self.refs.borrow().element().map(str::to_owned);
        }
        let id = self.model.borrow().selected_commit()?;
        Some(id.to_string())
    }

    /// The selected commits when they are several, the newest first: what a command with the parameter `elements` gets
    /// (G10).
    pub(super) fn elements(&self) -> Vec<String> {
        // Of the tree the branches and the tags (GT-17).
        if self.place() == Spot::Branches {
            return self.refs.borrow().elements();
        }
        let model = self.model.borrow();
        if model.count_selected() < 2 {
            return Vec::new();
        }
        let commits = model.selected_commits().into_iter();
        commits.map(|id| id.to_string()).collect()
    }

    // The commands.

    /// Does a command of the view on the main thread.
    pub(super) fn run(&self, command: &str, search: &mut TextEdit) -> Result<(), ApiError> {
        match command {
            FOCUS_SEARCH => {
                // With the whole text selected: typing replaces it.
                let end = search.text.len();
                search.set_selection(0, end);
                self.wish(Wish::Focus(Spot::Search));
            }
            SHOW_DIFF => self.model.borrow().show_diff(),
            EXPAND_ALL => self.model.borrow_mut().expand_all(),
            COLLAPSE_ALL => self.model.borrow_mut().collapse_all(),
            JUMP_TO_SOURCE => self.model.borrow().jump_to_source(),
            ALL_BRANCHES => {
                let branch = self.shows_every_branch().then(|| HEAD.to_owned());
                self.source.state().set_branch(branch);
            }
            ALL_FILES => {
                if let Some(id) = self.model.borrow().selected_commit() {
                    self.source.show_commit(id.to_string());
                }
            }
            TO_PARENTS => self.model.borrow_mut().toggle_parents(),
            command if Part::of(command).is_some() => {
                if let Some(part) = Part::of(command) {
                    let look = self.source.state().toggle(part);
                    self.source.remember(LOOK_KEY, look.kept());
                    if part == Part::Directories {
                        self.model.borrow_mut().lay_out_the_files();
                    }
                }
            }
            command if part::OF_FILES.contains(&command) => {
                self.model.borrow_mut().change_files(command);
            }
            command if file::OF_A_FILE.contains(&command) => {
                self.model.borrow_mut().run_on_file(command);
            }
            COPY_PATH => {
                let path = self.model.borrow().path_to_copy();
                path.into_iter()
                    .for_each(|path| self.wish(Wish::Copy(path)));
            }
            COPY_REVISION => {
                // Of several the oldest first, as `git cherry-pick` takes them (G10).
                let ids = self.model.borrow().selected_commits().into_iter().rev();
                let ids: Vec<String> = ids.map(|id| id.to_string()).collect();
                if !ids.is_empty() {
                    self.wish(Wish::Copy(ids.join(" ")));
                }
            }
            _ => return Err(not_open(command)),
        }
        Ok(())
    }

    /// The handler of a button that runs a command of the registry (UI-4). Its condition is the place of the button:
    /// `spot` takes the focus first; without one the focus stays anywhere in the tab, and comes to the commits from
    /// elsewhere.
    pub(super) fn command(self: &Rc<Self>, command: &'static str, spot: Option<Spot>) -> TxHandler {
        let log = self.clone();
        TxHandler::any(move |tx: &mut Tx| match spot {
            None if tx.focus_within(LOG) => log.do_now(Then::Run(command)),
            _ => log.go_and(spot.unwrap_or_default(), Then::Run(command), tx),
        })
    }

    /// The menu of the right button of a place, at a point of the window.
    fn open_menu(&self, spot: Spot, at: (f32, f32), lines: Vec<MenuLine>, tx: &mut Tx) {
        match lines.is_empty() {
            true => self.go_to(spot, tx),
            false => self.go_and(spot, Then::Menu(at, lines), tx),
        }
    }

    /// The focus comes into the place, and then the rest is done.
    fn go_and(&self, spot: Spot, then: Then, tx: &mut Tx) {
        self.go_to(spot, tx);
        self.wish(Wish::In(spot, 0, then));
    }

    fn do_now(&self, then: Then) {
        let given = self.given.borrow();
        match (then, &given.host) {
            (Then::Run(command), _) => given.run(command),
            (Then::Menu(at, lines), Some(host)) => host.open_menu(at, lines),
            (Then::Menu(..), None) => {}
        }
    }

    // Drawing.

    pub(super) fn view(
        self: &Rc<Self>,
        search: &TextEdit,
        branch_search: &TextEdit,
        preview: Option<El>,
        look: &Look,
    ) -> El {
        let given = self.given.borrow().clone();
        let filter = self.source.state().filter();
        let mut whole = row()
            .key(LOG)
            .key_context(KEY)
            .w_full()
            .h_full()
            .min_h(0.)
            .fill(look.editor_card())
            .font(TextStyle::new(UI_TEXT_SIZE, 400.))
            .color(look.text());
        // The filters that are chosen: the commands of their "×" are there only then (UI-26).
        let chosen = [
            (filter.branch.is_some(), BRANCH_CHOSEN),
            (filter.author.is_some(), USER_CHOSEN),
            (filter.root.is_some(), ROOT_CHOSEN),
            (filter.date.is_some(), DATE_CHOSEN),
            (filter.path.is_some(), PATHS_CHOSEN),
        ];
        for (_, context) in chosen.into_iter().filter(|(is_chosen, _)| *is_chosen) {
            whole = whole.key_context(context);
        }
        let under_the_bar = row()
            .w_full()
            .grow(1.)
            .min_h(0.)
            .child(list::view(self, &given, look));
        // What the person hid gives its room to the commits (G45).
        let has_details = self.has(Part::Details);
        let mut under_the_bar = under_the_bar;
        if has_details {
            under_the_bar = under_the_bar
                .child(self.edge(PANEL_EDGE, look))
                .child(panel::view(self, &given, look));
        }
        let mut beside = match has_details {
            true => EDGE + self.panel.least,
            false => 0.,
        };
        if let Some(preview) = preview {
            let preview = col().child(preview.grow(1.).min_h(0.));
            under_the_bar = under_the_bar
                .child(self.edge(PREVIEW_EDGE, look))
                .child(self.side(PREVIEW_EDGE, preview));
            beside += EDGE + self.preview.least;
        }
        let right = col()
            .key("git-log-right")
            .grow(1.)
            .min_w(LIST_MIN + beside)
            .h_full()
            .min_h(0.)
            .child(bar::view(self, &given, &filter, search, look))
            .child(under_the_bar);
        whole = whole.child(branches::strip(self, &given, look));
        if !self.refs.borrow().hidden {
            whole = whole
                .child(branches::view(self, &given, branch_search, look))
                .child(self.edge(BRANCHES_EDGE, look));
        }
        whole.child(right)
    }

    /// The edge between two parts of the tab: dragged, it changes the width of the branches or of the panel.
    fn edge(self: &Rc<Self>, key: &'static str, look: &Look) -> El {
        let (width, away) = self.dragged(key);
        let line = match width.dragging.get() {
            true => look.accent(),
            false => look.border(),
        };
        let label = self.given.borrow().text(match away > 0. {
            true => "branches-panel.edge",
            false => "log.panel-edge",
        });
        let log = self.clone();
        row()
            .key(key)
            .role("separator")
            .label(label)
            .w(EDGE)
            .shrink_by(0.)
            .h_full()
            .center()
            .cursor(Cursor::ResizeColumn)
            .hover(look.muted().alpha(0.25))
            .preserve_focus_on_press(true)
            .on_drag_any(move |drag: &mut Drag, tx: &mut Tx| {
                let (width, away) = log.dragged(key);
                width.drag(drag, away, &*log.source, tx);
            })
            .child(el().w(1.).h_full().fill(line))
    }

    /// The width an edge changes, and which way of the pointer makes it wider.
    fn dragged(&self, edge: &str) -> (&Width, f32) {
        match edge {
            BRANCHES_EDGE => (&self.branches, 1.),
            PREVIEW_EDGE => (&self.preview, -1.),
            _ => (&self.panel, -1.),
        }
    }

    /// A panel at the side: as wide as the person made it, narrower down to its least while the commits need the room.
    fn side(self: &Rc<Self>, edge: &'static str, panel: El) -> El {
        let (width, _) = self.dragged(edge);
        let log = self.clone();
        panel
            .w(width.chosen.get())
            .min_w(width.least)
            .shrink()
            .h_full()
            .min_h(0.)
            .on_layout_any(move |rect: [f32; 4], tx: &mut Tx| {
                log.dragged(edge).0.drawn.set(rect[2]);
                // Nothing that is drawn asks for it.
                tx.live_only();
            })
    }
}

/// A button of a strip or a bar of the tab with the key of its title.
fn button(
    log: &Rc<Log>,
    given: &Given,
    look: &Look,
    key: &str,
    (command, title): (&'static str, &str),
    (picture, enabled): (Picture, bool),
    spot: Option<Spot>,
) -> El {
    let title = given.text(title);
    let tool = Tool {
        key,
        command,
        title: &title,
        picture,
        enabled,
        on: None,
    };
    let press = log.command(command, spot);
    let button = match spot {
        // Over the files of a commit the buttons are lower (RS-12, docs/decisions/0173).
        Some(Spot::Files) => tool.in_low_bar(given, look, press),
        _ => tool.draw(given, look, press),
    };
    button.shrink_by(0.).preserve_focus_on_press(true)
}

/// A button of the strip that is on or off.
fn switch(
    log: &Rc<Log>,
    given: &Given,
    look: &Look,
    key: &str,
    (command, title): (&'static str, &str),
    (picture, enabled): (Picture, bool),
    on: bool,
) -> El {
    let title = given.text(title);
    let tool = Tool {
        key,
        command,
        title: &title,
        picture,
        enabled,
        on: Some(on),
    };
    let button = tool.draw(given, look, log.command(command, Some(Spot::Branches)));
    button.shrink_by(0.).preserve_focus_on_press(true)
}

fn icon(icon: webcyclone_plugin_api::icons::ActionIcon) -> Picture {
    Picture::Icon(Icon::Action(icon))
}

fn glyph(glyph: Glyph) -> Picture {
    Picture::Glyph(glyph)
}

/// "8 files", "1 file".
fn count_of_files(given: &Given, count: usize) -> String {
    let key = match count {
        1 => "log.files-one",
        _ => "log.files-many",
    };
    given.message(&Message::new(key).with("count", count.to_string()))
}

/// The date as the resources of the plugin write it, in the time zone of the person. In the list (`today` given) the
/// dates of today and of yesterday are words, "Today 14:30" (UI-26); in the panel the whole date.
pub(super) fn write_date(
    seconds: i64,
    zone: Option<&Zone>,
    given: &Given,
    today: Option<jiff::civil::Date>,
) -> String {
    let Some((zone, at)) = zone.zip(jiff::Timestamp::from_second(seconds).ok()) else {
        return String::new();
    };
    let at = zone.to_datetime(at);
    let two = |value: i8| format!("{value:02}");
    let date = at.date();
    let key = match today {
        Some(today) if date == today => "log.date-today",
        Some(today) if today.yesterday().is_ok_and(|yesterday| yesterday == date) => {
            "log.date-yesterday"
        }
        Some(_) => "log.date",
        None => "log.date-long",
    };
    let words = Message::new(key)
        .with("year", at.year().to_string())
        .with("month", two(at.month()))
        .with("day", two(at.day()))
        .with("hour", two(at.hour()))
        .with("minute", two(at.minute()));
    given.message(&words)
}

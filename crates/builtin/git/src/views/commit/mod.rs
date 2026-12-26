//! The tool window Commit (GIT-2, UI-27, RS-2, docs/decisions/0058, 0153, 0163) on Rune, with the tabs of its content in
//! its title by the mechanism of the window Git (UI-25, docs/decisions/0150): Commit — the changes, Amend, the message
//! ([`changes`]) — and Shelf, the entries of the stash ([`shelf`]). Both are always there. The core draws the tabs and asks
//! this view which one it shows; the view keeps both and draws the one in front, and tells the plugin which one it is
//! (`State::tab`): Expand All and Collapse All act on it.
//!
//! What the tabs show and what the person chooses is the state of the plugin ([`crate::commit::Commit`]): the commands of
//! the registry change it too, and the view follows its signal. `git.show-shelf` reaches the view through it
//! (`Commit::ask_to_show`): the command runs on a thread of the plugin, and the window may not have its view yet — the
//! request is there when it is made.
//!
//! Nothing here waits (AR-4): the tree of the changes is made on the task of the plugin, the stash is read on threads of
//! the view, and the rows in sight only are built.

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    sync::Arc,
    thread,
};

use rune::{El, TextEdit, TextStyle, Tx, TxHandler, Waker, col, row};
use webcyclone_plugin_api::{commands::Argument, errors::ApiError};
use webcyclone_view_api::{
    ContentTab, ContentTabs, Look, NativeView, NativeViews, Texts, UI_TEXT_SIZE, ViewHost, not_open,
};

use super::{
    parts::{Given, Picture, Tool, bar_height, separator},
    rows::{self, Place},
    shared::Shared,
};
use crate::{
    commit::{Commit, State, WINDOW, WindowTab},
    shelf::ShelfSource,
};

mod changes;
mod patch;
mod rollback;
mod shelf;
#[cfg(test)]
mod tests;

pub use changes::{
    AMEND, AND_PUSH, CHANGES, CHECKS, COMMIT_BUTTON, FOUND, HOOKS, JOINS, MESSAGE, REMARKS,
    RESOLVE_KEY, SAID, WRITE, change_key, check_key,
};
pub use patch::{
    PATCH_ALL, PATCH_LIST, REVERSED, STRIP, STRIP_LESS, STRIP_MORE, patch_check_key, patch_key,
};
pub use rollback::{ALL, DELETES, ROLLBACK_LIST, rollback_check_key, rollback_key};
pub use shelf::{SHELF, shelf_key};

/// The factory of the window with the tabs Commit and Shelf (UI-27): for the plugin and for the tests, which give a shelf
/// of their own.
pub fn add_commit_with(views: &mut NativeViews, commit: Arc<Commit>, shelf: Arc<dyn ShelfSource>) {
    // Not `views.add(…)`: the policy of the disk reads that spelling as `GitignoreBuilder::add`.
    NativeViews::add(views, WINDOW, move |_key: &str| {
        Box::new(CommitWindow::new(commit.clone(), shelf.clone())) as Box<dyn NativeView>
    });
}

/// What the handlers of the window hold.
struct Core {
    commit: Arc<Commit>,
    source: Arc<dyn ShelfSource>,
    shared: Arc<Shared<shelf::Data>>,
    given: RefCell<Given>,
    shown: Cell<WindowTab>,
    /// The lists of the two tabs.
    changes: Rc<Place>,
    entries: Rc<Place>,
    shelf: RefCell<shelf::Shelf>,
    /// The number of the signal of the plugin that the window drew last, and the one of the readings of the shelf.
    seen: Cell<(u64, u64)>,
    /// The request to bring the cursor into sight that the window followed last (`State::reveal`).
    revealed: Cell<u64>,
    message_focused: Cell<bool>,
    /// Where the focus was in the tab Commit last, in the message and not in the list: it comes back there.
    in_the_message: Cell<bool>,
    /// What takes the focus in the next frame: the message a command asked for (G7), or the list that comes in the place
    /// of the one that had it.
    wants_focus: Cell<Option<&'static str>>,
    /// The list of the files that are chosen for something else, as the window drew it last (G38, G42).
    chooses: Cell<Option<&'static str>>,
    /// Grows with what the person does to the rows of the shelf: they are built again.
    version: Cell<u64>,
}

/// The view of the window Commit.
pub struct CommitWindow {
    core: Rc<Core>,
    /// The text of the message as the field has it: Rune types into it ([`NativeView::field`]).
    message: RefCell<TextEdit>,
    /// The version of the message the field has (`State::message_version`).
    message_version: Cell<u64>,
}

/// The text with the caret at a place of it, else at its end.
fn field_of(text: String, caret: Option<usize>) -> TextEdit {
    let mut field = TextEdit::new(text);
    if let Some(caret) = caret.filter(|caret| field.text.is_char_boundary(*caret)) {
        (field.anchor, field.focus) = (caret, caret);
    }
    field
}

impl CommitWindow {
    pub fn new(commit: Arc<Commit>, source: Arc<dyn ShelfSource>) -> Self {
        let (message, version, revealed, news) = {
            let state = commit.lock();
            let message = field_of(state.message.clone(), state.message_caret);
            let news = state.shelf_news;
            (message, state.message_version, state.reveal, news)
        };
        // A request made before the window had its view is taken first.
        let shown = commit.take_tab_request().unwrap_or_default();
        commit.set_tab(shown);
        let core = Core {
            shared: Shared::new(shelf::Data::default()),
            given: RefCell::default(),
            shown: Cell::new(shown),
            changes: Rc::default(),
            entries: Rc::default(),
            shelf: RefCell::new(shelf::Shelf::new(news)),
            seen: Cell::default(),
            revealed: Cell::new(revealed),
            message_focused: Cell::default(),
            in_the_message: Cell::default(),
            wants_focus: Cell::default(),
            chooses: Cell::default(),
            version: Cell::new(0),
            commit,
            source,
        };
        Self {
            core: Rc::new(core),
            message: RefCell::new(message),
            message_version: Cell::new(version),
        }
    }
}

/// The list in the place of the changes while the person chooses files for something else.
fn choosing_list(state: &State) -> Option<&'static str> {
    match (&state.rollback, &state.patch) {
        (Some(_), _) => Some(ROLLBACK_LIST),
        (None, Some(_)) => Some(PATCH_LIST),
        (None, None) => None,
    }
}

impl Core {
    fn text(&self, key: &str) -> String {
        self.given.borrow().text(key)
    }

    /// The rows are built again.
    fn touch(&self) {
        self.version.set(self.version.get() + 1);
    }

    fn select_tab(&self, tab: WindowTab) {
        self.shown.set(tab);
        self.commit.set_tab(tab);
        self.touch();
    }

    /// The key of the element of the tab in front that has its focus.
    fn focus_key(&self) -> &'static str {
        match self.shown.get() {
            WindowTab::Commit => match choosing_list(&self.commit.lock()) {
                Some(list) => list,
                None if self.in_the_message.get() => MESSAGE,
                None => CHANGES,
            },
            WindowTab::Shelf => SHELF,
        }
    }

    /// Runs a command of a strip, of a menu or of Amend where the focus is in the tab, so that its condition holds: the
    /// focus comes into the list when it is neither there nor in the message.
    fn run(&self, command: &str, tx: &mut Tx) {
        let list = match self.shown.get() {
            WindowTab::Commit => CHANGES,
            WindowTab::Shelf => SHELF,
        };
        if !tx.focus_within(list) && !tx.focus_within(MESSAGE) {
            tx.focus(list, false);
        }
        self.given.borrow().run(command);
    }

    /// The handler of a button that runs a command.
    fn command(self: &Rc<Self>, command: &'static str) -> TxHandler {
        let core = self.clone();
        TxHandler::any(move |tx: &mut Tx| core.run(command, tx))
    }
}

/// A button of a strip: its command, the key of its title, its picture, whether it can be pressed, whether it is on.
struct Action {
    command: &'static str,
    title: String,
    picture: Picture,
    enabled: bool,
    on: Option<bool>,
}

/// The height of the strip of buttons with the line under it, and the room above and below the rows of a list.
const BAR: f32 = 33.;
const AROUND_ROWS: f32 = 4.;

/// The strip of buttons of a tab, its groups with a line between them.
fn strip(core: &Rc<Core>, key: &str, label: String, groups: Vec<Vec<Action>>, look: &Look) -> El {
    let given = core.given.borrow();
    let mut strip = row()
        .key(key)
        .role("toolbar")
        .label(label)
        .preserve_focus_on_press(true)
        .w_full()
        .h(bar_height(look, BAR))
        .px(4.)
        .gap(2.)
        .center_y()
        .border_sides([0., 0., 1., 0.], look.border());
    for (group, actions) in groups.into_iter().enumerate() {
        if group > 0 {
            // In a narrow window the lines give way first.
            strip = strip.child(separator(look).shrink());
        }
        for action in actions {
            let tool = Tool {
                key: action.command,
                command: action.command,
                title: &action.title,
                picture: action.picture,
                enabled: action.enabled,
                on: action.on,
            };
            strip = strip.child(tool.in_bar(&given, look, core.command(action.command)));
        }
    }
    strip
}

impl NativeView for CommitWindow {
    fn title(&self) -> String {
        self.core.text("commit.title")
    }

    fn view(&self, look: &Look) -> El {
        let whole = col()
            .key("git-commit-window")
            .w_full()
            .h_full()
            .min_h(0.)
            .font(TextStyle::new(UI_TEXT_SIZE, 400.))
            .color(look.panel_text());
        match self.core.shown.get() {
            WindowTab::Commit => {
                let (choosing, applying) = {
                    let state = self.core.commit.lock();
                    (state.rollback.clone(), state.patch.clone())
                };
                match (choosing, applying) {
                    (Some(choosing), _) => rollback::view(&self.core, choosing, whole, look),
                    (None, Some(applying)) => patch::view(&self.core, applying, whole, look),
                    (None, None) => changes::view(&self.core, &self.message.borrow(), whole, look),
                }
            }
            WindowTab::Shelf => shelf::view(&self.core, whole, look),
        }
    }

    fn poll(&self, _now: f64) -> bool {
        let core = &self.core;
        if core.message_focused.get() || core.changes.is_focused() {
            core.in_the_message.set(core.message_focused.get());
        }
        let now = (core.commit.signal().seen(), core.shared.generation());
        if core.seen.replace(now) == now {
            return false;
        }
        if let Some(tab) = core.commit.take_tab_request() {
            core.select_tab(tab);
        }
        if core.commit.take_message_request() {
            core.in_the_message.set(true);
            core.wants_focus.set(Some(MESSAGE));
        }
        let chooses = choosing_list(&core.commit.lock());
        if core.chooses.replace(chooses) != chooses {
            if core.changes.is_focused() || core.message_focused.get() {
                core.wants_focus.set(Some(chooses.unwrap_or(CHANGES)));
            }
            core.in_the_message.set(false);
        }
        core.follow_the_changes();
        core.follow_the_shelf();
        // The message the plugin set goes into the field.
        let (version, text, caret) = {
            let state = core.commit.lock();
            let caret = state.message_caret;
            (state.message_version, state.message.clone(), caret)
        };
        if self.message_version.replace(version) != version {
            let mut message = self.message.borrow_mut();
            // The text of a field knows whether the field has the focus: another text has to know it too.
            let is_focused = message.focused;
            *message = field_of(text, caret);
            message.focused = is_focused;
        }
        true
    }

    fn settle(&self, tx: &mut Tx) {
        let core = &self.core;
        if let Some(key) = core.wants_focus.take() {
            tx.focus(key, false);
        }
        match core.shown.get() {
            WindowTab::Commit => {
                let list = choosing_list(&core.commit.lock());
                core.changes.settle(list.unwrap_or(CHANGES), tx);
            }
            WindowTab::Shelf => core.entries.settle(SHELF, tx),
        }
    }

    fn run(&self, command: &str, _args: Vec<Argument>) -> Result<(), ApiError> {
        Err(not_open(command))
    }

    fn connect(&self, wake: Waker) {
        let core = &self.core;
        core.shared.connect(wake);
        core.read_the_shelf();
        let (shared, commit) = (core.shared.clone(), core.commit.clone());
        thread::Builder::new()
            .name("git.view.commit".into())
            .spawn(move || {
                let mut seen = commit.signal().seen();
                while let Some(now) = shared.wait_while(commit.signal().after(seen)) {
                    seen = now;
                    shared.change(|_| {});
                }
            })
            .expect("a thread for the changes");
    }

    fn texts(&self, texts: Texts) {
        self.core.given.borrow_mut().texts = Some(texts);
    }

    fn host(&self, host: Rc<dyn ViewHost>) {
        self.core.given.borrow_mut().host = Some(host);
    }

    fn content_tabs(&self) -> Option<ContentTabs> {
        let tabs = WindowTab::ALL.map(|tab| ContentTab {
            id: tab.id().into(),
            label: self.core.text(match tab {
                WindowTab::Commit => "commit.tab-commit",
                WindowTab::Shelf => "commit.tab-shelf",
            }),
        });
        Some(ContentTabs {
            tabs: tabs.to_vec(),
            selected: self.core.shown.get().id().into(),
        })
    }

    fn select_tab(&self, id: &str) -> Result<(), ApiError> {
        let tab = WindowTab::of(id).ok_or_else(|| not_open(&format!("tab {id}")))?;
        self.core.select_tab(tab);
        Ok(())
    }

    fn element(&self) -> Option<String> {
        match self.core.shown.get() {
            WindowTab::Commit => self.core.commit.lock().cursor.clone(),
            WindowTab::Shelf => self.core.shelf.borrow().selected.clone(),
        }
    }

    fn focus_key(&self) -> Option<String> {
        Some(self.core.focus_key().into())
    }

    fn field(&mut self, key: &str) -> Option<&mut TextEdit> {
        (key == MESSAGE).then(|| self.message.get_mut())
    }

    fn typed(&self, _key: &str) {
        let text = self.message.borrow().text.clone();
        self.core.commit.set_message(text);
    }
}

impl Drop for CommitWindow {
    fn drop(&mut self) {
        self.core.shared.close();
    }
}

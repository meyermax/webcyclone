//! The window Push Commits (G24, GT-164, docs/decisions/0199): a tab of the editors that says what a push sends and where
//! before it is sent, and closes with it. Over everything the branch and its target, `main → origin : main`; under them,
//! when other repositories of the project have something to push too, all of them with a flag each (G51); then the
//! commits at the left and the files of the selected ones at the right; at the bottom what is wrong or how many commits
//! go, Cancel and Push.
//!
//! What the window knows is in [`model`], without the screen; [`Core`] is what the handlers of the elements hold. Nothing
//! here waits (AR-4): the thread of the plugin reads, the futures are looked at in the frame after they rang
//! ([`super::alarm`]). A commit, a fetch and another branch read the window again.
//!
//! The name of the target is a field while it is changed: Enter takes it, Escape leaves the one that was. Nothing is sent
//! while the commits of a new target are not read yet: the person pushes what is seen. The arrow beside Push has Force
//! Push (G25).

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    sync::Arc,
};

use rune::{El, TextEdit, Tx, TxHandler, Waker};
use webcyclone_plugin_api::{commands::Argument, errors::ApiError, values::Value};
use webcyclone_view_api::{Look, NativeView, NativeViews, Texts, ViewHost, not_open};

use super::{alarm::Alarm, parts::Given, rows::Place};
use crate::push::{
    Destination, PushSource,
    commands::{
        CANCEL, EDIT_TARGET, PUSH_COMMITS, PUSH_TO, SHOW_DIFF, TO_BRANCH, TO_REMOTE, WINDOW,
    },
    force::FORCE,
};

mod draw;
mod model;
#[cfg(test)]
mod tests;

pub use draw::{
    BRANCH, CANCEL_BUTTON, COMMITS, FILES, MORE_BUTTON, NAME, NEW, PUSH_BUTTON, REMOTE,
    REPOSITORIES, STATUS, TARGET, UPSTREAM, commit_key, file_key, repository_flag_key,
    repository_key,
};
use model::Model;

/// The factory of the window: for the plugin and for the tests, which give a source of their own.
pub fn add_push_with(views: &mut NativeViews, source: Arc<dyn PushSource>) {
    // Not `views.add(…)`: the policy of the disk reads that spelling as `GitignoreBuilder::add`.
    NativeViews::add(views, WINDOW, move |key: &str| {
        Box::new(PushWindow::new(source.clone(), key)) as Box<dyn NativeView>
    });
}

/// What the handlers of the window hold.
struct Core {
    source: Arc<dyn PushSource>,
    /// What the tab was opened with: the branch, empty for the current one.
    key: String,
    alarm: Arc<Alarm>,
    given: RefCell<Given>,
    model: RefCell<Model>,
    repositories: Rc<Place>,
    commits: Rc<Place>,
    files: Rc<Place>,
    /// The element that gets the focus in the next frame.
    focus: Cell<Option<&'static str>>,
    /// The news of the plugin the window took last, and the ones after which the alarm is asked to ring.
    seen: Cell<u64>,
    asked: Cell<Option<u64>>,
}

/// The view of the window Push Commits.
pub struct PushWindow {
    core: Rc<Core>,
    /// The name of the branch of the remote while the person changes it.
    name: RefCell<TextEdit>,
}

impl PushWindow {
    pub fn new(source: Arc<dyn PushSource>, key: &str) -> Self {
        let core = Core {
            seen: Cell::new(source.news().seen()),
            source,
            key: key.to_owned(),
            alarm: Alarm::new(),
            given: RefCell::default(),
            model: RefCell::default(),
            repositories: Rc::default(),
            commits: Rc::default(),
            files: Rc::default(),
            focus: Cell::new(None),
            asked: Cell::new(None),
        };
        Self {
            core: Rc::new(core),
            name: RefCell::default(),
        }
    }

    /// The name goes into the field, selected: typing replaces it.
    fn edit(&self) {
        // The target that can be changed is the one of the repository of the window.
        if self.core.model.borrow().shown > 0 {
            self.core.show_repository(0);
        }
        if let Some(name) = self.core.model.borrow_mut().edit() {
            let end = name.len();
            let mut field = TextEdit::new(name);
            field.set_selection(0, end);
            *self.name.borrow_mut() = field;
            self.core.focus.set(Some(NAME));
        }
    }
}

impl Core {
    /// Reads what a push sends now.
    fn read(&self) {
        self.model.borrow_mut().read(&*self.source, &self.key);
        self.alarm.ring();
    }

    fn take_news(&self) {
        let state = self.source.news();
        loop {
            let news = state.news(self.seen.get());
            if news.generation > self.seen.get() {
                self.seen.set(news.generation);
                if news.repository {
                    self.read();
                }
            }
            // Rings with the next news; what came since the look is taken now.
            let seen = self.seen.get();
            if self.asked.replace(Some(seen)) == Some(seen) {
                return;
            }
            let after = std::pin::pin!(state.after(seen));
            if self.alarm.look(after).is_none() {
                return;
            }
        }
    }

    /// Takes the name of the field; one that git does not take stays there.
    fn finish_the_name(&self) {
        let named = self.model.borrow_mut().finish_the_name();
        if named {
            self.focus.set(Some(COMMITS));
            self.read();
        }
    }

    fn leave_the_name(&self) {
        self.model.borrow_mut().editing = None;
        self.focus.set(Some(COMMITS));
    }

    fn push(&self) {
        // The name that is typed is the target the person means, and its commits were not seen yet.
        if self.model.borrow().editing.is_some() {
            return self.finish_the_name();
        }
        let (mut orders, of_one) = {
            let model = self.model.borrow();
            (model.orders(), model.beside.is_empty())
        };
        if orders.is_empty() {
            return;
        }
        match of_one {
            true => self.source.push(orders.remove(0)),
            false => self.source.push_each(orders),
        }
        self.source.close(&self.key);
    }

    /// Shows the commits of a repository.
    fn show_repository(&self, at: usize) {
        let mut model = self.model.borrow_mut();
        model.show(at, &*self.source);
        self.repositories
            .show(model.shown.saturating_sub(model.first()));
        self.commits.show(0);
        self.alarm.ring();
    }

    /// Force Push asks before it sends: the window stays until the person has said yes.
    fn push_by_force(&self) {
        let order = self.model.borrow().forced();
        if let Some(order) = order {
            self.source.push_by_force(order, &self.key);
        }
    }

    /// Selects a row of the commits and reads its files.
    fn select(&self, row: usize) {
        let mut model = self.model.borrow_mut();
        model.select(row, &*self.source);
        self.commits.show(model.row);
        self.alarm.ring();
    }

    fn show_diff(&self) {
        let model = self.model.borrow();
        if let Some((range, file)) = model.selected_file() {
            self.source.open_diff(range, file);
        }
    }

    /// Runs a command of the registry, as its keys do.
    fn command(self: &Rc<Self>, command: &'static str) -> TxHandler {
        let core = self.clone();
        TxHandler::any(move |tx: &mut Tx| {
            // The conditions of the commands of the window ask for the focus in it.
            if !tx.focus_within(draw::ROOT) {
                tx.focus(COMMITS, false);
            }
            core.given.borrow().run(command);
        })
    }
}

impl NativeView for PushWindow {
    fn title(&self) -> String {
        self.core.given.borrow().text("push.title")
    }

    fn view(&self, look: &Look) -> El {
        draw::view(&self.core, &self.name.borrow(), look)
    }

    fn poll(&self, _now: f64) -> bool {
        let core = &self.core;
        if !core.alarm.take() {
            return false;
        }
        core.take_news();
        core.model.borrow_mut().look(&*core.source, &core.alarm);
        true
    }

    fn shown(&self) {
        self.core.repositories.come_back();
        self.core.commits.come_back();
        self.core.files.come_back();
    }

    fn settle(&self, tx: &mut Tx) {
        let core = &self.core;
        if let Some(key) = core.focus.take() {
            tx.focus_when_shown(key, false);
        }
        core.repositories.settle(REPOSITORIES, tx);
        core.commits.settle(COMMITS, tx);
        core.files.settle(FILES, tx);
    }

    fn run(&self, command: &str, args: Vec<Argument>) -> Result<(), ApiError> {
        let core = &self.core;
        let text = |name: &str| {
            let argument = args.iter().find(|argument| argument.name == name)?;
            match &argument.value {
                Value::Text(text) => Some(text.clone()),
                _ => None,
            }
        };
        match command {
            PUSH_COMMITS => core.push(),
            FORCE => core.push_by_force(),
            EDIT_TARGET => self.edit(),
            PUSH_TO => {
                if let Some((remote, branch)) = text(TO_REMOTE).zip(text(TO_BRANCH)) {
                    let to = Destination { remote, branch };
                    core.show_repository(0);
                    core.model.borrow_mut().goes_to(to);
                    core.focus.set(Some(COMMITS));
                    core.read();
                }
            }
            SHOW_DIFF => core.show_diff(),
            CANCEL => core.source.close(&core.key),
            _ => return Err(not_open(command)),
        }
        core.alarm.ring();
        Ok(())
    }

    fn connect(&self, wake: Waker) {
        self.core.alarm.connect(wake);
        self.core.read();
    }

    fn texts(&self, texts: Texts) {
        self.core.given.borrow_mut().texts = Some(texts);
    }

    fn host(&self, host: Rc<dyn ViewHost>) {
        self.core.given.borrow_mut().host = Some(host);
    }

    fn focus_key(&self) -> Option<String> {
        let key = match self.core.files.is_focused() {
            true => FILES,
            false => COMMITS,
        };
        Some(key.into())
    }

    fn field(&mut self, key: &str) -> Option<&mut TextEdit> {
        (key == NAME).then(|| self.name.get_mut())
    }

    fn typed(&self, _key: &str) {
        self.core
            .model
            .borrow_mut()
            .typed(self.name.borrow().text.clone());
    }
}

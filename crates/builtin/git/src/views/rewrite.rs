//! The tab with the plan of a rewritten history (G11, G12, docs/decisions/0197): the commits of the branch from the oldest
//! one down to the last, what becomes of each and the message of the one they go into. For Edit Commit Message and Squash
//! the tab has the message only. Nothing changes until the person starts it.
//!
//! Keys in the commits: Up and Down select; the letters of `git rebase` — p, r, s, f, e, d — choose what becomes of the
//! selected one. The buttons are commands of the registry.

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    sync::Arc,
};

use rune::{
    El, Key, KeyEvent, ScrollSpec, TextEdit, TextStyle, Tx, TxHandler, Waker, col, el, row, text,
    text_input,
};
use webcyclone_plugin_api::{errors::ApiError, texts::Message, themes::ColorRole};
use webcyclone_view_api::{
    Look, UI_TEXT_SIZE,
    controls::{self, Face},
    not_open,
};

use super::{
    alarm::Alarm,
    parts::{Given, small},
    rows::{List, Place, Row},
};
use crate::{
    history::{
        rewrite::{Act, DOWN, Kind, RESET, Rewrite, SHOW_COMMANDS, START, UP, shown_commands},
        show::CLOSE,
        shown,
    },
    log::{LogSource, commands::KEY},
};

/// The key of the commits of the plan: it takes the focus.
pub const PLAN: &str = "git-rewrite-plan";
/// The key of the field of the message.
pub const PLAN_MESSAGE: &str = "git-rewrite-message";
/// The keys of the words about commits that others have, and of the commands of git.
pub const PLAN_PUSHED: &str = "git-rewrite-pushed";
pub const PLAN_COMMANDS: &str = "git-rewrite-commands";

/// The key of a commit of the plan.
pub fn plan_key(row: usize) -> String {
    format!("git-rewrite-{row}")
}

const MESSAGE: f32 = 140.;
/// Two lines of it, and two rows of the commits: what a low window leaves them.
const MESSAGE_LEAST: f32 = 54.;
const LIST_LEAST: f32 = 48.;
const MESSAGE_LINE: f32 = 18.;
const FRAMES_TO_FOCUS: u8 = 5;

pub(super) struct RewriteTab {
    source: Arc<dyn LogSource>,
    given: RefCell<Given>,
    alarm: Arc<Alarm>,
    plan: RefCell<Rewrite>,
    /// The plan as it was made: Reset.
    before: Rewrite,
    selected: Cell<usize>,
    shows_commands: Cell<bool>,
    version: Cell<u64>,
    /// A command that waits until the tab has the focus, and the frames it waited.
    asked: Cell<Option<(u8, &'static str)>>,
    place: Rc<Place>,
}

impl RewriteTab {
    pub(super) fn new(
        source: Arc<dyn LogSource>,
        plan: Rewrite,
        given: Given,
        window: Waker,
    ) -> Rc<Self> {
        let alarm = Alarm::new();
        alarm.connect(window);
        Rc::new(Self {
            source,
            given: RefCell::new(given),
            alarm,
            before: plan.clone(),
            plan: RefCell::new(plan),
            selected: Cell::new(0),
            shows_commands: Cell::new(false),
            version: Cell::new(0),
            asked: Cell::new(None),
            place: Rc::default(),
        })
    }

    pub(super) fn give(&self, change: impl FnOnce(&mut Given)) {
        change(&mut self.given.borrow_mut());
    }

    fn has_a_list(&self) -> bool {
        self.plan.borrow().kind == Kind::List
    }

    /// The commit whose message is written: the one that the selected commit is in.
    fn head(&self) -> Option<usize> {
        self.plan.borrow().head_of(self.selected.get())
    }

    /// The message in the field; `None` while there is none to write.
    pub(super) fn message(&self) -> Option<String> {
        let head = self.head()?;
        self.plan.borrow().message(head)
    }

    pub(super) fn write(&self, message: &str) {
        if let Some(head) = self.head() {
            self.plan.borrow_mut().write(head, message);
            self.changed();
        }
    }

    fn changed(&self) {
        self.version.set(self.version.get() + 1);
        self.alarm.ring();
    }

    pub(super) fn poll(&self) -> bool {
        self.alarm.take()
    }

    pub(super) fn focus_key(&self) -> &'static str {
        match self.has_a_list() {
            true => PLAN,
            false => PLAN_MESSAGE,
        }
    }

    pub(super) fn settle(&self, tx: &mut Tx) {
        if let Some((waited, command)) = self.asked.take() {
            let is_there = waited > 0 && tx.focus_within("git-rewrite");
            if !is_there && waited < FRAMES_TO_FOCUS {
                self.asked.set(Some((waited + 1, command)));
                self.alarm.ring();
            } else {
                self.given.borrow().run(command);
            }
        }
        self.place.settle(PLAN, tx);
    }

    fn select(&self, row: usize) {
        let last = self.plan.borrow().entries.len().saturating_sub(1);
        self.selected.set(row.min(last));
        self.place.show(self.selected.get());
        self.changed();
    }

    fn choose(&self, act: Act) {
        if self.plan.borrow_mut().choose(self.selected.get(), act) {
            self.changed();
        }
    }

    /// Whether the plan may start: git makes no commit without a message.
    fn can_start(&self) -> bool {
        !self.plan.borrow().has_an_empty_message()
    }

    /// Does a command of the tab; `Ok(true)` when the tab is done with.
    pub(super) fn run(&self, command: &str) -> Result<bool, ApiError> {
        match command {
            START => {
                let can_start = self.can_start();
                if can_start {
                    self.source.rewrite(self.plan.borrow().clone());
                }
                return Ok(can_start);
            }
            RESET => {
                self.plan.replace(self.before.clone());
                self.select(self.selected.get());
            }
            SHOW_COMMANDS => {
                self.shows_commands.set(!self.shows_commands.get());
                self.changed();
            }
            UP | DOWN => {
                let to = self
                    .plan
                    .borrow_mut()
                    .move_by(self.selected.get(), command == DOWN);
                if let Some(to) = to {
                    self.select(to);
                }
            }
            command => {
                let mut acts = Act::ALL.into_iter();
                let Some(act) = acts.find(|act| act.command() == command) else {
                    return Err(not_open(command));
                };
                self.choose(act);
            }
        }
        Ok(false)
    }

    fn on_key(&self, event: &KeyEvent) -> bool {
        let mods = event.mods;
        if mods.cmd || mods.ctrl || mods.alt || mods.shift {
            return false;
        }
        let row = self.selected.get();
        match &event.key {
            Key::Up => self.select(row.saturating_sub(1)),
            Key::Down => self.select(row + 1),
            Key::Home => self.select(0),
            Key::End => self.select(usize::MAX),
            Key::Text(letter) => {
                let act = match letter.as_str() {
                    "p" => Act::Pick,
                    "r" => Act::Reword,
                    "s" => Act::Squash,
                    "f" => Act::Fixup,
                    "e" => Act::Stop,
                    "d" => Act::Drop,
                    _ => return false,
                };
                self.choose(act);
            }
            _ => return false,
        }
        true
    }

    /// A button runs its command once the tab has the focus: its condition is the tab.
    fn command(self: &Rc<Self>, command: &'static str) -> TxHandler {
        let tab = self.clone();
        TxHandler::any(move |tx: &mut Tx| {
            if tx.focus_within("git-rewrite") {
                tab.given.borrow().run(command);
                return;
            }
            tx.focus(tab.focus_key(), false);
            tab.asked.set(Some((0, command)));
            tab.alarm.ring();
        })
    }

    pub(super) fn view(self: &Rc<Self>, message: &TextEdit, look: &Look) -> El {
        let given = self.given.borrow().clone();
        let plan = self.plan.borrow();
        let title = match plan.kind {
            Kind::List => "history.rewrite.list",
            _ if plan.entries.iter().any(|entry| entry.act.joins()) => "history.rewrite.squash",
            _ => "history.rewrite.message",
        };
        let head = &plan.entries[self.head().unwrap_or(0)];
        let title = Message::new(title)
            .with("commit", shown(&head.commit))
            .with("count", plan.entries.len().to_string());
        let pushed = (plan.pushed > 0).then(|| {
            let words = Message::new("history.rewrite.pushed");
            let words = words.with("count", plan.pushed.to_string());
            let words = text(given.message(&words)).key(PLAN_PUSHED).role("status");
            let words = words.color(look.color(ColorRole::Warning));
            words.w_full().shrink_by(0.).wrap()
        });
        let has_message = self.message().is_some();
        let list = self.has_a_list().then(|| {
            let list = col().w_full().grow(1.).min_h(LIST_LEAST);
            list.child(self.commits(&given, look))
        });
        let commands = self.shows_commands.get().then(|| {
            let commands = text(shown_commands(&plan)).key(PLAN_COMMANDS);
            let commands = commands.font(TextStyle::new(UI_TEXT_SIZE, 400.).mono());
            let commands = commands.color(look.muted()).selectable(true);
            col()
                .w_full()
                .max_h(MESSAGE)
                .shrink_by(0.)
                .scroll(ScrollSpec::default())
                .child(commands)
        });
        // What a low window has no room for scrolls; the buttons are always there.
        let parts = col()
            .key("git-rewrite-parts")
            .w_full()
            .grow(1.)
            .min_h(0.)
            .gap(8.)
            .scroll(ScrollSpec::default())
            .child(text(given.message(&title)).w_full().shrink_by(0.).wrap())
            .children(pushed)
            .children(self.has_a_list().then(|| self.acts(&given, look)))
            .children(list)
            .children(has_message.then(|| self.field(&given, message, look)))
            .children(commands);
        col()
            .key("git-rewrite")
            .key_context(KEY)
            .w_full()
            .h_full()
            .min_h(0.)
            .padding(8.)
            .gap(8.)
            .fill(look.editor_card())
            .font(TextStyle::new(UI_TEXT_SIZE, 400.))
            .color(look.text())
            .child(given.scroll_bar(parts, false, look))
            .child(self.buttons(&given, look))
    }

    /// What may become of the selected commit, as buttons, the one it has marked.
    fn acts(self: &Rc<Self>, given: &Given, look: &Look) -> El {
        let plan = self.plan.borrow();
        let selected = plan.entries.get(self.selected.get()).map(|entry| entry.act);
        let button = |key: &'static str, title: &str, is_on: bool| {
            let title = given.text(title);
            let tooltip = given.tooltip(&title, key);
            let face = if is_on { Face::Main } else { Face::Plain };
            let button = controls::button(key, title, face, look, self.command(key));
            controls::small(button).help(tooltip)
        };
        let acts = Act::ALL.map(|act| {
            let title = title_of(act);
            button(act.command(), title, selected == Some(act))
        });
        row()
            .w_full()
            .shrink_by(0.)
            .gap(4.)
            .children(acts)
            .child(el().w(12.))
            .child(button(UP, "history.rewrite.up", false))
            .child(button(DOWN, "history.rewrite.down", false))
    }

    fn commits(self: &Rc<Self>, given: &Given, look: &Look) -> El {
        let list = List {
            key: PLAN,
            role: "list",
            label: given.text("history.rewrite.commits"),
            contexts: Vec::new(),
            place: &self.place,
            look,
        };
        let (rows, keys) = (self.clone(), self.clone());
        let (row_given, row_look) = (given.clone(), look.clone());
        let count = self.plan.borrow().entries.len();
        let list = list.draw(
            count,
            plan_key,
            move |index, focused| rows.commit(index, focused, &row_given, &row_look),
            (self.version.get(), look.id.clone(), look.dark),
            move |event: &KeyEvent, _tx: &mut Tx| keys.on_key(event),
        );
        given.scroll_bar(list, false, look)
    }

    fn commit(self: &Rc<Self>, index: usize, focused: bool, given: &Given, look: &Look) -> El {
        let plan = self.plan.borrow();
        let Some(entry) = plan.entries.get(index) else {
            return row();
        };
        let act = given.text(title_of(entry.act));
        let drawn = Row {
            // What goes into another commit stands under it.
            depth: usize::from(entry.act.joins()),
            spoken: format!("{act}, {}", entry.subject),
            label: entry.subject.clone(),
            color: match entry.act {
                Act::Drop => look.muted(),
                _ => look.text(),
            },
            detail: Some(format!("{act}  {}", shown(&entry.commit))),
            selected: self.selected.get() == index,
            ..Row::default()
        };
        let press = self.clone();
        drawn
            .draw(given, look, focused)
            .on_press(TxHandler::any(move |tx: &mut Tx| {
                press.select(index);
                tx.focus(PLAN, false);
            }))
    }

    fn field(&self, given: &Given, message: &TextEdit, look: &Look) -> El {
        let input = text_input(message, controls::TEXT.lh(MESSAGE_LINE))
            .key(PLAN_MESSAGE)
            .label(given.text("commit.message"))
            .placeholder(given.text("commit.message-placeholder"), look.muted())
            .return_inserts_newline(true)
            .w_full()
            .shrink_by(0.)
            .min_h_frac(1.)
            .px(10.)
            .py(8.)
            .color(look.text());
        let input = match &given.host {
            Some(host) => host.field(PLAN_MESSAGE, input),
            None => input,
        };
        let place = col()
            .w_full()
            .h(MESSAGE)
            .shrink()
            .min_h(MESSAGE_LEAST)
            .radius(controls::RADIUS)
            .clip_rounded(controls::RADIUS)
            .fill(look.field())
            .border(1., look.field_border())
            .focus_within_ring(2., 0., look.color(ColorRole::FocusBorder).alpha(0.5))
            .scroll(ScrollSpec::default())
            .child(input);
        given.scroll_bar(place, false, look)
    }

    fn buttons(self: &Rc<Self>, given: &Given, look: &Look) -> El {
        let start = match self.has_a_list() {
            true => "history.rewrite.start",
            false => "history.rewrite.save",
        };
        let button = |key: &'static str, title: &str, face| {
            let title = given.text(title);
            let tooltip = given.tooltip(&title, key);
            let button = match key == START && !self.can_start() {
                true => controls::idle_button(key, title, face, look),
                false => controls::button(key, title, face, look, self.command(key)),
            };
            controls::small(button).help(tooltip)
        };
        let of_the_list = [
            (RESET, "history.rewrite.reset"),
            (SHOW_COMMANDS, "history.rewrite.show-commands"),
        ];
        let of_the_list = of_the_list.into_iter().filter(|_| self.has_a_list());
        let of_the_list = of_the_list.map(|(key, title)| button(key, title, Face::Plain));
        let words = match self.can_start() {
            true => None,
            false => Some(small(
                given.text("history.rewrite.no-message"),
                look.muted(),
            )),
        };
        row()
            .w_full()
            .shrink_by(0.)
            .gap(8.)
            .center_y()
            .child(button(START, start, Face::Main))
            .child(button(CLOSE, "history.rewrite.cancel", Face::Plain))
            .children(of_the_list)
            .children(words)
    }
}

fn title_of(act: Act) -> &'static str {
    match act {
        Act::Pick => "history.rewrite.pick",
        Act::Reword => "history.rewrite.reword",
        Act::Squash => "history.rewrite.squash-act",
        Act::Fixup => "history.rewrite.fixup",
        Act::Stop => "history.rewrite.stop",
        Act::Drop => "history.rewrite.drop",
    }
}

//! The tab of an issue that the person opens as a task (R33, RN-116, GT-203, docs/decisions/0206): the name of its branch, what
//! a new one begins from, and the step that changes the state of the issue. The checkout is an operation as any other.

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    sync::Arc,
};

use rune::{
    El, Key, KeyEvent, KeyHandler, TextEdit, TextStyle, Tx, TxHandler, Waker, col, row, text,
    text_input,
};
use webcyclone_plugin_api::{
    BoxFuture, commands::Argument, errors::ApiError, texts::Message, themes::ColorRole,
    values::Value,
};
use webcyclone_view_api::{
    Glyph, Look, NativeView, NativeViews, Texts, UI_TEXT_SIZE, ViewHost,
    controls::{self, Face},
    not_open,
};

use super::{
    alarm::Alarm,
    parts::{Given, SMALL_TEXT, ring, small},
};
use crate::{
    review::server::Trouble,
    tasks::{
        Opening, Order, TaskSource,
        commands::{
            CHOOSE_FROM, CHOOSE_STEP, FROM, OPEN_NOW, PAGE, SET, STEP, TITLE as NAME, VALUE, WHAT,
        },
        why,
    },
};

#[cfg(test)]
mod tests;

pub const ROOT: &str = "git-task";
pub const ISSUE: &str = "git-task-issue";
pub const BRANCH: &str = "git-task-branch";
pub const FROM_BUTTON: &str = "git-task-from";
pub const STEP_BUTTON: &str = "git-task-step";
pub const OPEN_BUTTON: &str = "git-task-open";
pub const CANCEL_BUTTON: &str = "git-task-cancel";
/// What will be done with the branch, or what the tab waits for.
pub const STATUS: &str = "git-task-status";
pub const REFUSAL: &str = "git-task-refusal";

const FIELD: f32 = 28.;
const WIDTH: f32 = 560.;

/// The factory of the tab: for the plugin and for the tests, which give a source of their own.
pub fn add_task_with(views: &mut NativeViews, source: Arc<dyn TaskSource>) {
    NativeViews::add(views, PAGE, move |key: &str| {
        Box::new(TaskPage::new(source.clone(), key)) as Box<dyn NativeView>
    });
}

/// A choice of a list: what the command takes, and how it is shown.
type Choice = Option<(String, String)>;

/// What the handlers of the tab hold.
struct Core {
    source: Arc<dyn TaskSource>,
    /// The number of the issue.
    key: String,
    alarm: Arc<Alarm>,
    given: RefCell<Given>,
    reading: RefCell<Option<BoxFuture<'static, Result<Opening, Trouble>>>>,
    opening: RefCell<Option<Result<Opening, Trouble>>>,
    from: RefCell<Choice>,
    step: RefCell<Choice>,
    is_opening: RefCell<Option<BoxFuture<'static, Result<(), Message>>>>,
    refusal: RefCell<Option<Message>>,
    /// The person pressed Open: the view has the field.
    wants_to_open: Cell<bool>,
    focus: Cell<bool>,
}

/// The view of the tab.
pub struct TaskPage {
    core: Rc<Core>,
    branch: RefCell<TextEdit>,
}

impl TaskPage {
    pub fn new(source: Arc<dyn TaskSource>, key: &str) -> Self {
        let core = Core {
            source,
            key: key.to_owned(),
            alarm: Alarm::new(),
            given: RefCell::default(),
            reading: RefCell::default(),
            opening: RefCell::default(),
            from: RefCell::default(),
            step: RefCell::default(),
            is_opening: RefCell::default(),
            refusal: RefCell::default(),
            wants_to_open: Cell::new(false),
            focus: Cell::new(false),
        };
        Self {
            core: Rc::new(core),
            branch: RefCell::default(),
        }
    }

    fn open(&self) {
        let core = &self.core;
        if core.is_opening.borrow().is_some() {
            return;
        }
        let Some(Ok(opening)) = &*core.opening.borrow() else {
            return;
        };
        let branch = self.branch.borrow().text.trim().to_owned();
        if branch.is_empty() {
            return core.focus.set(true);
        }
        let value = |choice: &Choice| choice.as_ref().map(|(value, _)| value.clone());
        let order = Order {
            card: opening.card.clone(),
            branch,
            from: value(&core.from.borrow()),
            step: value(&core.step.borrow()),
        };
        *core.is_opening.borrow_mut() = Some(core.source.open(order));
        *core.refusal.borrow_mut() = None;
    }
}

impl Core {
    fn open(&self) {
        self.wants_to_open.set(true);
        self.alarm.ring();
    }

    fn read(&self) {
        *self.reading.borrow_mut() = Some(self.source.opening(&self.key));
        self.alarm.ring();
    }

    fn command(self: &Rc<Self>, command: &'static str) -> TxHandler {
        let core = self.clone();
        TxHandler::any(move |tx: &mut Tx| {
            // The conditions of the commands of the tab ask for the focus in it.
            if !tx.focus_within(ROOT) {
                tx.focus(ROOT, false);
            }
            core.given.borrow().run(command);
        })
    }
}

/// The answer of a future that has one, which is gone then.
fn taken<T>(waited: &RefCell<Option<BoxFuture<'static, T>>>, alarm: &Arc<Alarm>) -> Option<T> {
    let mut waited = waited.borrow_mut();
    let answer = waited
        .as_mut()
        .and_then(|future| alarm.look(future.as_mut()));
    if answer.is_some() {
        *waited = None;
    }
    answer
}

impl NativeView for TaskPage {
    fn title(&self) -> String {
        self.core.key.clone()
    }

    fn view(&self, look: &Look) -> El {
        let core = &self.core;
        let given = &core.given.borrow();
        let page = col()
            .key(ROOT)
            .role("form")
            .label(given.text("tasks.open"))
            .focusable(true)
            .no_focus_ring()
            .w_full()
            .max_w(WIDTH)
            .padding(16.)
            .gap(8.)
            .font(TextStyle::new(UI_TEXT_SIZE, 400.))
            .color(look.text());
        match &*core.opening.borrow() {
            Some(Ok(opening)) => self.form(page, opening, given, look),
            Some(Err(trouble)) => {
                let words = text(given.message(&why(trouble)))
                    .key(REFUSAL)
                    .role("alert");
                page.child(words.wrap().w_full().color(look.color(ColorRole::Error)))
            }
            None => {
                let words = text(given.text("reviews.reading")).key(STATUS);
                page.child(words.role("status").color(look.muted()))
            }
        }
    }

    fn poll(&self, _now: f64) -> bool {
        let core = &self.core;
        if !core.alarm.take() {
            return false;
        }
        if core.wants_to_open.take() {
            self.open();
        }
        if let Some(opening) = taken(&core.reading, &core.alarm) {
            if let Ok(opening) = &opening {
                *self.branch.borrow_mut() = TextEdit::new(opening.branch.clone());
                core.focus.set(true);
            }
            *core.opening.borrow_mut() = Some(opening);
        }
        // The plugin closes the tab of a task that is opened.
        if let Some(opened) = taken(&core.is_opening, &core.alarm) {
            *core.refusal.borrow_mut() = opened.err();
        }
        true
    }

    fn settle(&self, tx: &mut Tx) {
        if self.core.focus.take() {
            tx.focus_when_shown(BRANCH, false);
        }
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
            OPEN_NOW => core.open(),
            CHOOSE_FROM => core.source.choose(CHOOSE_FROM, &core.key),
            CHOOSE_STEP => core.source.choose(CHOOSE_STEP, &core.key),
            SET => {
                let value = text(VALUE).filter(|value| !value.is_empty());
                let choice = value.zip(text(NAME));
                match text(WHAT).as_deref() {
                    Some(FROM) => *core.from.borrow_mut() = choice,
                    Some(STEP) => *core.step.borrow_mut() = choice,
                    _ => {}
                }
                core.alarm.ring();
            }
            _ => return Err(not_open(command)),
        }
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
        Some(ROOT.into())
    }

    fn field(&mut self, key: &str) -> Option<&mut TextEdit> {
        (key == BRANCH).then(|| self.branch.get_mut())
    }
}

impl TaskPage {
    fn form(&self, page: El, opening: &Opening, given: &Given, look: &Look) -> El {
        let core = &self.core;
        let card = &opening.card;
        let label = |key: &str| small(given.text(key), look.muted()).wrap().w_full();
        let issue = text(format!("{} {}", card.key, card.title))
            .key(ISSUE)
            .role("heading");
        let state = [card.kind.as_str(), card.status.as_str()];
        let state = state.into_iter().filter(|word| !word.is_empty());
        let state = state.collect::<Vec<_>>().join(", ");
        let branch = self.branch.borrow();
        let name = branch.text.trim();
        let is_there = opening.branches.iter().any(|branch| branch == name);
        let mut form = page
            .child(issue.wrap().w_full().selectable(true))
            .child(small(state, look.muted()))
            .child(label("tasks.branch"))
            .child(self.field_of_the_branch(&branch, given, look));
        let status = match is_there {
            _ if core.is_opening.borrow().is_some() => "tasks.opening",
            _ if name.is_empty() => "branches.errors.empty",
            true if opening.current == name => "tasks.is-current",
            true => "tasks.is-there",
            false => "tasks.is-new",
        };
        if !is_there {
            let from = core.from.borrow();
            let from = from.as_ref().map(|(_, shown)| shown.clone());
            let from = from.unwrap_or_else(|| opening.current.clone());
            form = form.child(label("tasks.from")).child(self.choice(
                FROM_BUTTON,
                CHOOSE_FROM,
                "tasks.from",
                from,
                given,
                look,
            ));
        }
        let step = core.step.borrow();
        let step = step.as_ref().map(|(_, shown)| shown.clone());
        let step = step.unwrap_or_else(|| given.text("tasks.no-step"));
        form = form.child(label("tasks.step")).child(self.choice(
            STEP_BUTTON,
            CHOOSE_STEP,
            "tasks.step",
            step,
            given,
            look,
        ));
        if let Some(refusal) = &*core.refusal.borrow() {
            let words = text(given.message(refusal)).key(REFUSAL).role("alert");
            let words = words.wrap().w_full().selectable(true);
            form = form.child(words.color(look.color(ColorRole::Error)));
        }
        let is_idle = name.is_empty() || core.is_opening.borrow().is_some();
        let words = given.text("tasks.open");
        let open = match is_idle {
            true => controls::idle_button(OPEN_BUTTON, words, Face::Main, look),
            false => {
                let press = core.command(OPEN_NOW);
                controls::button(OPEN_BUTTON, words, Face::Main, look, press)
            }
        };
        let leave = core.clone();
        let leave = TxHandler::any(move |_tx: &mut Tx| leave.source.leave(&leave.key));
        let cancel = given.text("reviews.cancel");
        let cancel = controls::button(CANCEL_BUTTON, cancel, Face::Plain, look, leave);
        let status = small(given.text(status), look.muted());
        let buttons = row().w_full().pt(4.).gap(8.).center_y().flex_wrap();
        form.child(
            buttons
                .child(controls::small(open))
                .child(controls::small(cancel))
                .child(status.key(STATUS).role("status")),
        )
    }

    fn field_of_the_branch(&self, branch: &TextEdit, given: &Given, look: &Look) -> El {
        let input = text_input(branch, TextStyle::new(UI_TEXT_SIZE, 400.))
            .key(BRANCH)
            .label(given.text("tasks.branch"))
            .single_line()
            .color(look.text());
        let input = match &given.host {
            Some(host) => host.field(BRANCH, input),
            None => input,
        };
        let keys = self.core.clone();
        let on_key = move |event: &KeyEvent, _tx: &mut Tx| {
            let is_enter = event.key == Key::Enter;
            if is_enter {
                keys.open();
            }
            is_enter
        };
        let input = input.on_input_key_handler(KeyHandler::any(on_key));
        row()
            .key(format!("{BRANCH}-place"))
            .w_full()
            .h(FIELD)
            .px(8.)
            .center_y()
            .radius(controls::RADIUS)
            .fill(look.field())
            .border(1., look.field_border())
            .focus_within_ring(2., 0., ring(look))
            .child(input.grow(1.).min_w(0.))
    }

    /// A button that shows a list, with what is chosen on it.
    fn choice(
        &self,
        key: &'static str,
        command: &'static str,
        title: &str,
        chosen: String,
        given: &Given,
        look: &Look,
    ) -> El {
        let label = format!("{}: {chosen}", given.text(title));
        let arrow = given.glyph_of(Glyph::Expanded, SMALL_TEXT, look, Some(look.muted()));
        let words = small(chosen, look.text()).truncate().min_w(0.).shrink();
        let button = row()
            .key(key)
            .role("button")
            .label(label.clone())
            .help(given.tooltip(&label, command))
            .h(FIELD)
            .px(8.)
            .gap(4.)
            .center_y()
            .min_w(0.)
            .shrink()
            .radius(controls::RADIUS)
            .border(1., look.border())
            .hover(look.hover())
            .focusable(true)
            .keyboard_focus_only()
            .press_on_return()
            .child(words.a11y_hidden())
            .child(row().shrink_by(0.).child(arrow).a11y_hidden())
            .on_press(self.core.command(command));
        row().w_full().min_w(0.).child(button)
    }
}

//! The tab of a new merge request (G30, GT-189, docs/decisions/0200): the branches, the title, the description, who is asked and
//! what the server does with the commits. The branch is sent with it; the page of the new one opens once it is there.
//!
//! What it begins with comes from the commits of the branch, and comes again with another branch: what the person typed
//! stays. Nothing here waits (AR-4): the futures of the source are looked at in the frame after they rang.

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    sync::Arc,
};

use rune::{
    El, Key, KeyEvent, KeyHandler, ScrollSpec, TextEdit, TextStyle, Tx, TxHandler, Waker, col, el,
    row, text, text_input,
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
    super::{
        alarm::Alarm,
        parts::{BOX, Given, SMALL_TEXT, checkbox, flag, ring, small},
    },
    draw::pressed,
    page::Part,
};
use crate::{
    commit::Check,
    review::{
        Offered, Place, Project, ReviewSource,
        commands::{CREATE_NOW, Choice, LOG_IN, LOGIN, NEW, NEW_SET, TITLE as NAME, VALUE, WHAT},
        create::{Beginning, NewReview},
        model::{Person, prefix},
        said,
        server::Trouble,
    },
};

#[cfg(test)]
mod tests;

/// The key of the whole tab: it takes the focus.
pub const ROOT: &str = "git-new-review";
pub const TITLE: &str = "git-new-review-title";
pub const DESCRIPTION: &str = "git-new-review-description";
pub const CREATE_BUTTON: &str = "git-new-review-create";
pub const CANCEL_BUTTON: &str = "git-new-review-cancel";
/// Opens the merge request that the branch has already.
pub const EXISTING: &str = "git-new-review-existing";
/// What the tab is at, and why it was not created.
pub const STATUS: &str = "git-new-review-status";
pub const REFUSAL: &str = "git-new-review-refusal";

/// The button of a choice, and the "×" of one of the chosen.
pub fn choice_key(choice: Choice) -> String {
    format!("git-new-review-choice:{}", choice.id())
}
pub fn chosen_key(choice: Choice, value: &str) -> String {
    format!("git-new-review-chosen:{}:{value}", choice.id())
}

/// What the server and the repository do with the merge request.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Flag {
    Draft,
    Squash,
    RemovesSource,
}

pub fn flag_key(flag: Flag) -> String {
    format!("git-new-review-flag:{}", title_of(flag))
}

fn title_of(flag: Flag) -> &'static str {
    match flag {
        Flag::Draft => "review.as-draft",
        Flag::Squash => "review.squash",
        Flag::RemovesSource => "review.remove-source",
    }
}

const WIDTH: f32 = 720.;
const FIELD: f32 = 28.;
const AREA: f32 = 180.;
/// The width of the words before a line of choices.
const LABEL: f32 = 90.;

/// The factory of the tab: for the plugin and for the tests, which give a source of their own.
pub fn add_new_review_with(views: &mut NativeViews, source: Arc<dyn ReviewSource>) {
    NativeViews::add(views, NEW, move |_key: &str| {
        Box::new(NewReviewPage::new(source.clone())) as Box<dyn NativeView>
    });
}

#[derive(Default)]
struct Model {
    place: Option<Result<Place, String>>,
    placing: Option<BoxFuture<'static, Result<Place, String>>>,
    beginning: Part<Beginning>,
    /// What the person chose; the title and the description are in their fields.
    new: NewReview,
    /// Fields whose text is the person's own.
    has_title: bool,
    has_description: bool,
    template: Part<String>,
    creating: Option<BoxFuture<'static, Result<u64, Trouble>>>,
    refusal: Option<Trouble>,
}

/// What the fields have to say from now on.
#[derive(Default)]
struct Fill {
    title: Option<String>,
    description: Option<String>,
}

impl Model {
    fn project(&self) -> Option<&Project> {
        match self.place.as_ref()?.as_ref().ok()? {
            Place::LoggedIn(project) => Some(project),
            _ => None,
        }
    }

    /// Reads what it begins with; without a branch the current one is meant.
    fn begin(&mut self, source: &dyn ReviewSource) {
        if let Some(project) = self.project() {
            let named = |name: &str| (!name.is_empty()).then(|| name.to_owned());
            let (own, target) = (named(&self.new.source), named(&self.new.target));
            let beginning = source.beginning(project, own, target);
            self.beginning.ask(beginning);
        }
    }

    fn look(&mut self, source: &dyn ReviewSource, alarm: &Arc<Alarm>) -> Fill {
        let mut fill = Fill::default();
        if let Some(placing) = &mut self.placing
            && let Some(place) = alarm.look(placing.as_mut())
        {
            self.placing = None;
            if self.place.as_ref() != Some(&place) {
                self.place = Some(place);
                self.begin(source);
            }
        }
        if self.beginning.look(alarm)
            && let Some(Beginning { new, .. }) = self.beginning.get().cloned()
        {
            // The flags are the ones of the project the first time only.
            if self.new.source.is_empty() {
                (self.new.squash, self.new.removes_source) = (new.squash, new.removes_source);
            }
            (self.new.source, self.new.target) = (new.source, new.target);
            fill.title = (!self.has_title).then_some(new.title);
            fill.description = (!self.has_description).then_some(new.description);
        }
        if self.template.look(alarm) {
            match std::mem::take(&mut self.template).read {
                Some(Ok(text)) => {
                    fill.description = Some(text);
                    self.has_description = true;
                }
                Some(Err(trouble)) => self.refusal = Some(trouble),
                None => {}
            }
        }
        if let Some(creating) = &mut self.creating
            && let Some(created) = alarm.look(creating.as_mut())
        {
            self.creating = None;
            // The plugin closes this tab and opens the page of the new one.
            self.refusal = created.err();
        }
        fill
    }

    /// Why it cannot be created now: the key of the words.
    fn misses(&self, title: &str) -> Option<&'static str> {
        let new = &self.new;
        match () {
            () if new.source.is_empty() => Some("review.no-branch"),
            () if new.source == new.target => Some("review.same-branch"),
            () if title.trim().is_empty() => Some("review.no-title"),
            () => None,
        }
    }

    fn create(&mut self, source: &dyn ReviewSource, title: &str, description: &str) {
        if self.creating.is_some() || self.misses(title).is_some() {
            return;
        }
        let Some(project) = self.project() else {
            return;
        };
        let new = NewReview {
            title: title.to_owned(),
            description: description.to_owned(),
            ..self.new.clone()
        };
        self.creating = Some(source.create(project, new));
        self.refusal = None;
    }

    /// Takes a row of a list: a branch, a person or a label more or less, a template.
    fn set(
        &mut self,
        source: &dyn ReviewSource,
        choice: Choice,
        value: &str,
        (login, name): (&str, &str),
    ) {
        let toggled = |people: &mut Vec<Person>| {
            let Ok(id) = value.parse::<u64>() else {
                return;
            };
            let before = people.len();
            people.retain(|person| person.id != id);
            if people.len() == before {
                people.push(Person {
                    id,
                    login: login.to_owned(),
                    name: name.to_owned(),
                });
            }
        };
        match choice {
            Choice::Source => {
                self.new.source = value.to_owned();
                self.begin(source);
            }
            Choice::Target => {
                self.new.target = value.to_owned();
                self.begin(source);
            }
            Choice::Assignees => toggled(&mut self.new.assignees),
            Choice::Reviewers => toggled(&mut self.new.reviewers),
            Choice::Labels => {
                let labels = &mut self.new.labels;
                let before = labels.len();
                labels.retain(|label| label != value);
                if labels.len() == before {
                    labels.push(value.to_owned());
                }
            }
            Choice::Template => {
                if let Some(project) = self.project() {
                    let template = source.template(project, value);
                    self.template.ask(template);
                }
            }
        }
    }

    /// The chosen ones of a list, by their values and as they are shown.
    fn chosen(&self, choice: Choice) -> Vec<(String, String)> {
        let of = |people: &[Person]| {
            let people = people.iter();
            let people = people.map(|one| (one.id.to_string(), one.shown().to_owned()));
            people.collect()
        };
        match choice {
            Choice::Assignees => of(&self.new.assignees),
            Choice::Reviewers => of(&self.new.reviewers),
            Choice::Labels => {
                let labels = self.new.labels.iter();
                labels.map(|label| (label.clone(), label.clone())).collect()
            }
            _ => Vec::new(),
        }
    }
}

/// What the handlers of the tab hold.
struct Core {
    source: Arc<dyn ReviewSource>,
    alarm: Arc<Alarm>,
    given: RefCell<Given>,
    model: RefCell<Model>,
    /// The person pressed Create: the view has the fields.
    wants_to_create: Cell<bool>,
    focus: Cell<Option<&'static str>>,
    seen: Cell<u64>,
    asked: Cell<Option<u64>>,
}

/// The view of the tab.
pub struct NewReviewPage {
    core: Rc<Core>,
    title: RefCell<TextEdit>,
    description: RefCell<TextEdit>,
}

impl NewReviewPage {
    pub fn new(source: Arc<dyn ReviewSource>) -> Self {
        let core = Core {
            seen: Cell::new(source.state().seen()),
            source,
            alarm: Alarm::new(),
            given: RefCell::default(),
            model: RefCell::default(),
            wants_to_create: Cell::new(false),
            focus: Cell::new(Some(TITLE)),
            asked: Cell::new(None),
        };
        Self {
            core: Rc::new(core),
            title: RefCell::default(),
            description: RefCell::default(),
        }
    }
}

impl Core {
    /// Another account or another remote: it begins again.
    fn take_news(&self) {
        let state = self.source.state();
        loop {
            let news = state.news(self.seen.get());
            if news.generation > self.seen.get() {
                self.seen.set(news.generation);
                if news.place {
                    let place = self.source.place();
                    self.model.borrow_mut().placing = Some(place);
                }
                self.alarm.ring();
            }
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

    fn create(&self) {
        self.wants_to_create.set(true);
        self.alarm.ring();
    }

    fn run(&self, command: &str, tx: &mut Tx) {
        // The conditions of the commands of the tab ask for the focus in it.
        if !tx.focus_within(ROOT) {
            tx.focus(ROOT, false);
        }
        self.given.borrow().run(command);
    }

    fn command(self: &Rc<Self>, command: &'static str) -> TxHandler {
        let core = self.clone();
        TxHandler::any(move |tx: &mut Tx| core.run(command, tx))
    }
}

impl NativeView for NewReviewPage {
    fn title(&self) -> String {
        self.core.given.borrow().text("review.new")
    }

    fn view(&self, look: &Look) -> El {
        let drawing = Drawing {
            core: &self.core,
            given: &self.core.given.borrow(),
            model: &self.core.model.borrow(),
            look,
        };
        drawing.page(&self.title.borrow(), &self.description.borrow())
    }

    fn poll(&self, _now: f64) -> bool {
        let core = &self.core;
        if !core.alarm.take() {
            return false;
        }
        core.take_news();
        let mut model = core.model.borrow_mut();
        if core.wants_to_create.take() {
            let (title, description) = (self.title.borrow(), self.description.borrow());
            model.create(&*core.source, &title.text, &description.text);
        }
        let fill = model.look(&*core.source, &core.alarm);
        if let Some(title) = fill.title {
            *self.title.borrow_mut() = TextEdit::new(title);
        }
        if let Some(description) = fill.description {
            *self.description.borrow_mut() = TextEdit::new(description);
        }
        true
    }

    fn settle(&self, tx: &mut Tx) {
        if let Some(key) = self.core.focus.take() {
            tx.focus_when_shown(key, false);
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
            CREATE_NOW => core.create(),
            NEW_SET => {
                let choice = text(WHAT).and_then(|id| Choice::of(&id));
                if let Some((choice, value)) = choice.zip(text(VALUE)) {
                    let of = |name: &str| text(name).unwrap_or_default();
                    let (login, name) = (of(LOGIN), of(NAME));
                    let mut model = core.model.borrow_mut();
                    model.set(&*core.source, choice, &value, (&login, &name));
                }
            }
            command if Choice::ALL.iter().any(|one| one.choose() == command) => {
                let offered = Offered {
                    new: core.model.borrow().new.clone(),
                    ..Offered::default()
                };
                core.source.state().offer(offered);
            }
            _ => return Err(not_open(command)),
        }
        core.alarm.ring();
        Ok(())
    }

    fn connect(&self, wake: Waker) {
        let core = &self.core;
        core.alarm.connect(wake);
        core.model.borrow_mut().placing = Some(core.source.place());
        core.alarm.ring();
    }

    fn texts(&self, texts: Texts) {
        self.core.given.borrow_mut().texts = Some(texts);
    }

    fn host(&self, host: Rc<dyn ViewHost>) {
        self.core.given.borrow_mut().host = Some(host);
    }

    fn focus_key(&self) -> Option<String> {
        Some(TITLE.into())
    }

    fn field(&mut self, key: &str) -> Option<&mut TextEdit> {
        match key {
            TITLE => Some(self.title.get_mut()),
            DESCRIPTION => Some(self.description.get_mut()),
            _ => None,
        }
    }

    /// A field that was emptied is filled again with another branch.
    fn typed(&self, key: &str) {
        let mut model = self.core.model.borrow_mut();
        match key {
            TITLE => model.has_title = !self.title.borrow().text.is_empty(),
            _ => model.has_description = !self.description.borrow().text.is_empty(),
        }
    }
}

struct Drawing<'a> {
    core: &'a Rc<Core>,
    given: &'a Given,
    model: &'a Model,
    look: &'a Look,
}

impl Drawing<'_> {
    fn page(&self, title: &TextEdit, description: &TextEdit) -> El {
        let (given, look) = (self.given, self.look);
        let page = col()
            .key(ROOT)
            .role("form")
            .label(given.text("review.new"))
            .focusable(true)
            .no_focus_ring()
            .w_full()
            .h_full()
            .min_h(0.)
            .font(TextStyle::new(UI_TEXT_SIZE, 400.))
            .color(look.text())
            .scroll(ScrollSpec::default());
        let content = match (self.model.project(), self.model.beginning.get()) {
            (Some(project), Some(beginning)) => self.form(project, beginning, title, description),
            _ => self.in_place(),
        };
        let content = content.w_full().max_w(WIDTH).padding(16.).gap(10.);
        given.scroll_bar(page.child(content), false, look)
    }

    fn in_place(&self) -> El {
        let (given, model) = (self.given, self.model);
        let is_out = model.place.is_some() && model.project().is_none();
        let (role, words) = match model.beginning.trouble() {
            _ if is_out => ("status", given.text("review.logged-out")),
            Some(trouble) => ("alert", given.message(&said(trouble))),
            None => ("status", given.text("reviews.reading")),
        };
        let words = text(words).key(STATUS).role(role);
        let log_in = is_out.then(|| {
            let title = given.text("reviews.log-in");
            let key = format!("{ROOT}-log-in");
            let press = self.core.command(LOG_IN);
            controls::small(controls::button(&key, title, Face::Plain, self.look, press))
        });
        let words = words.wrap().color(self.look.muted());
        col()
            .child(words)
            .children(log_in.map(|button| row().child(button)))
    }

    fn form(
        &self,
        project: &Project,
        beginning: &Beginning,
        title: &TextEdit,
        description: &TextEdit,
    ) -> El {
        let (given, look, model) = (self.given, self.look, self.model);
        let branches = self
            .line("review.from")
            .child(self.choice(Choice::Source, model.new.source.clone()))
            .child(small("→", look.muted()).a11y_hidden())
            .child(self.choice(Choice::Target, model.new.target.clone()));
        let count = Message::new("review.commits-count");
        let count = given.message(&count.with("count", beginning.commits.to_string()));
        let mut form = col().child(branches).child(small(count, look.muted()));
        if let Some(number) = beginning.existing {
            let number = format!("{}{number}", prefix(project.account.kind));
            let words = Message::new("review.exists").with("number", number);
            form = form.child(self.existing(given.message(&words), beginning.existing));
        }
        form = form
            .child(self.field(TITLE, "review.title", title))
            .child(self.field(DESCRIPTION, "review.description", description))
            .child(row().child(self.choice(Choice::Template, given.text("review.template"))));
        for choice in [Choice::Assignees, Choice::Reviewers, Choice::Labels] {
            form = form.child(self.several(choice));
        }
        let flags = [
            (Flag::Draft, model.new.is_draft),
            (Flag::Squash, model.new.squash),
            (Flag::RemovesSource, model.new.removes_source),
        ];
        let flags = flags.map(|(flag, is_on)| self.flag(flag, is_on));
        form = form.child(
            row()
                .w_full()
                .gap(16.)
                .center_y()
                .flex_wrap()
                .children(flags),
        );
        if let Some(refusal) = &model.refusal {
            let words = text(given.message(&said(refusal)))
                .key(REFUSAL)
                .role("alert");
            let words = words.w_full().wrap().selectable(true);
            form = form.child(words.color(look.color(ColorRole::Error)));
        }
        form.child(self.buttons(&title.text))
    }

    fn line(&self, title: &str) -> El {
        let title = small(self.given.text(title), self.look.muted());
        let line = row().w_full().min_w(0.).gap(6.).center_y().flex_wrap();
        line.child(title.w(LABEL).shrink_by(0.))
    }

    /// The branch has one: a press opens it.
    fn existing(&self, words: String, number: Option<u64>) -> El {
        let core = self.core.clone();
        row().child(
            pressed(EXISTING.to_owned(), self.look)
                .label(words.clone())
                .child(small(words, self.look.color(ColorRole::Warning)).a11y_hidden())
                .on_press(TxHandler::any(move |_tx: &mut Tx| {
                    if let Some(number) = number {
                        core.source.open(number);
                    }
                })),
        )
    }

    /// A button that shows a list, with what is chosen on it.
    fn choice(&self, choice: Choice, words: String) -> El {
        let (given, look) = (self.given, self.look);
        let title = given.text(choice.title());
        let label = match choice {
            Choice::Source | Choice::Target => format!("{title}: {words}"),
            _ => title,
        };
        let arrow = given.glyph_of(Glyph::Expanded, SMALL_TEXT, look, Some(look.muted()));
        pressed(choice_key(choice), look)
            .label(label.clone())
            .help(given.tooltip(&label, choice.choose()))
            .min_w(0.)
            .shrink()
            .border(1., look.border())
            .child(
                small(words, look.text())
                    .truncate()
                    .min_w(0.)
                    .shrink()
                    .a11y_hidden(),
            )
            .child(row().shrink_by(0.).child(arrow).a11y_hidden())
            .on_press(self.core.command(choice.choose()))
    }

    /// People or labels: each with its "×", and the button of the list after them.
    fn several(&self, choice: Choice) -> El {
        let (given, look) = (self.given, self.look);
        let chosen = self.model.chosen(choice).into_iter().map(|(value, shown)| {
            let title = Message::new("review.take-away").with("name", shown.as_str());
            let title = given.message(&title);
            let core = self.core.clone();
            let cross = given.glyph_of(Glyph::Clear, SMALL_TEXT, look, Some(look.muted()));
            pressed(chosen_key(choice, &value), look)
                .label(title.clone())
                .help(title)
                .shrink_by(0.)
                .border(1., look.border())
                .child(small(shown, look.text()).a11y_hidden())
                .child(cross.a11y_hidden())
                .on_press(TxHandler::any(move |_tx: &mut Tx| {
                    let mut model = core.model.borrow_mut();
                    model.set(&*core.source, choice, &value, ("", ""));
                }))
        });
        let line = self.line(choice.title()).children(chosen);
        line.child(self.choice(choice, given.text("review.add")))
    }

    fn flag(&self, which: Flag, is_on: bool) -> El {
        let check = match is_on {
            true => Check::Checked,
            false => Check::Unchecked,
        };
        let label = self.given.text(title_of(which));
        let toggle = self.core.clone();
        checkbox(row().key(flag_key(which)), check)
            .label(label.clone())
            .shrink_by(0.)
            .gap(6.)
            .center_y()
            .focusable(true)
            .keyboard_focus_only()
            .press_on_return()
            .child(flag(self.given, check, true, BOX, self.look).a11y_hidden())
            .child(text(label).nowrap().a11y_hidden())
            .on_press(TxHandler::any(move |_tx: &mut Tx| {
                let new = &mut toggle.model.borrow_mut().new;
                let own = match which {
                    Flag::Draft => &mut new.is_draft,
                    Flag::Squash => &mut new.squash,
                    Flag::RemovesSource => &mut new.removes_source,
                };
                *own = !*own;
            }))
    }

    /// Cmd+Enter creates from both fields, Enter in the title goes to the description.
    fn field(&self, key: &'static str, title: &str, own: &TextEdit) -> El {
        let (given, look) = (self.given, self.look);
        let is_title = key == TITLE;
        let title = given.text(title);
        let mut input = text_input(own, controls::TEXT)
            .key(key)
            .label(title.clone())
            .placeholder(title, look.muted())
            .color(look.text());
        input = match is_title {
            true => input.single_line(),
            false => input
                .return_inserts_newline(true)
                .w_full()
                .min_h(AREA - 2.)
                .px(10.)
                .py(8.),
        };
        let input = match &given.host {
            Some(host) => host.field(key, input),
            None => input,
        };
        let keys = self.core.clone();
        let on_key = move |event: &KeyEvent, tx: &mut Tx| {
            match event.key {
                Key::Enter if event.mods.cmd || event.mods.ctrl => keys.create(),
                Key::Enter if is_title => tx.focus(DESCRIPTION, false),
                _ => return false,
            }
            true
        };
        let input = input.on_input_key_handler(KeyHandler::any(on_key));
        let place = match is_title {
            true => row()
                .h(FIELD)
                .px(8.)
                .center_y()
                .child(input.grow(1.).min_w(0.)),
            false => col()
                .h(AREA)
                .clip_rounded(controls::RADIUS)
                .scroll(ScrollSpec::default())
                .child(input),
        };
        let place = place
            .key(format!("{key}-place"))
            .w_full()
            .shrink_by(0.)
            .radius(controls::RADIUS)
            .fill(look.field())
            .border(1., look.field_border())
            .focus_within_ring(2., 0., ring(look));
        match is_title {
            true => place,
            false => given.scroll_bar(place, false, look),
        }
    }

    fn buttons(&self, title: &str) -> El {
        let (given, look, model) = (self.given, self.look, self.model);
        let words = given.text("review.create");
        let misses = model.misses(title);
        let is_creating = model.creating.is_some();
        let create = match misses.is_some() || is_creating {
            true => controls::idle_button(CREATE_BUTTON, words, Face::Main, look),
            false => {
                let press = self.core.command(CREATE_NOW);
                controls::button(CREATE_BUTTON, words, Face::Main, look, press)
            }
        };
        let close = self.core.clone();
        let close = TxHandler::any(move |_tx: &mut Tx| close.source.leave_the_new_one());
        let cancel = given.text("reviews.cancel");
        let cancel = controls::button(CANCEL_BUTTON, cancel, Face::Plain, look, close);
        let status = match is_creating {
            true => Some("review.creating"),
            false => misses,
        };
        let status = status.map(|words| {
            let words = small(given.text(words), look.muted());
            words.key(STATUS).role("status")
        });
        row()
            .w_full()
            .gap(8.)
            .center_y()
            .flex_wrap()
            .child(create)
            .child(cancel)
            .children(status)
            .child(el().grow(1.))
    }
}

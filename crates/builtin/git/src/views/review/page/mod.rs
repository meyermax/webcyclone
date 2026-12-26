//! The page of a merge request (G28, docs/decisions/0200): a tab of the editors. Over everything what it is, what its
//! checks say and what keeps it from being merged, who reviews it, and what the person does with it; under it its files as
//! a tree, of all the commits or of one, with marks of the viewed ones, or its conversation.
//!
//! What the page knows is in [`model`], without the screen; [`Core`] is what the handlers of the elements hold. Nothing
//! here waits (AR-4): the futures of the source are looked at in the frame after they rang
//! ([`super::super::alarm`]). What other people see is done by a press here only, and is read again once it is done.

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    sync::Arc,
};

use rune::{El, TextEdit, Tx, TxHandler, Waker};
use webcyclone_plugin_api::{commands::Argument, errors::ApiError, values::Value};
use webcyclone_view_api::{Look, MenuLine, NativeView, NativeViews, Texts, ViewHost, not_open};

use super::super::{alarm::Alarm, parts::Given, rows::Place as Scrolled};
use crate::{
    log::Zone,
    review::{
        ReviewSource,
        commands::{
            APPROVE, ASK_AGAIN, ASK_FOR_CHANGES, ATTACH, ATTACH_FILE, BROWSE, CHECKOUT,
            CHOOSE_COMMIT, CLOSE, COMMIT, COPY_ADDRESS, LOGIN, MERGE, OPEN_PIPELINE, PAGE, PERSON,
            POST, REBASE, REFRESH, REOPEN, REQUEST, RESOLVE, REVIEW_MYSELF, SEND_DRAFTS,
            SHOW_COMMIT, SHOW_IN_LOG, TAKE_APPROVAL_BACK, TEXT, TITLE, TOGGLE_REVIEWER,
            TOGGLE_VIEWED, WRITE,
        },
        detail::{Act, Say},
        lines::Talk,
        model::Person,
    },
};

mod draw;
mod model;
mod talk;
#[cfg(test)]
mod tests;
mod timeline;
mod writing;

pub use draw::{
    CANCEL_MERGE, FILES, MERGE_NOW, MESSAGE, REFUSAL, REMOVE_SOURCE, SQUASH, STATE, STATUS,
    button_key, file_key, files_tab, issue_key, reviewer_key, timeline_tab, viewed_key,
};
pub(in crate::views::review) use model::Part;
use model::{Half, Model};
pub use talk::Shows;
use talk::What;
pub use timeline::{
    ADD, EARLIER, TIMELINE, answer_key, delete_key, edit_key, note_key, react_key, react_menu_key,
    resolve_key, shows_key, spot_key,
};
pub use writing::{COMMENT, LEAVE, SAY, SAY_LATER, offer_key};

/// The factory of the page: for the plugin and for the tests, which give a source of their own. The key of a tab is the
/// number of the merge request.
pub fn add_review_with(views: &mut NativeViews, source: Arc<dyn ReviewSource>) {
    NativeViews::add(views, PAGE, move |key: &str| {
        Box::new(ReviewPage::new(source.clone(), key)) as Box<dyn NativeView>
    });
}

/// So many letters of the title are in the tab.
const IN_THE_TAB: usize = 40;

/// What a handler asks of the view, which has the fields.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Wants {
    Merge,
    /// What is in the field of the comment, at once or for later.
    Say {
        is_draft: bool,
    },
    /// The picked one of the offered people goes into the field.
    Mention,
    Leave,
}

/// What the handlers of the page hold.
struct Core {
    source: Arc<dyn ReviewSource>,
    alarm: Arc<Alarm>,
    given: RefCell<Given>,
    model: RefCell<Model>,
    files: Rc<Scrolled>,
    timeline: Rc<Scrolled>,
    zone: Option<Zone>,
    wants: Cell<Option<Wants>>,
    /// The element that gets the focus in the next frame.
    focus: Cell<Option<&'static str>>,
    /// When the state of the review is asked for again.
    again: Cell<Option<f64>>,
    /// The news of the plugin the page took last, and the ones after which the alarm is asked to ring.
    seen: Cell<u64>,
    asked: Cell<Option<u64>>,
    /// The review has just come: what stood in its place had the focus.
    has_come: Cell<bool>,
    /// What the page gave the plugin of the conversations last.
    talked: RefCell<Option<Talk>>,
}

/// The view of the page of a merge request.
pub struct ReviewPage {
    core: Rc<Core>,
    /// The message of the merge.
    message: RefCell<TextEdit>,
    comment: RefCell<TextEdit>,
    /// What the field of the comment was filled for.
    filled: RefCell<Option<What>>,
}

impl ReviewPage {
    pub fn new(source: Arc<dyn ReviewSource>, key: &str) -> Self {
        let core = Core {
            seen: Cell::new(source.state().seen()),
            source,
            alarm: Alarm::new(),
            given: RefCell::default(),
            model: RefCell::new(Model::new(key.parse().unwrap_or_default())),
            files: Rc::default(),
            timeline: Rc::default(),
            zone: Zone::try_system().ok(),
            wants: Cell::new(None),
            focus: Cell::new(None),
            again: Cell::new(None),
            asked: Cell::new(None),
            has_come: Cell::new(false),
            talked: RefCell::default(),
        };
        Self {
            core: Rc::new(core),
            message: RefCell::default(),
            comment: RefCell::default(),
            filled: RefCell::default(),
        }
    }

    /// What the handlers asked for since the last frame.
    fn do_what_is_wanted(&self) {
        let core = &self.core;
        match core.wants.take() {
            Some(Wants::Merge) => {
                let act = core.model.borrow().merge(&self.message.borrow().text);
                core.act(act);
            }
            Some(Wants::Say { is_draft }) => {
                let text = &self.comment.borrow().text;
                if text.trim().is_empty() {
                    core.focus.set(Some(COMMENT));
                }
                let mut model = core.model.borrow_mut();
                model.say_what_is_written(&*core.source, text, is_draft);
                core.alarm.ring();
            }
            Some(Wants::Mention) => {
                let taken = core.model.borrow_mut().take_the_mention();
                if let Some((from, to, login)) = taken {
                    let mut field = self.comment.borrow_mut();
                    field.set_selection(from, to);
                    field.insert(&login);
                }
            }
            Some(Wants::Leave) => core.leave_the_field(),
            None => {}
        }
    }

    /// The field has the text of the note that is edited, and nothing else when another thing is written.
    fn fill_the_field(&self) {
        let mut model = self.core.model.borrow_mut();
        let what = model.writing.as_ref().map(|writing| writing.what.clone());
        let mut filled = self.filled.borrow_mut();
        if *filled != what {
            let text = model.text_to_edit().unwrap_or_default();
            *self.comment.borrow_mut() = TextEdit::new(text);
            *filled = what;
        }
        // The Markdown of a file that was sent goes where the caret is.
        if let Some(markdown) = model.take_the_upload() {
            self.comment.borrow_mut().insert(&markdown);
        }
    }
}

impl Core {
    fn take_news(&self, number: u64) {
        let state = self.source.state();
        loop {
            let news = state.news(self.seen.get());
            if news.generation > self.seen.get() {
                self.seen.set(news.generation);
                let mut model = self.model.borrow_mut();
                if news.place {
                    model.find_the_place(&*self.source);
                }
                if news.changed == Some(number) {
                    model.read(&*self.source);
                }
                self.alarm.ring();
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

    /// Does what other people see; nothing while the server is at the thing before.
    fn act(&self, act: Option<Act>) {
        if let Some(act) = act {
            self.model.borrow_mut().act(&*self.source, act);
            self.alarm.ring();
        }
    }

    fn ask(&self, wants: Wants) {
        self.wants.set(Some(wants));
        self.alarm.ring();
    }

    // The conversations.

    /// The field for a note, with the focus.
    fn write(&self, what: What) {
        self.model.borrow_mut().write(what);
        self.focus.set(Some(COMMENT));
        self.alarm.ring();
    }

    fn leave_the_field(&self) {
        self.model.borrow_mut().writing = None;
        self.focus.set(Some(TIMELINE));
        self.alarm.ring();
    }

    fn pick(&self, forward: bool) {
        self.model.borrow_mut().pick(forward);
    }

    fn take_offer(&self, at: usize) {
        let writing = &mut self.model.borrow_mut().writing;
        let mention = writing.as_mut().and_then(|own| own.mention.as_mut());
        if let Some(mention) = mention {
            mention.picked = at;
        }
        self.focus.set(Some(COMMENT));
        self.ask(Wants::Mention);
    }

    fn hide_the_offers(&self) {
        if let Some(writing) = &mut self.model.borrow_mut().writing {
            writing.mention = None;
        }
    }

    fn say(&self, say: Say) {
        self.act(Some(Act::Say(say)));
    }

    fn show(&self, half: Half) {
        self.model.borrow_mut().half = half;
        let place = match half {
            Half::Files => &self.files,
            Half::Timeline => &self.timeline,
        };
        place.come_back();
        self.focus.set(Some(half.list()));
        self.alarm.ring();
    }

    fn select(&self, row: usize) {
        let mut model = self.model.borrow_mut();
        model.select(row);
        self.files.show(model.row);
    }

    fn open_diff(&self) {
        self.model.borrow_mut().open_diff(&*self.source);
    }

    /// Runs a command of the registry, as its keys do.
    fn command(self: &Rc<Self>, command: &'static str) -> TxHandler {
        let core = self.clone();
        TxHandler::any(move |tx: &mut Tx| core.run_command(command, tx))
    }

    fn run_command(&self, command: &str, tx: &mut Tx) {
        // The conditions of the commands of the page ask for the focus in it.
        if !tx.focus_within(draw::ROOT) {
            let half = self.model.borrow().half;
            tx.focus(half.list(), false);
        }
        self.given.borrow().run(command);
    }

    /// The menu of the selected file.
    fn open_menu(&self, at: (f32, f32), tx: &mut Tx) {
        tx.focus(FILES, false);
        let given = self.given.borrow();
        let item = MenuLine::Item {
            command: TOGGLE_VIEWED.to_owned(),
            title: given.text("commands.review-toggle-viewed"),
            available: true,
        };
        if let Some(host) = &given.host {
            host.open_menu(at, vec![item]);
        }
    }
}

impl NativeView for ReviewPage {
    /// `!12 Pay by card`.
    fn title(&self) -> String {
        let model = self.core.model.borrow();
        let number = format!("{}{}", model.prefix(), model.number());
        let Some(detail) = model.detail.get() else {
            return number;
        };
        let title = &detail.review.title;
        match title.char_indices().nth(IN_THE_TAB) {
            Some((end, _)) => format!("{number} {}…", title[..end].trim_end()),
            None => format!("{number} {title}"),
        }
    }

    fn view(&self, look: &Look) -> El {
        let fields = draw::Fields {
            message: &self.message.borrow(),
            comment: &self.comment.borrow(),
        };
        draw::view(&self.core, &fields, look)
    }

    fn poll(&self, now: f64) -> bool {
        let core = &self.core;
        let is_time = core.again.get().is_some_and(|again| again <= now);
        if is_time {
            core.again.set(None);
            core.model.borrow_mut().read_the_state(&*core.source);
        }
        if !core.alarm.take() && !is_time {
            return false;
        }
        self.do_what_is_wanted();
        let number = core.model.borrow().number();
        core.take_news(number);
        let mut model = core.model.borrow_mut();
        let was_there = model.detail.get().is_some();
        let was_writing = model.writing.is_some();
        model.look(&*core.source, &core.alarm);
        if was_writing && model.writing.is_none() {
            // It is said, and the field goes with the focus.
            core.focus.set(Some(TIMELINE));
        }
        if !was_there && model.detail.get().is_some() {
            core.has_come.set(true);
        }
        if let Some(pause) = model.again_after() {
            core.again.set(Some(now + pause));
        }
        let talk = model.talk();
        drop(model);
        // The tabs of the differences and Review Mode show what is said at their lines. The same is not said again: what the
        // plugin has read since is newer.
        let is_new = *core.talked.borrow() != talk;
        if let Some(talk) = talk.filter(|_| is_new) {
            core.talked.replace(Some(talk.clone()));
            core.source.keep_talk(talk);
        }
        self.fill_the_field();
        true
    }

    fn shown(&self) {
        self.core.files.come_back();
        self.core.timeline.come_back();
    }

    /// Only the tab in front is settled, so a page that nobody looks at does not ask the server again.
    fn settle(&self, tx: &mut Tx) {
        let core = &self.core;
        // The list of the review takes the focus of the words that stood there; not the one of another place.
        if core.has_come.take() && tx.focus_within(draw::ROOT) {
            tx.focus_when_shown(core.model.borrow().half.list(), false);
        }
        if let Some(key) = core.focus.take() {
            tx.focus_when_shown(key, false);
        }
        if let Some(again) = core.again.get() {
            tx.wake_at(again);
        }
        core.files.settle(FILES, tx);
        core.timeline.settle(TIMELINE, tx);
    }

    fn run(&self, command: &str, args: Vec<Argument>) -> Result<(), ApiError> {
        let core = &self.core;
        let source = &*core.source;
        let text = |name: &str| {
            let argument = args.iter().find(|argument| argument.name == name)?;
            match &argument.value {
                Value::Text(text) => Some(text.clone()).filter(|text| !text.is_empty()),
                _ => None,
            }
        };
        let person = || {
            Some(Person {
                id: text(PERSON)?.parse().ok()?,
                login: text(LOGIN).unwrap_or_default(),
                name: text(TITLE).unwrap_or_default(),
            })
        };
        // What the server is asked to do is made of what the person sees.
        let act = {
            let model = core.model.borrow();
            match command {
                APPROVE | TAKE_APPROVAL_BACK => {
                    let wants_back = command == TAKE_APPROVAL_BACK;
                    let act = model.approval();
                    act.filter(|act| matches!(act, Act::TakeApprovalBack) == wants_back)
                }
                REBASE => model.is_open().then_some(Act::Rebase),
                CLOSE => model.close_or_reopen().filter(|act| *act == Act::Close),
                REOPEN => model.close_or_reopen().filter(|act| *act == Act::Reopen),
                POST => model.post(),
                REVIEW_MYSELF => model.review_myself(),
                TOGGLE_REVIEWER => person().and_then(|person| model.toggle_reviewer(person)),
                ASK_AGAIN => person().and_then(|person| model.ask_again(person.id)),
                SEND_DRAFTS => (model.drafts() > 0).then_some(Act::Say(Say::SendDrafts)),
                _ => None,
            }
        };
        match command {
            APPROVE | TAKE_APPROVAL_BACK | REBASE | CLOSE | REOPEN | POST | REVIEW_MYSELF
            | TOGGLE_REVIEWER | ASK_AGAIN | SEND_DRAFTS => core.act(act),
            MERGE => {
                let mut model = core.model.borrow_mut();
                model.begin_to_merge();
                if model.merging.is_some() {
                    core.focus.set(Some(MESSAGE));
                }
            }
            REFRESH => core.model.borrow_mut().read(source),
            // The plugin does them with the review of the page.
            BROWSE | COPY_ADDRESS | CHECKOUT | SHOW_IN_LOG | RESOLVE => {
                source.state().select(core.model.borrow().selected());
            }
            OPEN_PIPELINE => {
                let model = core.model.borrow();
                let pipeline = model
                    .detail
                    .get()
                    .and_then(|detail| detail.pipeline.as_ref());
                let address = pipeline.map(|pipeline| pipeline.address.clone());
                let address = address.filter(|address| !address.is_empty());
                source.state().wants_the_page(address);
            }
            CHOOSE_COMMIT | REQUEST => source.state().offer(core.model.borrow().offered()),
            SHOW_COMMIT => {
                let mut model = core.model.borrow_mut();
                model.choose_commit(source, text(COMMIT));
                core.focus.set(Some(FILES));
            }
            TOGGLE_VIEWED => core.model.borrow_mut().toggle_the_mark(source),
            WRITE => {
                core.show(Half::Timeline);
                core.write(What::New);
            }
            ASK_FOR_CHANGES => {
                let head = core.model.borrow().asks_for_changes_of();
                if let Some(head) = head {
                    core.show(Half::Timeline);
                    core.write(What::Changes(head));
                }
            }
            // The plugin asks for the file, and the answer comes with the other command.
            ATTACH => {}
            ATTACH_FILE => {
                if let Some(file) = text(TEXT) {
                    core.model.borrow_mut().upload(source, &file);
                    core.focus.set(Some(COMMENT));
                }
            }
            _ => return Err(not_open(command)),
        }
        core.alarm.ring();
        Ok(())
    }

    fn connect(&self, wake: Waker) {
        let core = &self.core;
        core.alarm.connect(wake);
        core.model.borrow_mut().find_the_place(&*core.source);
        core.alarm.ring();
    }

    fn texts(&self, texts: Texts) {
        self.core.given.borrow_mut().texts = Some(texts);
    }

    fn host(&self, host: Rc<dyn ViewHost>) {
        self.core.given.borrow_mut().host = Some(host);
    }

    fn focus_key(&self) -> Option<String> {
        Some(self.core.model.borrow().half.list().into())
    }

    fn field(&mut self, key: &str) -> Option<&mut TextEdit> {
        match key {
            MESSAGE => Some(self.message.get_mut()),
            COMMENT => Some(self.comment.get_mut()),
            _ => None,
        }
    }

    fn typed(&self, key: &str) {
        if key == COMMENT {
            let field = self.comment.borrow();
            let mut model = self.core.model.borrow_mut();
            model.typed(&*self.core.source, &field.text, field.focus);
            self.core.alarm.ring();
        }
    }
}

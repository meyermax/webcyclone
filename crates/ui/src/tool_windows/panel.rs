//! The panel of one tool window: asks the plugin for the content, keeps what it answered and tells the plugin what
//! the person does (AR-5). Nothing here waits for the plugin (AR-4): a request runs on a task of the project, its
//! answer comes back through the inbox of the tool windows and rings the window ([`Requester`]). Nothing here draws:
//! the view of the panel is `view.rs`, the one of a table and of a form their own files.
//!
//! The same as `crates/ui/src/tool_windows/panel.rs` of `main` without GPUI: the dock of GPUI told a panel that it is in
//! front of its place (`set_active`), here the window does it in its `poll` from the windows the shell shows.

use std::{collections::HashMap, future::Future, pin::Pin, sync::Arc, task::Poll};

use rune::TextEdit;
use rust_i18n::t;
use webcyclone_core::{
    Calls, Entry, ErrorCode, Registry, Runtime,
    api::{
        commands::Command,
        errors::ApiError,
        texts::Label,
        tool_windows::{CellKind, ContentKind, FormContent, ToolWindow, ToolWindowEvent},
    },
};
use webcyclone_view_api::{ContentTabs, NativeView};

use super::{
    elements::{Element, Elements, KeptTree, Level, Request, Texts, UNFOLD_LIMIT},
    form::{Form, Input},
    load::Load,
    options::{self, PROJECT},
    service::Refresh,
    speed_search::Search,
    table::{Column, PAGE, Page, PageRequest, Table},
    text::SharedString,
};
use crate::{bell::Bell, editor::menu::marks::Marks};

pub mod reading;

/// How many expanded elements of a tree, and collapsed ones, are kept for the next run (REL-3).
pub const KEPT_NODES: usize = 200;

/// The text of a window by lines: only the lines in sight are drawn.
#[derive(Debug, Default)]
pub(crate) struct Text {
    pub(crate) lines: Vec<SharedString>,
}

/// How many lines of a text a window shows, and how many characters of a line (AR-4, docs/decisions/0216): the last line
/// says that there is more.
const MOST_LINES: usize = 100_000;
const LONGEST_LINE: usize = 5_000;
/// How many characters of what went wrong a window shows: what a person can do about it stays in sight under it, and the
/// log has all of it.
const LONGEST_REASON: usize = 400;

impl Text {
    fn new(text: &str) -> Self {
        let line = |line: &str| match line.len() > LONGEST_LINE {
            true => {
                let end = line.char_indices().nth(LONGEST_LINE).map(|(end, _)| end);
                match end {
                    Some(end) => SharedString::from(format!("{}…", &line[..end])),
                    None => SharedString::new(line),
                }
            }
            false => SharedString::new(line),
        };
        let mut rest = text.lines();
        let mut lines: Vec<SharedString> = rest.by_ref().take(MOST_LINES).map(line).collect();
        if rest.next().is_some() {
            lines.push(SharedString::new("…"));
        }
        Self { lines }
    }
}

/// What a window shows.
pub(crate) enum Content {
    /// A tree or a list.
    Elements(Box<Elements>),
    Text(Load<Text>),
    /// The rows of a table by pages (PL-9).
    Table(Box<TableState>),
    /// The fields of a form (PL-9).
    Form(Box<FormState>),
    /// A window that a built-in plugin draws (docs/decisions/0052).
    Native(Native),
}

/// A table and the requests for its pages that are on their way.
pub(crate) struct TableState {
    pub(crate) table: Table,
    /// By the number of the request: dropping the sender cancels it.
    requests: HashMap<u64, async_channel::Sender<()>>,
}

/// A form and what the person typed into its fields of one line.
#[derive(Default)]
pub(crate) struct FormState {
    pub(crate) load: Load<Form>,
    /// The fields of text and of numbers by their ids, made when the form comes.
    pub(crate) inputs: HashMap<String, TextEdit>,
    /// The field of a choice whose list is open.
    pub(crate) open_choice: Option<String>,
}

/// The view of a native window: made on the main thread when the window is shown the first time.
pub(crate) enum Native {
    NotShown,
    /// The build has no view for it (AR-1).
    NoFactory,
    /// The factory panicked (REL-1).
    Failed,
    View(Box<dyn NativeView>),
}

/// What the plugin answered, on its way from a task of the project to the window.
pub(crate) enum Answer {
    Level {
        window: String,
        request: Request,
        level: Result<Level, ApiError>,
    },
    Text {
        window: String,
        text: Result<Text, ApiError>,
    },
    Page {
        window: String,
        request: PageRequest,
        page: Result<Page, ApiError>,
    },
    Form {
        window: String,
        form: Result<Form, ApiError>,
    },
}

/// Starts the calls of the panels on the tasks of the project and brings their answers to the window.
#[derive(Clone)]
pub(crate) struct Requester {
    pub(crate) calls: Calls,
    pub(crate) runtime: Arc<dyn Runtime>,
    /// The marks of what the window Project does not show, while it hides what is excluded (U7).
    pub(super) hidden: Option<Arc<Marks>>,
    answers: async_channel::Sender<Answer>,
    bell: Bell,
}

impl Requester {
    pub(crate) fn new(
        calls: Calls,
        runtime: Arc<dyn Runtime>,
        bell: Bell,
    ) -> (Self, async_channel::Receiver<Answer>) {
        let (answers, receiver) = async_channel::unbounded();
        let requester = Self {
            calls,
            runtime,
            hidden: None,
            answers,
            bell,
        };
        (requester, receiver)
    }

    /// The marks of what a window does not show.
    pub(super) fn hidden_in(&self, window: &str) -> Option<Arc<Marks>> {
        self.hidden.clone().filter(|_| window == PROJECT)
    }

    pub(crate) fn registry(&self) -> &Registry {
        self.calls.registry()
    }

    /// Takes the answer of the plugin when it comes: `prepare` runs off the main thread, as a big level or page takes
    /// a while (AR-4); the answer rings the window. A call that cannot start is answered at once the same way.
    fn receive<T, P, F>(
        &self,
        call: Result<F, ApiError>,
        cancel: Option<async_channel::Receiver<()>>,
        prepare: impl FnOnce(T) -> P + Send + 'static,
        answer: impl FnOnce(Result<P, ApiError>) -> Answer + Send + 'static,
    ) where
        T: Send + 'static,
        P: Send + 'static,
        F: Future<Output = Result<T, ApiError>> + Send + 'static,
    {
        let answers = self.answers.clone();
        let bell = self.bell.clone();
        self.runtime.spawn(Box::pin(async move {
            let result = match call {
                Ok(call) => match cancel {
                    None => Some(call.await),
                    Some(cancel) => until_cancelled(call, cancel).await,
                },
                Err(error) => Some(Err(error)),
            };
            // Dropped: the window does not want it any more, and the call is cancelled.
            let Some(result) = result else {
                return;
            };
            if answers.send(answer(result.map(prepare))).await.is_ok() {
                bell.ring();
            }
        }));
    }

    /// Tells the plugin what the person did, or what the core did for them; nobody waits for it, the error is in the
    /// statistics of the plugin.
    fn send(&self, window: &str, event: ToolWindowEvent) {
        // A selection, Enter, a double click or a check box: a person did it in the window of the plugin, and the
        // plugin may ask them now. An element that opens or closes is not something to answer
        // (docs/decisions/0084, 0087).
        let by_person = matches!(
            event,
            ToolWindowEvent::Activated(_)
                | ToolWindowEvent::Checked(_)
                | ToolWindowEvent::Selected(_)
        );
        let sent = match by_person {
            true => self.calls.tool_window_event_by_person(window, event),
            false => self.calls.tool_window_event(window, event),
        };
        if let Ok(call) = sent {
            self.runtime.spawn(Box::pin(async move {
                let _ = call.await;
            }));
        }
    }
}

/// The result of `call`, or `None` once `cancel` is closed: the call is dropped then, which cancels it.
async fn until_cancelled<T>(
    call: impl Future<Output = T>,
    cancel: async_channel::Receiver<()>,
) -> Option<T> {
    let mut call = Box::pin(call);
    let mut cancelled = Box::pin(cancel.recv());
    std::future::poll_fn(move |cx| {
        if let Poll::Ready(answer) = call.as_mut().poll(cx) {
            return Poll::Ready(Some(answer));
        }
        match Pin::new(&mut cancelled).poll(cx) {
            Poll::Ready(_) => Poll::Ready(None),
            Poll::Pending => Poll::Pending,
        }
    })
    .await
}

/// Whether the code of the plugin is still being loaded: the same call answers when it is.
pub(super) fn is_loading(error: &ApiError) -> bool {
    error.code == ErrorCode::PluginLoading.as_str()
}

/// What the content keeps of an answer: of an error the words for the person; the window keeps the error itself.
fn kept<T>(answer: Result<T, ApiError>, trouble: &mut Option<ApiError>) -> Result<T, SharedString> {
    match answer {
        Ok(content) => {
            *trouble = None;
            Ok(content)
        }
        Err(error) => {
            let words = failure(&error);
            *trouble = Some(error);
            Err(words)
        }
    }
}

/// What the person reads when there is no content.
pub(crate) fn failure(error: &ApiError) -> SharedString {
    if error.code == ErrorCode::CallTimeout.as_str() {
        return t!("tool_windows.timeout").into();
    }
    let mut reason = error.message.clone();
    webcyclone_core::cut(&mut reason, LONGEST_REASON);
    t!("tool_windows.failed", reason = reason).into()
}

/// What the labels of `plugin` say in the language of the interface (QA-4).
pub(crate) fn texts_of(registry: &Registry, plugin: &str) -> Box<Texts> {
    let registry = registry.clone();
    let plugin = plugin.to_owned();
    let locale = rust_i18n::locale().to_string();
    Box::new(move |label| match label {
        Label::Data(data) => data,
        Label::Message(message) => registry.message(&plugin, &message, &locale),
    })
}

/// The tabs in the title of a tool window whose content is a tree (N40): a plugin of the core has them, as the contract
/// has tabs for native views only. What the tree shows with another tab the plugin says itself.
pub trait TabsOfTree: Send + Sync {
    fn tabs(&self) -> ContentTabs;
    fn select(&self, id: &str);
}

/// One tool window of a plugin and its content.
pub(crate) struct Panel {
    pub(crate) entry: Arc<Entry<ToolWindow>>,
    /// In the language of the interface.
    pub(crate) title: String,
    pub(crate) content: Content,
    /// It is shown in its place: the content is asked for only then.
    pub(crate) displayed: bool,
    /// The selected row is to be scrolled into sight once it is shown.
    pub(crate) reveal: bool,
    /// Changes whenever what the window shows changes: the native view and the form are built again.
    pub(crate) version: u64,
    /// Expand Selected stopped at its limit and the person has not been told yet (UI-13).
    pub(crate) unfold_stopped: bool,
    /// Where the list of the rows is scrolled to and how high it is, once it is laid out: the rows in sight.
    pub(crate) viewport: Option<rune::ScrollPos>,
    /// The tab of the content to show once the view is made (UI-25).
    kept_tab: Option<String>,
    /// The tabs of a tree.
    pub(super) tabs: Option<Arc<dyn TabsOfTree>>,
    /// What a person types to find a row, while they do (U6).
    pub(super) search: Option<Search>,
    /// The error of the last answer, when it was one.
    trouble: Option<ApiError>,
    /// The person restarts the plugin from the window: until it is done, the window says so instead of the error.
    is_restarting: bool,
    /// What was not allowed when the person closed the bar that says so: it stays closed until that is something else.
    pub(super) closed_refusal: Option<Vec<webcyclone_core::Permission>>,
}

/// What a window has to show.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Has {
    Content,
    /// The plugin has not answered yet, or its code is being loaded.
    NothingYet,
    /// The plugin answered with an error: there is nothing else to show.
    Trouble,
}

impl Panel {
    pub(crate) fn new(entry: Arc<Entry<ToolWindow>>, registry: &Registry) -> Self {
        let locale = rust_i18n::locale();
        let text = |key: &str| registry.text(entry.plugin.as_str(), key, &locale);
        let title = text(&entry.value.title_key);
        let content = match &entry.value.content {
            ContentKind::Tree | ContentKind::List => {
                let info = registry.plugin(entry.plugin.as_str());
                let is_third_party =
                    info.is_none_or(|info| info.trust == webcyclone_core::TrustLevel::ThirdParty);
                Content::Elements(Box::new(match is_third_party {
                    true => Elements::of_a_third_party(),
                    false => Elements::new(),
                }))
            }
            ContentKind::Text => Content::Text(Load::default()),
            ContentKind::Table(table) => {
                let columns = table.columns.iter().map(|column| Column {
                    id: column.id.clone().into(),
                    title: text(&column.title_key).into(),
                    kind: column.kind,
                    width: column.width.map(|width| width as f32),
                    sortable: column.sortable,
                });
                Content::Table(Box::new(TableState {
                    table: Table::new(columns.collect()),
                    requests: HashMap::new(),
                }))
            }
            ContentKind::Form => Content::Form(Box::default()),
            ContentKind::Native(_) => Content::Native(Native::NotShown),
        };
        Self {
            entry,
            title,
            content,
            displayed: false,
            reveal: false,
            version: 0,
            unfold_stopped: false,
            viewport: None,
            kept_tab: None,
            tabs: None,
            search: None,
            trouble: None,
            is_restarting: false,
            closed_refusal: None,
        }
    }

    pub(crate) fn id(&self) -> &str {
        &self.entry.value.id
    }

    pub(crate) fn is_tree(&self) -> bool {
        self.entry.value.content == ContentKind::Tree
    }

    /// What there is to show now.
    pub(crate) fn has(&self) -> Has {
        match (self.failure(), self.has_content()) {
            (Some(_), _) if !self.is_restarting => Has::Trouble,
            (None, true) => Has::Content,
            _ => Has::NothingYet,
        }
    }

    /// Why there is no content at all, in the words for the person.
    pub(super) fn failure(&self) -> Option<&SharedString> {
        match &self.content {
            Content::Elements(elements) => elements.failure(),
            Content::Text(load) => load.content()?.err(),
            Content::Table(state) => state.table.error().filter(|_| !state.table.has_content()),
            Content::Form(state) => state.load.content()?.err(),
            Content::Native(_) => None,
        }
    }

    /// The error behind [`Self::failure`].
    pub(super) fn trouble(&self) -> Option<&ApiError> {
        self.trouble.as_ref()
    }

    pub(super) fn is_restarting(&self) -> bool {
        self.is_restarting
    }

    /// The person restarts the plugin: what it says after that is asked for with the next refresh.
    pub(super) fn restart(&mut self) {
        self.is_restarting = true;
        self.version = self.version.wrapping_add(1);
    }

    /// There is something of the plugin to show: neither a place for an answer nor an error.
    pub(crate) fn has_content(&self) -> bool {
        match &self.content {
            Content::Elements(elements) => elements.has_content(),
            Content::Text(load) => load.ready().is_some(),
            Content::Table(state) => state.table.has_content(),
            Content::Form(state) => state.load.ready().is_some(),
            Content::Native(native) => matches!(native, Native::View(_)),
        }
    }

    /// The view a built-in plugin draws in the window, once it is made.
    pub(crate) fn native_view(&self) -> Option<&dyn NativeView> {
        match &self.content {
            Content::Native(Native::View(view)) => Some(view.as_ref()),
            _ => None,
        }
    }

    /// The window is shown in its place, or not any more. Shown, it asks for what it does not have, and a native one
    /// makes its view on the main thread now (AR-4: the factory does not wait). Returns whether anything changed.
    pub(crate) fn display(
        &mut self,
        displayed: bool,
        requester: &Requester,
        make: impl FnOnce(&str) -> Native,
    ) -> bool {
        if self.displayed == displayed {
            return false;
        }
        self.displayed = displayed;
        if !displayed {
            return false;
        }
        if let Content::Native(native @ Native::NotShown) = &mut self.content {
            *native = make(&self.entry.value.id);
            if let (Native::View(view), Some(tab)) = (&*native, self.kept_tab.take()) {
                let _ = view.select_tab(&tab);
            }
        }
        self.retry();
        self.changed(requester);
        true
    }

    /// Forgets the errors, so that what they stand for is asked for again.
    fn retry(&mut self) {
        match &mut self.content {
            Content::Elements(elements) => elements.retry(),
            Content::Text(load) => load.retry(),
            Content::Table(state) => state.table.retry(),
            Content::Form(state) => state.load.retry(),
            Content::Native(_) => {}
        }
    }

    /// The plugin says that the content changed.
    pub(crate) fn refresh(&mut self, refresh: &Refresh, requester: &Requester) {
        self.is_restarting = false;
        match (&mut self.content, refresh) {
            (Content::Elements(elements), Refresh::Window) => elements.refresh(),
            (Content::Elements(elements), Refresh::Nodes(ids)) => elements.refresh_nodes(ids),
            (Content::Text(load), Refresh::Window | Refresh::Nodes(_)) => load.refresh(),
            // Only a tree has parents (`tool-windows.wrong-content`).
            (Content::Table(state), _) => state.table.refresh(),
            (Content::Form(state), _) => state.load.refresh(),
            // The service refuses it (`tool-windows.wrong-content`).
            (Content::Native(_), _) => {}
        }
        self.changed(requester);
    }

    /// The plugin selects an element (`tool-windows.select`): now or when it is shown.
    pub(crate) fn select(&mut self, id: &str, requester: &Requester) {
        match &mut self.content {
            Content::Elements(elements) => {
                elements.select_id(id);
                self.reveal = true;
            }
            // A row of a table is selected when its page comes.
            Content::Table(state) => state.table.select_id(id),
            Content::Text(_) | Content::Form(_) | Content::Native(_) => {}
        }
        self.changed(requester);
    }

    /// Asks for what has to be shown and is not there; the rows that follow from it are new.
    pub(crate) fn changed(&mut self, requester: &Requester) {
        self.version = self.version.wrapping_add(1);
        self.look_for_rows();
        let window = self.entry.value.id.clone();
        match &mut self.content {
            Content::Elements(elements) => {
                self.unfold_stopped |= elements.take_unfold_stopped();
                let garbage = elements.take_garbage();
                if !garbage.is_empty() {
                    // Freeing a big level takes a while.
                    requester
                        .runtime
                        .spawn(Box::pin(async move { drop(garbage) }));
                }
                if self.displayed {
                    for request in elements.take_requests() {
                        request_level(&self.entry, request, requester);
                    }
                }
            }
            Content::Text(load) => {
                if self.displayed && (load.is_missing() || load.is_outdated()) {
                    load.ask();
                    let call = requester.calls.text(&window);
                    requester.receive(
                        call,
                        None,
                        |text: String| Text::new(&text),
                        move |text| Answer::Text { window, text },
                    );
                }
            }
            Content::Table(state) => {
                for number in state.table.take_cancelled() {
                    state.requests.remove(&number);
                }
                // Asked for when the window is shown.
                if self.displayed {
                    let kinds = state.table.kinds();
                    for request in state.table.take_requests() {
                        let (cancel, cancelled) = async_channel::bounded(1);
                        state.requests.insert(request.number, cancel);
                        request_page(&self.entry, request, kinds.clone(), cancelled, requester);
                    }
                }
            }
            Content::Form(state) => {
                if self.displayed && (state.load.is_missing() || state.load.is_outdated()) {
                    state.load.ask();
                    request_form(&self.entry, requester);
                }
            }
            Content::Native(_) => {}
        }
    }

    /// An answer of the plugin came.
    pub(crate) fn answered(&mut self, answer: Answer, requester: &Requester) {
        let trouble = &mut self.trouble;
        match (answer, &mut self.content) {
            (Answer::Level { request, level, .. }, Content::Elements(elements)) => {
                elements.loaded(request, kept(level, trouble));
            }
            (Answer::Text { text, .. }, Content::Text(load)) => {
                load.answer(kept(text, trouble));
            }
            (Answer::Page { request, page, .. }, Content::Table(state)) => {
                state.requests.remove(&request.number);
                if let Some(event) = state.table.loaded(&request, kept(page, trouble)) {
                    requester.send(&self.entry.value.id, event);
                }
            }
            (Answer::Form { form, .. }, Content::Form(state)) => {
                let form = kept(form, trouble).map(|mut form| {
                    if let Some(before) = state.load.ready() {
                        form.keep_changes(before);
                    }
                    form
                });
                state.load.answer(form);
                state.inputs = inputs_of(state.load.ready(), std::mem::take(&mut state.inputs));
            }
            // The content of the window changed its kind: the registry has another window with the id now.
            _ => {}
        }
        // The call did not wait for the code of the plugin any longer, and the person does: it is no error.
        if self.trouble.take_if(|error| is_loading(error)).is_some() {
            self.retry();
        }
        self.changed(requester);
    }

    /// Does something with the elements of a tree or a list and tells the plugin about it.
    pub(crate) fn act(
        &mut self,
        requester: &Requester,
        act: impl FnOnce(&mut Elements) -> Option<ToolWindowEvent>,
    ) {
        let Content::Elements(elements) = &mut self.content else {
            return;
        };
        if let Some(event) = act(elements) {
            if let ToolWindowEvent::Selected(_) = event {
                // The person chose another one, and it is in sight: the view scrolls to it.
                self.reveal = true;
            }
            requester.send(&self.entry.value.id, event);
        }
        self.changed(requester);
    }

    /// Does something with the table and tells the plugin about it; the selected row stays in sight.
    pub(crate) fn act_table(
        &mut self,
        requester: &Requester,
        act: impl FnOnce(&mut Table) -> Option<ToolWindowEvent>,
    ) {
        let Content::Table(state) = &mut self.content else {
            return;
        };
        if let Some(event) = act(&mut state.table) {
            requester.send(&self.entry.value.id, event);
        }
        self.reveal = true;
        self.changed(requester);
    }

    /// Whether Enter and a double click expand and collapse an element. A file of the window Project that has others under
    /// it only opens (U31).
    fn is_toggled(&self, element: &Element) -> bool {
        element.expandable && (self.entry.value.id != PROJECT || element.is_directory())
    }

    /// Enter or a double click: the plugin decides what it means, an expandable element is expanded or collapsed too.
    pub(crate) fn activate(&mut self, row: usize, requester: &Requester) {
        let Content::Elements(elements) = &self.content else {
            return;
        };
        let Some(element) = elements.element_at(row) else {
            return;
        };
        let is_toggled = self.is_toggled(element);
        requester.send(
            &self.entry.value.id,
            ToolWindowEvent::Activated(element.id.to_string()),
        );
        if is_toggled {
            self.act(requester, |elements| elements.toggle(row));
        }
    }

    /// Enter on the selected element or row; when several are selected, on each that does not expand (U10).
    pub(crate) fn confirm(&mut self, requester: &Requester) -> bool {
        match &self.content {
            Content::Elements(elements) if !elements.several_selected().is_empty() => {
                let rows = (0..elements.row_count()).filter(|row| elements.is_selected(*row));
                let is_leaf = |row: &usize| {
                    let element = elements.element_at(*row);
                    element.is_some_and(|it| !self.is_toggled(it))
                };
                let rows: Vec<usize> = rows.filter(is_leaf).collect();
                for row in rows {
                    self.activate(row, requester);
                }
                true
            }
            Content::Elements(elements) => match elements.selected_row() {
                Some(row) => {
                    self.activate(row, requester);
                    true
                }
                None => false,
            },
            Content::Table(state) => match state.table.activate_selected() {
                Some(event) => {
                    requester.send(&self.entry.value.id, event);
                    true
                }
                None => false,
            },
            Content::Text(_) | Content::Form(_) | Content::Native(_) => false,
        }
    }

    /// Space checks or clears the check box of the selected element or row. Whether it did.
    pub(crate) fn toggle_check(&mut self, requester: &Requester) -> bool {
        let event = match &mut self.content {
            Content::Elements(elements) => elements.toggle_selected_check(),
            Content::Table(state) => state.table.toggle_selected(),
            Content::Text(_) | Content::Form(_) | Content::Native(_) => None,
        };
        let Some(event) = event else {
            return false;
        };
        requester.send(&self.entry.value.id, event);
        self.version = self.version.wrapping_add(1);
        true
    }

    /// Expand Selected of a tree (UI-13, `ui.expand-selected`): the selected node and what is below it, at most
    /// [`UNFOLD_LIMIT`] elements below it.
    pub(crate) fn unfold_selected(&mut self, requester: &Requester) {
        self.act(requester, |elements| elements.unfold_selected(UNFOLD_LIMIT));
    }

    /// Collapse All of a tree (UI-13, `ui.collapse-all`).
    pub(crate) fn collapse_all(&mut self, requester: &Requester) {
        self.act(requester, Elements::collapse_all);
    }

    /// Expand All of a tree whose nodes start expanded, such as Structure (NV-84).
    pub(crate) fn expand_all(&mut self, requester: &Requester) {
        self.act(requester, Elements::expand_all);
    }

    /// How the tree of the window is now, for the next run (REL-3); `None` for a window that is not a tree or a tree
    /// as it starts.
    pub(crate) fn kept_tree(&self) -> Option<KeptTree> {
        let Content::Elements(elements) = &self.content else {
            return None;
        };
        if !self.is_tree() {
            return None;
        }
        Some(elements.kept(KEPT_NODES)).filter(|kept| !kept.is_empty())
    }

    /// Puts the tree back as it was left (REL-3): its levels expand and its selection comes back as they come.
    pub(crate) fn restore_tree(&mut self, kept: &KeptTree, requester: &Requester) {
        let is_tree = self.is_tree();
        let Content::Elements(elements) = &mut self.content else {
            return;
        };
        if !is_tree {
            return;
        }
        elements.restore(kept);
        self.reveal |= kept.selected.is_some();
        self.changed(requester);
    }

    /// The id of the selected node, list item or row that is shown: a command with the parameter `element` gets it,
    /// run by its keys, by a button of the window or from Find Action (`menus.wit`).
    pub(crate) fn selected_element(&self) -> Option<String> {
        match &self.content {
            Content::Elements(elements) => elements.selected_element().map(ToString::to_string),
            Content::Table(state) => state.table.selected_id().map(ToString::to_string),
            Content::Native(Native::View(view)) => view.element(),
            Content::Text(_) | Content::Form(_) | Content::Native(_) => None,
        }
    }

    /// The ids of all the selected nodes when a person selected several (U10).
    pub(crate) fn several_selected(&self) -> Vec<String> {
        match &self.content {
            Content::Elements(elements) => elements.several_selected(),
            Content::Native(Native::View(view)) => view.elements(),
            _ => Vec::new(),
        }
    }

    /// The paths of the selected nodes of a tree of files, and whether each is a directory (G4).
    pub(crate) fn selected_paths(&self) -> Vec<(String, bool)> {
        match &self.content {
            Content::Elements(elements) => elements.selected_paths(),
            _ => Vec::new(),
        }
    }

    /// What the selected nodes that have a path are in the project (UI-23, U10).
    pub(crate) fn selected_kinds(&self) -> Vec<crate::key_contexts::ProjectElement> {
        match &self.content {
            Content::Elements(elements) => elements.selected_kinds(),
            _ => Vec::new(),
        }
    }

    /// The path of the selected directory, when the window is a tree of files (UI-68).
    pub(crate) fn selected_directory(&self) -> Option<String> {
        match &self.content {
            Content::Elements(elements) => elements.selected_directory(),
            _ => None,
        }
    }

    /// The tabs of the content: the ones of the native view, or of the tree.
    pub(super) fn content_tabs(&self) -> Option<ContentTabs> {
        match &self.tabs {
            Some(tabs) => Some(tabs.tabs()),
            None => self.native_view()?.content_tabs(),
        }
    }

    /// The id of the tab of the content that is shown: what the conditions of commands see as `tool-window-tab`.
    pub(crate) fn shown_tab(&self) -> Option<String> {
        Some(self.content_tabs()?.selected)
    }

    /// The tab of the content to keep for the next run (UI-25): `None` when it is the first one, which the window shows by
    /// itself.
    pub(crate) fn tab_to_keep(&self) -> Option<String> {
        let Some(tabs) = self.content_tabs() else {
            return self.kept_tab.clone();
        };
        let is_first = tabs.tabs.first().is_some_and(|tab| tab.id == tabs.selected);
        (!is_first).then_some(tabs.selected)
    }

    /// Shows the tab `id` of the content. Before the view is made the panel keeps it for the view.
    pub(crate) fn select_tab(&mut self, id: &str) {
        match &self.content {
            Content::Native(Native::View(view)) => {
                // A view that panicked says so as its commands do; the tab it shows stays.
                let _ = view.select_tab(id);
            }
            Content::Native(Native::NotShown) => self.kept_tab = Some(id.to_owned()),
            _ => {
                if let Some(tabs) = &self.tabs {
                    tabs.select(id);
                }
            }
        }
        self.version = self.version.wrapping_add(1);
    }

    /// Shows the next tab of the content, or the previous one, round from the last to the first (UI-25).
    pub(crate) fn step_tab(&mut self, by: isize) -> bool {
        let Some(tabs) = self.content_tabs() else {
            return false;
        };
        let Some(now) = tabs.selected_index() else {
            return false;
        };
        let next = step(now, tabs.tabs.len(), by);
        if next == now {
            return false;
        }
        let id = tabs.tabs[next].id.clone();
        self.select_tab(&id);
        true
    }

    /// The person typed into a field of a form: the core checks it while they type, the plugin is not called.
    pub(crate) fn set_field(&mut self, id: &str, value: Input) {
        let Content::Form(state) = &mut self.content else {
            return;
        };
        let Some(form) = state.load.ready_mut() else {
            return;
        };
        if let Some(index) = form.index_of(id) {
            form.set(index, value);
        }
    }

    /// The button of a form, or Enter in a field of one line: the command of the plugin with the values of the fields
    /// when they pass the checks; otherwise every problem is shown.
    pub(crate) fn submit(&mut self, runner: &crate::commands::CommandRunner) -> bool {
        let Content::Form(state) = &mut self.content else {
            return false;
        };
        let Some(form) = state.load.ready_mut() else {
            return false;
        };
        let command = form.command.clone();
        match form.submit() {
            Some(args) => {
                runner.run_with(&command, args);
                true
            }
            None => false,
        }
    }
}

/// The fields of text and of numbers of a form that came, with the text of each: what the person typed stays.
fn inputs_of(
    form: Option<&Form>,
    mut before: HashMap<String, TextEdit>,
) -> HashMap<String, TextEdit> {
    let Some(form) = form else {
        return before;
    };
    let mut inputs = HashMap::new();
    for field in &form.fields {
        let text = match &field.value {
            Input::Text(text) | Input::Number(text) => text,
            Input::Check(_) | Input::Choice(_) => continue,
        };
        let id = field.id.to_string();
        let edit = match before.remove(&id) {
            Some(mut edit) if edit.text != *text => {
                edit.replace_text(text.clone());
                edit
            }
            Some(edit) => edit,
            None => TextEdit::new(text.clone()),
        };
        inputs.insert(id, edit);
    }
    inputs
}

fn request_level(entry: &Entry<ToolWindow>, request: Request, requester: &Requester) {
    let window = entry.value.id.clone();
    let texts = texts_of(requester.registry(), entry.plugin.as_str());
    match entry.value.content {
        ContentKind::List => {
            let call = requester.calls.list_items(&window);
            requester.receive(
                call,
                None,
                move |items| Level::of_items(items, &texts),
                move |level| Answer::Level {
                    window,
                    request,
                    level,
                },
            );
        }
        _ => {
            let call = requester
                .calls
                .tree_children(&window, request.parent.as_deref());
            let hidden = requester.hidden_in(&window);
            requester.receive(
                call,
                None,
                move |nodes| {
                    let nodes = options::without_excluded(hidden.as_deref(), nodes);
                    Level::of_nodes(nodes, &texts)
                },
                move |level| Answer::Level {
                    window,
                    request,
                    level,
                },
            );
        }
    }
}

fn request_page(
    entry: &Entry<ToolWindow>,
    request: PageRequest,
    kinds: Vec<CellKind>,
    cancelled: async_channel::Receiver<()>,
    requester: &Requester,
) {
    let window = entry.value.id.clone();
    let texts = texts_of(requester.registry(), entry.plugin.as_str());
    let call = requester
        .calls
        .table_rows(&window, request.sort.clone(), request.first(), PAGE);
    requester.receive(
        call,
        Some(cancelled),
        // Off the main thread: a page may have thousands of cells.
        move |page| Page::of(page, &kinds, &texts),
        move |page| Answer::Page {
            window,
            request,
            page,
        },
    );
}

fn request_form(entry: &Entry<ToolWindow>, requester: &Requester) {
    let window = entry.value.id.clone();
    let call = requester.calls.form(&window);
    let registry = requester.registry().clone();
    let plugin = entry.plugin.to_string();
    let locale = rust_i18n::locale().to_string();
    let texts = texts_of(&registry, &plugin);
    // Off the main thread, as the content of any window.
    let prepare = move |content: FormContent| {
        let command = registry.find::<Command>(&content.submit.command);
        let parameters = command.map(|command| command.value.parameters.clone());
        let keys = move |key: &str| registry.text(&plugin, key, &locale);
        Form::of(content, &parameters.unwrap_or_default(), &keys, &texts)
    };
    requester.receive(call, None, prepare, move |form| Answer::Form {
        window,
        form,
    });
}

/// The tab `by` tabs after the one at `now` among `count`, round from the last to the first and back.
pub(crate) fn step(now: usize, count: usize, by: isize) -> usize {
    match count {
        0 => now,
        count => (now as isize + by).rem_euclid(count as isize) as usize,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// PL-16, AR-4 (docs/decisions/0216): a text of a window is as many lines, and each as long, as the window can draw;
    /// what is left out has an ellipsis in its place.
    #[test]
    fn s7_pl16_a_text_of_a_window_has_an_end() {
        let lines = |text: &str| Text::new(text).lines;
        assert_eq!(lines("a\nb").len(), 2);
        let long = "ж".repeat(LONGEST_LINE);
        assert_eq!(lines(&long)[0].chars().count(), LONGEST_LINE, "it fits");
        let longer = lines(&"ж".repeat(1 << 20)).remove(0);
        assert_eq!(longer.chars().count(), LONGEST_LINE + 1);
        assert!(longer.ends_with('…'));
        assert_eq!(lines(&"x\n".repeat(MOST_LINES)).len(), MOST_LINES);
        let many = lines(&"x\n".repeat(MOST_LINES + 1));
        assert_eq!(many.len(), MOST_LINES + 1);
        assert_eq!(&*many[MOST_LINES], "…");
    }
}

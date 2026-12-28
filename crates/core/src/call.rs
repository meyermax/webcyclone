//! Calls of the handlers of plugins.
//!
//! The core calls a plugin only through [`Calls`]. A call runs on the [`Runtime`], never on the thread
//! that asks for it (AR-4). It ends with the result of the handler, with the error `call.panic`, or
//! with the error `call.timeout` when the limit is over: the handler is then dropped at its next
//! `await`. Every call is counted (PL-18).
//!
//! The thread of a handler that blocks cannot be taken away from it, the CPU time of third-party plugins
//! will be limited by the WASM runtime (PL-16). What the core does about it (docs/decisions/0015):
//!
//! - the limits are watched by a thread of the core, so a call ends without a free thread too;
//! - the handlers of one plugin take at most [`Limits::threads`] threads;
//! - the next event of the plugin starts when nothing is left of the handler of the last one;
//! - a call that cannot start within [`Limits::start`] ends with an error.
//!
//! Events about documents, the project and the directories of version control are joined while they wait,
//! and a request to a language provider waits for them (docs/decisions/0021, 0053).

use std::{
    collections::BTreeSet,
    pin::Pin,
    sync::{Arc, Mutex},
    task::{Context, Poll},
    thread,
    time::Duration,
};

use async_channel::Receiver;
use futures_lite::future;

use crate::{
    api::{
        BoxFuture,
        background::BackgroundTask,
        commands::{Argument, Command, Commands, Parameter},
        documents::DocumentEvent,
        errors::ApiError,
        listeners::{DocumentListener, ProjectListener},
        pick_lists::{PickItem, PickList},
        processes::ProcessCommand,
        project::{ProgramEnd, ProjectEvent},
        search::{SearchQuery, SearchSource},
        settings::Setting,
        terminals::TerminalProvider,
        texts::{Label, Message},
        tool_windows::{ListItem, ToolWindow, ToolWindowEvent, TreeNode},
        values::Value,
        vcs::{VcsEvent, VcsProvider},
    },
    error::ErrorCode,
    guard::guarded,
    id::{ContributionId, PluginId},
    labels, lock,
    operations::{CallOperation, CoreText, OperationText, call::Stopping},
    registry::{Found, PluginRecord, Registry},
    runtime::Runtime,
};

mod bases;
mod clock;
mod events;
mod languages;
mod notices;
mod origin;
mod running;
mod tables;
mod threads;

pub use bases::{ANNOTATIONS_LIMIT, BASE_LIMIT};
pub(crate) use clock::current_operation;
pub use clock::{ClockWait, HandlerClock, PREPARING_LIMIT, handler_clock};
pub(crate) use events::Events;
pub(crate) use languages::unknown_provider;
pub use languages::{ACTIONS_PATIENCE, Answer};
pub use origin::{
    ASKED_BY_PERSON_WITHIN, CallOrigin, ForAgent, MAX_CALL_DEPTH, MAX_COMMANDS_IN_FLIGHT,
    call_origin, command_order, for_agent, is_for_agent, set_next_call_origin, with_call_origin,
    with_command_order,
};
pub(crate) use threads::Threads;

use notices::Notice;
use running::{Handle, Running, WaitingEvent, WaitingNotice, WaitingRequest};
use tables::Kind;

/// How much a handler may take.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    /// The time of an event: a setting changed, the user did something in a tool window.
    pub event: Duration,
    /// The time of a command or of a request for the content of a tool window.
    pub command: Duration,
    /// The time of what a language provider is asked while the user types: completions and their
    /// details, the text under the pointer, the signature, the symbols of the document.
    pub suggestion: Duration,
    /// The time of what a language provider is asked when the user waits for the answer: places, renaming,
    /// actions, formatting. The first question to a language server waits for it to load the project.
    pub answer: Duration,
    /// The time of a search.
    pub search: Duration,
    /// How long a call may wait until its handler starts, whatever it is. The time an event waits for
    /// the events before it does not count unless one of them is over and its handler still runs.
    pub start: Duration,
    /// How many threads the handlers of one plugin may take at the same time. A handler takes one only
    /// while its code runs, not while it waits at an `await`. The calls of a [`Registry`] that are the
    /// first to reach a plugin decide.
    pub threads: usize,
    /// How many events of one plugin may wait. The ones after that are refused; about documents and the
    /// project the plugin is told that some are lost.
    pub waiting_events: usize,
}

impl Default for Limits {
    fn default() -> Self {
        // One plugin leaves a thread to the core where the runtime has a thread per processor.
        let processors = thread::available_parallelism().map_or(1, |count| count.get());
        Self {
            event: Duration::from_millis(50),
            command: Duration::from_secs(5),
            suggestion: Duration::from_secs(5),
            answer: Duration::from_secs(30),
            search: Duration::from_secs(60),
            start: Duration::from_secs(5),
            threads: processors.saturating_sub(1).clamp(1, 2),
            waiting_events: 1000,
        }
    }
}

/// A call that was started. The future completes when the call ends. The call does not need it: it
/// runs to its end or to its limit when the future is dropped too.
pub struct Call<T>(pub(crate) BoxFuture<'static, Result<T, ApiError>>);

impl<T: Send + 'static> Call<T> {
    /// Lets the call run without waiting for it. Its error is in the statistics of the plugin.
    pub fn detach(self) {}

    fn ready(result: Result<T, ApiError>) -> Self {
        Self(Box::pin(future::ready(result)))
    }
}

impl<T> Future for Call<T> {
    type Output = Result<T, ApiError>;

    fn poll(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        self.0.as_mut().poll(cx)
    }
}

/// A question to a plugin. Unlike a [`Call`] it is for whoever asked: dropping it cancels it. The future
/// of the handler is dropped at its next `await`, a handler that has not begun is not called. Dropping it
/// returns at once and may happen on the thread that draws.
pub struct Request<T>(BoxFuture<'static, Result<T, ApiError>>);

impl<T> Future for Request<T> {
    type Output = Result<T, ApiError>;

    fn poll(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        self.0.as_mut().poll(cx)
    }
}

/// A call that was started for a [`Request`].
struct Started<T: Send + 'static> {
    call: Arc<Running<T>>,
    result: Call<T>,
}

impl<T: Send + 'static> Started<T> {
    fn request(self) -> Request<T> {
        Request(Box::pin(self))
    }
}

impl<T: Send + 'static> Future for Started<T> {
    type Output = Result<T, ApiError>;

    fn poll(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        Pin::new(&mut self.result).poll(cx)
    }
}

impl<T: Send + 'static> Drop for Started<T> {
    fn drop(&mut self) {
        self.call.cancel();
    }
}

/// Calls the handlers of the plugins in a [`Registry`]. A clone does the same.
///
/// The methods return at once. Their own error means that the call was not started; the error of
/// [`Call`] is how the call ended.
#[derive(Clone)]
pub struct Calls {
    registry: Registry,
    runtime: Arc<dyn Runtime>,
    limits: Limits,
    alone: Arc<Mutex<BTreeSet<String>>>,
}

impl Calls {
    pub fn new(registry: Registry, runtime: Arc<dyn Runtime>) -> Self {
        Self::with_limits(registry, runtime, Limits::default())
    }

    pub fn with_limits(registry: Registry, runtime: Arc<dyn Runtime>, limits: Limits) -> Self {
        registry.set_runtime(&runtime);
        Self {
            registry,
            runtime,
            limits,
            alone: Arc::default(),
        }
    }

    /// The document with this name is opened on its own (U23, docs/decisions/0193): the person asked for the file, not
    /// for the project it is in, and nobody trusted its directory. The plugins hear nothing of it and are not asked
    /// about it, for as long as this lives: the file may be closed and opened again.
    pub fn keep_alone(&self, path: &str) {
        lock(&self.alone).insert(path.to_owned());
    }

    /// Whether the plugins do not know of the document: [`Calls::keep_alone`].
    pub fn is_alone(&self, path: &str) -> bool {
        lock(&self.alone).contains(path)
    }

    pub fn registry(&self) -> &Registry {
        &self.registry
    }

    /// Runs a command. Does not look at [`Command::condition`]: whether a command is available
    /// depends on what is focused.
    ///
    /// The answer of a confirmation is not run here: only the question of the core runs it
    /// ([`run_confirmed`](Self::run_confirmed), `commands.confirmation-only`, docs/decisions/0084).
    pub fn run_command(&self, command: &str, args: Vec<Argument>) -> Result<Call<()>, ApiError> {
        self.run(self.command(command)?, args, Starter::Plugin)
    }

    /// The same for a command that a person started — pressed its keys, chose it in a menu, in Find Action, in a
    /// list, pressed its button or the button of a notification, clicked a mark: the plugin that has the command may
    /// ask the person something for a while ([`ASKED_BY_PERSON_WITHIN`]). Only that plugin: what the core asks other
    /// plugins while it does the command — a provider, the content of a window — is never a person's
    /// (docs/decisions/0084, 0087).
    pub fn run_command_by_person(
        &self,
        command: &str,
        args: Vec<Argument>,
    ) -> Result<Call<()>, ApiError> {
        self.run(self.command(command)?, args, Starter::Person)
    }

    /// The same for a command an agent of the control API started (`commands.execute`, AG-3, AG-5,
    /// docs/decisions/0097): nobody waits for the plugin that has it — what a person did with it a moment ago does not
    /// count —, so it shows no dialog and takes no focus; it reaches neither the clipboard nor the secrets, and what it
    /// starts from its calls is the agent's as well: [`Registry::set_agent_rule`] refuses what is closed to the agent.
    pub fn run_command_by_agent(
        &self,
        command: &str,
        args: Vec<Argument>,
    ) -> Result<Call<()>, ApiError> {
        self.run(self.command(command)?, args, Starter::Agent)
    }

    /// Runs the command of a confirmation: the button of the question of the core that a person pressed. The one
    /// way to run the answer of a confirmation.
    pub fn run_confirmed(
        &self,
        confirmation: &str,
        args: Vec<Argument>,
    ) -> Result<Call<()>, ApiError> {
        let entry = self
            .registry
            .find::<crate::api::dialogs::Confirmation>(confirmation)
            .ok_or_else(|| {
                ErrorCode::ContributionUnknown.error(
                    format!("confirmation {confirmation}"),
                    "there is no such confirmation",
                    "the id of a registered `confirmation`",
                    "correct the id or contribute the confirmation",
                )
            })?;
        let found = self.any_command(&entry.value.command)?;
        self.run(found, args, Starter::Person)
    }

    /// A command that may be run by its id: not the answer of a confirmation (`commands.confirmation-only`).
    pub(crate) fn command(&self, command: &str) -> Result<Found<Command>, ApiError> {
        if self.registry.is_confirmation_answer(command) {
            return Err(ErrorCode::CommandsConfirmationOnly.error(
                format!("command {command}"),
                "the command is the answer of a confirmation: it runs when a person presses the button of the \
                 question, not otherwise",
                "the command that asks the question",
                "run the command that calls `dialogs.confirm`",
            ));
        }
        self.any_command(command)
    }

    fn any_command(&self, command: &str) -> Result<Found<Command>, ApiError> {
        let found = self.registry.look_up(command);
        found.ok_or_else(|| unknown_command(command, &self.registry))
    }

    pub(crate) fn run(
        &self,
        command: Found<Command>,
        args: Vec<Argument>,
        starter: Starter,
    ) -> Result<Call<()>, ApiError> {
        let Found { entry, record } = command;
        // Told by the host of plugins when a plugin starts it from one of its calls; 0 and no agent otherwise.
        let mut origin = origin::take_next_call_origin();
        check_arguments(&entry.value, &args)?;
        // Started by an agent, or by the core while it does what an agent's method asked (docs/decisions/0102).
        if starter == Starter::Agent || origin::is_for_agent() {
            origin.by_agent = true;
        }
        let id = entry.value.id.clone();
        // What a plugin starts in a call of an agent is the agent's: what is closed to the agent is closed to it
        // (AG-5, docs/decisions/0097).
        if origin.by_agent {
            self.registry.may_agent_run(&id)?;
        }
        match starter {
            // A person waits for the plugin that has the command, and only for it (docs/decisions/0087).
            Starter::Person => record.note_person(),
            // Nobody waits: what the person did a moment ago does not let the plugin ask them or take the focus.
            Starter::Agent => record.forget_person(),
            Starter::Plugin => {}
        }
        let place = format!("plugin {}, command {id}", entry.plugin);
        let started = match record.info.trust {
            crate::point::TrustLevel::ThirdParty => Some(InFlight::take(
                &record,
                &place,
                origin.depth,
                self.limits.waiting_events,
            )?),
            crate::point::TrustLevel::BuiltIn => None,
        };
        // Taken here, where the commands are still one after another: their tasks are not (docs/decisions/0184).
        let order = origin::next_command_order();
        let handle: Handle<()> = Box::new(move |handlers| {
            let handler = handlers.command_handler.as_ref()?;
            let run = origin::with_command_order(order, || handler.run(id, args));
            Some(Box::pin(origin::WithOrder::new(order, async move {
                let _started = started;
                run.await
            })))
        });
        // A command is an operation under its title for as long as it runs (UI-10).
        let operation = self.operations().map(|operations| {
            let title = Message::new(entry.value.title_key.clone());
            let title = OperationText::message(&self.registry, entry.plugin.as_str(), title);
            CallOperation::new(
                operations,
                &self.registry,
                entry.plugin.as_str(),
                Some(title),
                Stopping::Never,
            )
        });
        Ok(match self.listens_to_documents(&entry.plugin) {
            // It may look at the document where it was called, and the plugin has heard of that then.
            true => {
                let (call, result) = self.call_after_events_with(
                    record,
                    place,
                    self.limits.command,
                    handle,
                    origin,
                    operation,
                );
                drop(call);
                result
            }
            false => {
                let (call, result) =
                    self.call_with(record, place, Some(self.limits.command), origin, operation);
                call.start(handle);
                result
            }
        })
    }

    /// The store of operations of the project, once the application gave the registry one (UI-10).
    fn operations(&self) -> Option<crate::operations::Operations> {
        self.registry.operations()
    }

    fn listens_to_documents(&self, plugin: &PluginId) -> bool {
        let listeners = self.registry.all::<DocumentListener>();
        listeners.iter().any(|entry| entry.plugin == *plugin)
    }

    /// Runs a command here and now, with code of the core instead of its handler: the commands that the
    /// core does itself in the main thread keep their place among the keys (docs/decisions/0022). The
    /// command is counted like a call of its handler, and a panic does not go further.
    pub(crate) fn run_here(
        &self,
        command: Found<Command>,
        args: Vec<Argument>,
        code: impl FnOnce(Vec<Argument>) -> Result<(), ApiError>,
    ) -> Result<Result<(), ApiError>, ApiError> {
        let Found { entry, record } = command;
        check_arguments(&entry.value, &args)?;
        let began = self.runtime.now();
        let outcome = guarded(|| code(args)).unwrap_or_else(|panic| {
            Err(ErrorCode::CallPanic.error(
                format!("plugin {}, command {}", entry.plugin, entry.value.id),
                format!("the command panicked: {panic}"),
                "a command that returns a result or an error",
                "correct the command; a panic is always a defect",
            ))
        });
        let time = self.runtime.now().saturating_duration_since(began);
        record.count_call(time, outcome.as_ref().err());
        Ok(outcome)
    }

    /// Asks for the children of a tree node, without `parent` for the top level.
    pub fn tree_children(
        &self,
        window: &str,
        parent: Option<&str>,
    ) -> Result<Call<Vec<TreeNode>>, ApiError> {
        let (record, place) = self.tool_window(window, Some(Kind::Tree))?;
        let depth = asked_depth(&record, window, &place)?;
        let window = window.to_owned();
        let parent = parent.map(str::to_owned);
        Ok(self.start_at(
            record,
            place,
            Box::new(move |handlers| {
                let children = handlers.tool_window_handler.as_ref()?;
                let children = children.tree_children(window, parent);
                // Here, on a thread of the plugin: there may be many.
                Some(Box::pin(async move {
                    let mut nodes = children.await?;
                    for node in &mut nodes {
                        // A text of the resources is the plugin's own and short.
                        if let Label::Data(label) = &mut node.label {
                            labels::bound(label, &mut node.matches);
                        }
                        if let Some(detail) = &mut node.detail {
                            labels::bound(detail, &mut Vec::new());
                        }
                    }
                    Ok(nodes)
                }))
            }),
            depth,
        ))
    }

    /// Asks for the items of a list.
    pub fn list_items(&self, window: &str) -> Result<Call<Vec<ListItem>>, ApiError> {
        let (record, place) = self.tool_window(window, Some(Kind::List))?;
        let depth = asked_depth(&record, window, &place)?;
        let window = window.to_owned();
        Ok(self.start_at(
            record,
            place,
            Box::new(move |handlers| {
                let items = handlers.tool_window_handler.as_ref()?.list_items(window);
                // As the nodes of a tree (`tool-windows.wit`).
                Some(Box::pin(async move {
                    let mut items = items.await?;
                    for item in &mut items {
                        if let Label::Data(label) = &mut item.label {
                            labels::bound(label, &mut item.matches);
                        }
                        if let Some(detail) = &mut item.detail {
                            labels::bound(detail, &mut Vec::new());
                        }
                    }
                    Ok(items)
                }))
            }),
            depth,
        ))
    }

    /// Asks for the items of a pick list (GIT-4): within the limit of a command, as the contract says.
    pub fn pick_list_items(
        &self,
        list: &str,
        context: Option<String>,
    ) -> Result<Call<Vec<PickItem>>, ApiError> {
        let found = self.registry.look_up::<PickList>(list);
        let Found { entry, record } = found.ok_or_else(|| {
            ErrorCode::ContributionUnknown.error(
                format!("pick list {list}"),
                "there is no such pick list",
                "the id of a registered `pick-list`",
                "correct the id or contribute the pick list",
            )
        })?;
        let place = format!("plugin {}, pick list {list}", entry.plugin);
        let depth = asked_depth(&record, list, &place)?;
        let list = list.to_owned();
        Ok(self.start_at(
            record,
            place,
            Box::new(move |handlers| {
                let items = handlers.pick_list_handler.as_ref()?.items(list, context);
                // Of a label or a detail that is too long a part is shown (`pick-lists.wit`).
                Some(Box::pin(async move {
                    let mut items = items.await?;
                    items.truncate(MAX_PICK_ITEMS);
                    for item in &mut items {
                        if let Label::Data(label) = &mut item.label {
                            labels::bound(label, &mut Vec::new());
                        }
                        if let Some(detail) = &mut item.detail {
                            labels::bound(detail, &mut Vec::new());
                        }
                    }
                    Ok(items)
                }))
            }),
            depth,
        ))
    }

    /// Asks for the text of a window.
    pub fn text(&self, window: &str) -> Result<Call<String>, ApiError> {
        let (record, place) = self.tool_window(window, Some(Kind::Text))?;
        let depth = asked_depth(&record, window, &place)?;
        let window = window.to_owned();
        Ok(self.start_at(
            record,
            place,
            Box::new(move |handlers| {
                let handler = handlers.tool_window_handler.as_ref()?;
                Some(handler.text(window))
            }),
            depth,
        ))
    }

    /// Tells a plugin what the user did in its tool window.
    pub fn tool_window_event(
        &self,
        window: &str,
        event: ToolWindowEvent,
    ) -> Result<Call<()>, ApiError> {
        self.window_event(window, event, Starter::Plugin)
    }

    /// The same for what a person did there — chose an element, pressed Enter, checked a box: the plugin that has the
    /// window may ask them something for a while (docs/decisions/0084, 0087).
    pub fn tool_window_event_by_person(
        &self,
        window: &str,
        event: ToolWindowEvent,
    ) -> Result<Call<()>, ApiError> {
        self.window_event(window, event, Starter::Person)
    }

    fn window_event(
        &self,
        window: &str,
        event: ToolWindowEvent,
        starter: Starter,
    ) -> Result<Call<()>, ApiError> {
        let (record, place) = self.tool_window(window, None)?;
        if starter == Starter::Person {
            record.note_person();
        }
        let window = window.to_owned();
        Ok(self.start_event(
            record,
            place,
            Box::new(move |handlers| {
                let handler = handlers.tool_window_handler.as_ref()?;
                Some(handler.event(window, event))
            }),
        ))
    }

    /// Tells the plugin that has the setting about its new value. A plugin without a handler for that
    /// is not called.
    pub fn setting_changed(&self, key: &str, value: Value) -> Result<Call<()>, ApiError> {
        let setting = self.registry.look_up::<Setting>(key).ok_or_else(|| {
            ErrorCode::SettingsUnknown.error(
                format!("setting {key}"),
                "there is no such setting",
                "the key of a registered setting",
                "correct the key or enable the plugin that has the setting",
            )
        })?;
        Ok(self.setting_event(setting, value))
    }

    /// Tells the plugin that has the setting its value again, as it is when the event starts — `value` reads it then;
    /// `None`: nothing is told —: a change the plugin did not hear (its host could not give it, docs/decisions/0090,
    /// 0109). In its turn after the events that wait, so a value told again is never older than one told before it.
    pub fn setting_told_again(
        &self,
        key: &str,
        value: impl FnOnce() -> Option<Value> + Send + 'static,
    ) -> Result<Call<()>, ApiError> {
        let Found { entry, record } = self.registry.look_up::<Setting>(key).ok_or_else(|| {
            ErrorCode::SettingsUnknown.error(
                format!("setting {key}"),
                "there is no such setting",
                "the key of a registered setting",
                "correct the key or enable the plugin that has the setting",
            )
        })?;
        if record.handlers.settings_handler.is_none() {
            return Ok(Call::ready(Ok(())));
        }
        let key = entry.value.key.clone();
        let place = format!("plugin {}, setting {key}", entry.plugin);
        Ok(self.start_event(
            record,
            place,
            Box::new(move |handlers| {
                let handler = handlers.settings_handler.as_ref()?;
                Some(match value() {
                    Some(value) => handler.changed(key, value),
                    None => Box::pin(future::ready(Ok(()))),
                })
            }),
        ))
    }

    /// The same for one contribution: whoever contributes the setting later is not told.
    pub(crate) fn contributed_setting_changed(
        &self,
        setting: ContributionId,
        value: Value,
    ) -> Option<Call<()>> {
        let setting = self.registry.look_up_by_id::<Setting>(setting)?;
        Some(self.setting_event(setting, value))
    }

    fn setting_event(&self, setting: Found<Setting>, value: Value) -> Call<()> {
        let Found { entry, record } = setting;
        if record.handlers.settings_handler.is_none() {
            return Call::ready(Ok(()));
        }
        let key = entry.value.key.clone();
        let place = format!("plugin {}, setting {key}", entry.plugin);
        self.start_event(
            record,
            place,
            Box::new(move |handlers| Some(handlers.settings_handler.as_ref()?.changed(key, value))),
        )
    }

    /// Tells the plugins that listen to documents in this language what happened to one. Returns at once:
    /// the event waits for its turn, and changes of the same document that wait are joined.
    ///
    /// The documents must be what the event says already: a plugin may ask for the text before it hears
    /// of it (`documents.text`).
    pub fn document_event(&self, language: &str, event: DocumentEvent) {
        if notices::path_of(&event).is_some_and(|path| self.is_alone(path)) {
            return;
        }
        let mut told = BTreeSet::new();
        // Only a listener that asked is told where the user is (PL-6).
        let is_selection = matches!(event, DocumentEvent::SelectionChanged(_));
        // What is too long is cut once, before it is copied for every plugin.
        let notice = Notice::document(event);
        for Found { entry, record } in self.registry.look_up_all::<DocumentListener>() {
            let languages = &entry.value.languages;
            let listens = languages.is_empty() || languages.iter().any(|own| own == language);
            let listens = listens && (!is_selection || entry.value.selections);
            if listens && told.insert(entry.plugin.clone()) {
                self.notify(record, notice.clone());
            }
        }
    }

    /// Tells the plugins that listen to the project what happened to it. Returns at once.
    pub fn project_event(&self, event: ProjectEvent) {
        let is_about_files = match event {
            ProjectEvent::FilesChanged(_) | ProjectEvent::Rescan(_) => true,
            // The second one goes to its plugin only: `program_ended`.
            ProjectEvent::TrustChanged(_) | ProjectEvent::ProgramEnded(_) => false,
        };
        let mut told = BTreeSet::new();
        let notice = Notice::project(event);
        for Found { entry, record } in self.registry.look_up_all::<ProjectListener>() {
            let listens = entry.value.file_changes || !is_about_files;
            if listens && told.insert(entry.plugin.clone()) {
                self.notify(record, notice.clone());
            }
        }
    }

    /// Tells the provider of version control with this id what changed in the directories it watches
    /// (`vcs-handler.event`). Returns at once; the event waits for its turn among the events of the plugin and
    /// is joined with the ones of the provider that wait. Nothing happens when there is no such provider.
    pub fn vcs_event(&self, provider: &str, event: VcsEvent) {
        if let Some(Found { record, .. }) = self.registry.look_up::<VcsProvider>(provider) {
            self.notify(record, Notice::vcs(provider.to_owned(), event));
        }
    }

    /// Tells a plugin that events meant for it did not reach it — its host could not give them, such as a third-party
    /// plugin that was not loaded yet when they came (docs/decisions/0090) —, as when its events pile up: its listener
    /// of documents gets `document-event.lost` (`documents`), its listener of the project `project-event.rescan` of
    /// the whole project (`project`), each in its turn among its events and joined with the ones that wait. Returns at
    /// once; a plugin without such a listener, or one that is not registered, is told nothing.
    pub fn tell_lost(&self, plugin: &str, documents: bool, project: bool) {
        if documents
            && let Some(found) = self
                .registry
                .look_up_all::<DocumentListener>()
                .into_iter()
                .find(|found| found.entry.plugin.as_str() == plugin)
        {
            self.notify(found.record, Notice::document(DocumentEvent::Lost));
        }
        if project
            && let Some(found) = self
                .registry
                .look_up_all::<ProjectListener>()
                .into_iter()
                .find(|found| found.entry.plugin.as_str() == plugin)
        {
            self.notify(
                found.record,
                Notice::project(ProjectEvent::Rescan(Vec::new())),
            );
        }
    }

    /// Tells a third-party plugin that listens to the project that a program it started is gone
    /// (`project-event.program-ended`, docs/decisions/0216, section 5). Returns at once.
    pub(crate) fn program_ended(&self, plugin: &str, end: ProgramEnd) {
        let listeners = self.registry.look_up_all::<ProjectListener>().into_iter();
        let mut listeners = listeners.filter(|found| found.entry.plugin.as_str() == plugin);
        if let Some(found) = listeners.next() {
            let event = ProjectEvent::ProgramEnded(end);
            self.notify(found.record, Notice::project(event));
        }
    }

    fn notify(&self, record: Arc<PluginRecord>, notice: Notice) {
        let event = WaitingNotice::new(self.clone(), record.clone(), notice);
        Events::add(&record, Box::new(event), self.limits.waiting_events);
    }

    /// Starts a search in one source. See [`SearchResults`](crate::SearchResults) for the results.
    pub(crate) fn search(
        &self,
        source: Found<SearchSource>,
        query: SearchQuery,
    ) -> (Request<()>, Cancel) {
        self.search_within(source, query, self.limits.search)
    }

    /// The same, ended by the limit of the core at `within`, when that is sooner than the limit of a search: what a
    /// caller waits for at most, without a timer of its own (docs/decisions/0107).
    pub(crate) fn search_within(
        &self,
        source: Found<SearchSource>,
        query: SearchQuery,
        within: Duration,
    ) -> (Request<()>, Cancel) {
        let Found { entry, record } = source;
        let id = entry.value.id.clone();
        let place = format!("plugin {}, search source {id}", entry.plugin);
        let limit = Some(self.limits.search.min(within));
        let (call, result) = self.call_with(record, place, limit, CallOrigin::default(), None);
        // A search is an operation under the words searched for, and a person may stop it (UI-10).
        if let Some(operations) = self.operations() {
            let stopped = Arc::downgrade(&call);
            let stop: crate::operations::Stop = Arc::new(move || {
                if let Some(call) = stopped.upgrade() {
                    call.cancel();
                }
            });
            let title = OperationText::Core(CoreText::Searching {
                text: query.text.clone(),
            });
            let plugin = entry.plugin.as_str();
            let operation = CallOperation::new(
                operations,
                &self.registry,
                plugin,
                Some(title),
                Stopping::Always(stop),
            );
            call.set_operation(operation);
        }
        let handle: Handle<()> =
            Box::new(move |handlers| Some(handlers.search_handler.as_ref()?.search(id, query)));
        call.clone().start(handle);
        let started = Started { call, result };
        let call = started.call.clone();
        (started.request(), Cancel(Box::new(move || call.cancel())))
    }

    /// Runs a background task. It is shown while it reports its progress or marks what it does that changes the files;
    /// `stop` stops it when a person presses the button of its operation (UI-10). The operation is given back: the
    /// service of the tasks tells it what the task marks.
    pub(crate) fn background(
        &self,
        task: Found<BackgroundTask>,
        stop: crate::operations::Stop,
    ) -> (Request<()>, Option<Arc<CallOperation>>) {
        let Found { entry, record } = task;
        let id = entry.value.id.clone();
        let place = format!("plugin {}, background task {id}", entry.plugin);
        let operation = self.operations().map(|operations| {
            CallOperation::new(
                operations,
                &self.registry,
                entry.plugin.as_str(),
                None,
                Stopping::WhenReported(stop),
            )
        });
        let handle: Handle<()> =
            Box::new(move |handlers| Some(handlers.background_handler.as_ref()?.run(id)));
        let (call, result) = self.call_with(
            record,
            place,
            None,
            CallOrigin::default(),
            operation.clone(),
        );
        call.clone().start(handle);
        (Started { call, result }.request(), operation)
    }

    /// Asks the provider of the terminal to run a program in a new tab (`terminal-handler.run`): the limit of
    /// a command. The core has checked the trust.
    pub(crate) fn terminal_run(
        &self,
        provider: Found<TerminalProvider>,
        run: u32,
        title: String,
        command: ProcessCommand,
    ) -> Call<()> {
        let Found { entry, record } = provider;
        let id = entry.value.id.clone();
        let place = format!("plugin {}, terminal provider {id}", entry.plugin);
        let handle: Handle<()> = Box::new(move |handlers| {
            let handler = handlers.terminal_handler.as_ref()?;
            Some(handler.run(id, run, title, command))
        });
        self.start(record, place, handle)
    }

    /// Asks the provider of the terminal to end the program of a run (`terminal-handler.stop`).
    pub(crate) fn terminal_stop(&self, provider: Found<TerminalProvider>, run: u32) -> Call<()> {
        let Found { entry, record } = provider;
        let id = entry.value.id.clone();
        let place = format!("plugin {}, terminal provider {id}", entry.plugin);
        let handle: Handle<()> =
            Box::new(move |handlers| Some(handlers.terminal_handler.as_ref()?.stop(id, run)));
        self.start(record, place, handle)
    }

    /// The plugin that has the window, and the place for errors.
    fn tool_window(
        &self,
        window: &str,
        content: Option<Kind>,
    ) -> Result<(Arc<PluginRecord>, String), ApiError> {
        let (found, place) = self.found_tool_window(window, content)?;
        Ok((found.record, place))
    }

    /// The same with the window.
    fn found_tool_window(
        &self,
        window: &str,
        content: Option<Kind>,
    ) -> Result<(Found<ToolWindow>, String), ApiError> {
        let found = self.registry.look_up::<ToolWindow>(window);
        let found = found.ok_or_else(|| {
            ErrorCode::ToolWindowsUnknown.error(
                format!("tool window {window}"),
                "there is no such tool window",
                "the id of a registered tool window",
                "correct the id or enable the plugin that has the tool window",
            )
        })?;
        let place = format!("plugin {}, tool window {window}", found.entry.plugin);
        let has = Kind::of(&found.entry.value.content);
        if let Some(content) = content
            && content != has
        {
            return Err(ErrorCode::ToolWindowsWrongContent.error(
                place,
                format!("the content of the window is {has:?}"),
                format!("a window whose content is {content:?}"),
                "ask for the content the window has",
            ));
        }
        Ok((found, place))
    }

    /// A command or a request for content: it does not wait for other calls.
    fn start<T: Send + 'static>(
        &self,
        record: Arc<PluginRecord>,
        place: String,
        handle: Handle<T>,
    ) -> Call<T> {
        self.start_at(record, place, handle, CallOrigin::default())
    }

    /// The same for a call of `origin` (docs/decisions/0084, 0097).
    fn start_at<T: Send + 'static>(
        &self,
        record: Arc<PluginRecord>,
        place: String,
        handle: Handle<T>,
        origin: CallOrigin,
    ) -> Call<T> {
        let (call, result) = self.call_at(record, place, Some(self.limits.command), origin);
        call.start(handle);
        result
    }

    /// The same for a request.
    fn started<T: Send + 'static>(
        &self,
        record: Arc<PluginRecord>,
        place: String,
        limit: Option<Duration>,
        handle: Handle<T>,
    ) -> Started<T> {
        self.started_at(record, place, limit, handle, CallOrigin::default())
    }

    /// The same for a request of `origin`.
    fn started_at<T: Send + 'static>(
        &self,
        record: Arc<PluginRecord>,
        place: String,
        limit: Option<Duration>,
        handle: Handle<T>,
        origin: CallOrigin,
    ) -> Started<T> {
        let (call, result) = self.call_at(record, place, limit, origin);
        call.clone().start(handle);
        Started { call, result }
    }

    /// A request that starts when the plugin has handled the events before it.
    fn started_after_events<T: Send + 'static>(
        &self,
        record: Arc<PluginRecord>,
        place: String,
        limit: Duration,
        handle: Handle<T>,
    ) -> Started<T> {
        let (call, result) = self.call_after_events(record, place, limit, handle);
        Started { call, result }
    }

    fn call_after_events<T: Send + 'static>(
        &self,
        record: Arc<PluginRecord>,
        place: String,
        limit: Duration,
        handle: Handle<T>,
    ) -> (Arc<Running<T>>, Call<T>) {
        self.call_after_events_at(record, place, limit, handle, CallOrigin::default())
    }

    fn call_after_events_at<T: Send + 'static>(
        &self,
        record: Arc<PluginRecord>,
        place: String,
        limit: Duration,
        handle: Handle<T>,
        origin: CallOrigin,
    ) -> (Arc<Running<T>>, Call<T>) {
        self.call_after_events_with(record, place, limit, handle, origin, None)
    }

    /// The same for a call that is an operation (UI-10).
    fn call_after_events_with<T: Send + 'static>(
        &self,
        record: Arc<PluginRecord>,
        place: String,
        limit: Duration,
        handle: Handle<T>,
        origin: CallOrigin,
        operation: Option<Arc<CallOperation>>,
    ) -> (Arc<Running<T>>, Call<T>) {
        let (call, result) = self.call_with(record.clone(), place, Some(limit), origin, operation);
        call.do_not_wait_long();
        let request = WaitingRequest {
            call: call.clone(),
            handle,
        };
        Events::add(&record, Box::new(request), self.limits.waiting_events);
        (call, result)
    }

    /// An event waits for the ones before it.
    fn start_event(
        &self,
        record: Arc<PluginRecord>,
        place: String,
        handle: Handle<()>,
    ) -> Call<()> {
        let (call, result) = self.call(record.clone(), place, Some(self.limits.event));
        let event = WaitingEvent { call, handle };
        Events::add(&record, Box::new(event), self.limits.waiting_events);
        result
    }

    fn call<T: Send + 'static>(
        &self,
        record: Arc<PluginRecord>,
        place: String,
        limit: Option<Duration>,
    ) -> (Arc<Running<T>>, Call<T>) {
        self.call_at(record, place, limit, CallOrigin::default())
    }

    fn call_at<T: Send + 'static>(
        &self,
        record: Arc<PluginRecord>,
        place: String,
        limit: Option<Duration>,
        origin: CallOrigin,
    ) -> (Arc<Running<T>>, Call<T>) {
        self.call_with(record, place, limit, origin, None)
    }

    /// The same for a call that is an operation a person may see (UI-10): it ends with the call.
    fn call_with<T: Send + 'static>(
        &self,
        record: Arc<PluginRecord>,
        place: String,
        limit: Option<Duration>,
        origin: CallOrigin,
        operation: Option<Arc<CallOperation>>,
    ) -> (Arc<Running<T>>, Call<T>) {
        let runtime = self.runtime.clone();
        // Whatever starts it, a call that starts while the core does what a method of an agent asked is the agent's
        // (AG-5, docs/decisions/0102).
        let origin = CallOrigin {
            by_agent: origin.by_agent || origin::is_for_agent(),
            ..origin
        };
        let (call, receiver) =
            Running::new(record, place.clone(), limit, &self.limits, runtime, origin);
        if let Some(operation) = operation {
            call.set_operation(operation);
        }
        let result = Call(Box::pin(async move {
            receiver.recv().await.unwrap_or_else(|_| {
                Err(ErrorCode::CallCancelled.error(
                    place,
                    "the call was cancelled before it ended",
                    "a runtime that runs its tasks to the end",
                    "repeat the call; nothing to do if the application is quitting",
                ))
            })
        }));
        (call, result)
    }
}

/// Who starts a command or tells a plugin about its window: a person — the plugin that has it may ask them
/// something for a while —, an agent of the control API — nobody waits, and what the plugin starts is the agent's
/// (docs/decisions/0097) — or code, a plugin or the core (docs/decisions/0087).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Starter {
    Person,
    Agent,
    Plugin,
}

/// A command of a third-party plugin that is started and has not ended: what the handler holds until its end.
/// Whether it waits for its turn — for the events before it, for the calls the instance of the plugin has — or
/// runs, it counts here; how many run at once the host of plugins limits where their code begins
/// ([`MAX_COMMANDS_IN_FLIGHT`](origin::MAX_COMMANDS_IN_FLIGHT), docs/decisions/0084, 0087).
struct InFlight(Arc<std::sync::atomic::AtomicUsize>);

impl InFlight {
    /// Counts one more command started, or says why not (`call.too-many`): too deep in a chain of commands that
    /// start each other, or more than `waiting` started and not ended.
    fn take(
        record: &PluginRecord,
        place: &str,
        depth: u32,
        waiting: usize,
    ) -> Result<Self, ApiError> {
        use std::sync::atomic::Ordering;
        if depth > origin::MAX_CALL_DEPTH {
            return Err(ErrorCode::CallTooMany.error(
                place,
                format!(
                    "the plugin started commands from its commands {depth} deep: a command that starts itself"
                ),
                format!("commands started at most {} deep", origin::MAX_CALL_DEPTH),
                "do the work in one command, or end the chain",
            ));
        }
        let counter = record.commands_started.clone();
        let before = counter.fetch_add(1, Ordering::SeqCst);
        if before >= waiting {
            counter.fetch_sub(1, Ordering::SeqCst);
            return Err(ErrorCode::CallTooMany.error(
                place,
                format!("{before} commands of the plugin are started and have not ended"),
                format!("at most {waiting} commands of a plugin started and not ended"),
                TOO_MANY_COMMANDS_FIX,
            ));
        }
        Ok(Self(counter))
    }
}

/// How many items of a list of choices are kept, the first ones (`pick-lists.wit`): it is filtered with every key.
pub const MAX_PICK_ITEMS: usize = 10_000;

/// What a plugin with too many commands at once does instead: `commands.execute` gives nothing to wait for.
pub const TOO_MANY_COMMANDS_FIX: &str = "start one command for many things: collect what is to be done — the paths, \
                                         the items — and start one command that does all of it, as the example \
                                         acme.todo does";

impl Drop for InFlight {
    fn drop(&mut self) {
        self.0.fetch_sub(1, std::sync::atomic::Ordering::SeqCst);
    }
}

/// How deep the call that the core makes about `about` — a window or a list of the plugin — is: as deep as the call
/// of the plugin that asked the core for it lately (`tool-windows.refresh`, `show`, `toggle`, `pick-lists.show`), 0
/// otherwise. A third-party plugin that keeps asking for it from what it starts is refused at
/// [`MAX_CALL_DEPTH`](origin::MAX_CALL_DEPTH): a window that refreshes itself from its own content, or from commands
/// that start each other, ends (`call.too-many`, docs/decisions/0087).
pub(super) fn asked_depth(
    record: &PluginRecord,
    about: &str,
    place: &str,
) -> Result<CallOrigin, ApiError> {
    if record.info.trust != crate::point::TrustLevel::ThirdParty {
        return Ok(CallOrigin::default());
    }
    let depth = record.requested_depth(about);
    if depth > origin::MAX_CALL_DEPTH {
        return Err(ErrorCode::CallTooMany.error(
            place,
            format!(
                "the plugin asked for it from its calls {depth} deep: a window that refreshes itself from its own \
                 content, or from commands that start each other"
            ),
            format!("calls started at most {} deep", origin::MAX_CALL_DEPTH),
            "refresh the window from a command or an event, not from its content; end the chain of commands",
        ));
    }
    Ok(CallOrigin::at(depth))
}

/// Cancels a request when it is dropped, whoever waits for it.
pub(crate) struct Cancel(Box<dyn Fn() + Send + Sync>);

impl Drop for Cancel {
    fn drop(&mut self) {
        (self.0)();
    }
}

/// The service `commands` of the host.
impl Commands for Calls {
    fn execute(&self, command: String, args: Vec<Argument>) -> Result<(), ApiError> {
        self.run_command(&command, args).map(Call::detach)
    }
}

/// Nothing is ever sent to these channels.
pub(crate) async fn closed(channel: Receiver<()>) {
    while channel.recv().await.is_ok() {}
}

/// No command `command` is registered; the fix names the nearest ids (AG-6).
pub(crate) fn unknown_command(command: &str, registry: &Registry) -> ApiError {
    let commands = registry.all::<Command>();
    let ids = commands.iter().map(|entry| entry.value.id.as_str());
    let near = crate::nearest::nearest(command, ids, 3);
    ErrorCode::CommandsUnknown.error(
        format!("command {command}"),
        "there is no such command",
        "the id of a registered command",
        format!(
            "correct the id; {}. A command of a plugin that is turned off or waits for permissions is not there \
             until the plugin is registered",
            crate::nearest::the_nearest(&near)
        ),
    )
}

fn check_arguments(command: &Command, args: &[Argument]) -> Result<(), ApiError> {
    let invalid = |message: String, fix: &str| {
        let parameters = command.parameters.iter().map(describe);
        let parameters = parameters.collect::<Vec<_>>().join(", ");
        let expected = match parameters.as_str() {
            "" => "no arguments".to_owned(),
            parameters => format!("arguments: {parameters}"),
        };
        let place = format!("command {}", command.id);
        Err(ErrorCode::CommandsInvalidArguments.error(place, message, expected, fix))
    };
    for (index, arg) in args.iter().enumerate() {
        let name = &arg.name;
        if args[..index].iter().any(|earlier| earlier.name == *name) {
            return invalid(
                format!("the argument `{name}` is given twice"),
                "remove one of them",
            );
        }
        let parameters = &mut command.parameters.iter();
        let Some(parameter) = parameters.find(|parameter| parameter.name == *name) else {
            return invalid(
                format!("the command has no parameter `{name}`"),
                "remove the argument or correct its name",
            );
        };
        let kind = arg.value.kind();
        if kind != parameter.kind {
            return invalid(
                format!("the argument `{name}` is of the kind {kind}"),
                "pass a value of the right kind",
            );
        }
    }
    let missing = command
        .parameters
        .iter()
        .find(|parameter| parameter.required && args.iter().all(|arg| arg.name != parameter.name));
    match missing {
        Some(parameter) => invalid(
            format!("there is no argument `{}`", parameter.name),
            "pass the argument",
        ),
        None => Ok(()),
    }
}

/// `path: text`, `line: integer (optional)`
fn describe(parameter: &Parameter) -> String {
    let optional = if parameter.required {
        ""
    } else {
        " (optional)"
    };
    format!("{}: {}{optional}", parameter.name, parameter.kind)
}

#[cfg(test)]
mod tests;

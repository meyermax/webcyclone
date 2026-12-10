//! Who calls a service (PL-14, SEC-1, docs/decisions/0078): a contribution that a call names is the caller's
//! own, and a number of a process or of a run in the terminal is one the service gave to it; otherwise the call
//! ends with `permissions.foreign-contribution`. The host of a plugin has these checks in front of the services
//! that name contributions ([`checked`]); [`Registry::host_of`](crate::Registry::host_of) makes it, for a
//! built-in plugin and for a third-party one alike: the check is cheap and catches mistakes of built-in plugins
//! too. A contribution the registry does not know passes: the service says that it is unknown.
//!
//! A run of a search is checked by the service of the searches of the plugin (`SearchResults::of`): it knows
//! which source got the number.

use std::{
    collections::BTreeSet,
    sync::{Arc, Mutex},
};

use crate::{
    api::{
        BoxFuture, Host,
        background::{Background, BackgroundTask},
        commands::Argument,
        decorations::{Decoration, DecorationSource, Decorations},
        diagnostics::{Diagnostic, Diagnostics},
        dialogs::{Confirmation, Dialogs, TextPrompt},
        downloads::{Download, Downloads},
        errors::ApiError,
        languages::LanguageProvider,
        native_views::{EditorView, NativeViews},
        notifications::{Notification, Notifications},
        pick_lists::{PickAnchor, PickList, PickLists},
        processes::{
            ForegroundGroup, Process, ProcessCommand, ProcessOutput, Processes, TerminalSize,
        },
        status_bar::{ProgressReport, Status, StatusBar, StatusItem},
        terminals::{TerminalProvider, Terminals},
        texts::{Message, MessageArgument},
        tool_windows::{ToolWindow, ToolWindows},
        vcs::{FileStatus, Vcs, VcsProvider},
    },
    error::ErrorCode,
    lock,
    registry::{Contributed, Registry},
};

/// The plugin that calls, and what the services gave it.
#[derive(Clone)]
struct Caller(Arc<CallerState>);

struct CallerState {
    registry: Registry,
    plugin: String,
    /// The numbers of the processes it started.
    processes: Mutex<BTreeSet<u32>>,
    /// The numbers of its runs in the terminal.
    runs: Mutex<BTreeSet<u32>>,
}

impl Caller {
    /// The contribution `id` to the point of `T` is the caller's, or the registry does not know it.
    fn owns<T: Contributed>(&self, function: &str, id: &str) -> Result<(), ApiError> {
        let Some(entry) = self.0.registry.find::<T>(id) else {
            return Ok(());
        };
        if entry.plugin.as_str() == self.0.plugin {
            return Ok(());
        }
        Err(foreign(
            &self.0.plugin,
            function,
            id,
            &format!(
                "it is a contribution of the plugin {} to the {}",
                entry.plugin,
                T::POINT
            ),
            "a contribution of its own manifest",
        ))
    }

    fn gave(&self, numbers: &Mutex<BTreeSet<u32>>, number: u32) {
        lock(numbers).insert(number);
    }

    fn was_given(
        &self,
        numbers: &Mutex<BTreeSet<u32>>,
        function: &str,
        what: &str,
        number: u32,
    ) -> Result<(), ApiError> {
        if lock(numbers).contains(&number) {
            return Ok(());
        }
        Err(foreign(
            &self.0.plugin,
            function,
            &format!("{what} {number}"),
            &format!("the service gave the number {number} to another plugin, or to none"),
            &format!("a number that its own call gave it: the {what} it started"),
        ))
    }
}

/// `permissions.foreign-contribution`.
pub(crate) fn foreign(
    plugin: &str,
    function: &str,
    named: &str,
    why: &str,
    expected: &str,
) -> ApiError {
    ErrorCode::PermissionsForeignContribution.error(
        format!("plugin {plugin}, {function}, {named}"),
        format!("the plugin {plugin} may not name {named} in `{function}`: {why}"),
        expected.to_owned(),
        "name a contribution of the plugin itself, or a number that it got",
    )
}

/// `host` with the checks of who calls in front of its services that name contributions or numbers.
pub(crate) fn checked(host: Host, registry: &Registry, plugin: &str) -> Host {
    let caller = Caller(Arc::new(CallerState {
        registry: registry.clone(),
        plugin: plugin.to_owned(),
        processes: Mutex::default(),
        runs: Mutex::default(),
    }));
    fn of<T: ?Sized>(inner: Arc<T>, caller: &Caller) -> Of<T> {
        Of {
            inner,
            caller: caller.clone(),
        }
    }
    Host {
        tool_windows: Arc::new(of(host.tool_windows.clone(), &caller)),
        diagnostics: Arc::new(of(host.diagnostics.clone(), &caller)),
        status_bar: Arc::new(of(host.status_bar.clone(), &caller)),
        notifications: Arc::new(of(host.notifications.clone(), &caller)),
        background: Arc::new(of(host.background.clone(), &caller)),
        processes: Arc::new(of(host.processes.clone(), &caller)),
        downloads: Arc::new(of(host.downloads.clone(), &caller)),
        native_views: Arc::new(of(host.native_views.clone(), &caller)),
        vcs: Arc::new(of(host.vcs.clone(), &caller)),
        pick_lists: Arc::new(of(host.pick_lists.clone(), &caller)),
        dialogs: Arc::new(of(host.dialogs.clone(), &caller)),
        terminals: Arc::new(of(host.terminals.clone(), &caller)),
        decorations: Arc::new(of(host.decorations.clone(), &caller)),
        ..host
    }
}

/// A service of the host as one plugin calls it.
struct Of<T: ?Sized> {
    inner: Arc<T>,
    caller: Caller,
}

impl ToolWindows for Of<dyn ToolWindows> {
    fn refresh(&self, window: String, parent: Option<String>) -> Result<(), ApiError> {
        self.caller
            .owns::<ToolWindow>("tool-windows.refresh", &window)?;
        self.inner.refresh(window, parent)
    }

    fn show(&self, window: String, focus: bool) -> Result<(), ApiError> {
        self.caller
            .owns::<ToolWindow>("tool-windows.show", &window)?;
        self.inner.show(window, focus)
    }

    fn toggle(&self, window: String) -> Result<(), ApiError> {
        self.caller
            .owns::<ToolWindow>("tool-windows.toggle", &window)?;
        self.inner.toggle(window)
    }

    fn select(&self, window: String, node: String) -> Result<(), ApiError> {
        self.caller
            .owns::<ToolWindow>("tool-windows.select", &window)?;
        self.inner.select(window, node)
    }
}

impl Diagnostics for Of<dyn Diagnostics> {
    fn publish(
        &self,
        provider: String,
        path: String,
        version: Option<u32>,
        diagnostics: Vec<Diagnostic>,
    ) -> Result<(), ApiError> {
        self.caller
            .owns::<LanguageProvider>("diagnostics.publish", &provider)?;
        self.inner.publish(provider, path, version, diagnostics)
    }
}

impl StatusBar for Of<dyn StatusBar> {
    fn update(&self, item: String, status: Option<Status>) -> Result<(), ApiError> {
        self.caller.owns::<StatusItem>("status-bar.update", &item)?;
        self.inner.update(item, status)
    }

    /// Of its own call only: the core finds the call on the thread (UI-10).
    fn progress(&self, report: Option<ProgressReport>) -> Result<(), ApiError> {
        self.inner.progress(report)
    }
}

impl Notifications for Of<dyn Notifications> {
    fn show(&self, notification: String, arguments: Vec<MessageArgument>) -> Result<(), ApiError> {
        self.caller
            .owns::<Notification>("notifications.show", &notification)?;
        self.inner.show(notification, arguments)
    }

    fn hide(&self, notification: String) -> Result<(), ApiError> {
        self.caller
            .owns::<Notification>("notifications.hide", &notification)?;
        self.inner.hide(notification)
    }
}

impl Background for Of<dyn Background> {
    fn start(&self, task: String) -> Result<(), ApiError> {
        self.caller
            .owns::<BackgroundTask>("background.start", &task)?;
        self.inner.start(task)
    }

    fn sleep(&self, milliseconds: u32) -> BoxFuture<'_, ()> {
        self.inner.sleep(milliseconds)
    }

    fn finish_before_leaving(&self, task: String, doing: Option<Message>) -> Result<(), ApiError> {
        self.caller
            .owns::<BackgroundTask>("background.finish-before-leaving", &task)?;
        self.inner.finish_before_leaving(task, doing)
    }

    fn take_turn(&self, task: String) -> BoxFuture<'_, Result<(), ApiError>> {
        if let Err(error) = self
            .caller
            .owns::<BackgroundTask>("background.take-turn", &task)
        {
            return Box::pin(std::future::ready(Err(error)));
        }
        self.inner.take_turn(task)
    }

    fn end_turn(&self, task: String) -> Result<(), ApiError> {
        self.caller
            .owns::<BackgroundTask>("background.end-turn", &task)?;
        self.inner.end_turn(task)
    }

    fn want_turn(&self, task: String) -> Result<(), ApiError> {
        self.caller
            .owns::<BackgroundTask>("background.want-turn", &task)?;
        self.inner.want_turn(task)
    }
}

impl Of<dyn Processes> {
    fn given(&self, function: &str, process: u32) -> Result<(), ApiError> {
        let caller = &self.caller;
        caller.was_given(&caller.0.processes, function, "process", process)
    }
}

impl Processes for Of<dyn Processes> {
    fn start(
        &self,
        process: String,
        command: ProcessCommand,
    ) -> BoxFuture<'_, Result<u32, ApiError>> {
        Box::pin(async move {
            self.caller.owns::<Process>("processes.start", &process)?;
            let number = self.inner.start(process, command).await?;
            self.caller.gave(&self.caller.0.processes, number);
            Ok(number)
        })
    }

    fn write(&self, process: u32, data: Vec<u8>) -> Result<(), ApiError> {
        self.given("processes.write", process)?;
        self.inner.write(process, data)
    }

    fn close_input(&self, process: u32) -> Result<(), ApiError> {
        self.given("processes.close-input", process)?;
        self.inner.close_input(process)
    }

    fn read(&self, process: u32) -> BoxFuture<'_, Result<ProcessOutput, ApiError>> {
        Box::pin(async move {
            self.given("processes.read", process)?;
            self.inner.read(process).await
        })
    }

    fn kill(&self, process: u32) -> Result<(), ApiError> {
        self.given("processes.kill", process)?;
        self.inner.kill(process)
    }

    fn finish_before_leaving(&self, process: u32, doing: Message) -> Result<(), ApiError> {
        self.given("processes.finish-before-leaving", process)?;
        self.inner.finish_before_leaving(process, doing)
    }

    fn resize(&self, process: u32, size: TerminalSize) -> Result<(), ApiError> {
        self.given("processes.resize", process)?;
        self.inner.resize(process, size)
    }

    fn foreground(&self, process: u32) -> Result<Option<ForegroundGroup>, ApiError> {
        self.given("processes.foreground", process)?;
        self.inner.foreground(process)
    }
}

impl Downloads for Of<dyn Downloads> {
    fn fetch(&self, download: String) -> BoxFuture<'_, Result<String, ApiError>> {
        Box::pin(async move {
            self.caller.owns::<Download>("downloads.fetch", &download)?;
            self.inner.fetch(download).await
        })
    }

    fn find(&self, download: String) -> BoxFuture<'_, Result<Option<String>, ApiError>> {
        Box::pin(async move {
            self.caller.owns::<Download>("downloads.find", &download)?;
            self.inner.find(download).await
        })
    }
}

impl NativeViews for Of<dyn NativeViews> {
    fn open(&self, view: String, key: String, focus: bool) -> Result<(), ApiError> {
        self.caller.owns::<EditorView>("native-views.open", &view)?;
        self.inner.open(view, key, focus)
    }

    fn close(&self, view: String, key: String) -> Result<(), ApiError> {
        self.caller
            .owns::<EditorView>("native-views.close", &view)?;
        self.inner.close(view, key)
    }
}

impl Vcs for Of<dyn Vcs> {
    fn set_statuses(&self, provider: String, statuses: Vec<FileStatus>) -> Result<(), ApiError> {
        self.caller
            .owns::<VcsProvider>("vcs.set-statuses", &provider)?;
        self.inner.set_statuses(provider, statuses)
    }

    fn bases_changed(&self, provider: String, paths: Option<Vec<String>>) -> Result<(), ApiError> {
        self.caller
            .owns::<VcsProvider>("vcs.bases-changed", &provider)?;
        self.inner.bases_changed(provider, paths)
    }

    fn watch(&self, provider: String, directories: Vec<String>) -> Result<(), ApiError> {
        self.caller.owns::<VcsProvider>("vcs.watch", &provider)?;
        self.inner.watch(provider, directories)
    }
}

impl PickLists for Of<dyn PickLists> {
    fn show(
        &self,
        list: String,
        context: Option<String>,
        anchor: PickAnchor,
    ) -> Result<(), ApiError> {
        self.caller.owns::<PickList>("pick-lists.show", &list)?;
        self.inner.show(list, context, anchor)
    }
}

impl Dialogs for Of<dyn Dialogs> {
    fn ask_text(
        &self,
        prompt: String,
        initial: String,
        error: Option<Message>,
        arguments: Vec<Argument>,
    ) -> Result<(), ApiError> {
        self.caller
            .owns::<TextPrompt>("dialogs.ask-text", &prompt)?;
        self.inner.ask_text(prompt, initial, error, arguments)
    }

    fn confirm(
        &self,
        confirmation: String,
        texts: Vec<MessageArgument>,
        arguments: Vec<Argument>,
    ) -> Result<(), ApiError> {
        self.caller
            .owns::<Confirmation>("dialogs.confirm", &confirmation)?;
        self.inner.confirm(confirmation, texts, arguments)
    }
}

impl Of<dyn Terminals> {
    fn given(&self, function: &str, run: u32) -> Result<(), ApiError> {
        let caller = &self.caller;
        caller.was_given(&caller.0.runs, function, "run", run)
    }
}

impl Terminals for Of<dyn Terminals> {
    fn run(&self, title: String, command: ProcessCommand) -> BoxFuture<'_, Result<u32, ApiError>> {
        Box::pin(async move {
            let run = self.inner.run(title, command).await?;
            self.caller.gave(&self.caller.0.runs, run);
            Ok(run)
        })
    }

    fn wait(&self, run: u32) -> BoxFuture<'_, Result<Option<i32>, ApiError>> {
        Box::pin(async move {
            self.given("terminals.wait", run)?;
            self.inner.wait(run).await
        })
    }

    fn stop(&self, run: u32) -> Result<(), ApiError> {
        self.given("terminals.stop", run)?;
        self.inner.stop(run)
    }

    fn ended(&self, provider: String, run: u32, code: Option<i32>) -> Result<(), ApiError> {
        self.caller
            .owns::<TerminalProvider>("terminals.ended", &provider)?;
        self.inner.ended(provider, run, code)
    }
}

impl Decorations for Of<dyn Decorations> {
    fn set(
        &self,
        source: String,
        path: String,
        version: Option<u32>,
        decorations: Vec<Decoration>,
    ) -> Result<(), ApiError> {
        self.caller
            .owns::<DecorationSource>("decorations.set", &source)?;
        self.inner.set(source, path, version, decorations)
    }
}

#[cfg(test)]
mod tests;

//! The services of the host that need neither an interface nor a disk, put together.

use std::sync::Arc;

use crate::{
    api::{
        BoxFuture, Host,
        background::Background,
        commands::{Argument, Commands},
        diagnostics::{Diagnostic, Diagnostics},
        dialogs::Dialogs,
        documents::{ActiveEditor, Document, DocumentEdits, DocumentText, Documents},
        downloads::Downloads,
        errors::ApiError,
        native_views::NativeViews,
        notifications::Notifications,
        pick_lists::{PickAnchor, PickLists},
        processes::{ForegroundGroup, ProcessCommand, ProcessOutput, Processes, TerminalSize},
        project::Project,
        search::{Search, SearchResult},
        settings::Settings,
        status_bar::{Status, StatusBar},
        system::System,
        terminals::Terminals,
        texts::{Message, MessageArgument},
        tool_windows::ToolWindows,
        vcs::{FileStatus, Vcs},
    },
    background::BackgroundTasks,
    call::Calls,
    diagnostics::DiagnosticsStore,
    error::ErrorCode,
    notifications::NotificationStore,
    project_paths::ProjectPaths,
    runtime::Runtime,
    search::SearchResults,
    status_items::StatusItems,
    version_control::VcsStore,
};

/// What the core keeps for plugins and the interface. Each one is a service of the host.
#[derive(Clone)]
pub struct CoreServices {
    pub diagnostics: DiagnosticsStore,
    pub search: SearchResults,
    pub status_items: StatusItems,
    pub notifications: NotificationStore,
    pub background: BackgroundTasks,
    /// The statuses and the bases of version control (`vcs`): the interface and the editor read them.
    pub vcs: VcsStore,
}

impl CoreServices {
    /// Made before the plugins are registered.
    pub fn new(calls: &Calls, runtime: &Arc<dyn Runtime>, paths: Arc<ProjectPaths>) -> Self {
        let registry = calls.registry();
        Self {
            diagnostics: DiagnosticsStore::new(registry.clone(), paths.clone(), &**runtime),
            vcs: VcsStore::new(registry.clone(), paths.clone(), &**runtime),
            search: SearchResults::new(calls.clone(), runtime.clone(), paths),
            status_items: StatusItems::new(registry.clone()),
            notifications: NotificationStore::new(registry.clone()),
            background: BackgroundTasks::new(calls.clone(), runtime.clone()),
        }
    }
}

/// The services that a build does not have: no document is open, the rest is an error. The ones the
/// application lacks come in the steps of stage 3 (`crates/plugin_api/GUIDE.md`, "Кто что реализует").
pub struct NotConnected;

impl NotConnected {
    /// A host that has nothing else: for a plugin that was written for 0.1.
    pub fn host(
        commands: Arc<dyn Commands>,
        settings: Arc<dyn Settings>,
        tool_windows: Arc<dyn ToolWindows>,
        project: Arc<dyn Project>,
    ) -> Host {
        Host {
            commands,
            settings,
            tool_windows,
            project,
            documents: Arc::new(Self),
            diagnostics: Arc::new(Self),
            search: Arc::new(Self),
            status_bar: Arc::new(Self),
            notifications: Arc::new(Self),
            background: Arc::new(Self),
            processes: Arc::new(Self),
            downloads: Arc::new(Self),
            native_views: Arc::new(Self),
            vcs: Arc::new(Self),
            pick_lists: Arc::new(Self),
            dialogs: Arc::new(Self),
            terminals: Arc::new(Self),
            system: Arc::new(Self),
        }
    }

    fn error<T: Send + 'static>(service: &str) -> Result<T, ApiError> {
        Err(ErrorCode::HostNotConnected.error(
            format!("service {service}"),
            "this build of the application does not have the service",
            "a build that has the service",
            "use a newer version of the application",
        ))
    }
}

impl Documents for NotConnected {
    fn open_documents(&self) -> Vec<Document> {
        Vec::new()
    }

    fn active(&self) -> Option<ActiveEditor> {
        None
    }

    fn text(&self, _path: String) -> Option<DocumentText> {
        None
    }

    fn read(&self, _path: String) -> BoxFuture<'_, Result<String, ApiError>> {
        Box::pin(async { Self::error("documents") })
    }

    fn apply(&self, _edits: Vec<DocumentEdits>) -> BoxFuture<'_, Result<(), ApiError>> {
        Box::pin(async { Self::error("documents") })
    }

    fn save(&self, _paths: Vec<String>) -> BoxFuture<'_, Result<(), ApiError>> {
        Box::pin(async { Self::error("documents") })
    }
}

impl Processes for NotConnected {
    fn start(
        &self,
        _process: String,
        _command: ProcessCommand,
    ) -> BoxFuture<'_, Result<u32, ApiError>> {
        Box::pin(async { Self::error("processes") })
    }

    fn write(&self, _process: u32, _data: Vec<u8>) -> Result<(), ApiError> {
        Self::error("processes")
    }

    fn close_input(&self, _process: u32) -> Result<(), ApiError> {
        Self::error("processes")
    }

    fn read(&self, _process: u32) -> BoxFuture<'_, Result<ProcessOutput, ApiError>> {
        Box::pin(async { Self::error("processes") })
    }

    fn kill(&self, _process: u32) -> Result<(), ApiError> {
        Self::error("processes")
    }

    fn finish_before_leaving(&self, _process: u32, _doing: Message) -> Result<(), ApiError> {
        Self::error("processes")
    }

    fn resize(&self, _process: u32, _size: TerminalSize) -> Result<(), ApiError> {
        Self::error("processes")
    }

    fn foreground(&self, _process: u32) -> Result<Option<ForegroundGroup>, ApiError> {
        Self::error("processes")
    }
}

impl NativeViews for NotConnected {
    fn open(&self, _view: String, _key: String, _focus: bool) -> Result<(), ApiError> {
        Self::error("native-views")
    }

    fn close(&self, _view: String, _key: String) -> Result<(), ApiError> {
        Self::error("native-views")
    }
}

impl Vcs for NotConnected {
    fn set_statuses(&self, _provider: String, _statuses: Vec<FileStatus>) -> Result<(), ApiError> {
        Self::error("vcs")
    }

    fn bases_changed(
        &self,
        _provider: String,
        _paths: Option<Vec<String>>,
    ) -> Result<(), ApiError> {
        Self::error("vcs")
    }

    fn watch(&self, _provider: String, _directories: Vec<String>) -> Result<(), ApiError> {
        Self::error("vcs")
    }
}

impl PickLists for NotConnected {
    fn show(
        &self,
        _list: String,
        _context: Option<String>,
        _anchor: PickAnchor,
    ) -> Result<(), ApiError> {
        Self::error("pick-lists")
    }
}

impl Dialogs for NotConnected {
    fn ask_text(
        &self,
        _prompt: String,
        _initial: String,
        _error: Option<Message>,
        _arguments: Vec<Argument>,
    ) -> Result<(), ApiError> {
        Self::error("dialogs")
    }
}

impl Terminals for NotConnected {
    fn run(
        &self,
        _title: String,
        _command: ProcessCommand,
    ) -> BoxFuture<'_, Result<u32, ApiError>> {
        Box::pin(async { Self::error("terminals") })
    }

    fn wait(&self, _run: u32) -> BoxFuture<'_, Result<Option<i32>, ApiError>> {
        Box::pin(async { Self::error("terminals") })
    }

    fn stop(&self, _run: u32) -> Result<(), ApiError> {
        Self::error("terminals")
    }

    fn ended(&self, _provider: String, _run: u32, _code: Option<i32>) -> Result<(), ApiError> {
        Self::error("terminals")
    }
}

impl System for NotConnected {
    fn open_url(&self, _url: String) -> BoxFuture<'_, Result<(), ApiError>> {
        Box::pin(async { Self::error("system") })
    }
}

impl Downloads for NotConnected {
    fn fetch(&self, _download: String) -> BoxFuture<'_, Result<String, ApiError>> {
        Box::pin(async { Self::error("downloads") })
    }

    fn find(&self, _download: String) -> BoxFuture<'_, Result<Option<String>, ApiError>> {
        Box::pin(async { Self::error("downloads") })
    }
}

impl Diagnostics for NotConnected {
    fn publish(
        &self,
        _provider: String,
        _path: String,
        _version: Option<u32>,
        _diagnostics: Vec<Diagnostic>,
    ) -> Result<(), ApiError> {
        Self::error("diagnostics")
    }
}

impl Search for NotConnected {
    fn add(&self, _run: u32, _results: Vec<SearchResult>) -> Result<bool, ApiError> {
        Self::error("search")
    }
}

impl StatusBar for NotConnected {
    fn update(&self, _item: String, _status: Option<Status>) -> Result<(), ApiError> {
        Self::error("status-bar")
    }
}

impl Notifications for NotConnected {
    fn show(
        &self,
        _notification: String,
        _arguments: Vec<MessageArgument>,
    ) -> Result<(), ApiError> {
        Self::error("notifications")
    }

    fn hide(&self, _notification: String) -> Result<(), ApiError> {
        Self::error("notifications")
    }
}

impl Background for NotConnected {
    fn start(&self, _task: String) -> Result<(), ApiError> {
        Self::error("background")
    }

    fn sleep(&self, _milliseconds: u32) -> BoxFuture<'_, ()> {
        Box::pin(std::future::ready(()))
    }

    fn finish_before_leaving(
        &self,
        _task: String,
        _doing: Option<crate::api::texts::Message>,
    ) -> Result<(), ApiError> {
        Self::error("background")
    }
}

#[cfg(test)]
mod tests {
    use futures_lite::future::block_on;

    use super::*;

    /// A plugin that needs a service the build does not have is told so.
    #[test]
    fn ag6_a_service_that_is_not_connected_says_so() {
        let none = NotConnected;
        assert!(none.open_documents().is_empty());
        assert_eq!(none.active(), None);
        assert_eq!(none.text("a.ts".into()), None);
        block_on(none.sleep(1));
        let command = ProcessCommand::new("node", Vec::<String>::new());
        for (service, error) in [
            (
                "documents",
                block_on(Documents::read(&none, "a.ts".into())).err(),
            ),
            ("documents", block_on(none.apply(Vec::new())).err()),
            (
                "processes",
                block_on(Processes::start(&none, "a.b".into(), command)).err(),
            ),
            ("processes", none.write(1, Vec::new()).err()),
            ("processes", none.close_input(1).err()),
            ("processes", block_on(Processes::read(&none, 1)).err()),
            ("processes", none.kill(1).err()),
            (
                "processes",
                none.resize(
                    1,
                    TerminalSize {
                        columns: 80,
                        rows: 24,
                    },
                )
                .err(),
            ),
            ("processes", none.foreground(1).err()),
            (
                "native-views",
                none.open("a.b".into(), "k".into(), true).err(),
            ),
            (
                "native-views",
                NativeViews::close(&none, "a.b".into(), "k".into()).err(),
            ),
            ("vcs", none.set_statuses("a.b".into(), Vec::new()).err()),
            ("vcs", none.bases_changed("a.b".into(), None).err()),
            ("vcs", none.watch("a.b".into(), Vec::new()).err()),
            (
                "pick-lists",
                PickLists::show(&none, "a.b".into(), None, PickAnchor::Center).err(),
            ),
            (
                "dialogs",
                none.ask_text("a.b".into(), String::new(), None, Vec::new())
                    .err(),
            ),
            (
                "terminals",
                block_on(Terminals::run(
                    &none,
                    "t".into(),
                    ProcessCommand::new("npm", ["test"]),
                ))
                .err(),
            ),
            ("terminals", block_on(none.wait(1)).err()),
            ("terminals", Terminals::stop(&none, 1).err()),
            ("terminals", none.ended("a.b".into(), 1, None).err()),
            (
                "system",
                block_on(none.open_url("https://example.org".into())).err(),
            ),
            ("downloads", block_on(none.fetch("a.b".into())).err()),
            ("downloads", block_on(none.find("a.b".into())).err()),
            ("search", none.add(1, Vec::new()).err()),
            ("status-bar", none.update("a.b".into(), None).err()),
            (
                "notifications",
                Notifications::show(&none, "a.b".into(), Vec::new()).err(),
            ),
            ("notifications", none.hide("a.b".into()).err()),
            ("background", Background::start(&none, "a.b".into()).err()),
            (
                "diagnostics",
                none.publish("a.b".into(), "a".into(), None, Vec::new())
                    .err(),
            ),
        ] {
            let error = error.expect("there is no such service");
            assert_eq!(error.code, "host.not-connected");
            assert_eq!(error.place, format!("service {service}"));
        }
    }
}

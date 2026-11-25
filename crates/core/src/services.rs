//! The services of the host that need neither an interface nor a disk, put together.

use std::sync::Arc;

use crate::{
    api::{
        BoxFuture, Host,
        background::Background,
        commands::Commands,
        diagnostics::{Diagnostic, Diagnostics},
        documents::{ActiveEditor, Document, DocumentEdits, DocumentText, Documents},
        downloads::Downloads,
        errors::ApiError,
        notifications::Notifications,
        processes::{ProcessCommand, ProcessOutput, Processes},
        project::Project,
        search::{Search, SearchResult},
        settings::Settings,
        status_bar::{Status, StatusBar},
        texts::MessageArgument,
        tool_windows::ToolWindows,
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
};

/// What the core keeps for plugins and the interface. Each one is a service of the host.
#[derive(Clone)]
pub struct CoreServices {
    pub diagnostics: DiagnosticsStore,
    pub search: SearchResults,
    pub status_items: StatusItems,
    pub notifications: NotificationStore,
    pub background: BackgroundTasks,
}

impl CoreServices {
    /// Made before the plugins are registered.
    pub fn new(calls: &Calls, runtime: &Arc<dyn Runtime>, paths: Arc<ProjectPaths>) -> Self {
        let registry = calls.registry();
        Self {
            diagnostics: DiagnosticsStore::new(registry.clone(), paths, &**runtime),
            search: SearchResults::new(calls.clone(), runtime.clone()),
            status_items: StatusItems::new(registry.clone()),
            notifications: NotificationStore::new(registry.clone()),
            background: BackgroundTasks::new(calls.clone(), runtime.clone()),
        }
    }
}

/// The services that a build does not have: no document is open, the rest is an error. The ones the
/// application lacks come in the steps of stage 2 (docs/plans/stage-2/api-guide.md).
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
}

//! Small plugins.

use std::sync::Arc;

use crate::api::{
    BoxFuture, Handlers, Plugin,
    background::BackgroundTask,
    background_handler::BackgroundHandler,
    command_handler::CommandHandler,
    commands::{Argument, Command},
    document_handler::DocumentHandler,
    documents::{Document, DocumentChange, DocumentEdits, DocumentEvent},
    downloads::{Download, DownloadContent},
    errors::ApiError,
    language_handler::LanguageHandler,
    languages::{
        CodeAction, CodeActionKind, CompletionDetails, CompletionItem, CompletionList,
        DocumentSymbol, Feature, HoverText, Indentation, LanguageProvider, Location, Place,
        RenameTarget, SignatureHelp, SymbolKind, Target,
    },
    manifest::{Contribution, Manifest, StringResource},
    notifications::{Notification, NotificationAction},
    processes::Process,
    project::ProjectEvent,
    project_handler::ProjectHandler,
    search::{SearchKind, SearchQuery, SearchSource},
    search_handler::SearchHandler,
    settings::Setting,
    settings_handler::SettingsHandler,
    status_bar::{Side, StatusItem},
    text::{Position, Range, TextEdit},
    themes::{Appearance, Theme},
    tool_window_handler::ToolWindowHandler,
    tool_windows::{self, ContentKind, ListItem, ToolWindow, ToolWindowEvent, TreeNode},
    values::Value,
};

/// A plugin with the text `title` and without handlers.
pub fn plugin(id: &str, contributions: Vec<Contribution>) -> Plugin {
    Plugin {
        manifest: Manifest {
            id: id.into(),
            version: "1.0.0".into(),
            api_version: crate::api::VERSION.into(),
            contributions,
            strings: vec![StringResource {
                locale: "en".into(),
                toml: "title = \"Title\"".into(),
            }],
        },
        handlers: Handlers::default(),
    }
}

pub fn command(id: &str) -> Command {
    Command {
        id: id.into(),
        title_key: "title".into(),
        condition: None,
        parameters: Vec::new(),
    }
}

pub fn setting(key: &str, default: impl Into<Value>) -> Setting {
    let default = default.into();
    Setting {
        key: key.into(),
        kind: default.kind(),
        default,
        description_key: "title".into(),
    }
}

pub fn tool_window(id: &str, content: ContentKind) -> ToolWindow {
    ToolWindow {
        id: id.into(),
        title_key: "title".into(),
        location: tool_windows::Location::Left,
        content,
        open_at_start: true,
    }
}

pub fn theme(id: &str) -> Theme {
    Theme {
        id: id.into(),
        name_key: "title".into(),
        appearance: Appearance::Dark,
        colors: Vec::new(),
    }
}

/// With all features, for TypeScript.
pub fn language_provider(id: &str) -> LanguageProvider {
    LanguageProvider {
        id: id.into(),
        languages: vec!["typescript".into()],
        features: vec![
            Feature::Completion,
            Feature::Hover,
            Feature::Signatures,
            Feature::Declaration,
            Feature::Implementation,
            Feature::TypeDefinition,
            Feature::Usages,
            Feature::Rename,
            Feature::CodeActions,
            Feature::Formatting,
            Feature::DocumentSymbols,
        ],
        completion_triggers: vec![".".into()],
        signature_triggers: vec!["(".into()],
    }
}

pub fn search_source(id: &str, kind: SearchKind) -> SearchSource {
    let id = id.into();
    SearchSource { id, kind }
}

pub fn status_item(id: &str) -> StatusItem {
    StatusItem {
        id: id.into(),
        side: Side::Right,
        order: 5,
    }
}

/// With a button that runs a command.
pub fn notification(id: &str, command: &str) -> Notification {
    Notification {
        id: id.into(),
        severity: crate::api::diagnostics::Severity::Warning,
        text_key: "title".into(),
        actions: vec![NotificationAction {
            title_key: "title".into(),
            command: command.into(),
        }],
    }
}

pub fn background_task(id: &str, at_start: bool) -> BackgroundTask {
    let id = id.into();
    BackgroundTask { id, at_start }
}

pub fn process(id: &str) -> Process {
    Process { id: id.into() }
}

pub fn download(id: &str) -> Download {
    Download {
        id: id.into(),
        url: "https://example.org/server.tgz".into(),
        sha512: format!("{}==", "A".repeat(86)),
        content: DownloadContent::TarGz,
    }
}

/// Handlers that do the same for every call.
pub struct Handler<F>(F);

/// `handle` gets a description of the call: `run a.greet`, `expanded x`.
pub fn handlers<F, R>(handle: F) -> Handlers
where
    F: Fn(String) -> R + Send + Sync + 'static,
    R: Future<Output = Result<(), ApiError>> + Send + 'static,
{
    let handler = Arc::new(Handler(handle));
    Handlers {
        command_handler: Some(handler.clone()),
        settings_handler: Some(handler.clone()),
        tool_window_handler: Some(handler.clone()),
        document_handler: Some(handler.clone()),
        project_handler: Some(handler.clone()),
        language_handler: Some(handler.clone()),
        search_handler: Some(handler.clone()),
        background_handler: Some(handler),
    }
}

impl<F, R> CommandHandler for Handler<F>
where
    F: Fn(String) -> R + Send + Sync + 'static,
    R: Future<Output = Result<(), ApiError>> + Send + 'static,
{
    fn run(&self, command: String, args: Vec<Argument>) -> BoxFuture<'_, Result<(), ApiError>> {
        let names = args.into_iter().map(|arg| format!(" {}", arg.name));
        let call = format!("run {command}{}", names.collect::<String>());
        Box::pin((self.0)(call))
    }
}

impl<F, R> SettingsHandler for Handler<F>
where
    F: Fn(String) -> R + Send + Sync + 'static,
    R: Future<Output = Result<(), ApiError>> + Send + 'static,
{
    fn changed(&self, key: String, value: Value) -> BoxFuture<'_, Result<(), ApiError>> {
        Box::pin((self.0)(format!("changed {key} {value:?}")))
    }
}

impl<F, R> ToolWindowHandler for Handler<F>
where
    F: Fn(String) -> R + Send + Sync + 'static,
    R: Future<Output = Result<(), ApiError>> + Send + 'static,
{
    fn tree_children(
        &self,
        window: String,
        parent: Option<String>,
    ) -> BoxFuture<'_, Result<Vec<TreeNode>, ApiError>> {
        let handled = (self.0)(format!("children {window} {parent:?}"));
        Box::pin(async move {
            handled.await?;
            Ok(vec![TreeNode {
                expandable: true,
                ..TreeNode::new("node", "Node")
            }])
        })
    }

    fn list_items(&self, window: String) -> BoxFuture<'_, Result<Vec<ListItem>, ApiError>> {
        let handled = (self.0)(format!("items {window}"));
        Box::pin(async move {
            handled.await?;
            Ok(vec![ListItem {
                id: "item".into(),
                label: "Item".into(),
            }])
        })
    }

    fn text(&self, window: String) -> BoxFuture<'_, Result<String, ApiError>> {
        let handled = (self.0)(format!("text {window}"));
        Box::pin(async move {
            handled.await?;
            Ok("Text".to_owned())
        })
    }

    fn event(
        &self,
        _window: String,
        event: ToolWindowEvent,
    ) -> BoxFuture<'_, Result<(), ApiError>> {
        Box::pin((self.0)(match event {
            ToolWindowEvent::Expanded(id) => format!("expanded {id}"),
            ToolWindowEvent::Selected(id) => format!("selected {id}"),
            ToolWindowEvent::Activated(id) => format!("activated {id}"),
        }))
    }
}

impl<F, R> DocumentHandler for Handler<F>
where
    F: Fn(String) -> R + Send + Sync + 'static,
    R: Future<Output = Result<(), ApiError>> + Send + 'static,
{
    /// `opened a.ts 1`, `changed a.ts 1-3 x|y`, `closed a.ts`, `lost`.
    fn event(&self, event: DocumentEvent) -> BoxFuture<'_, Result<(), ApiError>> {
        Box::pin((self.0)(match event {
            DocumentEvent::Opened(Document { path, version, .. }) => {
                format!("opened {path} {version}")
            }
            DocumentEvent::Changed(DocumentChange {
                path,
                previous_version,
                version,
                edits,
            }) => {
                let texts = edits.map_or("everything".to_owned(), |edits| {
                    let texts = edits.into_iter().map(|edit| edit.new_text);
                    texts.collect::<Vec<_>>().join("|")
                });
                format!("changed {path} {previous_version}-{version} {texts}")
            }
            DocumentEvent::Saved(Document { path, version, .. }) => {
                format!("saved {path} {version}")
            }
            DocumentEvent::Closed(path) => format!("closed {path}"),
            DocumentEvent::Lost => "lost".to_owned(),
        }))
    }
}

impl<F, R> ProjectHandler for Handler<F>
where
    F: Fn(String) -> R + Send + Sync + 'static,
    R: Future<Output = Result<(), ApiError>> + Send + 'static,
{
    /// `trusted true`, `files a.ts b.ts`, `rescan`.
    fn event(&self, event: ProjectEvent) -> BoxFuture<'_, Result<(), ApiError>> {
        Box::pin((self.0)(match event {
            ProjectEvent::TrustChanged(is_trusted) => format!("trusted {is_trusted}"),
            ProjectEvent::FilesChanged(files) => {
                let paths = files.into_iter().map(|file| format!(" {}", file.path));
                format!("files{}", paths.collect::<String>())
            }
            ProjectEvent::Rescan => "rescan".to_owned(),
        }))
    }
}

impl<F, R> SearchHandler for Handler<F>
where
    F: Fn(String) -> R + Send + Sync + 'static,
    R: Future<Output = Result<(), ApiError>> + Send + 'static,
{
    /// `search a.files text`.
    fn search(&self, source: String, query: SearchQuery) -> BoxFuture<'_, Result<(), ApiError>> {
        Box::pin((self.0)(format!("search {source} {}", query.text)))
    }
}

impl<F, R> BackgroundHandler for Handler<F>
where
    F: Fn(String) -> R + Send + Sync + 'static,
    R: Future<Output = Result<(), ApiError>> + Send + 'static,
{
    fn run(&self, task: String) -> BoxFuture<'_, Result<(), ApiError>> {
        Box::pin((self.0)(format!("background {task}")))
    }
}

/// Every answer has one thing with the name of the provider in it.
impl<F, R> LanguageHandler for Handler<F>
where
    F: Fn(String) -> R + Send + Sync + 'static,
    R: Future<Output = Result<(), ApiError>> + Send + 'static,
{
    fn complete(
        &self,
        provider: String,
        place: Place,
        trigger: Option<String>,
    ) -> BoxFuture<'_, Result<CompletionList, ApiError>> {
        let trigger = trigger.map_or(String::new(), |trigger| format!(" {trigger}"));
        let call = format!("complete {provider} {}{trigger}", described(&place));
        self.answer(call, || CompletionList {
            items: vec![CompletionItem {
                label: provider,
                kind: SymbolKind::Text,
                detail: None,
                origin: None,
                filter_text: None,
                sort_text: None,
                edit: None,
                preselected: false,
                deprecated: false,
                data: String::new(),
            }],
            incomplete: false,
        })
    }

    fn resolve_completion(
        &self,
        provider: String,
        _document: Document,
        data: String,
    ) -> BoxFuture<'_, Result<CompletionDetails, ApiError>> {
        self.answer(format!("resolve-completion {provider} {data}"), || {
            CompletionDetails {
                detail: Some(provider),
                documentation: None,
                additional_edits: Vec::new(),
            }
        })
    }

    fn hover(
        &self,
        provider: String,
        place: Place,
    ) -> BoxFuture<'_, Result<Option<HoverText>, ApiError>> {
        let call = format!("hover {provider} {}", described(&place));
        self.answer(call, || {
            Some(HoverText {
                contents: provider,
                range: None,
            })
        })
    }

    fn signatures(
        &self,
        provider: String,
        place: Place,
        _trigger: Option<String>,
    ) -> BoxFuture<'_, Result<Option<SignatureHelp>, ApiError>> {
        self.answer(
            format!("signatures {provider} {}", described(&place)),
            || None,
        )
    }

    fn locate(
        &self,
        provider: String,
        place: Place,
        target: Target,
    ) -> BoxFuture<'_, Result<Vec<Location>, ApiError>> {
        let call = format!("locate {provider} {} {target:?}", described(&place));
        // One that has nothing to say.
        let is_silent = provider.ends_with("silent");
        self.answer(call, || match is_silent {
            true => Vec::new(),
            false => vec![location(provider)],
        })
    }

    fn prepare_rename(
        &self,
        provider: String,
        place: Place,
    ) -> BoxFuture<'_, Result<Option<RenameTarget>, ApiError>> {
        let call = format!("prepare-rename {provider} {}", described(&place));
        self.answer(call, || {
            Some(RenameTarget {
                range: location(String::new()).range,
                placeholder: provider,
            })
        })
    }

    fn rename(
        &self,
        provider: String,
        place: Place,
        new_name: String,
    ) -> BoxFuture<'_, Result<Vec<DocumentEdits>, ApiError>> {
        let call = format!("rename {provider} {} {new_name}", described(&place));
        self.answer(call, Vec::new)
    }

    fn code_actions(
        &self,
        provider: String,
        document: Document,
        range: Range,
        kind: Option<CodeActionKind>,
    ) -> BoxFuture<'_, Result<Vec<CodeAction>, ApiError>> {
        let call = format!("code-actions {provider} {} {range} {kind:?}", document.path);
        self.answer(call, || {
            vec![CodeAction {
                title: provider,
                kind: CodeActionKind::QuickFix,
                preferred: true,
                data: String::new(),
            }]
        })
    }

    fn resolve_code_action(
        &self,
        provider: String,
        _document: Document,
        data: String,
    ) -> BoxFuture<'_, Result<Vec<DocumentEdits>, ApiError>> {
        self.answer(format!("resolve-code-action {provider} {data}"), Vec::new)
    }

    fn format(
        &self,
        provider: String,
        document: Document,
        indentation: Indentation,
    ) -> BoxFuture<'_, Result<Option<Vec<TextEdit>>, ApiError>> {
        let call = format!("format {provider} {} {}", document.path, indentation.size);
        self.answer(call, || Some(Vec::new()))
    }

    fn document_symbols(
        &self,
        provider: String,
        document: Document,
    ) -> BoxFuture<'_, Result<Vec<DocumentSymbol>, ApiError>> {
        let call = format!("document-symbols {provider} {}", document.path);
        let range = location(String::new()).range;
        self.answer(call, || {
            vec![DocumentSymbol {
                name: provider,
                detail: None,
                kind: SymbolKind::Class,
                depth: 0,
                range,
                selection: range,
            }]
        })
    }
}

impl<F, R> Handler<F>
where
    F: Fn(String) -> R + Send + Sync + 'static,
    R: Future<Output = Result<(), ApiError>> + Send + 'static,
{
    fn answer<T: Send + 'static>(
        &self,
        call: String,
        answer: impl FnOnce() -> T,
    ) -> BoxFuture<'static, Result<T, ApiError>> {
        let handled = (self.0)(call);
        let answer = answer();
        Box::pin(async move {
            handled.await?;
            Ok(answer)
        })
    }
}

/// `a.ts 3 0:4`: the path, the version and the position.
fn described(place: &Place) -> String {
    let Document { path, version, .. } = &place.document;
    format!("{path} {version} {}", place.position)
}

fn location(path: String) -> Location {
    let range = Range::at(Position::new(0, 0));
    Location { path, range }
}

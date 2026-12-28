//! Small plugins.

use std::sync::Arc;

use crate::api::{
    BoxFuture, Handlers, Plugin,
    background::BackgroundTask,
    background_handler::BackgroundHandler,
    code_insight::{
        CallDirection, Hierarchy, HierarchyCall, HierarchyItem, Highlight, HighlightKind,
        InlayHint, InlayHintKind, Member, TabStop, TypeDirection, TypeMethod, Visibility,
    },
    code_insight_handler::CodeInsightHandler,
    command_handler::CommandHandler,
    commands::{Argument, Command, Parameter},
    decorations::DecorationSource,
    dialogs::{Confirmation, TextPrompt},
    document_handler::DocumentHandler,
    documents::{Document, DocumentChange, DocumentEdits, DocumentEvent},
    downloads::{Download, DownloadContent},
    errors::ApiError,
    language_handler::LanguageHandler,
    language_servers::{LanguageServer, ProgramPlace, ServerCommand, ServerProgram},
    languages::{
        CodeAction, CodeActionKind, CompletionDetails, CompletionItem, CompletionList,
        DocumentSymbol, Feature, HoverText, Language, LanguageProvider, LineMark, LineMarkKind,
        Location, Place, RenameAnswer, RenameCheck, RenameTarget, SignatureHelp, SignatureReason,
        SymbolKind, Target,
    },
    manifest::{Contribution, Manifest, StringResource},
    menus::{Menu, MenuItem},
    native_views::EditorView,
    notifications::{Notification, NotificationAction},
    pick_list_handler::PickListHandler,
    pick_lists::{PickItem, PickList},
    processes::{Process, ProcessCommand},
    project::ProjectEvent,
    project_handler::ProjectHandler,
    search::{CommandTarget, SearchKind, SearchQuery, SearchSource},
    search_handler::SearchHandler,
    settings::Setting,
    settings_handler::SettingsHandler,
    status_bar::{Side, StatusItem},
    terminal_handler::TerminalHandler,
    terminals::TerminalProvider,
    text::{Position, Range, Span, TextEdit},
    texts::{Label, Message},
    themes::{Appearance, Theme},
    tool_window_handler::ToolWindowHandler,
    tool_windows::{
        self, ContentKind, FieldKind, FormContent, FormField, FormSubmit, ListItem, TableCell,
        TablePage, TableRow, TableSort, TextField, ToolWindow, ToolWindowEvent, TreeNode,
    },
    values::{Value, ValueKind},
    vcs::{Annotation, FileBase, VcsEvent, VcsProvider},
    vcs_handler::VcsHandler,
};

/// A plugin with the text `title` and without handlers.
pub fn plugin(id: &str, contributions: Vec<Contribution>) -> Plugin {
    Plugin {
        manifest: Manifest {
            id: id.into(),
            name_key: "title".into(),
            version: "1.0.0".into(),
            api_version: crate::api::VERSION.into(),
            contributions,
            strings: vec![StringResource {
                locale: "en".into(),
                toml: "title = \"Title\"".into(),
            }],
            author: None,
            implementation: None,
            main: None,
            activation: Vec::new(),
            permissions: None,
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
        choices: Vec::new(),
        program: false,
    }
}

/// The contribution `tool_window` and the command it names, for a plugin with nothing but windows.
pub fn with_toggle(window: ToolWindow) -> [Contribution; 2] {
    [command(&window.toggle_command).into(), window.into()]
}

/// The plugin whose id the id of a contribution continues with one segment.
fn plugin_of(id: &str) -> &str {
    id.rsplit_once('.').map_or(id, |(plugin, _)| plugin)
}

/// Its plugin has the command `<plugin>.command`.
pub fn tool_window(id: &str, content: ContentKind) -> ToolWindow {
    ToolWindow {
        id: id.into(),
        title_key: "title".into(),
        location: tool_windows::Dock::Left,
        icon: None,
        toggle_command: format!("{}.command", plugin_of(id)),
        content,
        open_at_start: true,
        actions: Vec::new(),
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
            Feature::LineMarks,
            Feature::DocumentHighlights,
            Feature::CompletionStops,
            Feature::InlayHints,
            Feature::CallHierarchy,
            Feature::TypeHierarchy,
            Feature::CodeActionPreviews,
            Feature::Members,
            Feature::SourceDefinitions,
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
        initial: None,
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

pub fn menu_item(command: &str, menu: Menu) -> MenuItem {
    MenuItem {
        command: command.into(),
        menu,
        group: 1,
        order: 1,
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

pub fn editor_view(id: &str) -> EditorView {
    EditorView { id: id.into() }
}

/// Without commands and patterns.
pub fn vcs_provider(id: &str) -> VcsProvider {
    VcsProvider {
        id: id.into(),
        annotation_command: None,
        diff_command: None,
        ignored: Vec::new(),
    }
}

pub fn pick_list(id: &str) -> PickList {
    PickList {
        id: id.into(),
        title_key: "title".into(),
        placeholder_key: Some("title".into()),
    }
}

/// The command it names: [`text_command`].
pub fn text_prompt(id: &str, command: &str) -> TextPrompt {
    TextPrompt {
        id: id.into(),
        title_key: "title".into(),
        placeholder_key: None,
        command: command.into(),
    }
}

/// A command with the parameters `names`, required or not, of the kind `text`: what a text prompt or a
/// provider of version control names.
pub fn text_command(id: &str, names: &[(&str, bool)]) -> Command {
    let parameters = names.iter().map(|(name, required)| Parameter {
        name: (*name).into(),
        kind: ValueKind::Text,
        required: *required,
    });
    Command {
        parameters: parameters.collect(),
        ..command(id)
    }
}

/// The question runs `command` of the same plugin; every text is `title`.
pub fn confirmation(id: &str, command: &str) -> Confirmation {
    Confirmation {
        id: id.into(),
        title_key: "title".into(),
        text_key: "title".into(),
        confirm_key: "title".into(),
        command: command.into(),
    }
}

/// A language of files `.<id>` without a grammar, its name `title`.
pub fn language(id: &str) -> Language {
    Language {
        id: id.into(),
        name_key: "title".into(),
        extensions: vec![id.into()],
        file_names: Vec::new(),
        comment: Some("#".into()),
        block_comment: None,
        brackets: Vec::new(),
        auto_closing: Vec::new(),
        grammar: None,
    }
}

/// A server of TypeScript that `PATH` finds as `server`.
pub fn language_server(id: &str) -> LanguageServer {
    LanguageServer {
        id: id.into(),
        title_key: "title".into(),
        languages: vec!["typescript".into()],
        program: ServerProgram::Command(ServerCommand {
            program: "server".into(),
            place: ProgramPlace::System,
            arguments: vec!["--stdio".into()],
        }),
        initialization: None,
        settings: None,
        features: vec![Feature::Completion],
        completion_triggers: Vec::new(),
        signature_triggers: Vec::new(),
    }
}

pub fn decoration_source(id: &str) -> DecorationSource {
    DecorationSource { id: id.into() }
}

pub fn terminal_provider(id: &str) -> TerminalProvider {
    TerminalProvider { id: id.into() }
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
        background_handler: Some(handler.clone()),
        vcs_handler: Some(handler.clone()),
        pick_list_handler: Some(handler.clone()),
        terminal_handler: Some(handler.clone()),
        code_insight_handler: Some(handler),
    }
}

/// A class whose data is its name.
fn hierarchy_item(name: &str) -> HierarchyItem {
    HierarchyItem {
        name: name.into(),
        kind: SymbolKind::Class,
        detail: None,
        location: location("a.ts".into()),
        data: name.into(),
    }
}

fn member(name: &str) -> Member {
    Member {
        name: name.into(),
        kind: SymbolKind::Method,
        location: location("a.ts".into()),
        of_type: "Type".into(),
        visibility: Visibility::Public,
        is_static: false,
        is_abstract: false,
        signature: format!("{name}()"),
    }
}

impl<F, R> CodeInsightHandler for Handler<F>
where
    F: Fn(String) -> R + Send + Sync + 'static,
    R: Future<Output = Result<(), ApiError>> + Send + 'static,
{
    /// One place that is written, at the start of the document.
    fn highlights(
        &self,
        provider: String,
        place: Place,
    ) -> BoxFuture<'_, Result<Vec<Highlight>, ApiError>> {
        let call = format!("highlights {provider} {}", described(&place));
        let range = location(String::new()).range;
        self.answer(call, || {
            vec![Highlight {
                range,
                kind: HighlightKind::Write,
            }]
        })
    }

    /// One place before the text.
    fn tab_stops(
        &self,
        provider: String,
        _document: Document,
        data: String,
    ) -> BoxFuture<'_, Result<Vec<TabStop>, ApiError>> {
        self.answer(format!("tab-stops {provider} {data}"), || {
            vec![TabStop {
                number: 1,
                place: Span { start: 0, end: 0 },
            }]
        })
    }

    /// One at the start of the lines.
    fn inlay_hints(
        &self,
        provider: String,
        document: Document,
        lines: Range,
    ) -> BoxFuture<'_, Result<Vec<InlayHint>, ApiError>> {
        let call = format!("inlay-hints {provider} {} {lines}", document.path);
        self.answer(call, || {
            vec![InlayHint {
                position: lines.start,
                label: "name:".into(),
                kind: InlayHintKind::Parameter,
                padding_left: false,
                padding_right: true,
            }]
        })
    }

    fn prepare_hierarchy(
        &self,
        provider: String,
        place: Place,
        hierarchy: Hierarchy,
    ) -> BoxFuture<'_, Result<Vec<HierarchyItem>, ApiError>> {
        let call = format!(
            "prepare-hierarchy {provider} {} {hierarchy:?}",
            described(&place)
        );
        self.answer(call, || vec![hierarchy_item(&provider)])
    }

    fn calls(
        &self,
        provider: String,
        data: String,
        direction: CallDirection,
    ) -> BoxFuture<'_, Result<Vec<HierarchyCall>, ApiError>> {
        self.answer(format!("calls {provider} {data} {direction:?}"), || {
            vec![HierarchyCall {
                item: hierarchy_item("caller"),
                places: vec![location(String::new()).range],
            }]
        })
    }

    fn types(
        &self,
        provider: String,
        data: String,
        direction: TypeDirection,
    ) -> BoxFuture<'_, Result<Vec<HierarchyItem>, ApiError>> {
        self.answer(format!("types {provider} {data} {direction:?}"), || {
            vec![hierarchy_item("base")]
        })
    }

    fn preview_code_action(
        &self,
        provider: String,
        document: Document,
        data: String,
    ) -> BoxFuture<'_, Result<Option<Vec<DocumentEdits>>, ApiError>> {
        let call = format!("preview-code-action {provider} {} {data}", document.path);
        self.answer(call, || Some(Vec::new()))
    }

    fn method(
        &self,
        provider: String,
        data: String,
        name: String,
    ) -> BoxFuture<'_, Result<TypeMethod, ApiError>> {
        self.answer(format!("method {provider} {data} {name}"), || TypeMethod {
            location: Some(location(name)),
            has_body: true,
            is_concrete: true,
        })
    }

    fn members(
        &self,
        provider: String,
        document: Document,
    ) -> BoxFuture<'_, Result<Vec<Member>, ApiError>> {
        let call = format!("members {provider} {}", document.path);
        self.answer(call, || vec![member("own")])
    }

    fn inherited_members(
        &self,
        provider: String,
        place: Place,
    ) -> BoxFuture<'_, Result<Vec<Member>, ApiError>> {
        let call = format!("inherited-members {provider} {}", described(&place));
        self.answer(call, || vec![member("inherited")])
    }

    fn sources(
        &self,
        provider: String,
        place: Place,
    ) -> BoxFuture<'_, Result<Vec<Location>, ApiError>> {
        let call = format!("sources {provider} {}", described(&place));
        self.answer(call, || vec![location("a.js".into())])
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
        // The children of `long` have names that nobody can read.
        let label = match parent.as_deref() {
            Some("long") => format!("{}Node{}", "-".repeat(2_000), "-".repeat(2_000)),
            _ => "Node".to_owned(),
        };
        Box::pin(async move {
            handled.await?;
            let start = label.find("Node").unwrap_or_default() as u32;
            Ok(vec![TreeNode {
                expandable: true,
                matches: vec![Span {
                    start,
                    end: start + 4,
                }],
                detail: Some(label.clone()),
                ..TreeNode::new("node", label)
            }])
        })
    }

    fn list_items(&self, window: String) -> BoxFuture<'_, Result<Vec<ListItem>, ApiError>> {
        let handled = (self.0)(format!("items {window}"));
        Box::pin(async move {
            handled.await?;
            Ok(vec![ListItem::new("item", "Item")])
        })
    }

    fn text(&self, window: String) -> BoxFuture<'_, Result<String, ApiError>> {
        let handled = (self.0)(format!("text {window}"));
        Box::pin(async move {
            handled.await?;
            Ok("Text".to_owned())
        })
    }

    /// One row of one cell: `Row`.
    fn table_rows(
        &self,
        window: String,
        sort: Option<TableSort>,
        first: u32,
        count: u32,
    ) -> BoxFuture<'_, Result<TablePage, ApiError>> {
        let sort = sort.map_or(String::new(), |sort| format!(" by {}", sort.by));
        let handled = (self.0)(format!("rows {window}{sort} {first} {count}"));
        Box::pin(async move {
            handled.await?;
            let row = TableRow {
                id: "row".into(),
                cells: vec![TableCell::Label("Row".into())],
            };
            Ok(TablePage {
                total: 1,
                first,
                rows: vec![row],
            })
        })
    }

    /// One text field `name` and a button that runs `<window>.submit`.
    fn form(&self, window: String) -> BoxFuture<'_, Result<FormContent, ApiError>> {
        let handled = (self.0)(format!("form {window}"));
        Box::pin(async move {
            handled.await?;
            Ok(FormContent {
                fields: vec![FormField {
                    id: "name".into(),
                    label_key: "title".into(),
                    description_key: None,
                    required: true,
                    kind: FieldKind::Text(TextField {
                        value: String::new(),
                        placeholder_key: None,
                    }),
                    error: None,
                }],
                submit: FormSubmit {
                    title_key: "title".into(),
                    command: format!("{window}.submit"),
                },
            })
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
            ToolWindowEvent::Checked(change) => {
                format!("checked {} {}", change.element, change.checked)
            }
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
            DocumentEvent::IndentationChanged(Document {
                path, indentation, ..
            }) => format!("indentation of {path} {}", indentation.size),
            DocumentEvent::Saved(Document { path, version, .. }) => {
                format!("saved {path} {version}")
            }
            DocumentEvent::Closed(path) => format!("closed {path}"),
            DocumentEvent::Lost => "lost".to_owned(),
            DocumentEvent::SelectionChanged(editor) => {
                format!("selection {} {}", editor.path, editor.caret)
            }
        }))
    }
}

impl<F, R> ProjectHandler for Handler<F>
where
    F: Fn(String) -> R + Send + Sync + 'static,
    R: Future<Output = Result<(), ApiError>> + Send + 'static,
{
    /// `trusted true`, `files a.ts b.ts`, `rescan a b`.
    fn event(&self, event: ProjectEvent) -> BoxFuture<'_, Result<(), ApiError>> {
        Box::pin((self.0)(match event {
            ProjectEvent::TrustChanged(is_trusted) => format!("trusted {is_trusted}"),
            ProjectEvent::ProgramEnded(end) => format!("{:?} ended {:?}", end.program, end.code),
            ProjectEvent::FilesChanged(files) => {
                let paths = files.into_iter().map(|file| format!(" {}", file.path));
                format!("files{}", paths.collect::<String>())
            }
            ProjectEvent::Rescan(places) => {
                let places = places.into_iter().map(|place| format!(" {place}"));
                format!("rescan{}", places.collect::<String>())
            }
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

/// `base a.git src/a.ts`; the base is `base of <path>`, the annotations are none.
impl<F, R> VcsHandler for Handler<F>
where
    F: Fn(String) -> R + Send + Sync + 'static,
    R: Future<Output = Result<(), ApiError>> + Send + 'static,
{
    fn base(
        &self,
        provider: String,
        path: String,
    ) -> BoxFuture<'_, Result<Option<FileBase>, ApiError>> {
        let handled = (self.0)(format!("base {provider} {path}"));
        Box::pin(async move {
            handled.await?;
            Ok(Some(FileBase {
                content: format!("base of {path}").into_bytes(),
                revision: provider,
            }))
        })
    }

    fn annotations(
        &self,
        provider: String,
        path: String,
    ) -> BoxFuture<'_, Result<Vec<Annotation>, ApiError>> {
        let handled = (self.0)(format!("annotations {provider} {path}"));
        Box::pin(async move {
            handled.await?;
            Ok(Vec::new())
        })
    }

    /// `vcs a.git changed /p/.git:HEAD,index`, `vcs a.git rescan`.
    fn event(&self, provider: String, event: VcsEvent) -> BoxFuture<'_, Result<(), ApiError>> {
        Box::pin((self.0)(match event {
            VcsEvent::Changed(changes) => {
                let changes = changes
                    .into_iter()
                    .map(|change| format!(" {}:{}", change.directory, change.paths.join(",")));
                format!("vcs {provider} changed{}", changes.collect::<String>())
            }
            VcsEvent::Rescan(directories) => {
                let directories = directories
                    .into_iter()
                    .map(|directory| format!(" {directory}"));
                format!("vcs {provider} rescan{}", directories.collect::<String>())
            }
        }))
    }
}

/// `items a.branches main`: one item that runs `<list>.choose`.
impl<F, R> PickListHandler for Handler<F>
where
    F: Fn(String) -> R + Send + Sync + 'static,
    R: Future<Output = Result<(), ApiError>> + Send + 'static,
{
    fn items(
        &self,
        list: String,
        context: Option<String>,
    ) -> BoxFuture<'_, Result<Vec<PickItem>, ApiError>> {
        let context = context.map_or(String::new(), |context| format!(" {context}"));
        let handled = (self.0)(format!("items {list}{context}"));
        Box::pin(async move {
            handled.await?;
            Ok(vec![PickItem {
                label: Label::Data("Item".into()),
                detail: None,
                icon: None,
                group_key: None,
                pinned: false,
                command: CommandTarget {
                    command: format!("{list}.choose"),
                    arguments: Vec::new(),
                },
            }])
        })
    }
}

/// `terminal a.terminal run 1 build npm`, `terminal a.terminal stop 1`.
impl<F, R> TerminalHandler for Handler<F>
where
    F: Fn(String) -> R + Send + Sync + 'static,
    R: Future<Output = Result<(), ApiError>> + Send + 'static,
{
    fn run(
        &self,
        provider: String,
        run: u32,
        title: String,
        command: ProcessCommand,
    ) -> BoxFuture<'_, Result<(), ApiError>> {
        let program = command.program;
        Box::pin((self.0)(format!(
            "terminal {provider} run {run} {title} {program}"
        )))
    }

    fn stop(&self, provider: String, run: u32) -> BoxFuture<'_, Result<(), ApiError>> {
        Box::pin((self.0)(format!("terminal {provider} stop {run}")))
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
        reason: SignatureReason,
    ) -> BoxFuture<'_, Result<Option<SignatureHelp>, ApiError>> {
        let call = format!("signatures {provider} {} {reason:?}", described(&place));
        self.answer(call, || None)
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
    ) -> BoxFuture<'_, Result<Option<RenameCheck>, ApiError>> {
        let call = format!("prepare-rename {provider} {}", described(&place));
        self.answer(call, || {
            Some(match refuses(&provider) {
                true => RenameCheck::Refused(Message::new("refused").with("name", "import")),
                false => RenameCheck::Possible(RenameTarget {
                    range: location(String::new()).range,
                    placeholder: provider,
                }),
            })
        })
    }

    fn rename(
        &self,
        provider: String,
        place: Place,
        new_name: String,
    ) -> BoxFuture<'_, Result<RenameAnswer, ApiError>> {
        let call = format!("rename {provider} {} {new_name}", described(&place));
        self.answer(call, || match refuses(&provider) {
            true => RenameAnswer::Refused(Message::new(&new_name).with("name", &new_name)),
            false => RenameAnswer::Edits(Vec::new()),
        })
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
        range: Option<Range>,
    ) -> BoxFuture<'_, Result<Option<Vec<TextEdit>>, ApiError>> {
        let range = range.map_or(String::new(), |range| format!(" {range}"));
        let call = format!(
            "format {provider} {} by {}{range}",
            document.path, document.indentation.size
        );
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

    /// One mark above and one below, at the start of the lines, whose tooltip is the text `title`. A
    /// provider whose id ends with `untargeted` names no target of the one above, one with `untold` a text
    /// that the plugin does not have.
    fn line_marks(
        &self,
        provider: String,
        document: Document,
        lines: Range,
    ) -> BoxFuture<'_, Result<Vec<LineMark>, ApiError>> {
        let call = format!("line-marks {provider} {} {lines}", document.path);
        let name = Range {
            start: lines.start,
            end: lines.start,
        };
        let tooltip = match provider.ends_with("untold") {
            true => Message::new("absent"),
            false => Message::new("title"),
        };
        let targets = match provider.ends_with("untargeted") {
            true => Vec::new(),
            false => vec![location(provider)],
        };
        self.answer(call, || {
            let below = LineMark {
                name,
                kind: LineMarkKind::Implemented,
                tooltip: tooltip.clone(),
                targets: Vec::new(),
            };
            let above = LineMark {
                name,
                kind: LineMarkKind::Overrides,
                tooltip,
                targets,
            };
            vec![below, above]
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

/// A provider that renames nothing, with the new name as the key of the reason.
fn refuses(provider: &str) -> bool {
    provider.ends_with("refuses")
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

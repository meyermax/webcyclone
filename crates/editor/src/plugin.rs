//! What the editor adds through the extension points: the plugin `editor`, with the service `documents`.

use std::sync::Arc;

use webcyclone_core::{
    Calls, DecorationsStore, ErrorCode, LocalProject, ProjectPaths, Runtime, SettingsStore,
    VcsStore,
    api::{
        BoxFuture, Handlers, Plugin, VERSION,
        command_handler::CommandHandler,
        commands::{Argument, Command, Parameter},
        errors::ApiError,
        manifest::{Manifest, StringResource},
        project::{ChangeKind, FileChange, ProjectEvent},
        settings::Setting,
        text::{Position, Range},
        values::{Value, ValueKind},
    },
    documents::{
        DocumentService, DocumentStore, disk,
        editorconfig::{DEFAULT_INDENTATION, EditorConfigs},
    },
    writes,
};
use webcyclone_ui::{
    FONT_FAMILY_SETTING, FONT_SIZE_SETTING, LINE_SPACING_SETTING, Messages,
    commands::{MainThreadCommands, MainThreadRequests, main_thread_commands},
    key_contexts,
};

use crate::{
    actions,
    document::Opened,
    files,
    requests::{self, Asker, EditorRequest, EditorRequests, WindowEditors},
};

/// Command that opens a file in a tab or brings its tab to the front. The argument `path` is relative to
/// the root of the project or absolute; `line`, `character`, `end-line` and `end-character` select a
/// place (`text.wit`).
pub const OPEN_FILE: &str = "editor.open-file";
/// Commands of the document in the editor that has the focus or had it last.
pub const SAVE: &str = "editor.save";
pub const SAVE_ALL: &str = "editor.save-all";
pub const CLOSE_TAB: &str = "editor.close-tab";
/// Closes the tabs in the split of the current one but the current one (UI-3).
pub const CLOSE_OTHER_TABS: &str = "editor.close-other-tabs";
/// The answers to a file that changed on the disk while the text had changes: the text stays, and saving
/// writes it over the disk; or the text of the disk replaces it, which undo takes back.
pub const KEEP_CHANGES: &str = "editor.keep-changes";
pub const RELOAD_FROM_DISK: &str = "editor.reload-from-disk";

/// The setting: whether documents are saved when the window loses the focus and when their tab is left
/// or closed (ED-5).
pub const AUTOSAVE: &str = "editor.autosave";

/// Makes an empty file of the project, with the directories above it that are not there, and opens it (UI-13): the
/// project tree makes files through it, since a plugin writes no disk itself (AR-3). A file or a directory with the
/// path is `editor.exists`; a write the system refuses is tried again, as every write (docs/decisions/0114).
pub const CREATE_FILE: &str = "editor.create-file";
/// Makes a directory of the project and the ones above it that are not there (UI-13), as [`CREATE_FILE`].
pub const CREATE_DIRECTORY: &str = "editor.create-directory";

/// The argument of `editor.open-file`; of `editor.close-tab` too, where it is the name of the document
/// whose tab is closed, as the close button of the tab says.
pub(crate) const PATH: &str = "path";
const LINE: &str = "line";
const CHARACTER: &str = "character";
const END_LINE: &str = "end-line";
const END_CHARACTER: &str = "end-character";

/// The plugin of the editor and what goes with it.
pub struct EditorPlugin {
    pub plugin: Plugin,
    /// The service `documents` of the host.
    pub documents: DocumentService,
    /// For [`EditorTabs::serve`](crate::EditorTabs::serve).
    pub window: ForWindow,
}

/// What the window that has the editors gets.
pub struct ForWindow {
    pub(crate) requests: EditorRequests,
    pub(crate) main_thread: MainThreadRequests,
    pub(crate) store: DocumentStore,
    pub(crate) calls: Calls,
    pub(crate) paths: Arc<ProjectPaths>,
    pub(crate) settings: SettingsStore,
    pub(crate) messages: Messages,
    pub(crate) editorconfigs: Arc<EditorConfigs>,
    /// The services of the language, once the application connected them (`connect_language`).
    pub(crate) language: Option<Arc<crate::language::Shared>>,
    /// The statuses and the bases of version control, once the application connected them (`connect_vcs`).
    pub(crate) vcs: Option<VcsStore>,
    /// What plugins mark in the text, once the application connected it (`connect_decorations`).
    pub(crate) decorations: Option<DecorationsStore>,
    /// The grammars of the languages of plugins, once the application connected them (`connect_grammars`).
    pub(crate) grammars: Option<Arc<dyn crate::plugin_grammar::Grammars>>,
    /// Who hears of the files the editor saved, once the application connected it (`connect_saves`).
    pub(crate) saves: Option<SavedFile>,
}

/// Hears of a file the editor saved, on the main thread, right after the bytes are on the disk: the absolute
/// path the document has. Waits for nothing.
pub type SavedFile = Arc<dyn Fn(&std::path::Path) + Send + Sync>;

/// The plugin for this project. Made before the plugins are registered; the documents are there when the
/// window serves [`EditorPlugin::window`].
pub fn plugin(
    project: Arc<LocalProject>,
    calls: Calls,
    runtime: Arc<dyn Runtime>,
    settings: SettingsStore,
    messages: Messages,
) -> EditorPlugin {
    let (asker, requests) = requests::requests();
    let (main_thread, main_thread_requests) = main_thread_commands();
    let store = DocumentStore::new();
    let paths = project.paths().clone();
    let editorconfigs = Arc::new(EditorConfigs::new());
    let documents = DocumentService::new(
        store.clone(),
        paths.clone(),
        calls.clone(),
        runtime,
        Arc::new(WindowEditors(asker.clone())),
    );
    let handler = EditorCommands {
        paths: paths.clone(),
        editorconfigs: editorconfigs.clone(),
        asker,
        main_thread,
        calls: calls.clone(),
        messages: messages.clone(),
    };
    let plugin = Plugin {
        manifest: manifest(),
        handlers: Handlers {
            command_handler: Some(Arc::new(handler)),
            ..Handlers::default()
        },
    };
    EditorPlugin {
        plugin,
        documents,
        window: ForWindow {
            requests,
            main_thread: main_thread_requests,
            store,
            calls,
            paths,
            settings,
            messages,
            editorconfigs,
            language: None,
            vcs: None,
            decorations: None,
            grammars: None,
            saves: None,
        },
    }
}

/// What the application gives the editor for version control (GIT-1, GIT-6): the store of the core where the
/// provider puts the statuses and says that the bases changed. Without it the editor shows no marks.
pub fn connect_vcs(editor: &mut EditorPlugin, vcs: VcsStore) {
    editor.window.vcs = Some(vcs);
}

/// What the application gives the editor for the decorations of plugins (PL-8): the store of the core that
/// the service `decorations` fills. The editor tells it the changes of the documents, so that a late
/// publication is moved to the text of now. Without it the editor shows none.
pub fn connect_decorations(editor: &mut EditorPlugin, decorations: DecorationsStore) {
    editor.window.decorations = Some(decorations);
}

/// What the application gives the editor for the grammars of the languages of plugins (PL-11,
/// docs/decisions/0080): the host of plugins runs them. Without it a language of a plugin has no colours.
pub fn connect_grammars(
    editor: &mut EditorPlugin,
    grammars: Arc<dyn crate::plugin_grammar::Grammars>,
) {
    editor.window.grammars = Some(grammars);
}

/// What the application gives the editor to hear of its saves: the repository of the configuration takes a file
/// of the settings the editor saved as a person's edit, never as an agent's (AG-4, docs/decisions/0094). The editor
/// does not know what it is for.
pub fn connect_saves(editor: &mut EditorPlugin, saves: SavedFile) {
    editor.window.saves = Some(saves);
}

fn manifest() -> Manifest {
    let parameter = |name: &str, kind, required| Parameter {
        name: name.into(),
        kind,
        required,
    };
    let number = |name| parameter(name, ValueKind::Integer, false);
    let command = |id: &str, title_key: &str, condition: Option<&str>, parameters| {
        Command {
            id: id.into(),
            title_key: title_key.into(),
            condition: condition.map(str::to_owned),
            parameters,
        }
        .into()
    };
    // What a document is for, where there is one: in an editor, or in a tool window next to them.
    let in_editor = Some(key_contexts::EDITOR);
    let with_documents = Some("editor || tool-window");
    // Any tab of the editor area: a document, or a native view such as a difference (docs/decisions/0052).
    let in_a_tab = Some("editor || view");
    Manifest {
        id: "editor".into(),
        name_key: "plugin.name".into(),
        version: env!("CARGO_PKG_VERSION").into(),
        api_version: VERSION.into(),
        contributions: [
            command(
                OPEN_FILE,
                "commands.open_file",
                None,
                vec![
                    parameter(PATH, ValueKind::Text, true),
                    number(LINE),
                    number(CHARACTER),
                    number(END_LINE),
                    number(END_CHARACTER),
                ],
            ),
            // Run by the project tree with the name the person gave; with a required parameter they are not in
            // Find Action.
            command(
                CREATE_FILE,
                "commands.create_file",
                None,
                vec![parameter(PATH, ValueKind::Text, true)],
            ),
            command(
                CREATE_DIRECTORY,
                "commands.create_directory",
                None,
                vec![parameter(PATH, ValueKind::Text, true)],
            ),
            command(SAVE, "commands.save", in_editor, Vec::new()),
            command(SAVE_ALL, "commands.save_all", with_documents, Vec::new()),
            command(
                CLOSE_TAB,
                "commands.close_tab",
                in_a_tab,
                vec![parameter(PATH, ValueKind::Text, false)],
            ),
            command(
                CLOSE_OTHER_TABS,
                "commands.close_other_tabs",
                in_a_tab,
                Vec::new(),
            ),
            command(KEEP_CHANGES, "commands.keep_changes", in_editor, Vec::new()),
            command(
                RELOAD_FROM_DISK,
                "commands.reload_from_disk",
                in_editor,
                Vec::new(),
            ),
            Setting {
                key: AUTOSAVE.into(),
                kind: ValueKind::Boolean,
                default: Value::Boolean(true),
                description_key: "settings.autosave".into(),
                choices: Vec::new(),
                program: false,
            }
            .into(),
            // The font of the code (UI-15, docs/decisions/0141): the core checks the values and applies them
            // (`webcyclone_ui::CodeFont`). Empty and 0 are the font of gpui-kit, as before the settings.
            Setting {
                key: FONT_FAMILY_SETTING.into(),
                kind: ValueKind::Text,
                default: Value::Text(String::new()),
                description_key: "settings.font_family".into(),
                choices: Vec::new(),
                program: false,
            }
            .into(),
            Setting {
                key: FONT_SIZE_SETTING.into(),
                kind: ValueKind::Number,
                default: Value::Number(0.),
                description_key: "settings.font_size".into(),
                choices: Vec::new(),
                program: false,
            }
            .into(),
            Setting {
                key: LINE_SPACING_SETTING.into(),
                kind: ValueKind::Number,
                default: Value::Number(0.),
                description_key: "settings.line_spacing".into(),
                choices: Vec::new(),
                program: false,
            }
            .into(),
        ]
        .into_iter()
        // The actions of the editor and the items of its menu (docs/decisions/0029).
        .chain(actions::contributions())
        // What the window Project does with the files (UI-23, docs/decisions/0147).
        .chain(crate::files::contributions())
        .chain(crate::language::contributions())
        // After the marks of inheritance on the page of the settings: the other thing written by the text (UI-22).
        .chain(crate::changes::contributions())
        .collect(),
        strings: vec![StringResource {
            locale: "en".into(),
            toml: include_str!("../locales/en.toml").into(),
        }],
        implementation: None,
        main: None,
        activation: Vec::new(),
        permissions: None,
    }
}

struct EditorCommands {
    paths: Arc<ProjectPaths>,
    editorconfigs: Arc<EditorConfigs>,
    asker: Asker,
    main_thread: MainThreadCommands,
    /// Tells the listeners of the project what a command made, as the watch of the disk would (UI-13).
    calls: Calls,
    /// The cards of the window: what a command of the window Project could not do, which the project tree that runs it
    /// does not wait for (UI-23).
    messages: Messages,
}

impl EditorCommands {
    /// The file is read here, on a background thread; tabs are made in the main one.
    async fn open_file(&self, args: Vec<Argument>) -> Result<(), ApiError> {
        let (path, place) = arguments(args)?;
        let name = self.paths.name(&path)?;
        let asked = format!("command {OPEN_FILE}");
        let select = |answer| EditorRequest::Select {
            name: name.clone(),
            place,
            answer,
        };
        if self.asker.ask(&asked, select).await? {
            return Ok(());
        }
        let file = self.paths.absolute(&name)?;
        let read = disk::read(&file, &name)?;
        let properties = self.editorconfigs.properties(&file);
        let opened = Opened {
            name,
            file,
            read,
            indent: properties.indent(DEFAULT_INDENTATION),
            end_of_line: properties.end_of_line,
        };
        let open = |answer| EditorRequest::Open {
            opened: Box::new(opened),
            place,
            answer,
        };
        self.asker.ask(&asked, open).await
    }
}

impl EditorCommands {
    /// `editor.create-file` and `editor.create-directory` (UI-13).
    async fn create(
        &self,
        command: &str,
        args: Vec<Argument>,
        directory: bool,
    ) -> Result<(), ApiError> {
        let path =
            args.into_iter()
                .find_map(|Argument { name, value }| match (name.as_str(), value) {
                    (PATH, Value::Text(path)) => Some(path),
                    _ => None,
                });
        let Some(path) = path.filter(|path| !path.is_empty()) else {
            return Err(ErrorCode::ProjectInvalidPath.error(
                format!("command {command}"),
                "there is no path",
                "the path of a file or a directory of the project to make",
                "pass the argument `path`",
            ));
        };
        let name = self.paths.name(&path)?;
        if std::path::Path::new(&name).is_absolute() {
            return Err(ErrorCode::ProjectOutsideRoot.error(
                format!("command {command}, path {path}"),
                "the path is not in the project",
                "a path relative to the root of the project",
                "pass the path of something inside the project",
            ));
        }
        let file = self.paths.resolve(&name)?;
        if file.symlink_metadata().is_ok() {
            let what = match file.is_dir() {
                true => "a directory",
                false => "a file",
            };
            return Err(ErrorCode::EditorExists.error(
                format!("command {command}, path {name}"),
                format!("the project has {what} with this path"),
                "the path of nothing in the project",
                "choose another name",
            ));
        }
        // The first of the names that is not there: what the listeners of the project hear was made.
        let names: Vec<&str> = name.split('/').collect();
        let made = (1..=names.len())
            .map(|count| names[..count].join("/"))
            .find(|prefix| {
                self.paths
                    .resolve(prefix)
                    .is_ok_and(|path| path.symlink_metadata().is_err())
            })
            .unwrap_or_else(|| name.clone());
        let target = file.clone();
        let written = writes::write(
            &file,
            writes::Place::Project,
            writes::Kind::Whole,
            writes::Patience::Again,
            None,
            // Each try tells the layer of the writes how it ended: a refusal of the process is tried again and is the
            // one card of the window (docs/decisions/0114, 0147).
            move || {
                let made = if directory {
                    writes::create_dir_all(&target, None)
                } else {
                    let parent = target.parent();
                    let parent =
                        parent.map_or(Ok(()), |parent| writes::create_dir_all(parent, None));
                    parent.and_then(|()| writes::create_new(&target).map(drop))
                };
                files::told(&target, made)
            },
        );
        written.await.map_err(|error| {
            let failure = writes::Failure::found_in(&error)
                .unwrap_or_else(|| writes::Failure::of(&error, &file));
            ErrorCode::DocumentsUnwritable.error(
                format!("command {command}, path {name}"),
                format!("it cannot be made: {error}"),
                "a path in a directory the user may write to",
                failure.fix(),
            )
        })?;
        // Without waiting for the watch of the disk, which a project may not have.
        let made = FileChange {
            path: made,
            kind: ChangeKind::Created,
        };
        self.calls
            .project_event(ProjectEvent::FilesChanged(vec![made]));
        if directory {
            return Ok(());
        }
        self.open_file(vec![Argument::new(PATH, name)]).await
    }
}

impl EditorCommands {
    /// `editor.copy-file` and `editor.move-file` (UI-23). What goes wrong is a card of the window as well: the project
    /// tree that runs them does not wait for them.
    async fn copy_or_move(&self, command: &str, args: Vec<Argument>) -> Result<(), ApiError> {
        let moving = command == files::MOVE_FILE;
        let done = files::copy_or_move(&self.paths, &self.calls, command, &args, moving).await;
        match done {
            Ok(Some((from, to))) => {
                let asked = format!("command {command}");
                let moved = |answer| EditorRequest::Moved { from, to, answer };
                self.asker.ask(&asked, moved).await
            }
            Ok(None) => Ok(()),
            Err(error) => {
                // A refusal of the process is the one card of the window already (docs/decisions/0114).
                if !webcyclone_core::writes::is_refused() {
                    self.messages.command_failed(error.clone());
                }
                Err(error)
            }
        }
    }

    /// `editor.open-in-right-split` (UI-23): the file in front, then moved into a split on the right, as Split and Move
    /// Right does.
    async fn open_in_right_split(&self, args: Vec<Argument>) -> Result<(), ApiError> {
        let path = files::text(&args, PATH).unwrap_or_default();
        self.open_file(vec![Argument::new(PATH, path)]).await?;
        let split = webcyclone_ui::SPLIT_AND_MOVE_RIGHT.to_owned();
        self.main_thread.run(split, Vec::new()).await
    }
}

/// The path and the place of `editor.open-file`.
fn arguments(args: Vec<Argument>) -> Result<(String, Option<Range>), ApiError> {
    let mut path = None;
    let mut numbers = std::collections::BTreeMap::new();
    for Argument { name, value } in args {
        match (name.as_str(), value) {
            (PATH, Value::Text(text)) => path = Some(text),
            (_, Value::Integer(number)) => {
                numbers.insert(name, u32::try_from(number).unwrap_or_default());
            }
            _ => {}
        }
    }
    let path = path.ok_or_else(|| unexpected(OPEN_FILE))?;
    let number = |name: &str| numbers.get(name).copied();
    let place = number(LINE).map(|line| {
        let start = Position::new(line, number(CHARACTER).unwrap_or_default());
        let end = number(END_LINE)
            .map(|line| Position::new(line, number(END_CHARACTER).unwrap_or_default()));
        Range::new(start, end.unwrap_or(start))
    });
    Ok((path, place))
}

impl CommandHandler for EditorCommands {
    fn run(&self, command: String, args: Vec<Argument>) -> BoxFuture<'_, Result<(), ApiError>> {
        Box::pin(async move {
            match command.as_str() {
                OPEN_FILE => self.open_file(args).await,
                CREATE_FILE => self.create(&command, args, false).await,
                CREATE_DIRECTORY => self.create(&command, args, true).await,
                files::COPY_FILE | files::MOVE_FILE => self.copy_or_move(&command, args).await,
                files::DELETE_FILE | files::REVEAL_FILE => {
                    self.main_thread.run(command, args).await
                }
                files::OPEN_IN_RIGHT_SPLIT => self.open_in_right_split(args).await,
                SAVE | SAVE_ALL | CLOSE_TAB | CLOSE_OTHER_TABS | KEEP_CHANGES
                | RELOAD_FROM_DISK => self.main_thread.run(command, args).await,
                action if actions::is_editor_action(action) => {
                    self.main_thread.run(command, args).await
                }
                id if crate::language::is_command(id) => self.main_thread.run(command, args).await,
                _ => Err(unexpected(&command)),
            }
        })
    }
}

fn unexpected(command: &str) -> ApiError {
    ApiError {
        code: "editor.unexpected-call".into(),
        place: format!("command {command}"),
        message: "the plugin has no such command or the arguments do not fit".into(),
        expected: "a command of the manifest with its arguments".into(),
        fix: "make the manifest and the handler agree".into(),
        source: None,
    }
}

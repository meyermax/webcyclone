//! The plugin `editor` of the window on Rune (RU-5, docs/decisions/0158): the commands and the setting of `main`
//! (`crates/editor/src/plugin.rs` of `main`) that the tabs of stage R do, with the same ids, parameters and conditions,
//! and the side of the editor of the layer of documents of the project. A command reads the disk on a thread of the
//! core and asks the window for the rest ([`super::requests`]).
//!
//! The open of a file is the seam of the other stations: the window Project (R2), the palettes (R4) and the paths in the
//! terminal (R5) run [`OPEN_FILE`] through the registry with the path and, if they have one, the place.

use std::sync::Arc;

use webcyclone_core::{
    Calls, ProjectPaths, Runtime, SearchResults, SettingsStore,
    api::{
        BoxFuture, Handlers, Plugin, VERSION,
        command_handler::CommandHandler,
        commands::{Argument, Command, Parameter},
        errors::ApiError,
        manifest::{Contribution, Manifest, StringResource},
        settings::Setting,
        text::{Position, Range},
        values::{Value, ValueKind},
    },
    documents::{
        Editors, disk,
        editorconfig::{DEFAULT_INDENTATION, EditorConfigs},
    },
    is_for_agent,
};

use super::{
    code_style,
    code_view::encodings,
    files::{self, Files},
    http::language::HttpLanguage,
    kinds::{indents, picture, viewer},
    language::{self, simple::Simple, windows::LanguageWindows},
    parts,
    requests::{self, Asker, Opened, Request, Requests, Where, WindowEditors},
};
use crate::{
    fonts::{FONT_FAMILY_SETTING, FONT_SIZE_SETTING, LINE_SPACING_SETTING},
    key_contexts,
    messages::Messages,
};

/// The id of the plugin.
pub const PLUGIN: &str = "editor";

/// Opens a file in a tab or brings its tab to the front. The argument `path` is relative to the root of the project or
/// absolute; `line`, `character`, `end-line` and `end-character` select a place (`text.wit`, from zero).
pub const OPEN_FILE: &str = "editor.open-file";
/// The same in the split at the right of the one the person works in, which is made when there is none (E26).
pub const OPEN_IN_RIGHT_SPLIT: &str = "editor.open-in-right-split";
/// The document of the tab in front.
pub const SAVE: &str = "editor.save";
/// Every document with changes.
pub const SAVE_ALL: &str = "editor.save-all";
/// The tab in front, or the tab of the document `path`.
pub const CLOSE_TAB: &str = "editor.close-tab";
/// Every tab but the one in front.
pub const CLOSE_OTHER_TABS: &str = "editor.close-other-tabs";
/// The answers to a file that changed on the disk while the text had changes: the text stays, and saving writes it
/// over the disk; or the text of the disk replaces it, which undo takes back.
pub const KEEP_CHANGES: &str = "editor.keep-changes";
pub const RELOAD_FROM_DISK: &str = "editor.reload-from-disk";
/// The actions of the text of the tab in front (docs/decisions/0029): Rune's field does them with its keys too.
pub const UNDO: &str = "editor.undo";
pub const REDO: &str = "editor.redo";
pub const SELECT_ALL: &str = "editor.select-all";
pub const COPY: &str = "editor.copy";
pub const CUT: &str = "editor.cut";
pub const PASTE: &str = "editor.paste";
/// Opens the field for a line and a column over the text in front (NAV-7).
pub const GO_TO_LINE: &str = "editor.go-to-line";
/// The changes against the base of version control (GIT-1): the caret goes to the next one or the previous one, round; the
/// ones at the lines of the selection go back.
pub const NEXT_CHANGE: &str = "editor.next-change";
pub const PREVIOUS_CHANGE: &str = "editor.previous-change";
pub const REVERT_CHANGE: &str = "editor.revert-change";

/// The setting: whether documents are saved when their tab is closed or left (ED-5).
pub const AUTOSAVE: &str = "editor.autosave";

/// The arguments of [`OPEN_FILE`]; `path` of [`CLOSE_TAB`] too.
pub const PATH: &str = "path";
pub const LINE: &str = "line";
pub const CHARACTER: &str = "character";
pub const END_LINE: &str = "end-line";
pub const END_CHARACTER: &str = "end-character";

/// The commands the window does on its main thread.
pub(crate) const IN_THE_WINDOW: [&str; 16] = [
    SAVE,
    SAVE_ALL,
    CLOSE_TAB,
    CLOSE_OTHER_TABS,
    KEEP_CHANGES,
    RELOAD_FROM_DISK,
    UNDO,
    REDO,
    SELECT_ALL,
    COPY,
    CUT,
    PASTE,
    GO_TO_LINE,
    NEXT_CHANGE,
    PREVIOUS_CHANGE,
    REVERT_CHANGE,
];

/// Whether the window does the command on its main thread.
fn is_in_the_window(command: &str) -> bool {
    IN_THE_WINDOW.contains(&command)
        || language::COMMANDS.iter().any(|(id, _)| *id == command)
        || parts::is_command(command)
}

/// The plugin of the editors of a project, made before the plugins are registered.
pub struct EditorPlugin {
    pub plugin: Plugin,
    /// For the layer of documents of the project.
    pub editors: Arc<dyn Editors>,
    /// What the window takes on its main thread.
    pub requests: Requests,
    /// Asks the window: for the plugins whose files the editors show, too.
    pub asker: Asker,
    /// The windows Find and Problems: the project gives them its services once it has them.
    pub language: LanguageWindows,
}

/// What the plugin works with in its project.
pub struct Parts {
    /// The names of the files.
    pub paths: Arc<ProjectPaths>,
    pub calls: Calls,
    pub runtime: Arc<dyn Runtime>,
    pub messages: Messages,
    /// How a file is shown in the file manager; `None`: with the system.
    pub reveal: Option<files::Reveal>,
    pub settings: SettingsStore,
    pub search: SearchResults,
}

/// The plugin `editor` of a project.
pub fn plugin(parts: Parts) -> EditorPlugin {
    let (asker, requests) = requests::channel();
    let Parts {
        paths,
        calls,
        runtime,
        messages,
        reveal,
        settings,
        search,
    } = parts;
    let windows = LanguageWindows::default();
    let file_names = paths.clone();
    let handler = EditorCommands {
        files: Files {
            paths: paths.clone(),
            calls,
            runtime,
            messages,
            asker: asker.clone(),
            reveal,
            settings,
            search,
            windows: windows.clone(),
        },
        paths,
        windows: windows.clone(),
        editorconfigs: Arc::new(EditorConfigs::new()),
        asker: asker.clone(),
    };
    let requests_of_files = HttpLanguage {
        windows: windows.clone(),
        paths: file_names,
    };
    let plugin = Plugin {
        manifest: manifest(),
        handlers: Handlers {
            language_handler: Some(Arc::new(Simple(requests_of_files))),
            command_handler: Some(Arc::new(handler)),
            tool_window_handler: Some(Arc::new(windows.clone())),
            document_handler: Some(Arc::new(windows.clone())),
            project_handler: Some(Arc::new(windows.clone())),
            ..Handlers::default()
        },
    };
    EditorPlugin {
        plugin,
        editors: Arc::new(WindowEditors(asker.clone())),
        requests,
        asker,
        language: windows,
    }
}

/// A command of the language or of its windows, for the manifest.
pub(crate) fn language_command(id: &str, title_key: &str, condition: Option<&str>) -> Contribution {
    Command {
        id: id.into(),
        title_key: title_key.into(),
        condition: condition.map(str::to_owned),
        parameters: Vec::new(),
    }
    .into()
}

fn manifest() -> Manifest {
    let parameter = |name: &str, kind, required| Parameter {
        name: name.into(),
        kind,
        required,
    };
    let number = |name| parameter(name, ValueKind::Integer, false);
    let command =
        |id: &str, title_key: &str, condition: Option<&str>, parameters| -> Contribution {
            Command {
                id: id.into(),
                title_key: title_key.into(),
                condition: condition.map(str::to_owned),
                parameters,
            }
            .into()
        };
    let of_a_place = || {
        vec![
            parameter(PATH, ValueKind::Text, true),
            number(LINE),
            number(CHARACTER),
            number(END_LINE),
            number(END_CHARACTER),
        ]
    };
    // What a document is for, where there is one: in an editor, or in a tool window next to them.
    let in_editor = Some(key_contexts::EDITOR);
    let with_documents = Some("editor || tool-window");
    // In the window Project Undo takes back the move of a file (N17, docs/decisions/0187).
    let with_undo = Some("editor || tool-window == project-tree.project");
    // Any tab of the editor area: a document, or a native view such as a difference (docs/decisions/0052).
    let in_a_tab = Some("editor || view");
    let mut contributions = vec![
        command(OPEN_FILE, "editor.commands.open_file", None, of_a_place()),
        command(
            OPEN_IN_RIGHT_SPLIT,
            "editor.commands.open_in_right_split",
            None,
            of_a_place(),
        ),
        command(SAVE, "editor.commands.save", in_editor, Vec::new()),
        command(
            SAVE_ALL,
            "editor.commands.save_all",
            with_documents,
            Vec::new(),
        ),
        command(
            CLOSE_TAB,
            "editor.commands.close_tab",
            in_a_tab,
            vec![parameter(PATH, ValueKind::Text, false)],
        ),
        command(
            CLOSE_OTHER_TABS,
            "editor.commands.close_other_tabs",
            in_a_tab,
            Vec::new(),
        ),
        command(
            KEEP_CHANGES,
            "editor.commands.keep_changes",
            in_editor,
            Vec::new(),
        ),
        command(
            RELOAD_FROM_DISK,
            "editor.commands.reload_from_disk",
            in_editor,
            Vec::new(),
        ),
        code_style::contribution(),
        command(UNDO, "editor.actions.undo", with_undo, Vec::new()),
        command(REDO, "editor.actions.redo", in_editor, Vec::new()),
        command(
            SELECT_ALL,
            "editor.actions.select_all",
            in_editor,
            Vec::new(),
        ),
        command(COPY, "editor.actions.copy", in_editor, Vec::new()),
        command(CUT, "editor.actions.cut", in_editor, Vec::new()),
        command(PASTE, "editor.actions.paste", in_editor, Vec::new()),
        command(
            GO_TO_LINE,
            "editor.actions.go_to_line",
            in_editor,
            Vec::new(),
        ),
        command(
            NEXT_CHANGE,
            "editor.actions.next_change",
            in_editor,
            Vec::new(),
        ),
        command(
            PREVIOUS_CHANGE,
            "editor.actions.previous_change",
            in_editor,
            Vec::new(),
        ),
        command(
            REVERT_CHANGE,
            "editor.actions.revert_change",
            in_editor,
            Vec::new(),
        ),
        Setting {
            key: AUTOSAVE.into(),
            kind: ValueKind::Boolean,
            default: Value::Boolean(true),
            description_key: "editor.settings.autosave".into(),
            choices: Vec::new(),
            program: false,
        }
        .into(),
        // The font of the code (UI-15): the window checks the values and applies them (`crate::fonts`).
        Setting {
            key: FONT_FAMILY_SETTING.into(),
            kind: ValueKind::Text,
            default: Value::Text(String::new()),
            description_key: "editor.settings.font_family".into(),
            choices: Vec::new(),
            program: false,
        }
        .into(),
        Setting {
            key: FONT_SIZE_SETTING.into(),
            kind: ValueKind::Number,
            default: Value::Number(0.),
            description_key: "editor.settings.font_size".into(),
            choices: Vec::new(),
            program: false,
        }
        .into(),
        Setting {
            key: LINE_SPACING_SETTING.into(),
            kind: ValueKind::Number,
            default: Value::Number(0.),
            description_key: "editor.settings.line_spacing".into(),
            choices: Vec::new(),
            program: false,
        }
        .into(),
    ];
    // What the window Project does with the files (`files`).
    contributions.extend(files::contributions());
    // What the providers of languages answer (`language`).
    contributions.extend(
        language::COMMANDS
            .iter()
            .map(|(id, title_key)| language_command(id, title_key, in_editor)),
    );
    for (key, default, description_key) in [
        (
            language::COMPLETE_WHILE_TYPING,
            true,
            "editor.settings.complete_while_typing",
        ),
        (
            language::FORMAT_ON_SAVE,
            false,
            "editor.settings.format_on_save",
        ),
    ] {
        contributions.push(
            Setting {
                key: key.into(),
                kind: ValueKind::Boolean,
                default: Value::Boolean(default),
                description_key: description_key.into(),
                choices: Vec::new(),
                program: false,
            }
            .into(),
        );
    }
    contributions.extend(language::windows::contributions());
    contributions.extend(parts::contributions());
    Manifest {
        id: PLUGIN.into(),
        name_key: "editor.plugin_name".into(),
        version: env!("CARGO_PKG_VERSION").into(),
        api_version: VERSION.into(),
        contributions,
        // The texts of the crate and of the parts: the keys of the plugin are in its section `[editor]`.
        strings: vec![StringResource {
            locale: "en".into(),
            toml: parts::with_strings(include_str!("../../locales/en.toml")),
        }],
        author: None,
        implementation: None,
        main: None,
        activation: Vec::new(),
        permissions: None,
    }
}

struct EditorCommands {
    files: Files,
    paths: Arc<ProjectPaths>,
    windows: LanguageWindows,
    editorconfigs: Arc<EditorConfigs>,
    asker: Asker,
}

impl EditorCommands {
    /// The file is read here, on a thread of the core; the tab is made on the main thread.
    async fn open_file(&self, command: &str, args: Vec<Argument>) -> Result<(), ApiError> {
        let (path, place) = arguments(args)?;
        let name = self.paths.name(&path)?;
        let asked = format!("command {command}");
        let to = match command {
            OPEN_IN_RIGHT_SPLIT => Where::RightSplit,
            _ => Where::Here,
        };
        if picture::opens_as_one(&name) {
            let file = self.paths.absolute(&name)?;
            let read = Some(disk::read_bytes(&file, &name)?);
            let opened = Box::new(viewer::Opened { name, file, read });
            let open = |answer| Request::Picture { opened, to, answer };
            return self.asker.ask(&asked, open).await;
        }
        let select = |answer| Request::Select {
            name: name.clone(),
            place,
            to,
            answer,
        };
        if self.asker.ask(&asked, select).await? {
            return Ok(());
        }
        let opened = match read(&self.paths, &self.editorconfigs, &name) {
            // The person says which encoding it is; an agent reads why it does not open (U57).
            Err(_) if !is_for_agent() && encodings::is_unknown(&self.paths, &name) => {
                let ask = |answer| Request::InWhichEncoding { name, answer };
                return self.asker.ask(&asked, ask).await;
            }
            opened => opened?,
        };
        let open = |answer| Request::Open {
            opened: Box::new(opened),
            place,
            to,
            answer,
        };
        self.asker.ask(&asked, open).await
    }
}

/// The file of a tab, read now: not on the thread that draws (AR-4).
pub(crate) fn read(
    paths: &ProjectPaths,
    configs: &EditorConfigs,
    name: &str,
) -> Result<Opened, ApiError> {
    let file = paths.absolute(name)?;
    let properties = configs.properties(&file);
    let mut wanted = paths.encoding_of(name);
    // `latin1` of `.editorconfig` is the one that the bytes do not say.
    wanted.of_the_file = wanted.of_the_file.or(properties.charset);
    let read = disk::read(&file, name, wanted)?;
    let indents = indents::Said {
        properties,
        detected: indents::detect(&read.file.text, DEFAULT_INDENTATION.size),
    };
    Ok(Opened {
        name: name.to_owned(),
        indents,
        end_of_line: properties.end_of_line,
        file,
        read,
    })
}

/// The path and the place of [`OPEN_FILE`].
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
                OPEN_FILE | OPEN_IN_RIGHT_SPLIT => self.open_file(&command, args).await,
                code_style::TAKE => code_style::take(&self.files.settings, &args).await,
                toggle if language::windows::is_command(toggle) => self.windows.toggle(toggle),
                in_window if is_in_the_window(in_window) => {
                    let asked = format!("command {command}");
                    let run = |answer| Request::Command {
                        command: command.clone(),
                        args,
                        answer,
                    };
                    self.asker.ask(&asked, run).await
                }
                of_files => match self.files.run(of_files, &args).await {
                    Some(Ok(Some(made))) => {
                        let made = vec![Argument::new(PATH, made)];
                        self.open_file(OPEN_FILE, made).await
                    }
                    Some(done) => done.map(drop),
                    None => Err(unexpected(&command)),
                },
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

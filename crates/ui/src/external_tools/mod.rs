//! External Tools (R32, RN-113, UI-185, docs/decisions/0202): programs of the person as commands. [`file`] is what the file
//! says; the plugin `external-tools` of the core has a command and an item of the menus for each tool, and is made again
//! whenever the file changes: the names of its commands are the ones of the person.
//!
//! A tool runs in a tab of the terminal, which refuses it in a project that is not trusted. The arguments go to the program
//! as they are, without a shell: a selected text is never a command. Only a person runs a tool
//! ([`webcyclone_core::is_for_a_person`]).

pub mod file;

#[cfg(test)]
mod tests;

use std::{
    fmt::Write as _,
    fs, io,
    path::{Path, PathBuf},
    sync::Arc,
    time::SystemTime,
};

use webcyclone_core::{
    ErrorCode, Paths, Registry, Runtime, TrustLevel, WATCH_INTERVAL,
    api::{
        BoxFuture, Handlers, Host, Plugin, VERSION,
        command_handler::CommandHandler,
        commands::{Argument, Command, Parameter},
        diagnostics::Severity,
        documents::ActiveEditor,
        errors::ApiError,
        manifest::{Contribution, Manifest, StringResource},
        menus::{Menu, MenuItem},
        notifications::Notification,
        processes::ProcessCommand,
        values::{Value, ValueKind},
    },
    write_whole, writes,
};

use crate::{editor::text, messages::Messages, projects, window::State};
use file::{FILE, NEW_FILE, PROJECT, Part, Tool, Tools, parts};

pub const PLUGIN: &str = "external-tools";
/// Opens the file; a command of the editor, which is there without a tool too.
pub const EDIT: &str = "editor.edit-external-tools";
/// `external-tools.run-prettier-check`.
const RUN: &str = webcyclone_core::EXTERNAL_TOOL;
const NO_FILE: &str = "external-tools.no-file";
/// The row of the window Project.
const ELEMENT: &str = "element";
const PROJECT_WINDOW: &str = "project-tree.project";
/// The group of the tools in the menus: after everything else.
const GROUP: i32 = 900;

/// What the tools of a project need.
pub struct Desk {
    pub registry: Registry,
    pub host: Host,
    pub messages: Messages,
    /// Where the files of the person are; without them there are no tools.
    pub directory: Option<PathBuf>,
}

/// The tools of the file are commands from now on, for as long as the project is open: its runtime ends the task.
pub fn start(desk: Desk, runtime: &Arc<dyn Runtime>) {
    let Some(path) = desk
        .directory
        .as_ref()
        .map(|directory| directory.join(FILE))
    else {
        return;
    };
    let timers = runtime.clone();
    let (registry, host, messages) = (desk.registry, desk.host, desk.messages);
    runtime.spawn(Box::pin(async move {
        let mut seen = None;
        let mut said = Vec::new();
        loop {
            let metadata = fs::metadata(&path).ok();
            let now: Option<(u64, Option<SystemTime>)> =
                metadata.map(|it| (it.len(), it.modified().ok()));
            if now != seen {
                seen = now;
                let read = read(&path);
                messages.withdraw(std::mem::take(&mut said));
                said.clone_from(&read.errors);
                said.extend(register(&registry, &host, read.tools).err());
                messages.not_used(said.clone());
            }
            timers.timer(WATCH_INTERVAL).await;
        }
    }));
}

fn read(path: &Path) -> Tools {
    let name = path.display().to_string();
    match fs::read_to_string(path) {
        Ok(text) => file::parse(&text, &name),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Tools::default(),
        Err(error) => Tools {
            errors: vec![ErrorCode::SettingsUnreadableFile.error(
                format!("file {name}"),
                format!("cannot read the file: {error}"),
                "a file of text in UTF-8",
                "allow to read the file, or correct it",
            )],
            ..Tools::default()
        },
    }
}

/// The plugin with these tools in the place of the one there was.
fn register(registry: &Registry, host: &Host, tools: Vec<Tool>) -> Result<(), ApiError> {
    // There is none before the first tool.
    let _ = registry.unregister(PLUGIN);
    if tools.is_empty() {
        return Ok(());
    }
    let host = registry.host_of(host, PLUGIN);
    registry
        .register(plugin(tools, host), TrustLevel::BuiltIn)
        .map(drop)
}

fn plugin(tools: Vec<Tool>, host: Host) -> Plugin {
    let mut strings = format!(
        "name = \"External Tools\"\nno-file = {}\n\n[run]\n",
        quoted(&rust_i18n::t!("external_tools.no_file"))
    );
    for Tool { id, name, .. } in &tools {
        let _ = writeln!(strings, "{id} = {}", quoted(name));
    }
    let manifest = Manifest {
        id: PLUGIN.into(),
        name_key: "name".into(),
        version: "0.1.0".into(),
        api_version: VERSION.into(),
        contributions: contributions(&tools),
        strings: vec![StringResource {
            locale: "en".into(),
            toml: strings,
        }],
        author: None,
        implementation: None,
        main: None,
        activation: Vec::new(),
        permissions: None,
    };
    let handlers = Handlers {
        command_handler: Some(Arc::new(Runner { tools, host })),
        ..Handlers::default()
    };
    Plugin { manifest, handlers }
}

fn contributions(tools: &[Tool]) -> Vec<Contribution> {
    let mut contributions = vec![
        Notification {
            id: NO_FILE.into(),
            severity: Severity::Information,
            text_key: "no-file".into(),
            actions: Vec::new(),
        }
        .into(),
    ];
    for (order, tool) in tools.iter().enumerate() {
        let command = format!("{RUN}{}", tool.id);
        let row = Parameter {
            name: ELEMENT.into(),
            kind: ValueKind::Text,
            required: false,
        };
        let of_the_text = Some(Menu::Editor);
        let of_the_tree = Menu::ToolWindow(PROJECT_WINDOW.into());
        // What is not about a file has no place in the menu of one.
        let of_the_tree = tool.needs_a_file().then_some(of_the_tree);
        for menu in of_the_text.into_iter().chain(of_the_tree) {
            let item = MenuItem {
                command: command.clone(),
                menu,
                group: GROUP,
                order: i32::try_from(order).unwrap_or(i32::MAX),
            };
            contributions.push(item.into());
        }
        contributions.push(
            Command {
                id: command,
                title_key: format!("run.{}", tool.id),
                condition: None,
                parameters: vec![row],
            }
            .into(),
        );
    }
    contributions
}

/// A text as a string of TOML.
fn quoted(text: &str) -> String {
    toml::Value::String(text.to_owned()).to_string()
}

/// The file a tool is about.
struct About {
    /// The whole path, and the one from the root of the project where it is in it.
    path: String,
    relative: String,
    selected: String,
    /// From one, as programs count them.
    line: u32,
    column: u32,
}

impl About {
    fn of(root: &str, name: &str, editor: Option<(&ActiveEditor, &str)>) -> Self {
        let is_whole = name.starts_with('/');
        let path = match is_whole {
            true => name.to_owned(),
            false => format!("{}/{name}", root.trim_end_matches('/')),
        };
        let (selected, line, column) = match editor {
            Some((editor, all)) => {
                let range = editor.selection;
                let (start, end) = (text::offset(all, range.start), text::offset(all, range.end));
                let selected = all.get(start..end).unwrap_or_default().to_owned();
                (selected, editor.caret.line + 1, editor.caret.character + 1)
            }
            None => (String::new(), 1, 1),
        };
        Self {
            path,
            relative: name.to_owned(),
            selected,
            line,
            column,
        }
    }

    fn value(&self, name: &str) -> String {
        let (directory, file) = self.path.rsplit_once('/').unwrap_or(("", &self.path));
        // `.gitignore` has no extension.
        let (stem, extension) = match file.rsplit_once('.') {
            Some((stem, extension)) if !stem.is_empty() => (stem, extension),
            _ => (file, ""),
        };
        match name {
            "FilePath" => self.path.clone(),
            "FileRelativePath" => self.relative.clone(),
            "FileDir" => directory.to_owned(),
            "FileName" => file.to_owned(),
            "FileNameWithoutExtension" => stem.to_owned(),
            "FileExt" => extension.to_owned(),
            "SelectedText" => self.selected.clone(),
            "LineNumber" => self.line.to_string(),
            "ColumnNumber" => self.column.to_string(),
            _ => String::new(),
        }
    }
}

/// A text with its macros put in; what is put in is not looked through again.
fn filled(text: &str, root: &str, about: Option<&About>) -> String {
    let parts = parts(text).into_iter().map(|part| match part {
        Part::Text(text) => text.to_owned(),
        Part::Macro(PROJECT) => root.to_owned(),
        Part::Macro(name) => about.map(|about| about.value(name)).unwrap_or_default(),
    });
    parts.collect()
}

/// The file in front, with its selection and its caret; `None`: there is no text in front.
fn in_front(host: &Host, root: &str) -> Option<About> {
    let documents = &host.documents;
    documents.active().map(|editor| {
        let all = documents.text(editor.path.clone());
        let all = all.map(|all| all.text).unwrap_or_default();
        About::of(root, &editor.path, Some((&editor, &all)))
    })
}

/// What the macros of a run stand for (RN-19, docs/decisions/0201): the file in front as it was then.
pub struct Filling {
    root: String,
    about: Option<About>,
}

impl Filling {
    pub async fn of(host: &Host) -> Self {
        let root = host.project.root().await;
        let about = in_front(host, &root);
        Self { root, about }
    }

    /// A text with its macros put in. What is none of them stays.
    pub fn put_into(&self, text: &str) -> String {
        file::with_known(text, |name| match name {
            PROJECT => self.root.clone(),
            name => {
                let about = self.about.as_ref();
                about.map(|about| about.value(name)).unwrap_or_default()
            }
        })
    }
}

/// The command that opens the file, for the part `menu` of the editors.
pub fn command_to_edit() -> Contribution {
    let command = Command {
        id: EDIT.into(),
        title_key: "editor.menu.commands.edit_external_tools".into(),
        condition: None,
        parameters: Vec::new(),
    };
    command.into()
}

struct Runner {
    tools: Vec<Tool>,
    host: Host,
}

impl Runner {
    async fn run_a_tool(&self, tool: &Tool, args: &[Argument]) -> Result<(), ApiError> {
        let root = self.host.project.root().await;
        let documents = &self.host.documents;
        // The program reads the disk, and the person sees the documents.
        let open = documents.open_documents().into_iter();
        documents
            .save(open.map(|document| document.path).collect())
            .await?;
        let row = args.iter().find(|argument| argument.name == ELEMENT);
        let about = match row.map(|row| &row.value) {
            Some(Value::Text(row)) => Some(About::of(&root, row, None)),
            _ => in_front(&self.host, &root),
        };
        if tool.needs_a_file() && about.is_none() {
            return self.host.notifications.show(NO_FILE.into(), Vec::new());
        }
        let filled = |text: &String| filled(text, &root, about.as_ref());
        let command = ProcessCommand {
            program: tool.program.clone(),
            arguments: tool.arguments.iter().map(filled).collect(),
            directory: tool.directory.as_ref().map(filled),
            environment: Vec::new(),
            argv0: None,
            terminal: None,
        };
        let terminals = &self.host.terminals;
        terminals.run(tool.name.clone(), command).await.map(drop)
    }
}

impl CommandHandler for Runner {
    fn run(&self, command: String, args: Vec<Argument>) -> BoxFuture<'_, Result<(), ApiError>> {
        Box::pin(async move {
            let id = command.strip_prefix(RUN).unwrap_or_default();
            match self.tools.iter().find(|tool| tool.id == id) {
                Some(tool) => self.run_a_tool(tool, &args).await,
                // The core knows the commands of the manifest only.
                None => Ok(()),
            }
        })
    }
}

/// Edit External Tools: the file opens as the one of the settings does; a new one says how to write a tool.
pub fn edit(s: &State) -> Result<(), ApiError> {
    let Some(project) = &s.project else {
        return Ok(());
    };
    let directory = project.user.as_ref().map(Paths::config_dir);
    let Some(path) = directory.map(|directory| directory.join(FILE)) else {
        return Err(ErrorCode::SettingsNoFile.error(
            "the files of the user",
            "there is no place for the files of the user",
            "a home directory, or the variable WEBCYCLONE_CONFIG_DIR",
            "start the application with WEBCYCLONE_CONFIG_DIR set to a directory",
        ));
    };
    let (messages, root) = (project.messages.clone(), project.root.clone());
    let open = s.settings_window.open_file.clone();
    project.runtime.spawn(Box::pin(async move {
        let file = path.clone();
        let written = writes::write(
            &path,
            writes::Place::Data,
            writes::Kind::Whole,
            writes::Patience::Once,
            None,
            move || match file.exists() {
                true => Ok(()),
                false => write_whole(
                    &file,
                    &file.with_extension("toml.partial"),
                    NEW_FILE.as_bytes(),
                ),
            },
        );
        match written.await {
            Ok(()) => projects::aside(move || open(&path, Some(&root))),
            Err(error) => messages.command_failed(ErrorCode::SettingsUnwritableFile.error(
                format!("file {}", path.display()),
                format!("cannot write the file: {error}"),
                "a file that can be written",
                "allow to write the file and its directory",
            )),
        }
    }));
    Ok(())
}

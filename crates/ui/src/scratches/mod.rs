//! Scratch files (U47, docs/decisions/0193): a file in any language that belongs to no project. Every project shows the
//! same ones, and one lives until the person deletes it. The plugin `scratches` has the commands and the lists; the files
//! are of the program ([`files`]), so the plugins know them as every document and nobody asks before the first edit.
//!
//! New Scratch File is done by the window, which knows where the focus is: with a text selected in the editor the file
//! has that text and its language, as in WebStorm; else the person chooses a language.

pub mod files;

use std::{path::Path, sync::Arc};

use rune::Tx;
use webcyclone_core::{
    Calls, ErrorCode, LANGUAGES, Paths, ProjectPaths,
    api::{
        BoxFuture, Handlers, Host, Plugin, VERSION,
        command_handler::CommandHandler,
        commands::{Argument, Command, Parameter},
        dialogs::TextPrompt,
        errors::ApiError,
        icons::{ActionIcon, Icon},
        languages::Language,
        manifest::{Contribution, Manifest, StringResource},
        pick_list_handler::PickListHandler,
        pick_lists::{PickAnchor, PickItem, PickList},
        project::{ChangeKind, FileChange, ProjectEvent},
        search::CommandTarget,
        texts::{Label, Message},
        values::ValueKind,
    },
    documents::DocumentStore,
};
use webcyclone_view_api::MainThreadCommands;

use crate::{
    editor::{
        Editor,
        bookmarks::plugin::text_of,
        files::{self as project_files, Found},
        kinds::{foreign::Allow, types},
        plugin::{OPEN_FILE, PATH},
        requests::{Asker, Request},
    },
    shell::places::Focus,
    window::{Done, State},
};
use files::Directory;

pub const PLUGIN: &str = "scratches";

/// Makes a scratch file: of the selected text, or in the language the person chooses.
pub const NEW: &str = "scratches.new";
/// The list of the scratch files.
pub const SHOW: &str = "scratches.show";
/// These are about the scratch file the person is in (`path`: another one); elsewhere they ask which one.
pub const RENAME: &str = "scratches.rename";
pub const MOVE_TO_PROJECT: &str = "scratches.move-to-project";
pub const DELETE: &str = "scratches.delete";

/// What the lists and the fields run: makes a file in a language (`language`) with a text (`text`)…
pub const MAKE: &str = "scratches.make";
/// …gives a file (`path`) the name that was typed (`text`)…
pub const RENAME_AS: &str = "scratches.rename-as";
/// …and takes it to a path of the project (`text`).
pub const MOVE_AS: &str = "scratches.move-as";

/// The lists: the languages, and the files for what the context says.
pub const WHICH_LANGUAGE: &str = "scratches.languages";
pub const WHICH_FILE: &str = "scratches.files";
/// The fields.
pub const NEW_NAME: &str = "scratches.new-name";
pub const PLACE: &str = "scratches.place";

pub const LANGUAGE: &str = "language";
pub const TEXT: &str = "text";

/// What the plugin works with in its project.
pub struct Parts {
    pub host: Host,
    pub calls: Calls,
    pub paths: Arc<ProjectPaths>,
    /// Where the person is.
    pub store: DocumentStore,
    /// Asks the editors of the window.
    pub asker: Asker,
    /// The files of the person; without them there is no place for a scratch file.
    pub user: Option<Paths>,
    /// Asks the window for what it does.
    pub window: MainThreadCommands,
}

pub fn plugin(parts: Parts) -> Plugin {
    let handler = Arc::new(Handler(parts));
    Plugin {
        manifest: Manifest {
            id: PLUGIN.into(),
            name_key: "scratches.title".into(),
            version: env!("CARGO_PKG_VERSION").into(),
            api_version: VERSION.into(),
            contributions: contributions(),
            strings: vec![StringResource {
                locale: "en".into(),
                toml: include_str!("../../locales/scratches.en.toml").into(),
            }],
            implementation: None,
            main: None,
            activation: Vec::new(),
            permissions: None,
        },
        handlers: Handlers {
            command_handler: Some(handler.clone()),
            pick_list_handler: Some(handler),
            ..Handlers::default()
        },
    }
}

fn contributions() -> Vec<Contribution> {
    let command = |id: &str, title_key: &str, parameters: &[(&str, bool)]| {
        let parameters = parameters.iter().map(|&(name, required)| Parameter {
            name: name.into(),
            kind: ValueKind::Text,
            required,
        });
        Contribution::from(Command {
            id: id.into(),
            title_key: title_key.into(),
            condition: None,
            parameters: parameters.collect(),
        })
    };
    let list = |id: &str, title_key: &str| {
        Contribution::from(PickList {
            id: id.into(),
            title_key: title_key.into(),
            placeholder_key: Some(title_key.into()),
        })
    };
    let prompt = |id: &str, title_key: &str, runs: &str| {
        Contribution::from(TextPrompt {
            id: id.into(),
            title_key: title_key.into(),
            placeholder_key: None,
            command: runs.into(),
        })
    };
    let of_a_file: &[(&str, bool)] = &[(PATH, false)];
    let typed: &[(&str, bool)] = &[(TEXT, true), (PATH, true)];
    vec![
        command(NEW, "scratches.commands.new", &[]),
        command(SHOW, "scratches.commands.show", &[]),
        command(RENAME, "scratches.commands.rename", of_a_file),
        command(MOVE_TO_PROJECT, "scratches.commands.move", of_a_file),
        command(DELETE, "scratches.commands.delete", of_a_file),
        // Required parameters keep them out of Find Action.
        command(
            MAKE,
            "scratches.commands.new",
            &[(LANGUAGE, true), (TEXT, false)],
        ),
        command(RENAME_AS, "scratches.commands.rename", typed),
        command(MOVE_AS, "scratches.commands.move", typed),
        list(WHICH_LANGUAGE, "scratches.which_language"),
        list(WHICH_FILE, "scratches.title"),
        prompt(NEW_NAME, "scratches.new_name", RENAME_AS),
        prompt(PLACE, "scratches.place", MOVE_AS),
    ]
}

/// The person may edit the scratch files without the question about files that are not of the project (E22).
pub(crate) fn are_own(editor: &mut Editor, user: Option<&Paths>) {
    if let Some(user) = user {
        let any = Directory::of(user).file("any");
        let allowed = &mut editor.parts.kinds.allowed;
        allowed.allow(&any.to_string_lossy(), Allow::Directory);
    }
}

/// What the person selected in the editor in front, with its language; `None`: nothing, or they are in a tool window.
fn selected(s: &State) -> Option<(String, String)> {
    if matches!(s.shell.places.focus(), Focus::ToolWindow(_)) {
        return None;
    }
    let tab = s.editor.front()?;
    let carets = tab.edit.carets();
    let mut selections: Vec<_> = carets
        .iter()
        .map(|caret| caret.anchor.min(caret.focus)..caret.anchor.max(caret.focus))
        .filter(|selection| !selection.is_empty())
        .collect();
    selections.sort_by_key(|selection| selection.start);
    let texts: Vec<&str> = selections
        .into_iter()
        .map(|selection| &tab.edit.text[selection])
        .collect();
    (!texts.is_empty()).then(|| (tab.language.clone(), texts.join("\n")))
}

/// The command that the window does.
pub fn run(s: &mut State, command: &str, args: Vec<Argument>, _tx: &mut Tx) -> Done {
    if command != NEW {
        return Done::NotMine(args);
    }
    let selected = selected(s);
    let Some(project) = &s.project else {
        return Done::Did(Ok(()));
    };
    let host = &project.host;
    Done::Did(match selected {
        Some((language, text)) => host.commands.execute(
            MAKE.into(),
            vec![Argument::new(LANGUAGE, language), Argument::new(TEXT, text)],
        ),
        None => host
            .pick_lists
            .show(WHICH_LANGUAGE.into(), None, PickAnchor::Center),
    })
}

/// The extension of a file in a language: the first one the core or the plugin of the language names.
fn extension_of(language: &str, of_plugins: &[(Language, String)]) -> String {
    let known = match language {
        "typescript" => "ts",
        "typescriptreact" => "tsx",
        "javascript" => "js",
        "javascriptreact" => "jsx",
        "json" => "json",
        "jsonc" => "jsonc",
        "css" => "css",
        "scss" => "scss",
        "html" => "html",
        "markdown" => "md",
        other => {
            let mut of_plugins = of_plugins.iter().map(|(language, _)| language);
            let found = of_plugins.find(|language| language.id == other);
            let extension = found.and_then(|language| language.extensions.first());
            return extension.map_or_else(|| "txt".to_owned(), String::clone);
        }
    };
    known.to_owned()
}

struct Handler(Parts);

impl Handler {
    fn directory(&self, command: &str) -> Result<Directory, ApiError> {
        let user = self.0.user.as_ref().ok_or_else(|| {
            ErrorCode::ProjectNotFound.error(
                format!("command {command}"),
                "WebCyclone has no directory for the files of the user, so there is no place for a scratch file",
                "a home directory",
                "set HOME, or WEBCYCLONE_CONFIG_DIR, and start WebCyclone again",
            )
        })?;
        Ok(Directory::of(user))
    }

    /// The languages of the plugins with their names for a person.
    fn languages_of_plugins(&self) -> Vec<(Language, String)> {
        let registry = self.0.calls.registry();
        let languages = registry.all::<Language>().into_iter();
        let languages = languages.map(|entry| {
            let name = registry.text(entry.plugin.as_str(), &entry.value.name_key, "en");
            (entry.value.clone(), name)
        });
        languages.collect()
    }

    /// The scratch file that a command is about: the one of its argument, else the one the person is in. `None`: they
    /// are in none.
    fn meant(&self, directory: &Directory, args: &[Argument]) -> Option<Found> {
        let path = match text_of(args, PATH) {
            Some(path) => path.to_owned(),
            None => self.0.store.active()?.path,
        };
        let file = self.0.paths.absolute(&path).ok()?;
        let name = self.0.paths.name(&path).ok()?;
        let is_there = directory.has(&file) && file.is_file();
        is_there.then_some(Found {
            name,
            file,
            is_directory: false,
        })
    }

    async fn do_it(&self, command: &str, args: &[Argument]) -> Result<(), ApiError> {
        let host = &self.0.host;
        if command == SHOW {
            let list = WHICH_FILE.into();
            return host.pick_lists.show(list, None, PickAnchor::Center);
        }
        let directory = self.directory(command)?;
        if command == MAKE {
            let language = text_of(args, LANGUAGE).unwrap_or_default();
            let extension = extension_of(language, &self.languages_of_plugins());
            let text = text_of(args, TEXT).unwrap_or_default().to_owned();
            let made = directory.make(command, &extension, text).await?;
            return self.open(&made);
        }
        let Some(found) = self.meant(&directory, args) else {
            // The person says which one, and the command comes again with its path.
            let (list, then) = (WHICH_FILE.into(), Some(command.to_owned()));
            return match text_of(args, PATH) {
                None => host.pick_lists.show(list, then, PickAnchor::Center),
                Some(path) => Err(no_scratch(command, path)),
            };
        };
        let typed = text_of(args, TEXT).unwrap_or_default().trim();
        match command {
            RENAME => self.ask(NEW_NAME, last(&found.file), None, &found),
            MOVE_TO_PROJECT => self.ask(PLACE, last(&found.file), None, &found),
            DELETE => {
                let found = vec![found];
                let ask = |answer| Request::AskToDelete { found, answer };
                self.0.asker.ask(&format!("command {command}"), ask).await
            }
            RENAME_AS => self.rename(&directory, &found, typed).await,
            MOVE_AS => self.move_to_project(&directory, &found, typed).await,
            _ => Err(unexpected(command)),
        }
    }

    fn open(&self, file: &Path) -> Result<(), ApiError> {
        let path = Argument::new(PATH, file.to_string_lossy().into_owned());
        self.0.host.commands.execute(OPEN_FILE.into(), vec![path])
    }

    /// Asks for a name or a path; `wrong` says what was wrong with the one typed before.
    fn ask(
        &self,
        prompt: &str,
        initial: &str,
        wrong: Option<&str>,
        found: &Found,
    ) -> Result<(), ApiError> {
        let error = wrong.map(|key| Message {
            key: key.to_owned(),
            arguments: Vec::new(),
        });
        let of = vec![Argument::new(PATH, found.name.as_str())];
        let dialogs = &self.0.host.dialogs;
        dialogs.ask_text(prompt.into(), initial.to_owned(), error, of)
    }

    /// The new name says the language of the file, too, as the one of every file.
    async fn rename(
        &self,
        directory: &Directory,
        found: &Found,
        name: &str,
    ) -> Result<(), ApiError> {
        if name == last(&found.file) {
            return Ok(());
        }
        let is_a_name = !name.is_empty() && !name.starts_with('.') && !name.contains(['/', '\\']);
        if !is_a_name {
            return self.ask(NEW_NAME, name, Some("scratches.no_name"), found);
        }
        let to = directory.file(name);
        match directory.rename(RENAME_AS, &found.file, &to).await? {
            true => self.follow(found, &to.to_string_lossy()).await,
            false => self.ask(NEW_NAME, name, Some("scratches.is_taken"), found),
        }
    }

    /// The scratch file is a file of the project from now on.
    async fn move_to_project(
        &self,
        directory: &Directory,
        found: &Found,
        path: &str,
    ) -> Result<(), ApiError> {
        let wrong = |key| self.ask(PLACE, path, Some(key), found);
        let place = project_files::target(&self.0.paths, MOVE_AS, found, path);
        let (name, to) = match place {
            Ok(place) => place,
            Err(error) if error.code == ErrorCode::EditorExists.as_str() => {
                return wrong("scratches.is_taken");
            }
            Err(error) if error.code == ErrorCode::ProjectNotFound.as_str() => {
                return wrong("scratches.no_directory");
            }
            Err(_) => return wrong("scratches.not_in_the_project"),
        };
        if !directory.rename(MOVE_AS, &found.file, &to).await? {
            return wrong("scratches.is_taken");
        }
        self.follow(found, &name).await?;
        let came = FileChange {
            path: name,
            kind: ChangeKind::Created,
        };
        let event = ProjectEvent::FilesChanged(vec![came]);
        self.0.calls.project_event(event);
        Ok(())
    }

    /// The tab of the file has its new name, with its text and what is not saved.
    async fn follow(&self, found: &Found, to: &str) -> Result<(), ApiError> {
        let moved = |answer| Request::Moved {
            from: found.name.clone(),
            to: to.to_owned(),
            answer,
        };
        self.0.asker.ask("a scratch file", moved).await
    }

    /// The languages: the ones of the scratch files that are there first, as the last ones the person took.
    fn languages(&self) -> Vec<PickItem> {
        let of_plugins = self.languages_of_plugins();
        let built_in = LANGUAGES.map(|id| (id.to_owned(), types::title(id).to_owned()));
        let others = of_plugins
            .iter()
            .map(|(language, name)| (language.id.clone(), name.clone()));
        let mut languages: Vec<(String, String)> = built_in.into_iter().chain(others).collect();
        languages.sort_by_key(|(_, title)| title.to_lowercase());
        let scratches = match self.directory(NEW) {
            Ok(directory) => directory.all(),
            Err(_) => Vec::new(), // the command says why
        };
        let registry = self.0.calls.registry();
        let mut taken = Vec::new();
        for scratch in scratches {
            let language = registry.language_of(&scratch.name);
            if !taken.contains(&language) {
                taken.push(language);
            }
        }
        // Stable: the others stay in the order of their names.
        languages.sort_by_key(|(id, _)| {
            let place = taken.iter().position(|language| language == id);
            place.unwrap_or(taken.len())
        });
        let items = languages.into_iter().map(|(id, title)| PickItem {
            label: Label::Data(title),
            detail: None,
            icon: Some(Icon::File(format!("a.{}", extension_of(&id, &of_plugins)))),
            group_key: None,
            pinned: false,
            command: CommandTarget {
                command: MAKE.into(),
                arguments: vec![Argument::new(LANGUAGE, id)],
            },
        });
        items.collect()
    }

    /// The scratch files, for a command that asked which one; without it one opens, and a new one can be made.
    fn files(&self, then: Option<&str>) -> Result<Vec<PickItem>, ApiError> {
        let item = |label, detail, icon, command: &str, path: Option<String>| PickItem {
            label,
            detail,
            icon: Some(icon),
            group_key: None,
            pinned: path.is_none(),
            command: CommandTarget {
                command: command.into(),
                arguments: path
                    .into_iter()
                    .map(|path| Argument::new(PATH, path))
                    .collect(),
            },
        };
        let new = then.is_none().then(|| {
            let label = Label::Message(Message {
                key: "scratches.commands.new".into(),
                arguments: Vec::new(),
            });
            item(label, None, Icon::Action(ActionIcon::Add), NEW, None)
        });
        let all = self.directory(SHOW)?.all().into_iter().map(|scratch| {
            let path = scratch.file.to_string_lossy().into_owned();
            let icon = Icon::File(scratch.name.clone());
            let label = Label::Data(scratch.name);
            let runs = then.unwrap_or(OPEN_FILE);
            item(label, scratch.begins, icon, runs, Some(path))
        });
        Ok(new.into_iter().chain(all).collect())
    }
}

/// The name of a file without its directories.
fn last(file: &Path) -> &str {
    file.file_name()
        .and_then(|name| name.to_str())
        .unwrap_or_default()
}

fn no_scratch(command: &str, path: &str) -> ApiError {
    ErrorCode::ProjectNotFound.error(
        format!("command {command}, path {path}"),
        "there is no such scratch file",
        "the path of a scratch file",
        "choose one in Scratch Files…",
    )
}

fn unexpected(what: &str) -> ApiError {
    ApiError {
        code: "scratches.unexpected-call".into(),
        place: what.into(),
        message: "the plugin has no such command or list".into(),
        expected: "a command or a list of the manifest".into(),
        fix: "make the manifest and the handler agree".into(),
        source: None,
    }
}

impl CommandHandler for Handler {
    fn run(&self, command: String, args: Vec<Argument>) -> BoxFuture<'_, Result<(), ApiError>> {
        Box::pin(async move {
            match command.as_str() {
                NEW => self.0.window.run(command, args).await,
                other => self.do_it(other, &args).await,
            }
        })
    }
}

impl PickListHandler for Handler {
    fn items(
        &self,
        list: String,
        context: Option<String>,
    ) -> BoxFuture<'_, Result<Vec<PickItem>, ApiError>> {
        let items = match list.as_str() {
            WHICH_LANGUAGE => Ok(self.languages()),
            WHICH_FILE => self.files(context.as_deref()),
            _ => Err(unexpected(&list)),
        };
        Box::pin(std::future::ready(items))
    }
}

#[cfg(test)]
mod tests;

//! File and Code Templates (U32, UI-57, docs/decisions/0193): files of the person's own that a new file begins with, one
//! or several at once. The templates are files themselves ([`store`]), so they are edited in the editor, and their
//! variables are the names in capitals ([`fill`]).
//!
//! New File from Template asks which one, then for a name, then for every variable that only the person knows; then the
//! files are there, every one or none, and the first of them opens.

mod fill;
mod nest;
pub mod store;

use std::{path::Path, sync::Arc};

use webcyclone_core::{
    Calls, ErrorCode, Paths, ProjectPaths,
    api::{
        BoxFuture, Handlers, Host, Plugin, VERSION,
        command_handler::CommandHandler,
        commands::{Argument, Command, Parameter},
        dialogs::TextPrompt,
        documents::DocumentEdits,
        errors::ApiError,
        icons::{ActionIcon, Icon},
        manifest::{Contribution, Manifest, StringResource},
        menus::{Menu, MenuItem},
        pick_list_handler::PickListHandler,
        pick_lists::{PickAnchor, PickItem, PickList},
        positions,
        search::CommandTarget,
        text::{Range, TextEdit},
        texts::{Label, Message},
        values::{Value, ValueKind},
    },
    documents::DocumentStore,
};

use crate::editor::{
    Editor,
    bookmarks::plugin::text_of,
    completion::user,
    files::{Found, several::make_files},
    kinds::foreign::Allow,
    plugin::{OPEN_FILE, PATH},
    requests::{Asker, Request},
};
use fill::{Values, as_it_is, variables, with_includes};
use store::{Made, Store, Template};

pub const PLUGIN: &str = "file-templates";

/// Makes files of a template: in the directory of a row of the window Project (`element`), else in the one of the
/// document in front.
pub const NEW: &str = "file-templates.new-file";
/// The list of the files of the templates: one opens in the editor, and there New Template… is.
pub const SHOW: &str = "file-templates.show";
/// Makes a template of the document in front.
pub const SAVE_FILE: &str = "file-templates.save-file";
pub const NEW_TEMPLATE: &str = "file-templates.new-template";
/// Moves a file of a template (`path`) to the Trash; without it a list asks which one.
pub const DELETE: &str = "file-templates.delete";

/// What the lists and the fields run: asks for a name for a template (`template`, `directory`)…
pub const ASK_NAME: &str = "file-templates.ask-name";
/// …makes its files with what was typed (`text`): the name, or the value of `variable` when there is one…
pub const MAKE: &str = "file-templates.make";
/// …and makes a file of a template (`text`), with the text of a document (`path`) or empty.
pub const SAVE_AS: &str = "file-templates.save-as";

/// The lists.
pub const WHICH: &str = "file-templates.templates";
pub const WHICH_FILE: &str = "file-templates.files";
/// The fields.
pub const NAME: &str = "file-templates.name";
pub const VALUE: &str = "file-templates.value";
pub const TEMPLATE_NAME: &str = "file-templates.template-name";

const ELEMENT: &str = "element";
const TEMPLATE: &str = "template";
const DIRECTORY: &str = "directory";
const TEXT: &str = "text";
/// The name that was typed, the variable that is asked for and the ones that were (`TICKET=WC-1`).
const TYPED: &str = "typed";
const VARIABLE: &str = "variable";
const VALUES: &str = "values";

/// The window Project and its menu: the item is the last one of New ▸, after the kinds of files of the window.
const PROJECT: &str = "project-tree.project";
const NEW_GROUP: i32 = 4;

/// What the plugin works with in its project.
pub struct Parts {
    pub host: Host,
    pub calls: Calls,
    pub paths: Arc<ProjectPaths>,
    /// Where the person is.
    pub store: DocumentStore,
    /// Asks the editors of the window.
    pub asker: Asker,
    /// The files of the person; without them there are only the templates of the project.
    pub user: Option<Paths>,
}

pub fn plugin(parts: Parts) -> Plugin {
    let templates = Store::new(parts.user.as_ref(), parts.paths.root());
    let handler = Arc::new(Handler { parts, templates });
    Plugin {
        manifest: Manifest {
            id: PLUGIN.into(),
            name_key: "file_templates.title".into(),
            version: env!("CARGO_PKG_VERSION").into(),
            api_version: VERSION.into(),
            contributions: contributions(),
            strings: vec![StringResource {
                locale: "en".into(),
                toml: include_str!("../../locales/file_templates.en.toml").into(),
            }],
            author: None,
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
    let text = |name: &str, required| Parameter {
        name: name.into(),
        kind: ValueKind::Text,
        required,
    };
    let command = |id: &str, title_key: &str, parameters: Vec<Parameter>| {
        Contribution::from(Command {
            id: id.into(),
            title_key: title_key.into(),
            condition: None,
            parameters,
        })
    };
    let list = |id: &str, title_key: &str| {
        Contribution::from(PickList {
            id: id.into(),
            title_key: title_key.into(),
            placeholder_key: Some(title_key.into()),
        })
    };
    let prompt = |id: &str, title_key: &str, placeholder: Option<&str>, runs: &str| {
        Contribution::from(TextPrompt {
            id: id.into(),
            title_key: title_key.into(),
            placeholder_key: placeholder.map(str::to_owned),
            command: runs.into(),
        })
    };
    let of_a_template = || vec![text(TEMPLATE, true), text(DIRECTORY, true)];
    let mut to_make = vec![text(TEXT, true)];
    to_make.extend(of_a_template());
    to_make.extend([text(TYPED, false), text(VARIABLE, false)]);
    to_make.push(Parameter {
        name: VALUES.into(),
        kind: ValueKind::Texts,
        required: false,
    });
    vec![
        command(
            NEW,
            "file_templates.commands.new_file",
            vec![text(ELEMENT, false)],
        ),
        command(SHOW, "file_templates.commands.show", Vec::new()),
        command(SAVE_FILE, "file_templates.commands.save_file", Vec::new()),
        command(
            NEW_TEMPLATE,
            "file_templates.commands.new_template",
            Vec::new(),
        ),
        command(
            DELETE,
            "file_templates.commands.delete",
            vec![text(PATH, false)],
        ),
        // Required parameters keep them out of Find Action.
        command(
            ASK_NAME,
            "file_templates.commands.new_file",
            of_a_template(),
        ),
        command(MAKE, "file_templates.commands.new_file", to_make),
        command(
            SAVE_AS,
            "file_templates.commands.save_file",
            vec![text(TEXT, true), text(PATH, false)],
        ),
        list(WHICH, "file_templates.which"),
        list(WHICH_FILE, "file_templates.title"),
        prompt(
            NAME,
            "file_templates.name",
            Some("file_templates.name_placeholder"),
            MAKE,
        ),
        prompt(VALUE, "file_templates.value", None, MAKE),
        prompt(
            TEMPLATE_NAME,
            "file_templates.template_name",
            Some("file_templates.template_name_placeholder"),
            SAVE_AS,
        ),
        MenuItem {
            command: NEW.into(),
            menu: Menu::ToolWindow(PROJECT.into()),
            group: NEW_GROUP,
            order: 5,
        }
        .into(),
    ]
}

/// The person may edit their templates without the question about files that are not of the project (E22).
pub(crate) fn are_own(editor: &mut Editor, user: Option<&Paths>) {
    if let Some(user) = user {
        let any = store::of_the_person(user).join("any");
        let allowed = &mut editor.parts.kinds.allowed;
        allowed.allow(&any.to_string_lossy(), Allow::Directory);
    }
}

fn message(key: &str) -> Message {
    Message::new(key)
}

fn texts_of<'a>(args: &'a [Argument], name: &str) -> &'a [String] {
    let mut found = args.iter().filter(|argument| argument.name == name);
    match found.next().map(|argument| &argument.value) {
        Some(Value::Texts(texts)) => texts,
        _ => &[],
    }
}

/// The path of a file from the directory the person chose: names joined with `/`, none of them `.` or `..`.
fn is_a_path(path: &str) -> bool {
    let is_name =
        |name: &str| !name.trim().is_empty() && name != "." && name != ".." && !name.contains('\\');
    path.split('/').all(is_name)
}

fn joined(directory: &str, path: &str) -> String {
    match directory {
        "" => path.to_owned(),
        directory => format!("{directory}/{path}"),
    }
}

struct Handler {
    parts: Parts,
    templates: Store,
}

/// What the person chose and typed so far.
struct Chosen<'a> {
    template: &'a str,
    directory: &'a str,
    typed: &'a str,
    values: Vec<String>,
}

impl Handler {
    /// The directory of a row of the window Project, else of the document in front; the root for what is not in the
    /// project.
    fn directory(&self, element: Option<&str>) -> String {
        let paths = &self.parts.paths;
        let path = match element {
            Some(element) => element.to_owned(),
            None => self
                .parts
                .store
                .active()
                .map_or_else(String::new, |document| document.path),
        };
        let Ok(name) = paths.name(&path) else {
            return String::new();
        };
        if Path::new(&name).is_absolute() {
            return String::new();
        }
        match paths.absolute(&name).is_ok_and(|file| file.is_dir()) {
            true => name,
            false => name
                .rsplit_once('/')
                .map_or_else(String::new, |(directory, _)| directory.to_owned()),
        }
    }

    async fn do_it(&self, command: &str, args: &[Argument]) -> Result<(), ApiError> {
        let host = &self.parts.host;
        let typed = text_of(args, TEXT).unwrap_or_default().trim();
        let show = |list: &str, context| {
            let list = list.to_owned();
            host.pick_lists.show(list, context, PickAnchor::Center)
        };
        match command {
            NEW => show(WHICH, Some(self.directory(text_of(args, ELEMENT)))),
            SHOW => show(WHICH_FILE, None),
            NEW_TEMPLATE => self.ask_for_a_template("", None, None),
            SAVE_FILE => {
                let document = self.parts.store.active();
                let document = document.ok_or_else(|| nothing_is_open(command))?;
                let name = document.path.rsplit('/').next().unwrap_or_default();
                self.ask_for_a_template(name, None, Some(&document.path))
            }
            SAVE_AS => self.save(typed, text_of(args, PATH)).await,
            DELETE => match text_of(args, PATH) {
                Some(path) => self.delete(path).await,
                None => show(WHICH_FILE, Some(command.to_owned())),
            },
            ASK_NAME => {
                let chosen = Chosen {
                    template: text_of(args, TEMPLATE).unwrap_or_default(),
                    directory: text_of(args, DIRECTORY).unwrap_or_default(),
                    typed: "",
                    values: Vec::new(),
                };
                self.ask(NAME, "", None, &chosen, None)
            }
            MAKE => self.make(typed, args).await,
            _ => Err(unexpected(command)),
        }
    }

    /// Asks for the name of the files or for the value of a variable.
    fn ask(
        &self,
        prompt: &str,
        initial: &str,
        says: Option<Message>,
        chosen: &Chosen<'_>,
        variable: Option<&str>,
    ) -> Result<(), ApiError> {
        let mut args = vec![
            Argument::new(TEMPLATE, chosen.template),
            Argument::new(DIRECTORY, chosen.directory),
        ];
        if let Some(variable) = variable {
            args.push(Argument::new(TYPED, chosen.typed));
            args.push(Argument::new(VARIABLE, variable));
            args.push(Argument::new(VALUES, chosen.values.clone()));
        }
        let dialogs = &self.parts.host.dialogs;
        dialogs.ask_text(prompt.into(), initial.to_owned(), says, args)
    }

    /// The name is typed, or the value of a variable: the next variable nobody knows is asked for, and with the last
    /// one the files are made.
    async fn make(&self, text: &str, args: &[Argument]) -> Result<(), ApiError> {
        let mut chosen = Chosen {
            template: text_of(args, TEMPLATE).unwrap_or_default(),
            directory: text_of(args, DIRECTORY).unwrap_or_default(),
            typed: text,
            values: texts_of(args, VALUES).to_vec(),
        };
        if let Some(variable) = text_of(args, VARIABLE) {
            chosen.typed = text_of(args, TYPED).unwrap_or_default();
            chosen.values.push(format!("{variable}={text}"));
        }
        let name_again = |says| self.ask(NAME, chosen.typed, Some(says), &chosen, None);
        if !is_a_path(chosen.typed) {
            return name_again(message("file_templates.no_name"));
        }
        let Some(template) = self.template(chosen.template, chosen.directory) else {
            return Err(no_template(MAKE, chosen.template));
        };
        let files = self.texts(&template)?;
        let (above, name) = chosen.typed.rsplit_once('/').unwrap_or(("", chosen.typed));
        // The person may type the whole name of the only file.
        let name = match &template.files[..] {
            [only] => {
                let extension = only.makes.strip_prefix("${NAME}");
                let bare = extension.and_then(|extension| name.strip_suffix(extension));
                bare.filter(|bare| !bare.is_empty()).unwrap_or(name)
            }
            _ => name,
        };
        let directory = match above {
            "" => chosen.directory.to_owned(),
            above => joined(chosen.directory, above),
        };
        let root = self.parts.paths.root();
        let project = root.file_name().unwrap_or_default().to_string_lossy();
        let mut values = Values::of(name, &directory, &project, &user::name(), &user::now());
        for value in &chosen.values {
            let (variable, value) = value.split_once('=').unwrap_or((value, ""));
            values.set(variable, value);
        }
        let mut all = files
            .iter()
            .flat_map(|(makes, text)| [makes.as_str(), text.as_str()])
            .flat_map(variables);
        if let Some(variable) = all.find(|variable| !values.has(variable)) {
            let says = message("file_templates.value_of").with("variable", variable);
            return self.ask(VALUE, "", Some(says), &chosen, Some(variable));
        }
        let mut made = Vec::new();
        let is_own = template.files.iter().all(|file| file.text.is_some());
        let of_its_name = directory.rsplit('/').next() == Some(&*values.fill("${NAME_KEBAB}"));
        for (makes, text) in &files {
            // In the directory of its name a part of NestJS needs no other one.
            let flat = makes.strip_prefix("${NAME_KEBAB}/");
            let makes = flat.filter(|_| is_own && of_its_name).unwrap_or(makes);
            let path = values.fill(makes);
            if !is_a_path(&path) {
                let says = message("file_templates.no_path").with("path", path);
                return name_again(says);
            }
            made.push((joined(&directory, &path), values.fill(text).into_bytes()));
        }
        let (paths, calls) = (&self.parts.paths, &self.parts.calls);
        match make_files(paths, calls, MAKE, made).await {
            Ok(names) => {
                if is_own {
                    self.wire(&template.name, &values, &names).await;
                }
                match names.first() {
                    Some(first) => self.open(first),
                    None => Ok(()),
                }
            }
            Err(error) if error.code == ErrorCode::EditorExists.as_str() => {
                name_again(message("file_templates.is_taken"))
            }
            Err(error) => Err(error),
        }
    }

    /// A template of the person, of the project, or of WebCyclone for the directory.
    fn template(&self, name: &str, directory: &str) -> Option<Template> {
        self.templates.find(name).or_else(|| {
            let mut own = self.own(directory).into_iter();
            own.find(|template| template.name == name)
        })
    }

    /// The templates of WebCyclone for a directory (L19).
    fn own(&self, directory: &str) -> Vec<Template> {
        let root = self.parts.paths.root();
        nest::templates(&root.join(directory), root)
    }

    /// A new class of NestJS becomes a part of the nearest module. What does not fit is left to the person: the files are
    /// there.
    async fn wire(&self, template: &str, values: &Values, made: &[String]) {
        let (pascal, kebab) = (values.fill("${NAME_PASCAL}"), values.fill("${NAME_KEBAB}"));
        let Some(part) = nest::part_of(template, &pascal, &kebab, made) else {
            return;
        };
        let Some(module) = nest::module_above(&part, made, self.parts.paths.root()) else {
            return;
        };
        let documents = &self.parts.host.documents;
        let Ok(text) = documents.read(module.clone()).await else {
            return;
        };
        let Some(edits) = nest::with_a_part(&text, &module, &part) else {
            return;
        };
        let place = |at: usize| positions::position(&text, at);
        let edits = edits.into_iter().map(|(range, new_text)| TextEdit {
            range: Range {
                start: place(range.start),
                end: place(range.end),
            },
            new_text,
        });
        let edits = DocumentEdits {
            path: module,
            version: None,
            edits: edits.collect(),
        };
        let _ = documents.apply(vec![edits]).await;
    }

    /// What the files of a template make: their paths and texts, with the includes and before the variables.
    fn texts(&self, template: &Template) -> Result<Vec<(String, String)>, ApiError> {
        let files = template.files.iter().map(|file| {
            let unreadable = |what: String| {
                ErrorCode::DocumentsUnreadable.error(
                    format!("command {MAKE}, path {}", file.file.display()),
                    what,
                    "a text in UTF-8, and the includes it names",
                    "change the file with File Templates…",
                )
            };
            if let Some(text) = file.text {
                return Ok((file.makes.clone(), text.to_owned()));
            }
            let text = store::read(&file.file)
                .map_err(|error| unreadable(format!("the template cannot be read: {error}")))?;
            let text = with_includes(&text, &|name| self.templates.include(name))
                .map_err(|name| unreadable(format!("the template names the include `{name}`, which is not in the directory `includes` or names itself")))?;
            Ok((file.makes.clone(), text))
        });
        files.collect()
    }

    fn open(&self, path: &str) -> Result<(), ApiError> {
        let path = Argument::new(PATH, path);
        let commands = &self.parts.host.commands;
        commands.execute(OPEN_FILE.into(), vec![path])
    }

    /// Asks what a new template is called; `of`: the document it is made of.
    fn ask_for_a_template(
        &self,
        initial: &str,
        wrong: Option<&str>,
        of: Option<&str>,
    ) -> Result<(), ApiError> {
        let of = of.map(|path| Argument::new(PATH, path));
        self.parts.host.dialogs.ask_text(
            TEMPLATE_NAME.into(),
            initial.to_owned(),
            wrong.map(message),
            of.into_iter().collect(),
        )
    }

    async fn save(&self, name: &str, of: Option<&str>) -> Result<(), ApiError> {
        let again = |wrong| self.ask_for_a_template(name, Some(wrong), of);
        if !is_a_path(name) || name.starts_with('.') {
            return again("file_templates.no_name");
        }
        let text = match of {
            // As the person sees it, saved or not.
            Some(path) => match self.parts.host.documents.text(path.to_owned()) {
                Some(document) => as_it_is(&document.text),
                None => return Err(nothing_is_open(SAVE_AS)),
            },
            None => String::new(),
        };
        match self.templates.make(SAVE_AS, name, text).await? {
            Made::File(file) => self.open(&file.to_string_lossy()),
            Made::IsTaken => again("file_templates.is_taken"),
        }
    }

    /// Only a template of the person: one of the project is a file of the project like any other.
    async fn delete(&self, path: &str) -> Result<(), ApiError> {
        let paths = &self.parts.paths;
        let file = paths.absolute(path)?;
        if !self.templates.is_of_the_person(&file) || !file.is_file() {
            return Err(no_template(DELETE, path));
        }
        let found = Found {
            name: paths.name(path)?,
            file,
            is_directory: false,
        };
        let found = vec![found];
        let ask = |answer| Request::AskToDelete { found, answer };
        self.parts
            .asker
            .ask("command file-templates.delete", ask)
            .await
    }

    fn templates(&self, directory: &str) -> Vec<PickItem> {
        let mut all = self.templates.all();
        // The ones of the person and of the project come first, also under the same name.
        let own = self.own(directory).into_iter();
        let own: Vec<Template> = own
            .filter(|own| all.iter().all(|template| template.name != own.name))
            .collect();
        all.extend(own);
        let all = all.into_iter().map(|template| {
            let makes: Vec<&str> = template.files.iter().map(|file| &*file.makes).collect();
            PickItem {
                detail: Some(makes.join(", ")),
                icon: Some(Icon::File(makes[0].to_owned())),
                group_key: None,
                pinned: false,
                command: CommandTarget {
                    command: ASK_NAME.into(),
                    arguments: vec![
                        Argument::new(TEMPLATE, template.name.as_str()),
                        Argument::new(DIRECTORY, directory),
                    ],
                },
                label: Label::Data(template.name),
            }
        });
        all.chain([new_template()]).collect()
    }

    /// The files of the templates, for a command that asked which one; without it one opens, and a new one can be made.
    fn files(&self, then: Option<&str>) -> Vec<PickItem> {
        let mut items = Vec::new();
        for template in self.templates.all() {
            if then == Some(DELETE) && template.is_of_the_project {
                continue;
            }
            for file in template.files {
                let path = file.file.to_string_lossy();
                items.push(PickItem {
                    label: Label::Data(template.name.clone()),
                    detail: Some(file.makes.clone()),
                    icon: Some(Icon::File(file.makes)),
                    group_key: None,
                    pinned: false,
                    command: CommandTarget {
                        command: then.unwrap_or(OPEN_FILE).into(),
                        arguments: vec![Argument::new(PATH, path.into_owned())],
                    },
                });
            }
        }
        if then.is_none() {
            items.push(new_template());
        }
        items
    }
}

/// The item New Template…
fn new_template() -> PickItem {
    PickItem {
        label: Label::Message(message("file_templates.commands.new_template")),
        detail: None,
        icon: Some(Icon::Action(ActionIcon::Add)),
        group_key: None,
        pinned: true,
        command: CommandTarget {
            command: NEW_TEMPLATE.into(),
            arguments: Vec::new(),
        },
    }
}

fn nothing_is_open(command: &str) -> ApiError {
    ErrorCode::DocumentsNotOpen.error(
        format!("command {command}"),
        "no document is open to make a template of",
        "an open document",
        "open a file with the command `editor.open-file` first",
    )
}

fn no_template(command: &str, name: &str) -> ApiError {
    ErrorCode::ProjectNotFound.error(
        format!("command {command}, template {name}"),
        "there is no such template of the person or of the project",
        "a template of the list",
        "choose one in File Templates…",
    )
}

fn unexpected(what: &str) -> ApiError {
    ApiError {
        code: "file-templates.unexpected-call".into(),
        place: what.into(),
        message: "the plugin has no such command or list".into(),
        expected: "a command or a list of the manifest".into(),
        fix: "make the manifest and the handler agree".into(),
        source: None,
    }
}

impl CommandHandler for Handler {
    fn run(&self, command: String, args: Vec<Argument>) -> BoxFuture<'_, Result<(), ApiError>> {
        Box::pin(async move { self.do_it(&command, &args).await })
    }
}

impl PickListHandler for Handler {
    fn items(
        &self,
        list: String,
        context: Option<String>,
    ) -> BoxFuture<'_, Result<Vec<PickItem>, ApiError>> {
        let items = match list.as_str() {
            WHICH => Ok(self.templates(context.as_deref().unwrap_or_default())),
            WHICH_FILE => Ok(self.files(context.as_deref())),
            _ => Err(unexpected(&list)),
        };
        Box::pin(std::future::ready(items))
    }
}

#[cfg(test)]
mod tests;

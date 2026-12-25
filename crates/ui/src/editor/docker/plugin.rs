//! The plugin `docker` (R31, R30, docs/decisions/0205): the language of a Dockerfile, the build of an image, the tool window
//! with the containers and what is done with them. What runs for long runs in a tab of the terminal, where a person sees and
//! ends it, and nothing runs in a project that they do not trust.

use std::sync::Arc;

use rust_i18n::t;
use webcyclone_core::{
    Calls, Registry, Runtime,
    api::{
        BoxFuture, Handlers, Host, Plugin, VERSION,
        command_handler::CommandHandler,
        commands::{Argument, Command, Parameter},
        dialogs::Confirmation,
        document_handler::DocumentHandler,
        documents::DocumentEvent,
        errors::ApiError,
        icons::{ActionIcon, Icon},
        listeners::DocumentListener,
        manifest::{Contribution, Manifest, StringResource},
        menus::{Menu, MenuItem},
        processes::{Process, ProcessCommand},
        settings::Setting,
        texts::MessageArgument,
        tool_window_handler::ToolWindowHandler,
        tool_windows::{
            ContentKind, Dock, FormContent, ListItem, TablePage, TableSort, ToolWindow,
            ToolWindowEvent, TreeNode, WindowAction,
        },
        values::ValueKind,
    },
};

use super::{
    cli,
    follow::Parts,
    language::{self, DOCKERFILE, DockerfileRules},
    things::{NOTE, Thing},
};
use crate::editor::{bookmarks::plugin::text_of, language::simple::Simple, plugin::SAVE_ALL};

pub const PLUGIN: &str = "docker";
/// Builds the image of the Dockerfile in front, or of the one of the argument, up to a stage.
pub const BUILD_IMAGE: &str = "docker.build-image";
/// Starts the services of the file of Compose of the argument, or one of them.
pub const COMPOSE_UP: &str = "docker.compose-up";
/// The tool window.
pub const WINDOW: &str = "docker.window";
pub const TOGGLE_WINDOW: &str = "docker.toggle-window";
pub const REFRESH: &str = "docker.refresh";
/// The menu of a row.
pub const START: &str = "docker.start";
pub const STOP: &str = "docker.stop";
pub const RESTART: &str = "docker.restart";
pub const SHOW_LOG: &str = "docker.show-log";
pub const OPEN_TERMINAL: &str = "docker.open-terminal";
pub const OPEN_IN_BROWSER: &str = "docker.open-in-browser";
pub const INSPECT: &str = "docker.inspect";
pub const COPY_NAME: &str = "docker.copy-name";
pub const DELETE: &str = "docker.delete";
/// What the question before it runs.
const DELETE_NOW: &str = "docker.delete-now";
const ASK_TO_DELETE: &str = "docker.ask-to-delete";

pub const FILE: &str = "file";
pub const STAGE: &str = "stage";
pub const SERVICE: &str = "service";
pub const ELEMENT: &str = "element";
const IN_A_DOCKERFILE: &str = "editor && editor-language == dockerfile";
const IN_WINDOW: &str = "tool-window == docker.window";

/// The menu of a row: with the keys of the titles and the group.
const MENU: [(&str, &str, i32); 10] = [
    (START, "editor.docker.commands.start", 10),
    (STOP, "editor.docker.commands.stop", 10),
    (RESTART, "editor.docker.commands.restart", 10),
    (SHOW_LOG, "editor.docker.commands.show_log", 20),
    (OPEN_TERMINAL, "editor.docker.commands.open_terminal", 20),
    (
        OPEN_IN_BROWSER,
        "editor.docker.commands.open_in_browser",
        20,
    ),
    (INSPECT, "editor.docker.commands.inspect", 20),
    (COPY_NAME, "editor.docker.commands.copy_name", 30),
    (DELETE, "editor.docker.commands.delete", 40),
    (REFRESH, "editor.docker.commands.refresh", 50),
];

/// What a terminal in a container starts: the better shell of the two that it may have.
const SHELL: &str = "command -v bash >/dev/null 2>&1 && exec bash || exec sh";

struct Handler {
    parts: Parts,
    calls: Calls,
    registry: Registry,
}

pub fn plugin(
    host: Host,
    registry: Registry,
    calls: Calls,
    runtime: &Arc<dyn Runtime>,
) -> (Plugin, Parts) {
    let rules = DockerfileRules::new(host.clone(), runtime.clone());
    let parts = Parts::new(host, runtime.clone());
    let handler = Arc::new(Handler {
        parts: parts.clone(),
        calls,
        registry,
    });
    let plugin = Plugin {
        manifest: Manifest {
            id: PLUGIN.into(),
            name_key: "editor.docker.title".into(),
            version: env!("CARGO_PKG_VERSION").into(),
            api_version: VERSION.into(),
            contributions: contributions(),
            strings: vec![StringResource {
                locale: "en".into(),
                toml: include_str!("../../../locales/editor/docker.en.toml").into(),
            }],
            implementation: None,
            main: None,
            activation: Vec::new(),
            permissions: None,
        },
        handlers: Handlers {
            command_handler: Some(handler.clone()),
            document_handler: Some(handler.clone()),
            tool_window_handler: Some(handler),
            language_handler: Some(Arc::new(Simple(rules))),
            ..Handlers::default()
        },
    };
    (plugin, parts)
}

fn contributions() -> Vec<Contribution> {
    let command = |id: &str, title: &str, condition: Option<&str>, names: &[(&str, bool)]| {
        let parameters = names.iter().map(|(name, required)| Parameter {
            name: (*name).into(),
            kind: ValueKind::Text,
            required: *required,
        });
        Contribution::from(Command {
            id: id.into(),
            title_key: title.into(),
            condition: condition.map(str::to_owned),
            parameters: parameters.collect(),
        })
    };
    let mut all: Vec<Contribution> = language::contributions().into();
    all.extend([
        command(
            BUILD_IMAGE,
            "editor.docker.commands.build_image",
            Some(IN_A_DOCKERFILE),
            &[(FILE, false), (STAGE, false)],
        ),
        // The marks of a file run it: a required parameter keeps it out of Find Action.
        command(
            COMPOSE_UP,
            "editor.docker.commands.compose_up",
            None,
            &[(FILE, true), (SERVICE, false)],
        ),
        command(
            TOGGLE_WINDOW,
            "editor.docker.commands.toggle_window",
            None,
            &[],
        ),
        command(
            DELETE_NOW,
            "editor.docker.commands.delete",
            None,
            &[(ELEMENT, true)],
        ),
        Confirmation {
            id: ASK_TO_DELETE.into(),
            title_key: "editor.docker.delete.title".into(),
            text_key: "editor.docker.delete.text".into(),
            confirm_key: "editor.docker.delete.confirm".into(),
            command: DELETE_NOW.into(),
        }
        .into(),
        Setting {
            key: cli::PATH.into(),
            kind: ValueKind::Text,
            default: "".into(),
            description_key: "editor.docker.settings.path".into(),
            choices: Vec::new(),
            program: true,
        }
        .into(),
        Process {
            id: cli::PROCESS.into(),
        }
        .into(),
        DocumentListener {
            languages: vec![DOCKERFILE.into()],
            selections: false,
        }
        .into(),
    ]);
    for (id, title, _) in MENU {
        // The service of a file of Compose has the same ones, without the window.
        let condition = (id == REFRESH).then_some(IN_WINDOW);
        all.push(command(id, title, condition, &[(ELEMENT, id != REFRESH)]));
    }
    all
}

/// The tool window and its menu: they come when a person asks for the window the first time.
fn window() -> Vec<Contribution> {
    let window = ToolWindow {
        id: WINDOW.into(),
        title_key: "editor.docker.title".into(),
        location: Dock::Bottom,
        icon: Some(Icon::Action(ActionIcon::Package)),
        toggle_command: TOGGLE_WINDOW.into(),
        content: ContentKind::Tree,
        open_at_start: false,
        actions: vec![WindowAction {
            command: REFRESH.into(),
            icon: Icon::Action(ActionIcon::Refresh),
        }],
    };
    let items = (0..).zip(MENU).map(|(order, (id, _, group))| {
        Contribution::from(MenuItem {
            command: id.into(),
            menu: Menu::ToolWindow(WINDOW.into()),
            group,
            order,
        })
    });
    std::iter::once(window.into()).chain(items).collect()
}

/// The name of the image of a file: the one of its directory, or of the project, in the letters that a name may have.
fn image_of(file: &str, project: &str) -> String {
    let directory = file.rsplit_once('/').map(|(directory, _)| directory);
    let name = directory.and_then(|directory| directory.rsplit('/').next());
    let name = name.filter(|name| !name.is_empty()).unwrap_or(project);
    let letters = name.to_lowercase();
    let letters = letters.chars().map(|letter| match letter {
        'a'..='z' | '0'..='9' | '.' | '_' | '-' => letter,
        _ => '-',
    });
    let name: String = letters.collect();
    match name.trim_matches(['.', '_', '-']) {
        "" => "image".to_owned(),
        name => name.to_owned(),
    }
}

/// `docker build` of a file, in the directory of the file.
fn build(file: &str, stage: Option<&str>, project: &str) -> Vec<String> {
    let directory = match file.rsplit_once('/') {
        Some(("", _)) => "/",
        Some((directory, _)) => directory,
        None => ".",
    };
    let mut arguments = vec!["build", "--file", file];
    if let Some(stage) = stage {
        arguments.extend(["--target", stage]);
    }
    let image = image_of(file, project);
    arguments.extend(["--tag", &image, directory]);
    arguments.into_iter().map(str::to_owned).collect()
}

/// What `docker` is asked to do with a thing; `None`: it cannot be done with it.
fn arguments_of(command: &str, thing: &Thing) -> Option<Vec<String>> {
    let words: Vec<&str> = match (command, thing) {
        (START, Thing::Container(id)) => vec!["start", id],
        (STOP, Thing::Container(id)) => vec!["stop", id],
        (RESTART, Thing::Container(id)) => vec!["restart", id],
        (START, Thing::Project(name)) => vec!["compose", "--project-name", name, "start"],
        (STOP, Thing::Project(name)) => vec!["compose", "--project-name", name, "stop"],
        (RESTART, Thing::Project(name)) => vec!["compose", "--project-name", name, "restart"],
        (DELETE_NOW, Thing::Container(id)) => vec!["rm", "--force", id],
        (DELETE_NOW, Thing::Project(name)) => vec!["compose", "--project-name", name, "down"],
        (DELETE_NOW, Thing::Image(id)) => vec!["image", "rm", id],
        (DELETE_NOW, Thing::Volume(name)) => vec!["volume", "rm", name],
        (DELETE_NOW, Thing::Network(name)) => vec!["network", "rm", name],
        (SHOW_LOG, Thing::Container(id)) => vec!["logs", "--follow", "--tail", "1000", id],
        (SHOW_LOG, Thing::Project(name)) => {
            let tail = ["logs", "--follow", "--tail", "1000"];
            ["compose", "--project-name", name]
                .into_iter()
                .chain(tail)
                .collect()
        }
        (OPEN_TERMINAL, Thing::Container(id)) => {
            vec!["exec", "--interactive", "--tty", id, "sh", "-c", SHELL]
        }
        (INSPECT, Thing::Container(id) | Thing::Image(id)) => vec!["inspect", id],
        (INSPECT, Thing::Volume(name)) => vec!["volume", "inspect", name],
        (INSPECT, Thing::Network(name)) => vec!["network", "inspect", name],
        _ => return None,
    };
    Some(words.into_iter().map(str::to_owned).collect())
}

impl Handler {
    fn host(&self) -> &Host {
        &self.parts.host
    }

    /// Runs `docker` in a tab of the terminal: the core refuses it in a project without trust.
    async fn in_a_tab(&self, title: String, arguments: Vec<String>) -> Result<(), ApiError> {
        let command = ProcessCommand::new(cli::program(self.host()), arguments);
        self.host().terminals.run(title, command).await.map(drop)
    }

    /// What is on the screen goes to the disk, where the program reads it.
    async fn save(&self) -> Result<(), ApiError> {
        match self.calls.run_command_by_person(SAVE_ALL, Vec::new()) {
            Ok(saved) => saved.await,
            Err(_) => Ok(()),
        }
    }

    async fn build(&self, args: &[Argument]) -> Result<(), ApiError> {
        let front = self.host().documents.active().map(|active| active.path);
        let Some(file) = text_of(args, FILE).map(str::to_owned).or(front) else {
            return Ok(());
        };
        self.save().await?;
        let root = self.host().project.root().await;
        let project = root.rsplit('/').next().unwrap_or_default();
        let arguments = build(&file, text_of(args, STAGE), project);
        self.in_a_tab(t!("editor.docker.build_tab").into_owned(), arguments)
            .await
    }

    async fn up(&self, args: &[Argument]) -> Result<(), ApiError> {
        let Some(file) = text_of(args, FILE) else {
            return Ok(());
        };
        self.save().await?;
        let words = ["compose", "--file", file, "up", "--detach"].into_iter();
        let words = words.chain(text_of(args, SERVICE)).map(str::to_owned);
        let title = t!("editor.docker.compose_tab").into_owned();
        self.in_a_tab(title, words.collect()).await?;
        self.parts.look();
        Ok(())
    }

    /// Does a command of the menu of a row.
    async fn with(&self, command: &str, thing: &Thing) -> Result<(), ApiError> {
        let name = thing.name(&self.parts.lock().things);
        match command {
            COPY_NAME => return self.host().clipboard.write_text(name).await,
            OPEN_IN_BROWSER => {
                let port = match thing {
                    Thing::Container(id) => {
                        let known = self.parts.lock();
                        let container = known.things.container(id);
                        container.and_then(|it| it.ports.first().copied())
                    }
                    _ => None,
                };
                let Some(port) = port else {
                    return Err(refused(&name, t!("editor.docker.no_port").into_owned()));
                };
                let page = format!("http://localhost:{port}");
                return self.host().system.open_url(page).await;
            }
            DELETE => {
                let texts = vec![MessageArgument {
                    name: "name".into(),
                    value: name,
                }];
                let args = vec![Argument::new(ELEMENT, thing.id())];
                let dialogs = &self.host().dialogs;
                return dialogs.confirm(ASK_TO_DELETE.into(), texts, args);
            }
            _ => {}
        }
        let Some(arguments) = arguments_of(command, thing) else {
            let reason = t!("editor.docker.not_for_it").into_owned();
            return Err(refused(&name, reason));
        };
        if [SHOW_LOG, OPEN_TERMINAL, INSPECT].contains(&command) {
            return self.in_a_tab(name, arguments).await;
        }
        if !self.host().project.is_trusted() {
            let reason = t!("editor.docker.not_trusted").into_owned();
            return Err(refused(&name, reason));
        }
        let arguments: Vec<&str> = arguments.iter().map(String::as_str).collect();
        let asked = cli::ask(self.host(), &self.parts.runtime, &arguments);
        let done = asked.await.map_err(|reason| refused(&name, reason));
        self.parts.read().await;
        done.map(drop)
    }

    /// Shows the window or hides it. The first time it is made.
    fn toggle(&self) -> Result<(), ApiError> {
        let windows = &self.host().tool_windows;
        if windows.toggle(WINDOW.into()).is_ok() {
            return Ok(());
        }
        for contribution in window() {
            self.registry.contribute(PLUGIN, contribution)?;
        }
        windows.toggle(WINDOW.into())
    }
}

impl CommandHandler for Handler {
    fn run(&self, command: String, args: Vec<Argument>) -> BoxFuture<'_, Result<(), ApiError>> {
        Box::pin(async move {
            match command.as_str() {
                BUILD_IMAGE => self.build(&args).await,
                COMPOSE_UP => self.up(&args).await,
                TOGGLE_WINDOW => self.toggle(),
                REFRESH => {
                    self.parts.look();
                    self.parts.read().await;
                    Ok(())
                }
                known if known == DELETE_NOW || MENU.iter().any(|(id, ..)| *id == known) => {
                    match text_of(&args, ELEMENT).and_then(Thing::of) {
                        Some(thing) => self.with(known, &thing).await,
                        // A row that is about nothing, such as Images.
                        None => Ok(()),
                    }
                }
                _ => Err(unexpected(&command, "the plugin has no such command")),
            }
        })
    }
}

impl ToolWindowHandler for Handler {
    fn tree_children(
        &self,
        window: String,
        parent: Option<String>,
    ) -> BoxFuture<'_, Result<Vec<TreeNode>, ApiError>> {
        if window != WINDOW {
            let refused = unexpected(&window, "the plugin has no such window");
            return Box::pin(std::future::ready(Err(refused)));
        }
        if parent.is_none() {
            self.parts.look();
        }
        let known = self.parts.lock();
        let nodes = match (&known.error, known.is_read) {
            (Some(reason), _) => vec![TreeNode::new(NOTE, reason.as_str())],
            (None, false) => vec![TreeNode::new(NOTE, t!("editor.docker.asking").into_owned())],
            (None, true) => known.things.nodes(parent.as_deref()),
        };
        Box::pin(std::future::ready(Ok(nodes)))
    }

    fn list_items(&self, window: String) -> BoxFuture<'_, Result<Vec<ListItem>, ApiError>> {
        Box::pin(std::future::ready(Err(not_a_tree(&window))))
    }

    fn text(&self, window: String) -> BoxFuture<'_, Result<String, ApiError>> {
        Box::pin(std::future::ready(Err(not_a_tree(&window))))
    }

    fn table_rows(
        &self,
        window: String,
        _sort: Option<TableSort>,
        _first: u32,
        _count: u32,
    ) -> BoxFuture<'_, Result<TablePage, ApiError>> {
        Box::pin(std::future::ready(Err(not_a_tree(&window))))
    }

    fn form(&self, window: String) -> BoxFuture<'_, Result<FormContent, ApiError>> {
        Box::pin(std::future::ready(Err(not_a_tree(&window))))
    }

    /// Enter and a double click show the log of a container.
    fn event(&self, _: String, event: ToolWindowEvent) -> BoxFuture<'_, Result<(), ApiError>> {
        let done = match event {
            ToolWindowEvent::Activated(id)
                if matches!(Thing::of(&id), Some(Thing::Container(_))) =>
            {
                let args = vec![Argument::new(ELEMENT, id)];
                self.host().commands.execute(SHOW_LOG.into(), args)
            }
            _ => Ok(()),
        };
        Box::pin(std::future::ready(done))
    }
}

impl DocumentHandler for Handler {
    fn event(&self, event: DocumentEvent) -> BoxFuture<'_, Result<(), ApiError>> {
        match event {
            DocumentEvent::Opened(document) => language::publish(self.host(), &document),
            DocumentEvent::Changed(change) => {
                let mut open = self.host().documents.open_documents().into_iter();
                if let Some(document) = open.find(|document| document.path == change.path) {
                    language::publish(self.host(), &document);
                }
            }
            DocumentEvent::Closed(path) => language::take_back(self.host(), &path),
            _ => {}
        }
        Box::pin(std::future::ready(Ok(())))
    }
}

fn not_a_tree(window: &str) -> ApiError {
    unexpected(window, "the window is a tree")
}

fn unexpected(what: &str, message: &str) -> ApiError {
    ApiError {
        code: "docker.unexpected-call".into(),
        place: what.into(),
        message: message.into(),
        expected: "a command or a window of the manifest".into(),
        fix: "make the manifest and the handler agree".into(),
        source: None,
    }
}

/// `docker` did not do it: why, in its own words.
fn refused(name: &str, reason: String) -> ApiError {
    ApiError {
        code: "docker.refused".into(),
        place: name.into(),
        message: reason,
        expected: "docker that runs and does what it is asked".into(),
        fix: "start Docker, or read what it says".into(),
        source: None,
    }
}

#[cfg(test)]
mod unit {
    use super::*;

    /// R31, RN-109: the image has the name of its directory in the letters that Docker takes; a stage is a target.
    #[test]
    fn r31_rn109_the_command_of_a_build() {
        let said = |file: &str, stage| build(file, stage, "My Shop").join(" ");
        assert_eq!(
            said("Dockerfile", None),
            "build --file Dockerfile --tag my-shop ."
        );
        assert_eq!(
            said("apps/API/Dockerfile.dev", Some("deps")),
            "build --file apps/API/Dockerfile.dev --target deps --tag api apps/API"
        );
        assert_eq!(
            said("/tmp/x/Dockerfile", None),
            "build --file /tmp/x/Dockerfile --tag x /tmp/x"
        );
        assert_eq!(image_of("Dockerfile", "Магазин"), "image");
    }

    /// R30, RN-107: what is done with each thing; what cannot be done with it is not asked of the program.
    #[test]
    fn r30_rn107_the_commands_of_the_things() {
        let said = |command, thing: Thing| {
            let arguments = arguments_of(command, &thing);
            arguments
                .map(|arguments| arguments.join(" "))
                .unwrap_or_default()
        };
        let container = || Thing::Container("a1".into());
        let project = || Thing::Project("shop".into());
        assert_eq!(said(START, container()), "start a1");
        assert_eq!(said(STOP, project()), "compose --project-name shop stop");
        assert_eq!(
            said(DELETE_NOW, project()),
            "compose --project-name shop down"
        );
        assert_eq!(said(DELETE_NOW, Thing::Volume("v".into())), "volume rm v");
        assert_eq!(said(SHOW_LOG, container()), "logs --follow --tail 1000 a1");
        assert_eq!(said(START, Thing::Image("i".into())), "");
        assert_eq!(said(OPEN_TERMINAL, project()), "");
    }
}

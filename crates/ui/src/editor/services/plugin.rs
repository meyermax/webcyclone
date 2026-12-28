//! The plugin `services` (R20, docs/decisions/0202): the tool window with its rows, its commands and their keys. The window of the
//! project does the commands ([`super::run`]): a start of a run saves the texts and shows a window.

use std::sync::Arc;

use webcyclone_core::{
    ELEMENT, ELEMENTS, Registry, TerminalService,
    api::{
        BoxFuture, Handlers, Host, Plugin, VERSION,
        command_handler::CommandHandler,
        commands::{Argument, Command, Parameter},
        errors::ApiError,
        icons::{ActionIcon, Icon},
        keymap::{KeyBinding, Platform},
        manifest::{Contribution, Manifest, StringResource},
        menus::{Menu, MenuItem},
        tool_window_handler::ToolWindowHandler,
        tool_windows::{
            ContentKind, Dock, FormContent, ListItem, TablePage, TableSort, ToolWindow,
            ToolWindowEvent, TreeNode, WindowAction,
        },
        values::ValueKind,
    },
};
use webcyclone_view_api::MainThreadCommands;

use super::rows::{Known, Row};
use crate::editor::{docker, runs};

/// Not `services`: the plugin of the languages has words of its own that begin so.
pub const PLUGIN: &str = "service-tree";
/// The tool window: it is there from the first time that a person asks for it.
pub const WINDOW: &str = "service-tree.window";
pub const TOGGLE_WINDOW: &str = "service-tree.toggle-window";
/// What is done with the selected rows.
pub const START: &str = "service-tree.start";
pub const DEBUG: &str = "service-tree.debug";
pub const STOP: &str = "service-tree.stop";
pub const RESTART: &str = "service-tree.restart";
/// The tab with the output of the selected row.
pub const SHOW: &str = "service-tree.show-output";
/// The run in Run/Debug Configurations.
pub const EDIT: &str = "service-tree.edit-configuration";

/// Where the commands work: [`WINDOW`] has the focus.
const IN_WINDOW: &str = "tool-window == service-tree.window";

/// The menu of the rows: the commands with their groups. The ones of Docker are of its own plugin.
const MENU: [(&str, i32); 11] = [
    (START, 10),
    (DEBUG, 10),
    (STOP, 10),
    (RESTART, 10),
    (SHOW, 20),
    (docker::plugin::OPEN_TERMINAL, 20),
    (docker::plugin::OPEN_IN_BROWSER, 20),
    (docker::plugin::INSPECT, 20),
    (EDIT, 30),
    (docker::plugin::COPY_NAME, 30),
    (docker::plugin::DELETE, 40),
];

const COMMANDS: [(&str, &str); 6] = [
    (START, "editor.services.commands.start"),
    (DEBUG, "editor.services.commands.debug"),
    (STOP, "editor.services.commands.stop"),
    (RESTART, "editor.services.commands.restart"),
    (SHOW, "editor.services.commands.show"),
    (EDIT, "editor.services.commands.edit"),
];

/// What the plugin and the window of its project share.
#[derive(Clone)]
pub struct Parts {
    pub host: Host,
    pub runs: runs::plugin::Parts,
    pub docker: docker::follow::Parts,
    /// What plugins run in the terminal.
    pub programs: TerminalService,
}

impl Parts {
    pub fn known(&self) -> Known {
        Known {
            list: self.runs.runs.lock().list.clone(),
            launches: self.runs.launches.lock().all().to_vec(),
            programs: self.programs.known().1,
        }
    }
}

struct Handler {
    parts: Parts,
    registry: Registry,
    main_thread: MainThreadCommands,
}

pub fn plugin(
    parts: Parts,
    registry: Registry,
    main_thread: MainThreadCommands,
) -> (Plugin, Parts) {
    let handler = Arc::new(Handler {
        parts: parts.clone(),
        registry,
        main_thread,
    });
    let plugin = Plugin {
        manifest: Manifest {
            id: PLUGIN.into(),
            name_key: "editor.services.title".into(),
            version: env!("CARGO_PKG_VERSION").into(),
            api_version: VERSION.into(),
            contributions: contributions(),
            strings: vec![StringResource {
                locale: "en".into(),
                toml: include_str!("../../../locales/editor/services.en.toml").into(),
            }],
            author: None,
            implementation: None,
            main: None,
            activation: Vec::new(),
            permissions: None,
        },
        handlers: Handlers {
            command_handler: Some(handler.clone()),
            tool_window_handler: Some(handler),
            ..Handlers::default()
        },
    };
    (plugin, parts)
}

/// Whether the window of the project does the command itself.
pub fn is_window_command(command: &str) -> bool {
    COMMANDS.iter().any(|(id, _)| *id == command)
}

/// Whether the menu of the window has a command for a row: what cannot be done with it is not there. `command`: any one that
/// the menu may have.
pub fn is_shown(command: &str, element: Option<&str>) -> bool {
    let row = element.and_then(Row::of);
    let is_of_docker = matches!(row, Some(Row::OfDocker(_)));
    match command {
        START | RESTART => !matches!(
            row,
            None | Some(Row::Docker | Row::Agents | Row::Programs | Row::Program(_))
        ),
        STOP => !matches!(row, None | Some(Row::Docker)),
        DEBUG => matches!(row, Some(Row::Run(_) | Row::Launch(_) | Row::Folder(_))),
        SHOW => matches!(
            row,
            Some(Row::Run(_) | Row::Launch(_) | Row::Program(_) | Row::OfDocker(_))
        ),
        EDIT => matches!(row, Some(Row::Run(_))),
        // The others in the menu are of Docker.
        _ => is_of_docker,
    }
}

fn contributions() -> Vec<Contribution> {
    let mut all = vec![
        Command {
            id: TOGGLE_WINDOW.into(),
            title_key: "editor.services.title".into(),
            condition: None,
            parameters: Vec::new(),
        }
        .into(),
    ];
    for (keys, platforms) in [
        ("cmd-8", vec![Platform::Macos]),
        ("alt-8", vec![Platform::Windows, Platform::Linux]),
    ] {
        let binding = KeyBinding {
            command: TOGGLE_WINDOW.into(),
            keys: keys.into(),
            platforms,
            context: None,
        };
        all.push(binding.into());
    }
    let parameter = |name: &str, kind| Parameter {
        name: name.into(),
        kind,
        required: false,
    };
    all.extend(COMMANDS.map(|(id, title)| {
        Contribution::from(Command {
            id: id.into(),
            title_key: title.into(),
            condition: Some(IN_WINDOW.into()),
            parameters: vec![
                parameter(ELEMENT, ValueKind::Text),
                parameter(ELEMENTS, ValueKind::Texts),
            ],
        })
    }));
    all
}

/// The tool window and its menu: they come when a person asks for the window the first time.
fn window() -> Vec<Contribution> {
    let action = |command: &str, icon| WindowAction {
        command: command.into(),
        icon: Icon::Action(icon),
    };
    let window = ToolWindow {
        id: WINDOW.into(),
        title_key: "editor.services.title".into(),
        location: Dock::Bottom,
        icon: Some(Icon::Action(ActionIcon::Structure)),
        toggle_command: TOGGLE_WINDOW.into(),
        content: ContentKind::Tree,
        open_at_start: false,
        actions: vec![
            action(START, ActionIcon::Run),
            action(STOP, ActionIcon::Stop),
            action(RESTART, ActionIcon::Refresh),
            action(runs::plugin::EDIT, ActionIcon::Add),
        ],
    };
    let items = (0..).zip(MENU).map(|(order, (id, group))| {
        Contribution::from(MenuItem {
            command: id.into(),
            menu: Menu::ToolWindow(WINDOW.into()),
            group,
            order,
        })
    });
    std::iter::once(window.into()).chain(items).collect()
}

impl Handler {
    /// Shows the window or hides it. The first time it is made.
    fn toggle(&self) -> Result<(), ApiError> {
        let windows = &self.parts.host.tool_windows;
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
                TOGGLE_WINDOW => self.toggle(),
                _ => self.main_thread.run(command, args).await,
            }
        })
    }
}

impl ToolWindowHandler for Handler {
    fn tree_children(
        &self,
        _: String,
        parent: Option<String>,
    ) -> BoxFuture<'_, Result<Vec<TreeNode>, ApiError>> {
        let docker = |parent: Option<&str>| {
            let nodes = self.parts.docker.nodes(parent).into_iter();
            let nodes = nodes.map(|node| TreeNode {
                id: Row::OfDocker(node.id).id(),
                ..node
            });
            nodes.collect()
        };
        let row = parent.as_deref().map(Row::of);
        let nodes = match row {
            None => {
                let has_docker = self.parts.docker.lock().is_read;
                self.parts.known().top(has_docker)
            }
            Some(Some(Row::Docker)) => docker(None),
            Some(Some(Row::OfDocker(thing))) => docker(Some(&thing)),
            Some(Some(row)) => self.parts.known().under(&row),
            Some(None) => Vec::new(),
        };
        Box::pin(std::future::ready(Ok(nodes)))
    }

    fn list_items(&self, _: String) -> BoxFuture<'_, Result<Vec<ListItem>, ApiError>> {
        Box::pin(std::future::ready(Err(not_a_tree())))
    }

    fn text(&self, _: String) -> BoxFuture<'_, Result<String, ApiError>> {
        Box::pin(std::future::ready(Err(not_a_tree())))
    }

    fn table_rows(
        &self,
        _: String,
        _sort: Option<TableSort>,
        _first: u32,
        _count: u32,
    ) -> BoxFuture<'_, Result<TablePage, ApiError>> {
        Box::pin(std::future::ready(Err(not_a_tree())))
    }

    fn form(&self, _: String) -> BoxFuture<'_, Result<FormContent, ApiError>> {
        Box::pin(std::future::ready(Err(not_a_tree())))
    }

    /// Enter and a double click show the output of a row.
    fn event(&self, _: String, event: ToolWindowEvent) -> BoxFuture<'_, Result<(), ApiError>> {
        let done = match event {
            ToolWindowEvent::Activated(id) if is_shown(SHOW, Some(&id)) => {
                let args = vec![Argument::new(ELEMENT, id)];
                self.parts.host.commands.execute(SHOW.into(), args)
            }
            _ => Ok(()),
        };
        Box::pin(std::future::ready(done))
    }
}

fn not_a_tree() -> ApiError {
    ApiError {
        code: "service-tree.unexpected-call".into(),
        place: WINDOW.into(),
        message: "the window is a tree".into(),
        expected: "a command or a window of the manifest".into(),
        fix: "make the manifest and the handler agree".into(),
        source: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RN-35: a row has the items that do something with it.
    #[test]
    fn r20_rn35_the_items_of_a_row() {
        let shown = |row: Row| -> Vec<&'static str> {
            let id = row.id();
            let all = MENU.iter().map(|(command, _)| *command);
            all.filter(|command| is_shown(command, Some(&id))).collect()
        };
        let own = [START, DEBUG, STOP, RESTART, SHOW, EDIT];
        assert_eq!(shown(Row::Run("a".into())), own);
        assert_eq!(
            shown(Row::Folder("a".into())),
            [START, DEBUG, STOP, RESTART]
        );
        assert_eq!(shown(Row::Program(1)), [STOP, SHOW]);
        assert_eq!(shown(Row::Docker), [""; 0]);
        let of_docker = shown(Row::OfDocker("container\n1".into()));
        assert_eq!(of_docker[..4], [START, STOP, RESTART, SHOW]);
        assert_eq!(of_docker.len(), 9);
        assert!(!is_shown(START, None));
    }
}

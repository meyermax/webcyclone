//! The plugin `navigation` of the core: the commands of navigation and the tool window Structure, with the ids, the
//! titles and the conditions of `main` (`crates/ui/src/navigation/plugin.rs`).

use std::sync::{Arc, Mutex};

use webcyclone_core::api::{
    BoxFuture, Handlers, Host, Plugin, VERSION,
    command_handler::CommandHandler,
    commands::{Argument, Command, Commands},
    errors::ApiError,
    icons::{ActionIcon, Icon},
    languages::Location,
    manifest::{Contribution, Manifest, StringResource},
    text::Range,
    tool_window_handler::ToolWindowHandler,
    tool_windows::{
        ContentKind, Dock, FormContent, ListItem, TablePage, TableSort, ToolWindow,
        ToolWindowEvent, ToolWindows, TreeNode,
    },
};
use webcyclone_view_api::MainThreadCommands;

use super::{
    BACK, FILE_STRUCTURE, FORWARD, IN_THE_WINDOW, LAST_EDIT_LOCATION, NEXT_EDIT_LOCATION,
    NEXT_METHOD, PREVIOUS_METHOD, SELECT_IN, STRUCTURE, TOGGLE_STRUCTURE, is_window_command,
    structure::{Shown, lock, nodes, place_of},
};
use crate::{editor::language::windows::open_arguments, key_contexts, palettes::open::OPEN_FILE};

/// What the plugin and the window of its project share: made with the plugin, taken by the window that opens the project
/// ([`super::Navigation::of`]).
#[derive(Clone)]
pub struct Parts {
    pub(super) shown: Arc<Mutex<Shown>>,
    /// The window Structure asks for symbols that nobody asked for.
    pub(super) demanded: async_channel::Receiver<()>,
}

/// The plugin of a project, with the services of its host; `main_thread` asks the window of the project for the commands
/// it does.
pub fn plugin(host: &Host, main_thread: MainThreadCommands) -> (Plugin, Parts) {
    let shown = Arc::new(Mutex::new(Shown::default()));
    // One waiting is enough.
    let (demands, demanded) = async_channel::bounded(1);
    let handler = Arc::new(Navigation {
        shown: shown.clone(),
        demands,
        commands: host.commands.clone(),
        tool_windows: host.tool_windows.clone(),
        main_thread,
    });
    let plugin = Plugin {
        manifest: manifest(),
        handlers: Handlers {
            command_handler: Some(handler.clone()),
            tool_window_handler: Some(handler),
            ..Handlers::default()
        },
    };
    (plugin, Parts { shown, demanded })
}

/// Where a command is for.
fn condition_of(command: &str) -> Option<String> {
    match command {
        // For where documents are: an editor, or a tool window next to them.
        BACK | FORWARD | SELECT_IN | LAST_EDIT_LOCATION | NEXT_EDIT_LOCATION => Some(format!(
            "{} || {}",
            key_contexts::EDITOR,
            key_contexts::TOOL_WINDOW
        )),
        FILE_STRUCTURE | NEXT_METHOD | PREVIOUS_METHOD => Some(key_contexts::EDITOR.to_owned()),
        // The Switcher and a closed tab are for anywhere in the window: a tab can be closed from a tool window, and the
        // last one leaves none.
        _ => None,
    }
}

fn manifest() -> Manifest {
    let command = |id: &str, title_key: &str| -> Contribution {
        Command {
            id: id.into(),
            title_key: title_key.into(),
            condition: condition_of(id),
            parameters: Vec::new(),
        }
        .into()
    };
    let window = ToolWindow {
        id: STRUCTURE.into(),
        title_key: "tool_windows.structure".into(),
        location: Dock::Left,
        icon: Some(Icon::Action(ActionIcon::Structure)),
        toggle_command: TOGGLE_STRUCTURE.into(),
        content: ContentKind::Tree,
        open_at_start: false,
        actions: Vec::new(),
    };
    Manifest {
        id: "navigation".into(),
        name_key: "navigation.name".into(),
        version: env!("CARGO_PKG_VERSION").into(),
        api_version: VERSION.into(),
        contributions: IN_THE_WINDOW
            .iter()
            .map(|(id, title_key)| command(id, title_key))
            .chain([
                command(TOGGLE_STRUCTURE, "commands.toggle_structure"),
                window.into(),
            ])
            .collect(),
        strings: vec![StringResource {
            locale: "en".into(),
            toml: include_str!("../../locales/en.toml").into(),
        }],
        implementation: None,
        main: None,
        activation: Vec::new(),
        permissions: None,
    }
}

struct Navigation {
    shown: Arc<Mutex<Shown>>,
    /// Asks the main thread for the symbols that the window is shown without.
    demands: async_channel::Sender<()>,
    commands: Arc<dyn Commands>,
    tool_windows: Arc<dyn ToolWindows>,
    main_thread: MainThreadCommands,
}

impl CommandHandler for Navigation {
    fn run(&self, command: String, args: Vec<Argument>) -> BoxFuture<'_, Result<(), ApiError>> {
        Box::pin(async move {
            match command.as_str() {
                TOGGLE_STRUCTURE => self.tool_windows.toggle(STRUCTURE.into()),
                command if is_window_command(command) => {
                    self.main_thread.run(command.to_owned(), args).await
                }
                _ => Err(unexpected(&command, "the plugin has no such command")),
            }
        })
    }
}

impl ToolWindowHandler for Navigation {
    /// From memory: what the window follows is asked for elsewhere.
    fn tree_children(
        &self,
        window: String,
        parent: Option<String>,
    ) -> BoxFuture<'_, Result<Vec<TreeNode>, ApiError>> {
        let nodes = match window == STRUCTURE {
            true => {
                let mut shown = lock(&self.shown);
                if parent.is_none() && shown.asked() {
                    // Full when one is waiting already.
                    let _ = self.demands.try_send(());
                }
                Ok(nodes(&shown, parent.as_deref()))
            }
            false => Err(unexpected(&window, "the plugin has no such window")),
        };
        Box::pin(std::future::ready(nodes))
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

    /// Enter and a double click go to the symbol; the editor remembers where the person was (NAV-7).
    fn event(&self, _: String, event: ToolWindowEvent) -> BoxFuture<'_, Result<(), ApiError>> {
        let ToolWindowEvent::Activated(id) = event else {
            return Box::pin(std::future::ready(Ok(())));
        };
        let place = place_of(&lock(&self.shown), &id);
        let opened = match place {
            Some((path, position)) => self.commands.execute(
                OPEN_FILE.into(),
                open_arguments(&Location {
                    path,
                    range: Range::at(position),
                }),
            ),
            None => Ok(()),
        };
        Box::pin(std::future::ready(opened))
    }
}

fn not_a_tree(window: &str) -> ApiError {
    unexpected(window, "the window is a tree")
}

fn unexpected(what: &str, message: &str) -> ApiError {
    ApiError {
        code: "navigation.unexpected-call".into(),
        place: what.into(),
        message: message.into(),
        expected: "a command or a window of the manifest".into(),
        fix: "make the manifest and the handler agree".into(),
        source: None,
    }
}

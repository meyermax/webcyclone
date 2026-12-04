//! The plugin `navigation` of the core: the commands of navigation and the tool window Structure.

use std::sync::{Arc, Mutex};

use gpui_kit::{App, AppContext as _};
use webcyclone_core::{
    Calls,
    api::{
        BoxFuture, Handlers, Plugin, VERSION,
        command_handler::CommandHandler,
        commands::{Argument, Command, Commands},
        errors::ApiError,
        icons::{ActionIcon, Icon},
        manifest::{Contribution, Manifest, StringResource},
        tool_window_handler::ToolWindowHandler,
        tool_windows::{
            ContentKind, Dock, ListItem, ToolWindow, ToolWindowEvent, ToolWindows, TreeNode,
        },
        values::Value,
    },
};

use super::{
    BACK, FILE_STRUCTURE, FORWARD, RECENT_FILES, REOPEN_CLOSED_TAB, STRUCTURE, SWITCHER,
    TOGGLE_STRUCTURE,
    structure::{Follower, Shown, lock, nodes, place_of},
};
use crate::{
    commands::{MainThreadCommands, MainThreadRequests, main_thread_commands},
    key_contexts,
};

/// The command of the core that opens a file at a place.
pub(crate) const OPEN_FILE: &str = "editor.open-file";

/// The commands that the main thread does, and the keys of their titles. The editor says what the first
/// three do, File Structure too: it knows where the user is.
const MAIN_THREAD: [(&str, &str); 6] = [
    (RECENT_FILES, "commands.recent_files"),
    (BACK, "commands.back"),
    (FORWARD, "commands.forward"),
    (FILE_STRUCTURE, "commands.file_structure"),
    (SWITCHER, "commands.switcher"),
    (REOPEN_CLOSED_TAB, "commands.reopen_closed_tab"),
];

/// What the plugin works with; the application has it before the plugins are registered.
pub struct NavigationParts {
    pub calls: Calls,
    /// Opens the symbol that the user chooses in the window.
    pub commands: Arc<dyn Commands>,
    pub tool_windows: Arc<dyn ToolWindows>,
}

/// The window Structure of one project: give it to the window of the project with
/// [`follow_in`](super::follow_in).
pub struct Structure(pub(super) gpui_kit::Entity<Follower>);

/// The plugin, the requests of its commands to the main window: serve them with
/// [`commands::serve`](crate::commands::serve), and the window Structure, which follows
/// [`user_is_at`](super::user_is_at) in the window it is given to.
pub fn plugin(parts: NavigationParts, cx: &mut App) -> (Plugin, MainThreadRequests, Structure) {
    let NavigationParts {
        calls,
        commands,
        tool_windows,
    } = parts;
    let shown = Arc::new(Mutex::new(Shown::default()));
    // One waiting is enough.
    let (demands, demanded) = async_channel::bounded(1);
    let windows = tool_windows.clone();
    let follower = cx.new(|cx| Follower::new(calls, windows, shown.clone(), demanded, cx));
    let (main_thread, requests) = main_thread_commands();
    let handler = Arc::new(Navigation {
        shown,
        demands,
        commands,
        tool_windows,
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
    (plugin, requests, Structure(follower))
}

fn manifest() -> Manifest {
    let command = |id: &str, title_key: &str, condition: Option<&str>| -> Contribution {
        Command {
            id: id.into(),
            title_key: title_key.into(),
            condition: condition.map(str::to_owned),
            parameters: Vec::new(),
        }
        .into()
    };
    // Back and Forward are for where documents are: an editor, or a tool window next to them.
    let near_documents = format!("{} || {}", key_contexts::EDITOR, key_contexts::TOOL_WINDOW);
    // The Switcher and a closed tab are for anywhere in the window: a tab can be closed from a tool
    // window, and the last one leaves none.
    let conditions = [
        None,
        Some(near_documents.as_str()),
        Some(near_documents.as_str()),
        Some(key_contexts::EDITOR),
        None,
        None,
    ];
    let commands = MAIN_THREAD
        .iter()
        .zip(conditions)
        .map(|((id, title_key), condition)| command(id, title_key, condition));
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
        contributions: commands
            .chain([
                command(TOGGLE_STRUCTURE, "commands.toggle_structure", None),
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
                command if MAIN_THREAD.iter().any(|(id, _)| *id == command) => {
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
        Box::pin(std::future::ready(Err(unexpected(
            &window,
            "the window is a tree",
        ))))
    }

    fn text(&self, window: String) -> BoxFuture<'_, Result<String, ApiError>> {
        Box::pin(std::future::ready(Err(unexpected(
            &window,
            "the window is a tree",
        ))))
    }

    fn table_rows(
        &self,
        window: String,
        _sort: Option<webcyclone_core::api::tool_windows::TableSort>,
        _first: u32,
        _count: u32,
    ) -> BoxFuture<'_, Result<webcyclone_core::api::tool_windows::TablePage, ApiError>> {
        Box::pin(std::future::ready(Err(unexpected(
            &window,
            "the window is a tree",
        ))))
    }

    fn form(
        &self,
        window: String,
    ) -> BoxFuture<'_, Result<webcyclone_core::api::tool_windows::FormContent, ApiError>> {
        Box::pin(std::future::ready(Err(unexpected(
            &window,
            "the window is a tree",
        ))))
    }

    /// Enter and a double click go to the symbol; the editor remembers where the user was (NAV-7).
    fn event(&self, _: String, event: ToolWindowEvent) -> BoxFuture<'_, Result<(), ApiError>> {
        let opened = match event {
            ToolWindowEvent::Activated(id) => {
                let place = place_of(&lock(&self.shown), &id);
                match place {
                    Some((path, position)) => self.commands.execute(
                        OPEN_FILE.into(),
                        vec![
                            Argument::new("path", path),
                            Argument::new("line", Value::Integer(position.line.into())),
                            Argument::new("character", Value::Integer(position.character.into())),
                        ],
                    ),
                    None => Ok(()),
                }
            }
            ToolWindowEvent::Expanded(_)
            | ToolWindowEvent::Selected(_)
            | ToolWindowEvent::Checked(_) => Ok(()),
        };
        Box::pin(std::future::ready(opened))
    }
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

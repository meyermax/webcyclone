//! The plugin `navigation` of the core: the commands of navigation and the tool window Structure, with the ids, the
//! titles and the conditions of `main` (`crates/ui/src/navigation/plugin.rs`).

use std::sync::{Arc, Mutex};

use webcyclone_core::api::{
    BoxFuture, Handlers, Host, Plugin, VERSION,
    command_handler::CommandHandler,
    commands::{Argument, Command, Commands, Parameter},
    errors::ApiError,
    icons::{ActionIcon, Icon},
    keymap::KeyBinding,
    languages::Location,
    manifest::{Contribution, Manifest, StringResource},
    menus::{Menu, MenuItem},
    text::Range,
    tool_window_handler::ToolWindowHandler,
    tool_windows::{
        ContentKind, Dock, FormContent, ListItem, TablePage, TableSort, ToolWindow,
        ToolWindowEvent, ToolWindows, TreeNode, WindowAction,
    },
    values::ValueKind,
};
use webcyclone_view_api::MainThreadCommands;

use super::{
    BACK, ELEMENT, FILE_STRUCTURE, FORWARD, IN_THE_WINDOW, LAST_EDIT_LOCATION, NEXT_EDIT_LOCATION,
    NEXT_METHOD, PREVIOUS_METHOD, SELECT_IN, STRUCTURE, STRUCTURE_BOOKMARK, STRUCTURE_EXPAND_ALL,
    STRUCTURE_FIND_USAGES, STRUCTURE_IMPLEMENTATIONS, STRUCTURE_JUMP, STRUCTURE_OPTIONS,
    STRUCTURE_REFACTOR_THIS, STRUCTURE_RENAME, STRUCTURE_RUN, STRUCTURE_SAFE_DELETE,
    TOGGLE_STRUCTURE, element_of, file_structure, is_window_command, options,
    structure::{Shown, lock, nodes, place_of},
};
use crate::{
    editor::language::windows::open_arguments, key_contexts, palettes::open::OPEN_FILE,
    plugin::COLLAPSE_ALL,
};

/// Where the commands of the window Structure are for.
const IN_STRUCTURE: &str = "tool-window == navigation.structure";
/// Their keys: in the window, not in an editor, the terminal, a tab of a view or Find in Files, where the same keys are
/// theirs. The focus is never in two of them; the negations say it to the check of the keymap (docs/decisions/0140).
const STRUCTURE_KEYS: &str =
    "tool-window == navigation.structure && !editor && !terminal && !view && !find-in-files";

/// The menu of a row (NV-87): the groups with their commands and the keys of the keymap data (see NOTICE), the same
/// ones on every platform.
const ROW_MENU: [(i32, &str, &str); 7] = [
    (10, STRUCTURE_JUMP, "f4"),
    (20, STRUCTURE_FIND_USAGES, "alt-f7"),
    (20, STRUCTURE_IMPLEMENTATIONS, "alt-cmd-b"),
    (30, STRUCTURE_REFACTOR_THIS, "ctrl-t"),
    (30, STRUCTURE_RENAME, "shift-f6"),
    (30, STRUCTURE_SAFE_DELETE, "cmd-delete"),
    (40, STRUCTURE_BOOKMARK, "f3"),
];

/// Its group in the menu. The keys of a run are the ones of the editor there: a tool window that is not a text has others
/// on them.
const RUN_GROUP: i32 = 35;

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
        // Also while it is open: its keys turn the members from above then.
        FILE_STRUCTURE => Some(format!(
            "{} || {}",
            key_contexts::EDITOR,
            file_structure::CONTEXT
        )),
        NEXT_METHOD | PREVIOUS_METHOD => Some(key_contexts::EDITOR.to_owned()),
        STRUCTURE_OPTIONS | STRUCTURE_EXPAND_ALL => Some(IN_STRUCTURE.to_owned()),
        // Of a text without tests there is nothing to run.
        STRUCTURE_RUN => Some(format!("{IN_STRUCTURE} && {}", key_contexts::TESTS)),
        id if is_of_a_row(id) => Some(IN_STRUCTURE.to_owned()),
        // The Switcher and a closed tab are for anywhere in the window: a tab can be closed from a tool window, and the
        // last one leaves none.
        _ => None,
    }
}

fn is_of_a_row(command: &str) -> bool {
    command == STRUCTURE_RUN || ROW_MENU.iter().any(|(_, id, _)| *id == command)
}

fn manifest() -> Manifest {
    let command = |id: &str, title_key: &str| -> Contribution {
        Command {
            id: id.into(),
            title_key: title_key.into(),
            condition: condition_of(id),
            parameters: match is_of_a_row(id) {
                true => vec![Parameter {
                    name: ELEMENT.into(),
                    kind: ValueKind::Text,
                    required: false,
                }],
                false => Vec::new(),
            },
        }
        .into()
    };
    let action = |command: &str, icon| WindowAction {
        command: command.into(),
        icon: Icon::Action(icon),
    };
    let items = ROW_MENU.iter().enumerate();
    let items = items.flat_map(|(order, (group, id, keys))| -> [Contribution; 2] {
        let item = MenuItem {
            command: (*id).into(),
            menu: Menu::ToolWindow(STRUCTURE.into()),
            group: *group,
            order: order as i32,
        };
        let keys = KeyBinding {
            command: (*id).into(),
            keys: (*keys).into(),
            platforms: Vec::new(),
            context: Some(STRUCTURE_KEYS.into()),
        };
        [item.into(), keys.into()]
    });
    let run = MenuItem {
        command: STRUCTURE_RUN.into(),
        menu: Menu::ToolWindow(STRUCTURE.into()),
        group: RUN_GROUP,
        order: 0,
    };
    let window = ToolWindow {
        id: STRUCTURE.into(),
        title_key: "tool_windows.structure".into(),
        location: Dock::Left,
        icon: Some(Icon::Action(ActionIcon::Structure)),
        toggle_command: TOGGLE_STRUCTURE.into(),
        content: ContentKind::Tree,
        open_at_start: false,
        // NV-84: the buttons of the reference.
        actions: vec![
            action(STRUCTURE_OPTIONS, ActionIcon::Settings),
            action(STRUCTURE_EXPAND_ALL, ActionIcon::ExpandAll),
            action(COLLAPSE_ALL, ActionIcon::CollapseAll),
        ],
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
                command(STRUCTURE_JUMP, "commands.structure_jump_to_source"),
                window.into(),
                run.into(),
            ])
            .chain(items)
            .chain(options::contributions())
            .collect(),
        strings: vec![StringResource {
            locale: "en".into(),
            toml: include_str!("../../locales/en.toml").into(),
        }],
        author: None,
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

impl Navigation {
    /// Opens the file at a symbol of the window, with the focus; the editor remembers where the person was (NAV-7).
    fn go_to(&self, id: &str) -> Result<(), ApiError> {
        let Some((path, position)) = place_of(&lock(&self.shown), id) else {
            return Ok(());
        };
        let place = Location {
            path,
            range: Range::at(position),
        };
        self.commands
            .execute(OPEN_FILE.into(), open_arguments(&place))
    }
}

impl CommandHandler for Navigation {
    fn run(&self, command: String, args: Vec<Argument>) -> BoxFuture<'_, Result<(), ApiError>> {
        Box::pin(async move {
            match command.as_str() {
                TOGGLE_STRUCTURE => self.tool_windows.toggle(STRUCTURE.into()),
                STRUCTURE_JUMP => element_of(&args).map_or(Ok(()), |id| self.go_to(id)),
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

    /// Enter and a double click go to the symbol; with Autoscroll to Source the caret follows the selection (NV-85).
    fn event(&self, _: String, event: ToolWindowEvent) -> BoxFuture<'_, Result<(), ApiError>> {
        let done = match event {
            ToolWindowEvent::Activated(id) => self.go_to(&id),
            ToolWindowEvent::Selected(id) => {
                if lock(&self.shown).selected(id) {
                    // Full when one is waiting already.
                    let _ = self.demands.try_send(());
                }
                Ok(())
            }
            _ => Ok(()),
        };
        Box::pin(std::future::ready(done))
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

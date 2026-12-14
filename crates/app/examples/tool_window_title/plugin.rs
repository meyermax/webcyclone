//! The plugin of the example: a list on the right side of the main window with two buttons of actions in its
//! title, what a third-party plugin is to the core, its handlers in Rust instead of in WASM.

use webcyclone_core::api::{
    BoxFuture, Handlers, Host, Plugin,
    command_handler::CommandHandler,
    commands::{Argument, Command},
    errors::ApiError,
    icons::{ActionIcon, Icon},
    manifest::{Contribution, Manifest, StringResource},
    texts::Label,
    tool_window_handler::ToolWindowHandler,
    tool_windows::{
        ContentKind, Dock, FormContent, ListItem, TablePage, TableSort, ToolWindow,
        ToolWindowEvent, TreeNode, WindowAction,
    },
};

pub const WINDOW: &str = "acme.outline.outline";
pub const TOGGLE: &str = "acme.outline.toggle";
const REFRESH: &str = "acme.outline.refresh";
const SORT: &str = "acme.outline.sort";

const STRINGS: &str = r#"name = "Outline"
[windows]
outline = "Outline"
[commands]
toggle = "Outline"
refresh = "Refresh the Outline"
sort = "Sort the Outline"
"#;

pub struct Outline {
    host: Host,
}

pub fn plugin(host: Host) -> Plugin {
    let command = |id: &str, title: &str| -> Contribution {
        Command {
            id: id.into(),
            title_key: format!("commands.{title}"),
            condition: None,
            parameters: Vec::new(),
        }
        .into()
    };
    let action = |command: &str, icon| WindowAction {
        command: command.into(),
        icon: Icon::Action(icon),
    };
    let window = ToolWindow {
        id: WINDOW.into(),
        title_key: "windows.outline".into(),
        location: Dock::Right,
        icon: Some(Icon::Action(ActionIcon::Structure)),
        toggle_command: TOGGLE.into(),
        content: ContentKind::List,
        open_at_start: false,
        actions: vec![
            action(REFRESH, ActionIcon::Refresh),
            action(SORT, ActionIcon::CollapseAll),
        ],
    };
    let outline = std::sync::Arc::new(Outline { host });
    Plugin {
        manifest: Manifest {
            id: "acme.outline".into(),
            name_key: "name".into(),
            version: "1.0.0".into(),
            api_version: "0.4.0".into(),
            contributions: vec![
                command(TOGGLE, "toggle"),
                command(REFRESH, "refresh"),
                command(SORT, "sort"),
                window.into(),
            ],
            strings: vec![StringResource {
                locale: "en".into(),
                toml: STRINGS.into(),
            }],
            implementation: None,
            main: None,
            activation: Vec::new(),
            permissions: None,
        },
        handlers: Handlers {
            command_handler: Some(outline.clone()),
            tool_window_handler: Some(outline),
            ..Handlers::default()
        },
    }
}

fn unexpected(what: &str) -> ApiError {
    ApiError::new(
        "acme.unexpected",
        what,
        "nothing of the kind",
        "a request of the kind of the window",
        "ask for what the window has",
    )
}

impl CommandHandler for Outline {
    fn run(&self, command: String, _: Vec<Argument>) -> BoxFuture<'_, Result<(), ApiError>> {
        let done = match command.as_str() {
            TOGGLE => self.host.tool_windows.toggle(WINDOW.into()),
            REFRESH | SORT => self.host.tool_windows.refresh(WINDOW.into(), None),
            _ => Err(unexpected(&command)),
        };
        Box::pin(std::future::ready(done))
    }
}

impl ToolWindowHandler for Outline {
    fn tree_children(
        &self,
        _: String,
        _: Option<String>,
    ) -> BoxFuture<'_, Result<Vec<TreeNode>, ApiError>> {
        Box::pin(std::future::ready(Err(unexpected("a tree"))))
    }

    fn list_items(&self, _: String) -> BoxFuture<'_, Result<Vec<ListItem>, ApiError>> {
        let items = ["Titles", "The name", "The actions", "Hide"].map(|name| ListItem {
            id: name.to_lowercase().replace(' ', "-"),
            label: Label::Data(name.into()),
            matches: Vec::new(),
            detail: None,
            icon: None,
            check: None,
        });
        Box::pin(std::future::ready(Ok(items.into())))
    }

    fn text(&self, _: String) -> BoxFuture<'_, Result<String, ApiError>> {
        Box::pin(std::future::ready(Err(unexpected("a text"))))
    }

    fn table_rows(
        &self,
        _: String,
        _: Option<TableSort>,
        _: u32,
        _: u32,
    ) -> BoxFuture<'_, Result<TablePage, ApiError>> {
        Box::pin(std::future::ready(Err(unexpected("a table"))))
    }

    fn form(&self, _: String) -> BoxFuture<'_, Result<FormContent, ApiError>> {
        Box::pin(std::future::ready(Err(unexpected("a form"))))
    }

    fn event(&self, _: String, _: ToolWindowEvent) -> BoxFuture<'_, Result<(), ApiError>> {
        Box::pin(std::future::ready(Ok(())))
    }
}

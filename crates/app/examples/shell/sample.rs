//! A plugin with a tool window of every kind. Like a third-party plugin it describes data only (AR-5).

use std::{
    sync::{Arc, Mutex},
    time::Instant,
};

use webcyclone_plugin_api::{
    BoxFuture, Handlers, Plugin,
    command_handler::CommandHandler,
    commands::{Argument, Command, Commands},
    errors::ApiError,
    manifest::{Manifest, StringResource},
    themes::{Appearance, Color, ColorRole, Theme, ThemeColor},
    tool_window_handler::ToolWindowHandler,
    tool_windows::{ContentKind, Dock, ListItem, ToolWindow, ToolWindowEvent, TreeNode},
};

pub const FILES: &str = "sample.files";
pub const THEME: &str = "sample.dusk";
/// The node with the big level, deep enough for the levels above it to matter.
const BIG: &str = "generated/deep/big";
pub const BIG_LEVEL: usize = 100_000;

/// The windows are always shown here.
const TOGGLE: &str = "sample.toggle";

const TASKS: &str = "sample.tasks";
const LOG: &str = "sample.log";

pub struct Sample {
    commands: Arc<dyn Commands>,
    /// When the big level was given to the core.
    pub answered: Mutex<Option<Instant>>,
}

impl Sample {
    pub fn new(commands: Arc<dyn Commands>) -> Self {
        Self {
            commands,
            answered: Mutex::default(),
        }
    }
}

pub fn plugin(sample: Arc<Sample>) -> Plugin {
    let window = |id: &str, title: &str, location, content| ToolWindow {
        id: id.into(),
        title_key: title.into(),
        location,
        icon: None,
        toggle_command: TOGGLE.into(),
        content,
        open_at_start: true,
        actions: Vec::new(),
    };
    let color = |role, rgb| ThemeColor {
        role,
        color: Color::rgb(rgb),
    };
    let dusk = Theme {
        id: THEME.into(),
        name_key: "themes.dusk".into(),
        appearance: Appearance::Dark,
        colors: vec![
            color(ColorRole::Background, 0x1c2230),
            color(ColorRole::Foreground, 0xd5dbe8),
            color(ColorRole::MutedForeground, 0x8590a6),
            color(ColorRole::Border, 0x2e3648),
            color(ColorRole::Accent, 0x5b8def),
            color(ColorRole::PanelBackground, 0x222938),
            color(ColorRole::PanelForeground, 0xc3cbdb),
            color(ColorRole::TabBarBackground, 0x222938),
            color(ColorRole::TabActiveBackground, 0x1c2230),
            color(ColorRole::TabActiveForeground, 0xffffff),
            color(ColorRole::RowHoverBackground, 0x2b3446),
            color(ColorRole::RowSelectedBackground, 0x35507f),
        ],
    };
    Plugin {
        manifest: Manifest {
            id: "sample".into(),
            name_key: "plugin.name".into(),
            version: "0.1.0".into(),
            api_version: "0.4.0".into(),
            contributions: vec![
                window(FILES, "tool_windows.files", Dock::Left, ContentKind::Tree).into(),
                window(TASKS, "tool_windows.tasks", Dock::Right, ContentKind::List).into(),
                window(LOG, "tool_windows.log", Dock::Bottom, ContentKind::Text).into(),
                dusk.into(),
                Command {
                    id: TOGGLE.into(),
                    title_key: "plugin.name".into(),
                    condition: None,
                    parameters: Vec::new(),
                }
                .into(),
            ],
            strings: vec![StringResource {
                locale: "en".into(),
                toml: include_str!("en.toml").into(),
            }],
            implementation: None,
            main: None,
            activation: Vec::new(),
            permissions: None,
        },
        handlers: Handlers {
            command_handler: Some(Arc::new(Nothing)),
            tool_window_handler: Some(sample),
            ..Handlers::default()
        },
    }
}

struct Nothing;

impl CommandHandler for Nothing {
    fn run(&self, _: String, _: Vec<Argument>) -> BoxFuture<'_, Result<(), ApiError>> {
        Box::pin(std::future::ready(Ok(())))
    }
}

/// The path of a file is the id of its node.
fn level(parent: &str) -> Vec<TreeNode> {
    let names: &[&str] = match parent {
        "" => &["crates", "generated"],
        "crates" => &["crates/app", "crates/editor"],
        "crates/app" => &["crates/app/examples", "crates/app/src"],
        "crates/app/examples" => &["crates/app/examples/shell"],
        "crates/app/examples/shell" => &["crates/app/examples/shell/sample.ts"],
        "crates/app/src" => &["crates/app/src/cli.rs", "crates/app/src/main.rs"],
        "crates/editor" => &["crates/editor/src"],
        "crates/editor/src" => &["crates/editor/src/lib.rs", "crates/editor/src/tab.rs"],
        "generated" => &["generated/deep"],
        "generated/deep" => &[BIG],
        _ => &[],
    };
    let node = |id: &str| TreeNode {
        expandable: !id.contains('.'),
        ..TreeNode::new(id, id.rsplit('/').next().unwrap_or(id))
    };
    names.iter().map(|id| node(id)).collect()
}

impl ToolWindowHandler for Sample {
    fn tree_children(
        &self,
        _window: String,
        parent: Option<String>,
    ) -> BoxFuture<'_, Result<Vec<TreeNode>, ApiError>> {
        Box::pin(async move {
            let parent = parent.unwrap_or_default();
            if parent != BIG {
                return Ok(level(&parent));
            }
            let nodes = (0..BIG_LEVEL).map(|number| {
                let label = format!("component-{number}.generated.ts");
                TreeNode {
                    // Every other node can be expanded: such a level is the harder one.
                    expandable: number % 2 == 0,
                    ..TreeNode::new(format!("{parent}/{label}"), label)
                }
            });
            let nodes = nodes.collect();
            *self.answered.lock().unwrap() = Some(Instant::now());
            Ok(nodes)
        })
    }

    fn list_items(&self, _window: String) -> BoxFuture<'_, Result<Vec<ListItem>, ApiError>> {
        let items = ["build", "lint", "test", "start"]
            .map(|task| ListItem::new(task, format!("npm run {task}")));
        Box::pin(std::future::ready(Ok(items.into())))
    }

    fn text(&self, _window: String) -> BoxFuture<'_, Result<String, ApiError>> {
        let lines = (1..=200).map(|line| format!("[{line:03}] compiled module {line} of 200\n"));
        Box::pin(std::future::ready(Ok(lines.collect())))
    }

    fn table_rows(
        &self,
        window: String,
        _sort: Option<webcyclone_core::api::tool_windows::TableSort>,
        _first: u32,
        _count: u32,
    ) -> BoxFuture<'_, Result<webcyclone_core::api::tool_windows::TablePage, ApiError>> {
        Box::pin(async move {
            Err(ApiError::new(
                "tool-windows.wrong-content",
                format!("tool window {window}"),
                "the window is not a table or a form",
                "a request of its kind of content",
                "ask for what the window has",
            ))
        })
    }

    fn form(
        &self,
        window: String,
    ) -> BoxFuture<'_, Result<webcyclone_core::api::tool_windows::FormContent, ApiError>> {
        Box::pin(async move {
            Err(ApiError::new(
                "tool-windows.wrong-content",
                format!("tool window {window}"),
                "the window is not a table or a form",
                "a request of its kind of content",
                "ask for what the window has",
            ))
        })
    }

    fn event(
        &self,
        _window: String,
        event: ToolWindowEvent,
    ) -> BoxFuture<'_, Result<(), ApiError>> {
        Box::pin(async move {
            if let ToolWindowEvent::Activated(path) = event
                && path.contains('.')
            {
                let args = vec![Argument::new("path", path)];
                self.commands.execute("editor.open-file".into(), args)?;
            }
            Ok(())
        })
    }
}

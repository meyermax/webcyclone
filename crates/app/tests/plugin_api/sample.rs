//! A built-in plugin that contributes to the extension points of 0.1: an example of
//! `crates/plugin_api/GUIDE.md`. A test checks that the code in the guide is the code here.
//!
//! Like a crate in `crates/builtin` it sees nothing but the plugin API (AR-3).

use std::sync::Arc;

use webcyclone_plugin_api::{
    BoxFuture, Handlers, Host, Plugin,
    command_handler::CommandHandler,
    commands::{Argument, Command},
    errors::ApiError,
    keymap::{KeyBinding, Platform},
    manifest::{Contribution, Manifest, StringResource},
    project::EntryKind,
    settings::Setting,
    settings_handler::SettingsHandler,
    themes::{Appearance, Color, ColorRole, Theme, ThemeColor},
    tool_window_handler::ToolWindowHandler,
    tool_windows::{ContentKind, Dock, ListItem, ToolWindow, ToolWindowEvent, TreeNode},
    values::{Value, ValueKind},
};

const TOGGLE: &str = "sample.toggle";
const SHOW_HIDDEN: &str = "sample.show-hidden";
const FILES: &str = "sample.files";

pub fn plugin(host: Host) -> Plugin {
    let sample = Arc::new(Sample { host });
    Plugin {
        manifest: manifest(),
        handlers: Handlers {
            command_handler: Some(sample.clone()),
            settings_handler: Some(sample.clone()),
            tool_window_handler: Some(sample),
            ..Handlers::default()
        },
    }
}

struct Sample {
    host: Host,
}

fn manifest() -> Manifest {
    Manifest {
        id: "sample".into(),
        name_key: "plugin.name".into(),
        version: env!("CARGO_PKG_VERSION").into(),
        api_version: "0.4.0".into(),
        contributions: contributions(),
        strings: vec![StringResource {
            locale: "en".into(),
            toml: include_str!("sample.en.toml").into(),
        }],
        implementation: None,
        main: None,
        activation: Vec::new(),
        permissions: None,
    }
}

fn contributions() -> Vec<Contribution> {
    vec![
        Command {
            id: TOGGLE.into(),
            title_key: "commands.toggle".into(),
            condition: None,
            parameters: Vec::new(),
        }
        .into(),
        KeyBinding {
            command: TOGGLE.into(),
            keys: "cmd-9".into(),
            platforms: vec![Platform::Macos],
            context: None,
        }
        .into(),
        KeyBinding {
            command: TOGGLE.into(),
            keys: "alt-9".into(),
            platforms: vec![Platform::Windows, Platform::Linux],
            context: None,
        }
        .into(),
        Setting {
            key: SHOW_HIDDEN.into(),
            kind: ValueKind::Boolean,
            default: false.into(),
            description_key: "settings.show-hidden".into(),
            choices: Vec::new(),
            program: false,
        }
        .into(),
        ToolWindow {
            id: FILES.into(),
            title_key: "tool_windows.files".into(),
            location: Dock::Left,
            icon: None,
            toggle_command: TOGGLE.into(),
            content: ContentKind::Tree,
            open_at_start: true,
            actions: Vec::new(),
        }
        .into(),
        Theme {
            id: "sample.night".into(),
            name_key: "themes.night".into(),
            appearance: Appearance::Dark,
            colors: vec![
                ThemeColor {
                    role: ColorRole::Background,
                    color: Color::rgb(0x101418),
                },
                ThemeColor {
                    role: ColorRole::Selection,
                    color: Color::rgba(0x3366cc80),
                },
            ],
        }
        .into(),
    ]
}

impl CommandHandler for Sample {
    fn run(&self, command: String, _args: Vec<Argument>) -> BoxFuture<'_, Result<(), ApiError>> {
        Box::pin(async move {
            match command.as_str() {
                TOGGLE => self.host.tool_windows.toggle(FILES.into()),
                _ => Err(unexpected(&command)),
            }
        })
    }
}

impl SettingsHandler for Sample {
    fn changed(&self, _key: String, _value: Value) -> BoxFuture<'_, Result<(), ApiError>> {
        Box::pin(async move { self.host.tool_windows.refresh(FILES.into(), None) })
    }
}

impl ToolWindowHandler for Sample {
    fn tree_children(
        &self,
        _window: String,
        parent: Option<String>,
    ) -> BoxFuture<'_, Result<Vec<TreeNode>, ApiError>> {
        Box::pin(async move {
            // The id of a node is the path of the file.
            let directory = parent.unwrap_or_default();
            let show_hidden = self.host.settings.get(SHOW_HIDDEN.into())? == Value::Boolean(true);
            let mut entries = self.host.project.read_directory(directory.clone()).await?;
            entries.retain(|entry| show_hidden || !entry.name.starts_with('.'));
            entries.sort_by(|a, b| {
                let directories_first =
                    (b.kind == EntryKind::Directory).cmp(&(a.kind == EntryKind::Directory));
                directories_first.then_with(|| a.name.cmp(&b.name))
            });
            let nodes = entries.into_iter().map(|entry| {
                let id = match directory.as_str() {
                    "" => entry.name.clone(),
                    directory => format!("{directory}/{}", entry.name),
                };
                TreeNode {
                    expandable: entry.kind == EntryKind::Directory,
                    ..TreeNode::new(id, entry.name)
                }
            });
            Ok(nodes.collect())
        })
    }

    fn event(
        &self,
        _window: String,
        event: ToolWindowEvent,
    ) -> BoxFuture<'_, Result<(), ApiError>> {
        Box::pin(async move {
            if let ToolWindowEvent::Activated(path) = event {
                let args = vec![Argument::new("path", path)];
                self.host
                    .commands
                    .execute("editor.open-file".into(), args)?;
            }
            Ok(())
        })
    }

    fn list_items(&self, window: String) -> BoxFuture<'_, Result<Vec<ListItem>, ApiError>> {
        Box::pin(async move { Err(unexpected(&window)) })
    }

    fn text(&self, window: String) -> BoxFuture<'_, Result<String, ApiError>> {
        Box::pin(async move { Err(unexpected(&window)) })
    }

    fn table_rows(
        &self,
        window: String,
        _sort: Option<webcyclone_core::api::tool_windows::TableSort>,
        _first: u32,
        _count: u32,
    ) -> BoxFuture<'_, Result<webcyclone_core::api::tool_windows::TablePage, ApiError>> {
        Box::pin(async move { Err(unexpected(&window)) })
    }

    fn form(
        &self,
        window: String,
    ) -> BoxFuture<'_, Result<webcyclone_core::api::tool_windows::FormContent, ApiError>> {
        Box::pin(async move { Err(unexpected(&window)) })
    }
}

/// The core calls only what the manifest contributes, so this is a defect of the plugin.
fn unexpected(id: &str) -> ApiError {
    ApiError {
        code: "sample.unexpected-call".into(),
        place: format!("plugin sample, {id}"),
        message: "the plugin has nothing for this call".into(),
        expected: "a call for a contribution of the manifest".into(),
        fix: "make the manifest and the handlers agree".into(),
        source: None,
    }
}

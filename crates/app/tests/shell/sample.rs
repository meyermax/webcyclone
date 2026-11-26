//! A plugin whose answers a test writes down beforehand.

use std::{
    collections::{BTreeSet, HashMap},
    sync::{Arc, Mutex},
};

use webcyclone_core::{
    Registry,
    api::{
        BoxFuture, Handlers, Plugin,
        command_handler::CommandHandler,
        commands::{Argument, Command},
        errors::ApiError,
        manifest::{Contribution, Manifest, StringResource},
        tool_window_handler::ToolWindowHandler,
        tool_windows::{ContentKind, ListItem, Location, ToolWindow, ToolWindowEvent, TreeNode},
    },
};

pub const TREE: &str = "sample.tree";
pub const LIST: &str = "sample.list";
pub const TEXT: &str = "sample.text";

/// The command the windows name.
pub const TOGGLE: &str = "sample.toggle";

/// The top level of a tree, where a parent is expected.
pub const TOP: &str = "";

pub fn tool_window(id: &str, location: Location, content: ContentKind) -> ToolWindow {
    ToolWindow {
        id: id.into(),
        title_key: id.replace("sample.", "tool_windows."),
        location,
        icon: None,
        toggle_command: TOGGLE.into(),
        content,
        open_at_start: true,
    }
}

pub fn tree() -> ToolWindow {
    tool_window(TREE, Location::Left, ContentKind::Tree)
}

pub fn list() -> ToolWindow {
    tool_window(LIST, Location::Right, ContentKind::List)
}

pub fn text() -> ToolWindow {
    tool_window(TEXT, Location::Bottom, ContentKind::Text)
}

/// How a handler behaves.
#[derive(Clone, Debug)]
pub enum Answer {
    /// Ids, the ones that end with `/` can be expanded. The lines of a text.
    Content(Vec<String>),
    Error(&'static str),
    Panic,
    /// Never answers.
    Hang,
}

impl Answer {
    pub fn content(lines: &[&str]) -> Self {
        Self::Content(lines.iter().map(|line| (*line).to_owned()).collect())
    }

    async fn give(self) -> Result<Vec<String>, ApiError> {
        match self {
            Self::Content(lines) => Ok(lines),
            Self::Error(message) => Err(ApiError {
                code: "sample.failed".into(),
                place: "plugin sample".into(),
                message: message.into(),
                expected: "a plugin that works".into(),
                fix: "write another answer".into(),
            }),
            Self::Panic => panic!("the sample panics"),
            Self::Hang => std::future::pending().await,
        }
    }
}

#[derive(Default)]
pub struct Sample {
    /// By the window and the parent.
    answers: Mutex<HashMap<(String, String), Answer>>,
    /// How events are handled when not at once.
    pub events: Mutex<Option<Answer>>,
    log: Mutex<Vec<String>>,
}

impl Sample {
    pub fn set(&self, window: &str, parent: &str, answer: Answer) {
        let key = (window.to_owned(), parent.to_owned());
        self.answers.lock().unwrap().insert(key, answer);
    }

    /// What the core asked for since the last time: `tree <parent>`, `list`, `text`, and the events.
    pub fn take_log(&self) -> Vec<String> {
        std::mem::take(&mut self.log.lock().unwrap())
    }

    fn log(&self, entry: String) {
        self.log.lock().unwrap().push(entry);
    }

    fn answer(&self, window: String, parent: &str) -> Answer {
        let answers = self.answers.lock().unwrap();
        let answer = answers.get(&(window, parent.to_owned())).cloned();
        answer.unwrap_or(Answer::Content(Vec::new()))
    }
}

/// A command that does nothing.
pub fn command(id: String) -> Contribution {
    Command {
        id,
        title_key: "plugin.name".into(),
        condition: None,
        parameters: Vec::new(),
    }
    .into()
}

/// For the tool windows that are contributed after everything was withdrawn.
pub fn contribute_toggle(registry: &Registry) {
    let toggle = command(TOGGLE.into());
    registry.contribute("sample", toggle).unwrap();
}

pub fn plugin(sample: Arc<Sample>, mut contributions: Vec<Contribution>) -> Plugin {
    let windows = contributions
        .iter()
        .filter_map(|contribution| match contribution {
            Contribution::ToolWindow(window) => Some(window.toggle_command.clone()),
            _ => None,
        });
    let mut commands: BTreeSet<_> = windows.collect();
    if commands.is_empty() {
        commands.insert(TOGGLE.into());
    }
    contributions.extend(commands.into_iter().map(command));
    Plugin {
        manifest: Manifest {
            id: "sample".into(),
            name_key: "plugin.name".into(),
            version: "0.1.0".into(),
            api_version: "0.2.0".into(),
            contributions,
            strings: vec![StringResource {
                locale: "en".into(),
                toml: include_str!("sample.en.toml").into(),
            }],
        },
        handlers: Handlers {
            command_handler: Some(Arc::new(Nothing)),
            tool_window_handler: Some(sample),
            ..Handlers::default()
        },
    }
}

/// The tests show and hide the windows themselves.
struct Nothing;

impl CommandHandler for Nothing {
    fn run(&self, _: String, _: Vec<Argument>) -> BoxFuture<'_, Result<(), ApiError>> {
        Box::pin(std::future::ready(Ok(())))
    }
}

impl ToolWindowHandler for Sample {
    fn tree_children(
        &self,
        window: String,
        parent: Option<String>,
    ) -> BoxFuture<'_, Result<Vec<TreeNode>, ApiError>> {
        Box::pin(async move {
            let parent = parent.unwrap_or_default();
            self.log(format!("tree {parent}").trim_end().to_owned());
            let nodes = self.answer(window, &parent).give().await?;
            let nodes = nodes.into_iter().map(|id| TreeNode {
                expandable: id.ends_with('/'),
                ..TreeNode::new(id.clone(), label(&id))
            });
            Ok(nodes.collect())
        })
    }

    fn list_items(&self, window: String) -> BoxFuture<'_, Result<Vec<ListItem>, ApiError>> {
        Box::pin(async move {
            self.log("list".to_owned());
            let items = self.answer(window, TOP).give().await?;
            let items = items.into_iter().map(|id| ListItem {
                label: label(&id),
                id,
            });
            Ok(items.collect())
        })
    }

    fn text(&self, window: String) -> BoxFuture<'_, Result<String, ApiError>> {
        Box::pin(async move {
            self.log("text".to_owned());
            Ok(self.answer(window, TOP).give().await?.join("\n"))
        })
    }

    fn event(
        &self,
        _window: String,
        event: ToolWindowEvent,
    ) -> BoxFuture<'_, Result<(), ApiError>> {
        Box::pin(async move {
            self.log(match event {
                ToolWindowEvent::Expanded(id) => format!("expanded {id}"),
                ToolWindowEvent::Selected(id) => format!("selected {id}"),
                ToolWindowEvent::Activated(id) => format!("activated {id}"),
            });
            let answer = self.events.lock().unwrap().clone();
            if let Some(answer) = answer {
                answer.give().await?;
            }
            Ok(())
        })
    }
}

/// The label is not the id.
fn label(id: &str) -> String {
    let name = id.trim_end_matches('/');
    name.rsplit('/').next().unwrap_or(name).to_owned()
}

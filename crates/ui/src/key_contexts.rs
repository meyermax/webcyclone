//! The key contexts of the interface: the names that the conditions of commands and key bindings refer
//! to. They are a part of the contract of plugins: `keymap.wit` lists them, a test compares the lists.

use gpui_kit::KeyContext;
use webcyclone_core::api::tool_windows::{ContentKind, NativeContent, ToolWindow};

/// The main window, whatever is focused in it.
pub const MAIN_WINDOW: &str = "main-window";
/// An editor tab.
pub const EDITOR: &str = "editor";
/// The language of the document in the editor tab. Step 3 of stage 2 gives it its value.
pub const EDITOR_LANGUAGE: &str = "editor-language";
/// A tool window; the value is its id.
pub const TOOL_WINDOW: &str = "tool-window";
/// What is in the tool window: `tree`, `list`, `text` or `native`.
pub const TOOL_WINDOW_CONTENT: &str = "tool-window-content";
/// A tab of a native view (`native-views.wit`); the value is the id of its `editor-view`. The tab of the
/// native views of stage 3 sets it (docs/decisions/0051).
pub const VIEW: &str = "view";

/// All of them.
pub const ALL: [&str; 6] = [
    MAIN_WINDOW,
    EDITOR,
    EDITOR_LANGUAGE,
    TOOL_WINDOW,
    TOOL_WINDOW_CONTENT,
    VIEW,
];

/// The context of the tab of a native view: `view == <id>`. GPUI cannot parse a value with a dot, so it is not
/// written as a text.
pub(crate) fn view(id: &str) -> KeyContext {
    let mut context = KeyContext::default();
    context.set(VIEW, id.to_owned());
    context
}

/// Where a tool window puts the id of its selected node or list item: not a key of a condition (the name
/// has a `:`, which no condition can write), but [`ContextKeys::element`](webcyclone_core::ContextKeys) for
/// a command with the parameter `element` (`menus.wit`).
pub(crate) const ELEMENT: &str = "webcyclone:element";

/// What the selected node of a tree is in the project, when the node has a path (`tree-node.path`): `root` for the
/// root of the project (the empty path, docs/decisions/0140), `directory` for a node that expands, else `file`.
/// A key of the core for its built-in plugins, such as the items of the menu of the window Project that are
/// inactive on the root (UI-23, docs/decisions/0147); not one that `keymap.wit` lists for plugins.
pub const PROJECT_ELEMENT: &str = "project-element";

/// What [`PROJECT_ELEMENT`] says of a node.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProjectElement {
    Root,
    Directory,
    File,
}

impl ProjectElement {
    /// Of a node with a path of the project.
    pub fn of(path: &str, expandable: bool) -> Self {
        match (path, expandable) {
            ("", _) => Self::Root,
            (_, true) => Self::Directory,
            (_, false) => Self::File,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Root => "root",
            Self::Directory => "directory",
            Self::File => "file",
        }
    }
}

/// The tab of the content a tool window shows, when its view has tabs in the title of the window (UI-25,
/// docs/decisions/0150): the id of the tab, such as `console` of the window Git. A key of the core for its built-in
/// plugins, whose views alone have such tabs: the commands of the next and the previous tab of a window and the
/// commands of one tab; not one that `keymap.wit` lists for plugins.
pub const TOOL_WINDOW_TAB: &str = "tool-window-tab";

/// The context of a tool window with its selected element, if it has one, what the element is in the project, and
/// the tab of its content that is shown.
pub(crate) fn tool_window_with(
    tool_window: &ToolWindow,
    element: Option<&str>,
    kind: Option<ProjectElement>,
    tab: Option<&str>,
) -> KeyContext {
    let mut context = self::tool_window(tool_window);
    if let Some(element) = element {
        context.set(ELEMENT, element.to_owned());
    }
    if let Some(kind) = kind {
        context.set(PROJECT_ELEMENT, kind.as_str());
    }
    if let Some(tab) = tab {
        context.set(TOOL_WINDOW_TAB, tab.to_owned());
    }
    context
}

/// GPUI cannot parse a value with a dot, so it is not written as a text.
pub(crate) fn tool_window(tool_window: &ToolWindow) -> KeyContext {
    let content = match tool_window.content {
        ContentKind::Tree => "tree",
        ContentKind::List => "list",
        ContentKind::Text => "text",
        ContentKind::Native(_) => "native",
        ContentKind::Table(_) => "table",
        ContentKind::Form => "form",
    };
    let mut context = KeyContext::default();
    context.set(TOOL_WINDOW, tool_window.id.clone());
    context.set(TOOL_WINDOW_CONTENT, content);
    // The key of a window that takes the keys (`native-content.key-context`): the bindings with it come
    // before the view (`native_views::keys`).
    if let ContentKind::Native(NativeContent {
        key_context: Some(key),
    }) = &tool_window.content
    {
        context.add(key.clone());
    }
    context
}

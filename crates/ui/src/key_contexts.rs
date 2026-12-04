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

/// The context of a tool window with its selected element, if it has one.
pub(crate) fn tool_window_with(tool_window: &ToolWindow, element: Option<&str>) -> KeyContext {
    let mut context = self::tool_window(tool_window);
    if let Some(element) = element {
        context.set(ELEMENT, element.to_owned());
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

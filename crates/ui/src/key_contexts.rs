//! The key contexts of the interface: the names that the conditions of commands and key bindings refer
//! to. They are a part of the contract of plugins: `keymap.wit` lists them, a test compares the lists.

use gpui_kit::KeyContext;
use webcyclone_core::api::tool_windows::{ContentKind, ToolWindow};

/// The main window, whatever is focused in it.
pub const MAIN_WINDOW: &str = "main-window";
/// An editor tab.
pub const EDITOR: &str = "editor";
/// The language of the document in the editor tab. Step 3 of stage 2 gives it its value.
pub const EDITOR_LANGUAGE: &str = "editor-language";
/// A tool window; the value is its id.
pub const TOOL_WINDOW: &str = "tool-window";
/// What is in the tool window: `tree`, `list` or `text`.
pub const TOOL_WINDOW_CONTENT: &str = "tool-window-content";

/// All of them.
pub const ALL: [&str; 5] = [
    MAIN_WINDOW,
    EDITOR,
    EDITOR_LANGUAGE,
    TOOL_WINDOW,
    TOOL_WINDOW_CONTENT,
];

/// GPUI cannot parse a value with a dot, so it is not written as a text.
pub(crate) fn tool_window(tool_window: &ToolWindow) -> KeyContext {
    let content = match tool_window.content {
        ContentKind::Tree => "tree",
        ContentKind::List => "list",
        ContentKind::Text => "text",
    };
    let mut context = KeyContext::default();
    context.set(TOOL_WINDOW, tool_window.id.clone());
    context.set(TOOL_WINDOW_CONTENT, content);
    context
}

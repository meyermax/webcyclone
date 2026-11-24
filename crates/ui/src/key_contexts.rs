//! The key contexts of the interface: the names that the conditions of commands and key bindings refer
//! to. A name or a value is letters, digits, `_` and `-`: GPUI cannot read anything else in a condition.

use gpui_kit::KeyContext;
use webcyclone_core::api::tool_windows::{ContentKind, ToolWindow};

/// The whole main window.
pub const MAIN_WINDOW: &str = "MainWindow";
/// A tool window; with [`TOOL_WINDOW_ID`] and [`TOOL_WINDOW_CONTENT`].
pub const TOOL_WINDOW: &str = "ToolWindow";
/// An editor tab.
pub const EDITOR: &str = "Editor";

/// Which tool window it is, see [`tool_window_id`].
pub const TOOL_WINDOW_ID: &str = "tool_window";
/// `tree`, `list` or `text`.
pub const TOOL_WINDOW_CONTENT: &str = "content";

/// The id of a tool window as a value of a key context: `project-tree_project` for
/// `project-tree.project`. An id has no `_`, so two ids do not become one.
pub fn tool_window_id(id: &str) -> String {
    id.replace('.', "_")
}

pub(crate) fn tool_window(tool_window: &ToolWindow) -> KeyContext {
    let mut context = KeyContext::default();
    context.add(TOOL_WINDOW);
    context.set(TOOL_WINDOW_ID, tool_window_id(&tool_window.id));
    let content = match tool_window.content {
        ContentKind::Tree => "tree",
        ContentKind::List => "list",
        ContentKind::Text => "text",
    };
    context.set(TOOL_WINDOW_CONTENT, content);
    context
}

#[cfg(test)]
mod tests {
    use gpui_kit::KeyBindingContextPredicate;
    use webcyclone_core::api::tool_windows::Location;

    use super::*;

    /// What a condition names is what the interface sets.
    #[test]
    fn ui2_a_condition_finds_a_tool_window_by_its_id() {
        let tree = tool_window(&ToolWindow {
            id: "project-tree.project".into(),
            title_key: "title".into(),
            location: Location::Left,
            content: ContentKind::Tree,
        });
        let main_window = KeyContext::parse(MAIN_WINDOW).unwrap();
        let matches = |condition: &str| {
            let predicate = KeyBindingContextPredicate::parse(condition).expect(condition);
            predicate.eval(&[main_window.clone(), tree.clone()])
        };
        assert!(matches("ToolWindow"));
        assert!(matches("ToolWindow && tool_window == project-tree_project"));
        assert!(matches("content == tree && content != list"));
        assert!(matches("MainWindow > ToolWindow"));
        assert!(!matches("tool_window == project-tree"));
        assert!(!matches("Editor"));
        assert!(
            KeyBindingContextPredicate::parse("tool_window == project-tree.project").is_err(),
            "an id itself cannot be written in a condition"
        );
    }
}

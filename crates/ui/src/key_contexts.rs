//! The key contexts of the interface: the names that the conditions of commands and key bindings refer
//! to. They are a part of the contract of plugins: `keymap.wit` lists them. The window on Rune builds the keys of
//! the place with the focus from them (the station R4 of stage R, docs/decisions/0155).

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

/// What the selected node of a tree is in the project, when the node has a path (`tree-node.path`): `root` for the
/// root of the project (the empty path, docs/decisions/0140), `directory` for a node that expands, else `file`.
/// A key of the core for its built-in plugins, such as the items of the menu of the window Project that are
/// inactive on the root (UI-23, docs/decisions/0147); not one that `keymap.wit` lists for plugins.
pub const PROJECT_ELEMENT: &str = "project-element";

/// A person selected several nodes (U10, docs/decisions/0189): what is done with one of them, such as Rename, is not
/// available then. A key of the core for its built-in plugins, as [`PROJECT_ELEMENT`].
pub const SEVERAL_ELEMENTS: &str = "several-elements";

/// The text in front has tests (R13): the menu of a row of the window Structure runs one of them (N37). A key of the core
/// for its own commands; not one that `keymap.wit` lists for plugins.
pub const TESTS: &str = "tests";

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

/// The window Find has the preview of a refactoring (N17, docs/decisions/0187): Do Refactor and Cancel work. A key of the
/// core for its own commands; not one that `keymap.wit` lists for plugins.
pub const REFACTORING_PREVIEW: &str = "refactoring-preview";

/// A program runs under the debugger (R7, docs/decisions/0203): [`STANDS`] while it stands where the person looks, else
/// [`RUNS`]. A key of the core for its own commands, wherever the focus is; not one that `keymap.wit` lists for plugins.
pub const DEBUGGER: &str = "debugger";
pub const STANDS: &str = "stands";
pub const RUNS: &str = "runs";

/// What the selected row of the window Debug is, when it is a watch (R21): [`WATCH`]. A key of the core for its own
/// commands, as [`DEBUGGER`].
pub const DEBUGGER_ROW: &str = "debugger-row";
pub const WATCH: &str = "watch";

/// The tab of the content a tool window shows, when its view has tabs in the title of the window (UI-25,
/// docs/decisions/0150): the id of the tab, such as `console` of the window Git. A key of the core for its built-in
/// plugins, whose views alone have such tabs: the commands of the next and the previous tab of a window and the
/// commands of one tab; not one that `keymap.wit` lists for plugins.
pub const TOOL_WINDOW_TAB: &str = "tool-window-tab";

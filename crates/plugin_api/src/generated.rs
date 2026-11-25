//! Generated from `crates/plugin_api/wit` (AR-2). Do not edit: change the WIT files and run
//! `sh scripts/update-plugin-api.sh`.
//!
//! The plugin API of WebCyclone: the only description of the contract between the core and a
//! plugin (AR-2). Rust types and traits are generated from these files
//! (`docs/decisions/0007`); since stage 4 the bindings of the WASM host and the TypeScript types of
//! the SDK come from the same files.
//!
//! One API, two trust levels: built-in plugins call it inside the process, third-party plugins are
//! WASM components (stage 4). What a plugin adds is described with data in its manifest
//! (`manifest.contribution`); the core calls the handlers below and draws everything itself (AR-5).
//!
//! Rules that hold for the whole API:
//!
//! - Ids. A plugin id is one or more segments joined with dots; a segment is lowercase letters,
//!   digits and single dashes and starts with a letter: `themes`, `acme.hello`. The id of a
//!   contribution is the plugin id, a dot and one or more segments: `acme.hello.greet`. So the id of
//!   a plugin does not continue the id of another registered plugin, nor the other way round:
//!   `acme` and `acme.hello` cannot be registered together, `acme.hello` and `acme.bye` can.
//! - Texts. What a user reads is a key of the plugin's string resources (`manifest.strings`), never
//!   a literal. Names that come from data, such as file names in a tree, are passed as they are.
//! - Functions marked `async` may take time. The core never waits for them while it handles input
//!   or draws a frame (AR-4). The other functions answer at once from memory.
//! - Handlers have limits: 50 ms for an event, 5 s for a command or a content request. A call
//!   that takes longer is cancelled and ends with an error. Events reach a plugin one at a
//!   time in the order they happened: the next one comes when nothing is left of the handler of the
//!   last one, after a timeout too. Commands and content requests may run at the same time.
//! - Handlers do not block their threads. The ones of a plugin may take two threads at the same time,
//!   or one on a machine with one or two processors; a handler that waits at an `await` takes none.
//!   A call whose handler cannot be started within 5 s ends with an error without being started, and
//!   while the handler of an event does not return, so do the events after it.
//! - After a plugin is removed none of its handlers is started: calls that have not begun end with an
//!   error.
//! - Permissions (PL-14) are checked where a call of a third-party plugin enters the host, before
//!   it reaches a service. Stage 4 adds the check; the functions that need it are marked below.
//!
//! Versions follow semver (PL-4). Before 1.0 a minor version may break the contract.

/// Version of the API (PL-4).
pub const VERSION: &str = "0.1.0";

/// What a plugin with commands implements.
pub mod command_handler {
    pub trait CommandHandler: Send + Sync + 'static {
        /// Runs a command of this plugin. The core has checked the arguments against the parameters.
        /// The limit is 5 s.
        fn run(
            &self,
            command: String,
            args: Vec<super::commands::Argument>,
        ) -> crate::BoxFuture<'_, Result<(), super::errors::ApiError>>;
    }
}

/// Extension point "commands": actions with a stable id that Find Action, shortcuts and other
/// plugins run.
pub mod commands {
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct Parameter {
        /// Not blank, unique in the command.
        pub name: String,
        pub kind: super::values::ValueKind,
        pub required: bool,
    }

    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct Command {
        pub id: String,
        /// Key of the title in the string resources.
        pub title_key: String,
        /// When the command is available; absent means always. See `keymap.key-binding.context` for
        /// the syntax. Where it is not, Find Action shows it as inactive and its keys are free for the
        /// next binding.
        pub condition: Option<String>,
        /// A command with required parameters is run by other code only: Find Action and shortcuts
        /// have nothing to pass.
        pub parameters: Vec<Parameter>,
    }

    #[derive(Clone, Debug, PartialEq)]
    pub struct Argument {
        pub name: String,
        pub value: super::values::Value,
    }

    pub trait Commands: Send + Sync + 'static {
        /// Starts a command of any plugin or of the core and returns without waiting for it to end. The
        /// error says why the command was not started: it is unknown or the arguments do not fit. What
        /// the handler returns goes to the accounting of the plugin that owns the command; an error is
        /// shown to the user too.
        ///
        /// The core registers its own commands the same way. The ones a plugin may rely on in 0.1:
        ///
        /// - `editor.open-file`, parameter `path: text` (as in `project.read-directory`): opens a file of
        ///   the project in an editor tab;
        /// - `ui.select-theme`, parameter `theme: text`: switches to the theme with this id.
        ///
        /// PL-14: a permission check for commands that act on files or processes goes here (stage 4).
        fn execute(
            &self,
            command: String,
            args: Vec<Argument>,
        ) -> Result<(), super::errors::ApiError>;
    }
}

pub mod errors {
    /// An error that a person or an agent can act on (AG-6). The texts are English diagnostics, not
    /// texts of the interface.
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct ApiError {
        /// Stable identifier of the kind of error, `<area>.<reason>`: `commands.unknown`.
        pub code: String,
        /// Where it happened: `plugin themes, command themes.toggle`.
        pub place: String,
        /// What happened.
        pub message: String,
        /// What was expected instead.
        pub expected: String,
        /// How to fix it.
        pub fix: String,
    }
}

/// Extension point "key bindings": shortcuts of commands.
pub mod keymap {
    #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
    pub enum Platform {
        Macos,
        Windows,
        Linux,
    }

    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct KeyBinding {
        /// Id of the command, of this or any other plugin. A command that does not exist is not an
        /// error: the plugin that owns it may be absent.
        pub command: String,
        /// One or more keystrokes separated with spaces. A keystroke is modifiers and a key joined with
        /// dashes, all lowercase: `cmd-shift-a`, `ctrl-k ctrl-s`, `f5`. Modifiers: `ctrl`, `alt`,
        /// `shift`, `fn` and `cmd` (Command on macOS, Win on Windows, Super on Linux). A key is a single
        /// character, `f1` to `f35` or one of `backspace`, `back`, `delete`, `down`, `end`, `enter`,
        /// `escape`, `forward`, `home`, `insert`, `left`, `menu`, `pagedown`, `pageup`, `right`, `space`,
        /// `tab`, `up`.
        pub keys: String,
        /// Where the binding works; empty means everywhere.
        pub platforms: Vec<Platform>,
        /// When the binding works; absent means always. An expression over context keys the core sets:
        /// a key, `key == value`, `key != value`, `!`, `&&`, `||` and parentheses. Keys and values are
        /// ASCII letters, digits, `-`, `_` and `.`. `key != value` holds without the key too.
        ///
        /// The keys say what is focused. These are the ones a plugin may rely on:
        ///
        /// - `main-window`: the main window, whatever is focused in it, but not a palette over it;
        /// - `editor`: an editor tab;
        /// - `tool-window`: a tool window, the value is its id: `tool-window == project-tree.project`;
        /// - `tool-window-content`: what is in the tool window: `tree`, `list` or `text`.
        ///
        /// A binding without a condition, or with one that holds in a palette too, such as `!editor`,
        /// takes its keys from the palette: Enter, Escape, the arrows, letters. Add `main-window` to
        /// leave them to it: `main-window && !editor`.
        pub context: Option<String>,
    }
}

/// What the core knows about a plugin before it runs any of its code (PL-2, PL-3). A built-in plugin
/// fills the record in; for a third-party plugin the host reads it from `plugin.toml` (stage 4), so
/// this interface is not a part of the world.
pub mod manifest {
    /// What a plugin adds, one case per extension point. Which trust level a point needs is decided
    /// by the core; in 0.1 all of them are open to third-party plugins.
    #[derive(Clone, Debug, PartialEq)]
    pub enum Contribution {
        Command(super::commands::Command),
        KeyBinding(super::keymap::KeyBinding),
        Setting(super::settings::Setting),
        ToolWindow(super::tool_windows::ToolWindow),
        Theme(super::themes::Theme),
    }

    /// The texts of the plugin in one language.
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct StringResource {
        /// `en`, `pt-BR`.
        pub locale: String,
        /// TOML: tables and strings. The key of a text is its path: `commands.greet`. A key is given once.
        pub toml: String,
    }

    #[derive(Clone, Debug, PartialEq)]
    pub struct Manifest {
        pub id: String,
        /// Version of the plugin, semver.
        pub version: String,
        /// Version of this API the plugin is written for, semver. The core accepts the plugin when its
        /// own version is compatible: `0.1.2` works with 0.1.2 and later 0.1.x, `1.2.0` with 1.2.0 and
        /// later 1.x.
        pub api_version: String,
        pub contributions: Vec<Contribution>,
        /// English is required when a contribution has texts. What a contribution shows is not blank in
        /// any language.
        pub strings: Vec<StringResource>,
    }
}

/// The open project.
///
/// Paths are relative to the root of the project, with `/` between the names and without `.` and
/// `..`; the root itself is the empty string.
pub mod project {
    #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
    pub enum EntryKind {
        File,
        Directory,
        /// A socket, a device, a broken symbolic link.
        Other,
    }

    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct DirectoryEntry {
        pub name: String,
        /// For a symbolic link it is the kind of what the link points to.
        pub kind: EntryKind,
        pub symbolic_link: bool,
    }

    pub trait Project: Send + Sync + 'static {
        /// The absolute path of the root, for showing to the user.
        fn root(&self) -> String;
        /// The entries of a directory, without its subdirectories' content, in no particular order.
        /// Entries whose names are not Unicode are left out.
        ///
        /// PL-14: the permission to read files is checked here (stage 4).
        fn read_directory(
            &self,
            path: String,
        ) -> crate::BoxFuture<'_, Result<Vec<DirectoryEntry>, super::errors::ApiError>>;
    }
}

/// Extension point "settings": the schema of what a plugin lets its user configure.
pub mod settings {
    #[derive(Clone, Debug, PartialEq)]
    pub struct Setting {
        /// Also the place in the settings file: `themes.current` is `current` in the table `[themes]`.
        pub key: String,
        pub kind: super::values::ValueKind,
        /// Has the kind `kind`.
        pub default: super::values::Value,
        /// Key of the description in the string resources.
        pub description_key: String,
    }

    pub trait Settings: Send + Sync + 'static {
        /// The current value of a setting of any plugin or of the core.
        ///
        /// PL-14: what a third-party plugin may read is checked here (stage 4).
        fn get(&self, key: String) -> Result<super::values::Value, super::errors::ApiError>;
    }
}

/// What a plugin that reacts to changes of its settings implements.
pub mod settings_handler {
    pub trait SettingsHandler: Send + Sync + 'static {
        /// Event: the value of a setting of this plugin changed. The limit is 50 ms.
        fn changed(
            &self,
            key: String,
            value: super::values::Value,
        ) -> crate::BoxFuture<'_, Result<(), super::errors::ApiError>>;
    }
}

/// Extension point "themes": a color theme is data.
pub mod themes {
    #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
    pub enum Appearance {
        Light,
        Dark,
    }

    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct Color {
        pub red: u8,
        pub green: u8,
        pub blue: u8,
        pub alpha: u8,
    }

    /// What a color is used for.
    #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
    pub enum ColorRole {
        /// The window behind everything else.
        Background,
        Foreground,
        /// Text of secondary importance, such as a description.
        MutedForeground,
        Border,
        /// The color that marks what is active: a default button, the focused tab.
        Accent,
        AccentForeground,
        /// The ring around the focused element.
        FocusBorder,
        /// Selected text.
        Selection,
        Caret,
        Link,
        /// Tool windows.
        PanelBackground,
        PanelForeground,
        TitleBarBackground,
        StatusBarBackground,
        TabBarBackground,
        TabActiveBackground,
        TabActiveForeground,
        /// A row of a tree or a list.
        RowHoverBackground,
        RowSelectedBackground,
        /// Menus, palettes and hints.
        PopupBackground,
        PopupForeground,
        InputBorder,
        Scrollbar,
        Error,
        Warning,
        Success,
        Info,
    }

    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct ThemeColor {
        pub role: ColorRole,
        pub color: Color,
    }

    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct Theme {
        pub id: String,
        /// Key of the name in the string resources.
        pub name_key: String,
        pub appearance: Appearance,
        /// A role that is not listed keeps the color the core has for this appearance.
        pub colors: Vec<ThemeColor>,
    }
}

/// What a plugin with tool windows implements. The core calls the function of the content kind of
/// the window; a plugin answers the other ones with an error.
pub mod tool_window_handler {
    pub trait ToolWindowHandler: Send + Sync + 'static {
        /// The children of a tree node in the order they are shown; without `parent` the top level.
        /// The limit is 5 s.
        fn tree_children(
            &self,
            window: String,
            parent: Option<String>,
        ) -> crate::BoxFuture<'_, Result<Vec<super::tool_windows::TreeNode>, super::errors::ApiError>>;
        /// The items of a list in the order they are shown. The limit is 5 s.
        fn list_items(
            &self,
            window: String,
        ) -> crate::BoxFuture<'_, Result<Vec<super::tool_windows::ListItem>, super::errors::ApiError>>;
        /// The text of the window. The limit is 5 s.
        fn text(
            &self,
            window: String,
        ) -> crate::BoxFuture<'_, Result<String, super::errors::ApiError>>;
        /// Event: the user did something in the window. The limit is 50 ms: start a command for anything
        /// longer.
        fn event(
            &self,
            window: String,
            event: super::tool_windows::ToolWindowEvent,
        ) -> crate::BoxFuture<'_, Result<(), super::errors::ApiError>>;
    }
}

/// Extension point "tool windows": panels around the editor. The plugin describes the content with
/// data, the core draws it (AR-5).
///
/// The core asks for the content when it has to show it, and for a tree one level at a time, so a
/// project with 100 thousand files costs as much as the part of it that is expanded. When the
/// content changes, the plugin calls `refresh` and the core asks again.
pub mod tool_windows {
    #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
    pub enum Location {
        Left,
        Right,
        Bottom,
    }

    /// What the window shows and which function of `tool-window-handler` the core calls for it.
    #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
    pub enum ContentKind {
        /// `tree-children`
        Tree,
        /// `list-items`
        List,
        /// `text`
        Text,
    }

    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct ToolWindow {
        pub id: String,
        /// Key of the title in the string resources.
        pub title_key: String,
        /// Where the window is placed until the user moves it.
        pub location: Location,
        pub content: ContentKind,
    }

    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct TreeNode {
        /// Unique in the window and stable: after `refresh` the core finds the expanded and the
        /// selected nodes by their ids.
        pub id: String,
        pub label: String,
        /// The node may have children. The core asks for them when the user expands the node.
        pub expandable: bool,
    }

    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct ListItem {
        /// Unique in the window and stable, see `tree-node.id`.
        pub id: String,
        pub label: String,
    }

    /// What the user did in the window. The payload is the id of a tree node or a list item.
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub enum ToolWindowEvent {
        /// Expanded a tree node. A notification only: the core asks for the children itself.
        Expanded(String),
        /// Moved the selection to an element.
        Selected(String),
        /// Pressed Enter on an element or double-clicked it.
        Activated(String),
    }

    pub trait ToolWindows: Send + Sync + 'static {
        /// Says that the content changed, so the core has to ask for it again. `parent` limits the change
        /// to the children of one tree node; absent means the whole window. Returns without waiting. The
        /// core joins repeated calls and asks for nothing while the window is hidden.
        fn refresh(
            &self,
            window: String,
            parent: Option<String>,
        ) -> Result<(), super::errors::ApiError>;
        /// Shows the window and moves the focus to it; hides it if it already has the focus.
        fn toggle(&self, window: String) -> Result<(), super::errors::ApiError>;
    }
}

pub mod values {
    /// The type of a setting or of a command argument.
    #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
    pub enum ValueKind {
        Boolean,
        Integer,
        Number,
        Text,
        Texts,
    }

    /// The value of a setting or of a command argument.
    #[derive(Clone, Debug, PartialEq)]
    pub enum Value {
        Boolean(bool),
        Integer(i64),
        Number(f64),
        Text(String),
        Texts(Vec<String>),
    }
}

/// What a plugin calls (imports) and what it implements (exports).
pub mod plugin {
    use std::sync::Arc;

    /// The services of the host that a plugin calls.
    #[derive(Clone)]
    pub struct Imports {
        pub commands: Arc<dyn super::commands::Commands>,
        pub settings: Arc<dyn super::settings::Settings>,
        pub tool_windows: Arc<dyn super::tool_windows::ToolWindows>,
        pub project: Arc<dyn super::project::Project>,
    }

    /// The handlers a plugin implements: only the ones its contributions need.
    #[derive(Clone, Default)]
    pub struct Exports {
        pub command_handler: Option<Arc<dyn super::command_handler::CommandHandler>>,
        pub settings_handler: Option<Arc<dyn super::settings_handler::SettingsHandler>>,
        pub tool_window_handler: Option<Arc<dyn super::tool_window_handler::ToolWindowHandler>>,
    }
}

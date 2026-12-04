//! Extension points and who may use them.

use std::fmt;

use crate::api::{languages::Feature, manifest::Contribution, tool_windows::ContentKind};

/// How much the core trusts a plugin. It is decided by the code that registers the plugin, the
/// plugin cannot state it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum TrustLevel {
    /// Written by the user or an agent, runs inside WASM with the permissions it was given (AR-5).
    ThirdParty,
    /// A crate of this repository, linked into the application.
    BuiltIn,
}

impl fmt::Display for TrustLevel {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::ThirdParty => "third-party",
            Self::BuiltIn => "built-in",
        })
    }
}

/// What a plugin can add to: one point per case of `manifest.contribution`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ExtensionPoint {
    Commands,
    KeyBindings,
    Settings,
    ToolWindows,
    Themes,
    MenuItems,
    DocumentListeners,
    ProjectListeners,
    LanguageProviders,
    SearchSources,
    StatusItems,
    Notifications,
    BackgroundTasks,
    Processes,
    Downloads,
    EditorViews,
    VcsProviders,
    PickLists,
    TextPrompts,
    TerminalProviders,
    Confirmations,
    Languages,
    LanguageServers,
    DecorationSources,
}

impl ExtensionPoint {
    pub const ALL: [Self; 24] = [
        Self::Commands,
        Self::KeyBindings,
        Self::Settings,
        Self::ToolWindows,
        Self::Themes,
        Self::MenuItems,
        Self::DocumentListeners,
        Self::ProjectListeners,
        Self::LanguageProviders,
        Self::SearchSources,
        Self::StatusItems,
        Self::Notifications,
        Self::BackgroundTasks,
        Self::Processes,
        Self::Downloads,
        Self::EditorViews,
        Self::VcsProviders,
        Self::PickLists,
        Self::TextPrompts,
        Self::TerminalProviders,
        Self::Confirmations,
        Self::Languages,
        Self::LanguageServers,
        Self::DecorationSources,
    ];

    /// The point a contribution goes to.
    pub fn of(contribution: &Contribution) -> Self {
        match contribution {
            Contribution::Command(_) => Self::Commands,
            Contribution::KeyBinding(_) => Self::KeyBindings,
            Contribution::Setting(_) => Self::Settings,
            Contribution::ToolWindow(_) => Self::ToolWindows,
            Contribution::Theme(_) => Self::Themes,
            Contribution::MenuItem(_) => Self::MenuItems,
            Contribution::DocumentListener(_) => Self::DocumentListeners,
            Contribution::ProjectListener(_) => Self::ProjectListeners,
            Contribution::LanguageProvider(_) => Self::LanguageProviders,
            Contribution::SearchSource(_) => Self::SearchSources,
            Contribution::StatusItem(_) => Self::StatusItems,
            Contribution::Notification(_) => Self::Notifications,
            Contribution::BackgroundTask(_) => Self::BackgroundTasks,
            Contribution::Process(_) => Self::Processes,
            Contribution::Download(_) => Self::Downloads,
            Contribution::EditorView(_) => Self::EditorViews,
            Contribution::VcsProvider(_) => Self::VcsProviders,
            Contribution::PickList(_) => Self::PickLists,
            Contribution::TextPrompt(_) => Self::TextPrompts,
            Contribution::TerminalProvider(_) => Self::TerminalProviders,
            Contribution::Confirmation(_) => Self::Confirmations,
            Contribution::Language(_) => Self::Languages,
            Contribution::LanguageServer(_) => Self::LanguageServers,
            Contribution::DecorationSource(_) => Self::DecorationSources,
        }
    }

    /// The trust level a plugin needs to contribute to the point. What is not in the list of the
    /// specification for third-party plugins (PL-5 to PL-13) is for built-in plugins only
    /// (docs/decisions/0019, 0021, 0051). Stage 4 opens processes (PL-12), lists of choices, text prompts
    /// and confirmations, which the core draws with the name of the plugin, the languages and their servers
    /// (PL-11), decorations and the language providers of quick fixes (PL-8, `contribution_trust`):
    /// docs/decisions/0069, 0070.
    pub fn required_trust(self) -> TrustLevel {
        match self {
            Self::Commands
            | Self::KeyBindings
            | Self::Settings
            | Self::ToolWindows
            | Self::Themes
            | Self::MenuItems
            | Self::DocumentListeners
            | Self::ProjectListeners
            | Self::LanguageProviders
            | Self::SearchSources
            | Self::StatusItems
            | Self::Notifications
            | Self::Processes
            | Self::PickLists
            | Self::TextPrompts
            | Self::Confirmations
            | Self::Languages
            | Self::LanguageServers
            | Self::DecorationSources => TrustLevel::ThirdParty,
            Self::BackgroundTasks
            | Self::Downloads
            | Self::EditorViews
            | Self::VcsProviders
            | Self::TerminalProviders => TrustLevel::BuiltIn,
        }
    }

    /// Whether the point takes one contribution in a registry, whoever makes it (docs/decisions/0051).
    pub fn takes_one(self) -> bool {
        matches!(self, Self::VcsProviders | Self::TerminalProviders)
    }
}

/// The trust level that a contribution needs whatever its point says: a tool window that a plugin draws
/// itself is for built-in plugins only (AR-5, docs/decisions/0051), and so is a language provider with a
/// feature other than `code-actions`: a third-party plugin publishes diagnostics and gives the quick fixes of
/// them (PL-8), the rest comes from language servers (docs/decisions/0069).
pub fn contribution_trust(contribution: &Contribution) -> TrustLevel {
    match contribution {
        Contribution::ToolWindow(window) if matches!(window.content, ContentKind::Native(_)) => {
            TrustLevel::BuiltIn
        }
        Contribution::LanguageProvider(provider)
            if provider
                .features
                .iter()
                .any(|feature| *feature != Feature::CodeActions) =>
        {
            TrustLevel::BuiltIn
        }
        _ => TrustLevel::ThirdParty,
    }
}

impl fmt::Display for ExtensionPoint {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Commands => "commands",
            Self::KeyBindings => "key bindings",
            Self::Settings => "settings",
            Self::ToolWindows => "tool windows",
            Self::Themes => "themes",
            Self::MenuItems => "menu items",
            Self::DocumentListeners => "document listeners",
            Self::ProjectListeners => "project listeners",
            Self::LanguageProviders => "language providers",
            Self::SearchSources => "search sources",
            Self::StatusItems => "status items",
            Self::Notifications => "notifications",
            Self::BackgroundTasks => "background tasks",
            Self::Processes => "processes",
            Self::Downloads => "downloads",
            Self::EditorViews => "editor views",
            Self::VcsProviders => "version control",
            Self::PickLists => "pick lists",
            Self::TextPrompts => "text prompts",
            Self::TerminalProviders => "terminal providers",
            Self::Confirmations => "confirmations",
            Self::Languages => "languages",
            Self::LanguageServers => "language servers",
            Self::DecorationSources => "decoration sources",
        })
    }
}

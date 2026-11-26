//! Extension points and who may use them.

use std::fmt;

use crate::api::manifest::Contribution;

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
}

impl ExtensionPoint {
    pub const ALL: [Self; 15] = [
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
        }
    }

    /// The trust level a plugin needs to contribute to the point. What is not in the list of the
    /// specification for third-party plugins (PL-5 to PL-13) is for built-in plugins only
    /// (docs/decisions/0019, 0021).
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
            | Self::SearchSources
            | Self::StatusItems
            | Self::Notifications => TrustLevel::ThirdParty,
            Self::LanguageProviders | Self::BackgroundTasks | Self::Processes | Self::Downloads => {
                TrustLevel::BuiltIn
            }
        }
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
        })
    }
}

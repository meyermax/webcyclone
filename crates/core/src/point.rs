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
}

impl ExtensionPoint {
    pub const ALL: [Self; 5] = [
        Self::Commands,
        Self::KeyBindings,
        Self::Settings,
        Self::ToolWindows,
        Self::Themes,
    ];

    /// The point a contribution goes to.
    pub fn of(contribution: &Contribution) -> Self {
        match contribution {
            Contribution::Command(_) => Self::Commands,
            Contribution::KeyBinding(_) => Self::KeyBindings,
            Contribution::Setting(_) => Self::Settings,
            Contribution::ToolWindow(_) => Self::ToolWindows,
            Contribution::Theme(_) => Self::Themes,
        }
    }

    /// The trust level a plugin needs to contribute to the point (docs/decisions/0004). All points of
    /// stage 1 are open; native views (stage 3) will be for built-in plugins only.
    pub fn required_trust(self) -> TrustLevel {
        match self {
            Self::Commands
            | Self::KeyBindings
            | Self::Settings
            | Self::ToolWindows
            | Self::Themes => TrustLevel::ThirdParty,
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
        })
    }
}

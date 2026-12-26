//! The keymap: which keys run which commands.
//!
//! Four layers, a later one has priority: the default keymap of the platform, the key bindings that
//! plugins contribute, the ready keymap that the person chose ([`Scheme`]), the keymap file of the user. Inside a layer the binding that comes later has
//! priority. [`KeymapStore`] resolves them into a [`Keymap`] whenever something changes.

mod double_tap;
mod edit;
mod file;
mod keys;
mod reserved;
mod resolve;
mod scheme;
mod store;
#[cfg(test)]
mod tests;
mod trial;

use std::{collections::BTreeMap, fmt};

use crate::{
    api::{errors::ApiError, keymap::Platform},
    condition::Condition,
    id::PluginId,
};

pub use double_tap::{
    DOUBLE_TAP_INTERVAL_DEFAULT, DOUBLE_TAP_INTERVAL_SETTING, DOUBLE_TAP_INTERVALS,
    DOUBLE_TAP_MODIFIERS, double_tap_interval,
};
pub use edit::NewBinding;
pub use keys::{Keys, Keystroke, Modifiers};
pub(crate) use reserved::types_text;
pub use reserved::{Reserved, SystemShortcut, system_shortcuts, typing_context_keys};
pub use scheme::{KEYMAP_SETTING, Scheme};
pub use store::{KeymapChanges, KeymapStore, Reload};
pub use trial::Trial;

/// The bindings of the default keymap of the core on `platform`: their keys, their contexts and commands. The
/// registry does not let a third-party plugin take them (docs/decisions/0084). Parsed once for each platform: the
/// registry asks for every plugin it registers (docs/decisions/0087).
pub(crate) fn default_bindings(platform: Platform) -> &'static [(Keys, Option<Condition>, String)] {
    type Parsed = std::sync::OnceLock<Vec<(Keys, Option<Condition>, String)>>;
    static PARSED: [Parsed; 3] = [const { Parsed::new() }; 3];
    let index = match platform {
        Platform::Macos => 0,
        Platform::Windows => 1,
        Platform::Linux => 2,
    };
    PARSED[index].get_or_init(|| {
        let parsed = resolve::default_keymap(platform);
        let bindings = parsed.file.map(|file| file.bindings).unwrap_or_default();
        let here = bindings.into_iter().filter(|binding| {
            binding.platforms.is_empty() || binding.platforms.contains(&platform)
        });
        here.map(|binding| (binding.keys, binding.context, binding.command))
            .collect()
    })
}

/// The name of a platform as people say it: `macOS`, `Windows`, `Linux`.
pub fn platform_name(platform: Platform) -> &'static str {
    match platform {
        Platform::Macos => "macOS",
        Platform::Windows => "Windows",
        Platform::Linux => "Linux",
    }
}

/// The bindings in force, on one platform.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Keymap {
    bindings: Vec<Binding>,
    /// Every binding of the default keymap and of the plugins on this platform, also the ones the file of the user
    /// takes away.
    below: Vec<resolve::Below>,
    conflicts: Vec<Conflict>,
    clashes: Vec<Clash>,
    problems: Vec<ApiError>,
    shortcuts: BTreeMap<String, Vec<Keys>>,
}

impl Keymap {
    /// What the keys run, the binding with the highest priority last. Only actions: a binding of a
    /// command that does not exist waits for its plugin and is not here.
    pub fn bindings(&self) -> &[Binding] {
        &self.bindings
    }

    /// Whether a person presses `keys` for something already: a binding in force, or one of the default keymap or of
    /// a plugin that the file of the user takes away — the person may bring it back. A chord whose start is bound,
    /// or which starts such keys, counts (AG-5, docs/decisions/0097, review A of stage 5).
    pub fn is_occupied(&self, keys: &Keys) -> bool {
        let strokes = keys.keystrokes();
        let overlaps = |other: &Keys| {
            let other = other.keystrokes();
            other.starts_with(strokes) || strokes.starts_with(other)
        };
        self.bindings.iter().any(|binding| overlaps(&binding.keys))
            || self.below.iter().any(|below| overlaps(&below.keys))
    }

    /// The keys that run a command now, the ones with the highest priority first. Keys that always
    /// run something else are not here.
    pub fn shortcuts(&self, command: &str) -> &[Keys] {
        self.shortcuts.get(command).map_or(&[], Vec::as_slice)
    }

    /// The same keys run different commands.
    pub fn conflicts(&self) -> &[Conflict] {
        &self.conflicts
    }

    /// Bindings whose keys the system or typing takes, in the order of [`Keymap::bindings`]. Only the
    /// bindings that run their command somewhere are here.
    pub fn clashes(&self) -> &[Clash] {
        &self.clashes
    }

    /// What could not be used: errors of the keymap file and of the contributions of plugins.
    pub fn problems(&self) -> &[ApiError] {
        &self.problems
    }
}

/// Keys that run an action.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Binding {
    pub command: String,
    pub keys: Keys,
    /// When the binding works, as it was written.
    pub context: Option<Condition>,
    /// When the keys run the command: the binding works and the command is available. `None` means
    /// always.
    pub when: Option<Condition>,
    pub source: Source,
}

/// Where a binding is declared. The order is the priority of the layers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Source {
    /// The default keymap of the platform.
    Default,
    /// A contribution.
    Plugin(PluginId),
    /// The keymap file of the user.
    User { line: usize },
}

impl Source {
    fn layer(&self) -> u8 {
        match self {
            Self::Default => 0,
            Self::Plugin(_) => 1,
            Self::User { .. } => 2,
        }
    }
}

impl fmt::Display for Source {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Default => f.write_str("default keymap"),
            Self::Plugin(plugin) => write!(f, "plugin {plugin}"),
            Self::User { line } => write!(f, "keymap file, line {line}"),
        }
    }
}

/// Two bindings of the same keys to different commands, in a context where both work.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Conflict {
    /// What the keys run in that context.
    pub winner: Binding,
    pub loser: Binding,
    pub reason: Reason,
}

/// A binding whose keys something else takes too.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Clash {
    pub binding: Binding,
    pub reserved: Reserved,
}

/// A diagnostic, in English.
impl fmt::Display for Clash {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Binding {
            keys,
            command,
            source,
            ..
        } = &self.binding;
        match self.reserved {
            Reserved::System(shortcut) => {
                write!(
                    f,
                    "{keys}: {command} ({source}) takes a shortcut of the system: {shortcut:?}"
                )
            }
            Reserved::Typing => {
                write!(f, "{keys}: {command} ({source}) takes the keys from typing")
            }
        }
    }
}

/// Why a binding wins.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reason {
    /// Its layer has priority.
    HigherLayer,
    /// It comes later in the same layer.
    LaterInLayer,
}

/// A diagnostic, in English.
impl fmt::Display for Conflict {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Self {
            winner,
            loser,
            reason,
        } = self;
        let reason = match reason {
            Reason::HigherLayer => "its layer has priority",
            Reason::LaterInLayer => "it comes later in the same layer",
        };
        write!(
            f,
            "{}: {} ({}) wins over {} ({}): {reason}",
            winner.keys, winner.command, winner.source, loser.command, loser.source
        )
    }
}

/// The platform this build is for.
pub fn current_platform() -> Platform {
    if cfg!(target_os = "macos") {
        Platform::Macos
    } else if cfg!(target_os = "windows") {
        Platform::Windows
    } else {
        Platform::Linux
    }
}

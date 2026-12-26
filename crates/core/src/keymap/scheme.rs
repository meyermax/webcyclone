//! The ready keymaps (U59, UI-134, docs/decisions/0191): the keys of another editor for those who come from it. Each is a
//! file as the one of the person, over the default keymap and the keys of the plugins: what it binds, it takes away from
//! every command below that works in the same place, so that it leaves no conflicts. What it does not name stays. The file
//! of the person is over all of them, whichever is chosen.

use std::{collections::HashMap, sync::Arc};

use super::{
    Binding,
    file::{self, ParsedFile},
};
use crate::{
    api::commands::Command,
    condition::{Condition, can_hold},
    registry::Entry,
};

/// The setting with the id of the keymap.
pub const KEYMAP_SETTING: &str = "ui.keymap";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Scheme {
    /// The default keymap of the platform alone.
    #[default]
    Default,
    VsCode,
    Sublime,
}

impl Scheme {
    pub const ALL: [Self; 3] = [Self::Default, Self::VsCode, Self::Sublime];

    pub fn id(self) -> &'static str {
        match self {
            Self::Default => "default",
            Self::VsCode => "vscode",
            Self::Sublime => "sublime",
        }
    }

    /// The keymap of an id; an unknown one is the default.
    pub fn of(id: &str) -> Self {
        let mut all = Self::ALL.into_iter();
        all.find(|scheme| scheme.id() == id).unwrap_or_default()
    }

    /// Its bindings; none of the default one. The errors are defects of the application, a test looks for them.
    pub(super) fn file(self) -> ParsedFile {
        let (text, name) = match self {
            Self::Default => ("", "default"),
            Self::VsCode => (include_str!("../../keymaps/vscode.toml"), "vscode.toml"),
            Self::Sublime => (include_str!("../../keymaps/sublime.toml"), "sublime.toml"),
        };
        file::parse(text, name)
    }
}

/// Whether a binding of a ready keymap takes the keys of one below: they begin alike and work in the same place. The one of a
/// command that is not there takes nothing.
pub(super) fn takes(
    over: &Binding,
    below: &Binding,
    commands: &HashMap<String, Arc<Entry<Command>>>,
) -> bool {
    if !(over.keys.starts_with(&below.keys) || below.keys.starts_with(&over.keys)) {
        return false;
    }
    let Some(command) = commands.get(&over.command) else {
        return false;
    };
    let of = |command: &Arc<Entry<Command>>| {
        let condition = command.value.condition.as_deref()?;
        Condition::parse(condition).ok()
    };
    let both = Condition::all([
        over.context.clone(),
        of(command),
        below.context.clone(),
        commands.get(&below.command).and_then(of),
    ]);
    both.is_none_or(|both| can_hold(&both))
}

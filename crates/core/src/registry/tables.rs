//! The contributions, one table per extension point.

use std::{
    collections::{BTreeMap, HashMap},
    sync::Arc,
};

use crate::{
    api::{
        commands::Command, keymap::KeyBinding, manifest::Contribution, settings::Setting,
        themes::Theme, tool_windows::ToolWindow,
    },
    id::{ContributionId, PluginId},
    point::ExtensionPoint,
};

/// A contribution in the registry.
#[derive(Debug)]
pub struct Entry<T> {
    pub id: ContributionId,
    pub plugin: PluginId,
    pub value: T,
}

/// What can be contributed: one type per extension point.
pub trait Contributed: Stored {
    const POINT: ExtensionPoint;

    /// The id the plugin gave, unique in the point.
    fn key(&self) -> Option<&str>;
}

/// Where a type is stored. Public only as a bound: the set of points is closed.
pub trait Stored: Sized + Send + Sync + 'static {
    fn table(tables: &Tables) -> &Table<Self>;
}

pub struct Table<T> {
    entries: BTreeMap<ContributionId, Arc<Entry<T>>>,
    by_key: HashMap<String, ContributionId>,
}

impl<T> Default for Table<T> {
    fn default() -> Self {
        Self {
            entries: BTreeMap::new(),
            by_key: HashMap::new(),
        }
    }
}

impl<T: Contributed> Table<T> {
    fn insert(&mut self, id: ContributionId, plugin: &PluginId, value: T) {
        if let Some(key) = value.key() {
            self.by_key.insert(key.to_owned(), id);
        }
        let plugin = plugin.clone();
        self.entries
            .insert(id, Arc::new(Entry { id, plugin, value }));
    }

    fn remove(&mut self, id: ContributionId) {
        let entry = self.entries.remove(&id);
        if let Some(key) = entry.as_ref().and_then(|entry| entry.value.key()) {
            self.by_key.remove(key);
        }
    }

    pub(super) fn find(&self, key: &str) -> Option<Arc<Entry<T>>> {
        self.get(*self.by_key.get(key)?)
    }

    pub(super) fn get(&self, id: ContributionId) -> Option<Arc<Entry<T>>> {
        self.entries.get(&id).cloned()
    }

    pub(super) fn all(&self) -> Vec<Arc<Entry<T>>> {
        self.entries.values().cloned().collect()
    }

    fn owner(&self, key: &str) -> Option<PluginId> {
        Some(self.find(key)?.plugin.clone())
    }
}

#[derive(Default)]
pub struct Tables {
    commands: Table<Command>,
    key_bindings: Table<KeyBinding>,
    settings: Table<Setting>,
    tool_windows: Table<ToolWindow>,
    themes: Table<Theme>,
}

impl Tables {
    pub(super) fn insert(
        &mut self,
        id: ContributionId,
        plugin: &PluginId,
        contribution: Contribution,
    ) {
        match contribution {
            Contribution::Command(value) => self.commands.insert(id, plugin, value),
            Contribution::KeyBinding(value) => self.key_bindings.insert(id, plugin, value),
            Contribution::Setting(value) => self.settings.insert(id, plugin, value),
            Contribution::ToolWindow(value) => self.tool_windows.insert(id, plugin, value),
            Contribution::Theme(value) => self.themes.insert(id, plugin, value),
        }
    }

    pub(super) fn remove(&mut self, point: ExtensionPoint, id: ContributionId) {
        match point {
            ExtensionPoint::Commands => self.commands.remove(id),
            ExtensionPoint::KeyBindings => self.key_bindings.remove(id),
            ExtensionPoint::Settings => self.settings.remove(id),
            ExtensionPoint::ToolWindows => self.tool_windows.remove(id),
            ExtensionPoint::Themes => self.themes.remove(id),
        }
    }

    /// The plugin that has this id in the point.
    pub(super) fn owner(&self, point: ExtensionPoint, key: &str) -> Option<PluginId> {
        match point {
            ExtensionPoint::Commands => self.commands.owner(key),
            ExtensionPoint::KeyBindings => self.key_bindings.owner(key),
            ExtensionPoint::Settings => self.settings.owner(key),
            ExtensionPoint::ToolWindows => self.tool_windows.owner(key),
            ExtensionPoint::Themes => self.themes.owner(key),
        }
    }
}

impl Stored for Command {
    fn table(tables: &Tables) -> &Table<Self> {
        &tables.commands
    }
}

impl Contributed for Command {
    const POINT: ExtensionPoint = ExtensionPoint::Commands;

    fn key(&self) -> Option<&str> {
        Some(&self.id)
    }
}

impl Stored for KeyBinding {
    fn table(tables: &Tables) -> &Table<Self> {
        &tables.key_bindings
    }
}

impl Contributed for KeyBinding {
    const POINT: ExtensionPoint = ExtensionPoint::KeyBindings;

    fn key(&self) -> Option<&str> {
        None
    }
}

impl Stored for Setting {
    fn table(tables: &Tables) -> &Table<Self> {
        &tables.settings
    }
}

impl Contributed for Setting {
    const POINT: ExtensionPoint = ExtensionPoint::Settings;

    fn key(&self) -> Option<&str> {
        Some(&self.key)
    }
}

impl Stored for ToolWindow {
    fn table(tables: &Tables) -> &Table<Self> {
        &tables.tool_windows
    }
}

impl Contributed for ToolWindow {
    const POINT: ExtensionPoint = ExtensionPoint::ToolWindows;

    fn key(&self) -> Option<&str> {
        Some(&self.id)
    }
}

impl Stored for Theme {
    fn table(tables: &Tables) -> &Table<Self> {
        &tables.themes
    }
}

impl Contributed for Theme {
    const POINT: ExtensionPoint = ExtensionPoint::Themes;

    fn key(&self) -> Option<&str> {
        Some(&self.id)
    }
}

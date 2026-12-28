//! The contributions, one table per extension point.

use std::{
    collections::{BTreeMap, HashMap},
    sync::Arc,
};

use crate::{
    api::{
        background::BackgroundTask,
        commands::Command,
        decorations::DecorationSource,
        dialogs::{Confirmation, TextPrompt},
        downloads::Download,
        keymap::KeyBinding,
        language_servers::LanguageServer,
        languages::{Language, LanguageProvider},
        listeners::{DocumentListener, ProjectListener},
        manifest::Contribution,
        menus::MenuItem,
        native_views::EditorView,
        notifications::Notification,
        pick_lists::PickList,
        processes::Process,
        search::SearchSource,
        settings::Setting,
        status_bar::StatusItem,
        terminals::TerminalProvider,
        themes::Theme,
        tool_windows::ToolWindow,
        vcs::VcsProvider,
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
    fn table_mut(tables: &mut Tables) -> &mut Table<Self>;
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
        let Some(key) = entry.as_ref().and_then(|entry| entry.value.key()) else {
            return;
        };
        if self.by_key.get(key) != Some(&id) {
            return;
        }
        // Another one that is called the same has the name again (`check::gives_way`).
        let mut others = self.entries.iter();
        match others.find(|(_, other)| other.value.key() == Some(key)) {
            Some((other, _)) => self.by_key.insert(key.to_owned(), *other),
            None => self.by_key.remove(key),
        };
    }

    /// Of several contributions with one name the one with the smallest rank has it, the first of equal ones: a language of
    /// the program and the one of a plugin of the person that is called the same.
    pub(super) fn rank_by(&mut self, rank: impl Fn(&Entry<T>) -> u8) {
        let mut best: HashMap<&str, (u8, ContributionId)> = HashMap::new();
        for (id, entry) in &self.entries {
            if let Some(key) = entry.value.key() {
                let own = (rank(entry), *id);
                let known = best.entry(key).or_insert(own);
                *known = own.min(*known);
            }
        }
        let best = best.into_iter().map(|(key, (_, id))| (key.to_owned(), id));
        self.by_key = best.collect();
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

    /// The plugin of the first contribution, if there is one.
    fn first_owner(&self) -> Option<PluginId> {
        Some(self.entries.values().next()?.plugin.clone())
    }
}

/// The tables of all points: the type of a contribution, its point, its table and its id in the point.
macro_rules! points {
    ($($value:ident: $point:ident in $table:ident, $key:expr;)*) => {
        #[derive(Default)]
        pub struct Tables {
            $($table: Table<$value>,)*
        }

        impl Tables {
            pub(super) fn insert(
                &mut self,
                id: ContributionId,
                plugin: &PluginId,
                contribution: Contribution,
            ) {
                match contribution {
                    $(Contribution::$value(value) => self.$table.insert(id, plugin, value),)*
                }
            }

            pub(super) fn remove(&mut self, point: ExtensionPoint, id: ContributionId) {
                match point {
                    $(ExtensionPoint::$point => self.$table.remove(id),)*
                }
            }

            /// The plugin that has this id in the point.
            pub(super) fn owner(&self, point: ExtensionPoint, key: &str) -> Option<PluginId> {
                match point {
                    $(ExtensionPoint::$point => self.$table.owner(key),)*
                }
            }

            /// The plugin of a contribution to the point, any of them.
            pub(super) fn any_owner(&self, point: ExtensionPoint) -> Option<PluginId> {
                match point {
                    $(ExtensionPoint::$point => self.$table.first_owner(),)*
                }
            }
        }

        $(
            impl Stored for $value {
                fn table(tables: &Tables) -> &Table<Self> {
                    &tables.$table
                }

                fn table_mut(tables: &mut Tables) -> &mut Table<Self> {
                    &mut tables.$table
                }
            }

            impl Contributed for $value {
                const POINT: ExtensionPoint = ExtensionPoint::$point;

                fn key(&self) -> Option<&str> {
                    let key: fn(&Self) -> Option<&str> = $key;
                    key(self)
                }
            }
        )*
    };
}

points! {
    Command: Commands in commands, |command| Some(&command.id);
    KeyBinding: KeyBindings in key_bindings, |_| None;
    Setting: Settings in settings, |setting| Some(&setting.key);
    ToolWindow: ToolWindows in tool_windows, |window| Some(&window.id);
    Theme: Themes in themes, |theme| Some(&theme.id);
    MenuItem: MenuItems in menu_items, |_| None;
    DocumentListener: DocumentListeners in document_listeners, |_| None;
    ProjectListener: ProjectListeners in project_listeners, |_| None;
    LanguageProvider: LanguageProviders in language_providers, |provider| Some(&provider.id);
    SearchSource: SearchSources in search_sources, |source| Some(&source.id);
    StatusItem: StatusItems in status_items, |item| Some(&item.id);
    Notification: Notifications in notifications, |notification| Some(&notification.id);
    BackgroundTask: BackgroundTasks in background_tasks, |task| Some(&task.id);
    Process: Processes in processes, |process| Some(&process.id);
    Download: Downloads in downloads, |download| Some(&download.id);
    EditorView: EditorViews in editor_views, |view| Some(&view.id);
    VcsProvider: VcsProviders in vcs_providers, |provider| Some(&provider.id);
    PickList: PickLists in pick_lists, |list| Some(&list.id);
    TextPrompt: TextPrompts in text_prompts, |prompt| Some(&prompt.id);
    TerminalProvider: TerminalProviders in terminal_providers, |provider| Some(&provider.id);
    Confirmation: Confirmations in confirmations, |confirmation| Some(&confirmation.id);
    // Not in the namespace of the plugin: `toml` (check::language).
    Language: Languages in languages, |language| Some(&language.id);
    LanguageServer: LanguageServers in language_servers, |server| Some(&server.id);
    DecorationSource: DecorationSources in decoration_sources, |source| Some(&source.id);
}

//! The commands that change the title bar, the menus and the quick lists by choosing from lists: the plugin `own-menus`.
//! Beside it is the plugin `quick-lists` with a command and a list of every quick list; it is made again when their names
//! change, so a list that is open to add actions, which is of the first plugin, stays.
//!
//! A command that adds to a quick list shows the actions again: a person puts a whole list together without beginning anew,
//! and Escape ends it. A command chosen in a quick list runs as from Find Action, where the person was.

use std::{collections::BTreeSet, fmt::Write as _, sync::Arc};

use webcyclone_core::{
    ErrorCode, KeymapStore, QUICK_LIST, Registry, Runtime, SettingsStore, TrustLevel,
    api::{
        BoxFuture, Handlers, Host, Plugin, VERSION,
        command_handler::CommandHandler,
        commands::{Argument, Command, Parameter},
        dialogs::TextPrompt,
        errors::ApiError,
        icons::{ActionIcon, Icon},
        manifest::{Contribution, Manifest, StringResource},
        menus::{Menu, MenuItem},
        pick_list_handler::PickListHandler,
        pick_lists::{PickAnchor, PickItem, PickList},
        search::CommandTarget,
        texts::{Label, Message},
        values::{Value, ValueKind},
    },
    is_action,
};

use super::{
    ADDED, HIDDEN, LISTS, OF_THE_PROJECT, OF_THE_TEXT, Own, QuickList, TOOLBAR, added_of, keys_of,
    layer_of, lists, menus, texts, title_of, toolbar, with_a_button,
};
use crate::{editor::bookmarks::plugin::text_of, messages::Messages, projects::menu::table};

pub const PLUGIN: &str = "own-menus";
/// The plugin with a command of each quick list.
pub const OF_THE_LISTS: &str = "quick-lists";

pub const NEW_LIST: &str = "own-menus.new-list";
pub const ADD_TO_LIST: &str = "own-menus.add-to-list";
pub const ADD_TO_TOOLBAR: &str = "own-menus.add-to-toolbar";
pub const ADD_TO_MENU: &str = "own-menus.add-to-menu";
pub const HIDE_ITEM: &str = "own-menus.hide-item";

/// What the lists and the field run: makes a list with the name that was typed (`text`)…
pub const MAKE_LIST: &str = "own-menus.make-list";
/// …asks which action goes to a place (`to`)…
pub const CHOOSE_ACTION: &str = "own-menus.choose-action";
/// …puts it there (`action`)…
pub const PUT: &str = "own-menus.put";
/// …and hides an item (`action`), or shows it again.
pub const TOGGLE_ITEM: &str = "own-menus.toggle-item";

pub const WHICH_LIST: &str = "own-menus.which-list";
pub const WHICH_MENU: &str = "own-menus.which-menu";
pub const WHICH_ACTION: &str = "own-menus.which-action";
pub const WHICH_ITEM: &str = "own-menus.which-item";
pub const NAME: &str = "own-menus.name";

const TEXT: &str = "text";
pub const TO: &str = "to";
pub const ACTION: &str = "action";

/// The places an action goes to: the title bar, a menu and a quick list by their names.
const TO_THE_TOOLBAR: &str = "toolbar";
const TO_A_MENU: &str = "menu:";
const TO_A_LIST: &str = "list:";

/// The command that opens a quick list.
pub fn command_of(list: &QuickList) -> String {
    format!("{QUICK_LIST}{}", list.id())
}

/// The list itself, for the core.
fn pick_list_of(list: &QuickList) -> String {
    format!("{OF_THE_LISTS}.list-{}", list.id())
}

/// What the plugins need of their project.
#[derive(Clone)]
pub struct Desk {
    pub registry: Registry,
    pub host: Host,
    pub settings: SettingsStore,
    pub keymap: KeymapStore,
    pub messages: Messages,
}

/// The commands are there from now on, and the ones of the quick lists follow the setting for as long as the project is
/// open: its runtime ends the task.
pub fn start(desk: Desk, runtime: &Arc<dyn Runtime>) {
    super::check_values(&desk.settings);
    let host = desk.registry.host_of(&desk.host, PLUGIN);
    let own = plugin(desk.handler(host));
    let refused = desk.registry.register(own, TrustLevel::BuiltIn).err();
    desk.messages.not_used(refused.into_iter().collect());
    let mut names = Vec::new();
    desk.follow(&mut names);
    let mut changes = desk.settings.subscribe();
    runtime.spawn(Box::pin(async move {
        while let Some(change) = changes.next().await {
            if change.key == LISTS {
                desk.follow(&mut names);
            }
        }
    }));
}

impl Desk {
    fn handler(&self, host: Host) -> Arc<Handler> {
        Arc::new(Handler {
            registry: self.registry.clone(),
            settings: self.settings.clone(),
            keymap: self.keymap.clone(),
            host,
        })
    }

    /// Makes the plugin of the quick lists again when it has other names than `names`: what is in a list is read when it
    /// opens.
    fn follow(&self, names: &mut Vec<String>) {
        let lists = lists(&self.settings);
        let now: Vec<String> = lists.iter().map(|list| list.name.clone()).collect();
        if now == *names {
            return;
        }
        *names = now;
        // There is none before the first list.
        let _ = self.registry.unregister(OF_THE_LISTS);
        if lists.is_empty() {
            return;
        }
        let host = self.registry.host_of(&self.host, OF_THE_LISTS);
        let plugin = plugin_of_the_lists(&lists, self.handler(host));
        if let Err(error) = self.registry.register(plugin, TrustLevel::BuiltIn) {
            self.messages.not_used(vec![error]);
        }
    }
}

fn command(id: &str, title_key: &str, parameters: &[&str]) -> Contribution {
    let parameters = parameters.iter().map(|&name| Parameter {
        name: name.into(),
        kind: ValueKind::Text,
        required: true,
    });
    Command {
        id: id.into(),
        title_key: title_key.into(),
        condition: None,
        parameters: parameters.collect(),
    }
    .into()
}

fn pick_list(id: &str, title_key: &str) -> Contribution {
    PickList {
        id: id.into(),
        title_key: title_key.into(),
        placeholder_key: Some(title_key.into()),
    }
    .into()
}

fn made(
    id: &str,
    name_key: &str,
    toml: String,
    contributions: Vec<Contribution>,
    handler: Arc<Handler>,
) -> Plugin {
    Plugin {
        manifest: Manifest {
            id: id.into(),
            name_key: name_key.into(),
            version: env!("CARGO_PKG_VERSION").into(),
            api_version: VERSION.into(),
            contributions,
            strings: vec![StringResource {
                locale: "en".into(),
                toml,
            }],
            author: None,
            implementation: None,
            main: None,
            activation: Vec::new(),
            permissions: None,
        },
        handlers: Handlers {
            command_handler: Some(handler.clone()),
            pick_list_handler: Some(handler),
            ..Handlers::default()
        },
    }
}

fn plugin(handler: Arc<Handler>) -> Plugin {
    let contributions = vec![
        command(NEW_LIST, "own_menus.commands.new_list", &[]),
        command(ADD_TO_LIST, "own_menus.commands.add_to_list", &[]),
        command(ADD_TO_TOOLBAR, "own_menus.commands.add_to_toolbar", &[]),
        command(ADD_TO_MENU, "own_menus.commands.add_to_menu", &[]),
        command(HIDE_ITEM, "own_menus.commands.hide_item", &[]),
        // Required parameters keep them out of Find Action.
        command(MAKE_LIST, "own_menus.commands.new_list", &[TEXT]),
        command(CHOOSE_ACTION, "own_menus.which_action", &[TO]),
        command(PUT, "own_menus.which_action", &[TO, ACTION]),
        command(TOGGLE_ITEM, "own_menus.commands.hide_item", &[ACTION]),
        pick_list(WHICH_LIST, "own_menus.which_list"),
        pick_list(WHICH_MENU, "own_menus.which_menu"),
        pick_list(WHICH_ACTION, "own_menus.which_action"),
        pick_list(WHICH_ITEM, "own_menus.which_item"),
        TextPrompt {
            id: NAME.into(),
            title_key: "own_menus.name".into(),
            placeholder_key: None,
            command: MAKE_LIST.into(),
        }
        .into(),
    ];
    let strings = include_str!("../../locales/own_menus.en.toml").to_owned();
    made(PLUGIN, "own_menus.title", strings, contributions, handler)
}

fn plugin_of_the_lists(lists: &[QuickList], handler: Arc<Handler>) -> Plugin {
    let mut strings = "name = \"Quick Lists\"\n\n[lists]\n".to_owned();
    let mut contributions = Vec::new();
    for list in lists {
        let (id, key) = (list.id(), format!("lists.{}", list.id()));
        let name = toml::Value::String(list.name.clone());
        let _ = writeln!(strings, "{id} = {name}");
        contributions.push(command(&command_of(list), &key, &[]));
        contributions.push(pick_list(&pick_list_of(list), &key));
    }
    made(OF_THE_LISTS, "name", strings, contributions, handler)
}

struct Handler {
    registry: Registry,
    settings: SettingsStore,
    keymap: KeymapStore,
    host: Host,
}

fn message(key: &str) -> Message {
    Message {
        key: key.to_owned(),
        arguments: Vec::new(),
    }
}

/// An item that runs a command of this plugin.
fn item(label: Label, detail: Option<String>, command: &str, args: &[(&str, &str)]) -> PickItem {
    let arguments = args.iter().map(|&(name, value)| Argument::new(name, value));
    PickItem {
        label,
        detail,
        icon: None,
        group_key: None,
        pinned: false,
        command: CommandTarget {
            command: command.into(),
            arguments: arguments.collect(),
        },
    }
}

/// An item above the others.
fn first(key: &str, command: &str, args: &[(&str, &str)]) -> PickItem {
    PickItem {
        icon: Some(Icon::Action(ActionIcon::Add)),
        pinned: true,
        ..item(Label::Message(message(key)), None, command, args)
    }
}

impl Handler {
    async fn write(&self, key: &str, lines: Vec<String>) -> Result<(), ApiError> {
        let layer = layer_of(&self.settings, key);
        self.settings.set(layer, key, Value::Texts(lines))?.await
    }

    fn show(&self, list: &str, context: Option<String>) -> Result<(), ApiError> {
        let lists = &self.host.pick_lists;
        lists.show(list.into(), context, PickAnchor::Center)
    }

    fn ask_the_name(&self, typed: &str, wrong: Option<&str>) -> Result<(), ApiError> {
        let error = wrong.map(message);
        let dialogs = &self.host.dialogs;
        dialogs.ask_text(NAME.into(), typed.to_owned(), error, Vec::new())
    }

    async fn do_it(&self, command: &str, args: &[Argument]) -> Result<(), ApiError> {
        let of = |name| text_of(args, name).unwrap_or_default().trim();
        match command {
            NEW_LIST => self.ask_the_name("", None),
            MAKE_LIST => self.make_a_list(of(TEXT)).await,
            ADD_TO_LIST if lists(&self.settings).is_empty() => self.ask_the_name("", None),
            ADD_TO_LIST => self.show(WHICH_LIST, None),
            ADD_TO_TOOLBAR => self.show(WHICH_ACTION, Some(TO_THE_TOOLBAR.into())),
            ADD_TO_MENU => self.show(WHICH_MENU, None),
            HIDE_ITEM => self.show(WHICH_ITEM, None),
            CHOOSE_ACTION => self.show(WHICH_ACTION, Some(of(TO).to_owned())),
            PUT => self.put(of(TO), of(ACTION)).await,
            TOGGLE_ITEM => self.toggle(of(ACTION)).await,
            _ => {
                let lists = lists(&self.settings);
                match lists.iter().find(|list| command_of(list) == command) {
                    Some(list) => self.show(&pick_list_of(list), None),
                    None => Err(unexpected(&format!("command {command}"))),
                }
            }
        }
    }

    async fn make_a_list(&self, name: &str) -> Result<(), ApiError> {
        let new = QuickList {
            name: name.to_owned(),
            commands: Vec::new(),
        };
        let known = lists(&self.settings);
        let wrong = match name {
            "" => Some("own_menus.wrong.no_name"),
            _ if name.contains(':') => Some("own_menus.wrong.colon"),
            _ if known.iter().any(|list| list.id() == new.id()) => Some("own_menus.wrong.taken"),
            _ => None,
        };
        if wrong.is_some() {
            return self.ask_the_name(name, wrong);
        }
        let mut lines = texts(&self.settings, LISTS);
        lines.push(new.line());
        self.write(LISTS, lines).await?;
        self.show(WHICH_ACTION, Some(format!("{TO_A_LIST}{name}")))
    }

    async fn put(&self, to: &str, action: &str) -> Result<(), ApiError> {
        if to == TO_THE_TOOLBAR {
            let items = with_a_button(toolbar(&self.settings), action);
            return self.write(TOOLBAR, items).await;
        }
        if let Some(menu) = to.strip_prefix(TO_A_MENU) {
            let mut lines = texts(&self.settings, ADDED);
            lines.push(format!("{menu}: {action}"));
            return self.write(ADDED, lines).await;
        }
        let Some(name) = to.strip_prefix(TO_A_LIST) else {
            return Err(unexpected(&format!("place {to:?}")));
        };
        // The other lines stay as the person wrote them.
        let lines = texts(&self.settings, LISTS).into_iter().map(|line| {
            let list = QuickList::of(&line).filter(|list| list.name == name);
            let list = list.filter(|list| !list.commands.iter().any(|it| it == action));
            match list {
                Some(mut list) => {
                    list.commands.push(action.to_owned());
                    list.line()
                }
                None => line,
            }
        });
        self.write(LISTS, lines.collect()).await?;
        self.show(WHICH_ACTION, Some(to.to_owned()))
    }

    async fn toggle(&self, action: &str) -> Result<(), ApiError> {
        let mut hidden = texts(&self.settings, HIDDEN);
        let before = hidden.len();
        hidden.retain(|command| command != action);
        if hidden.len() == before {
            hidden.push(action.to_owned());
        }
        self.write(HIDDEN, hidden).await?;
        self.show(WHICH_ITEM, None)
    }

    /// What a place has already.
    fn has(&self, to: &str) -> Vec<String> {
        if to == TO_THE_TOOLBAR {
            return toolbar(&self.settings);
        }
        if let Some(menu) = to.strip_prefix(TO_A_MENU) {
            let own = Own::of(&self.settings);
            return own.added_to(menu).map(str::to_owned).collect();
        }
        let name = to.strip_prefix(TO_A_LIST).unwrap_or_default();
        let lists = lists(&self.settings).into_iter();
        let mut lists = lists.filter(|list| list.name == name);
        lists.next().map(|list| list.commands).unwrap_or_default()
    }

    /// Every action that a place has not yet, by the titles, with its keys or, without them, whose it is.
    fn actions(&self, to: &str) -> Vec<PickItem> {
        let has = self.has(to);
        let locale = rust_i18n::locale();
        let commands = self.registry.all::<Command>().into_iter();
        let commands = commands.filter(|entry| is_action(&entry.value));
        let commands = commands.filter(|entry| !has.contains(&entry.value.id));
        let mut actions: Vec<(String, Option<String>, String)> = commands
            .map(|entry| {
                let (plugin, id) = (entry.plugin.as_str(), &entry.value.id);
                let title = self.registry.text(plugin, &entry.value.title_key, &locale);
                let detail = keys_of(&self.keymap.keymap(), id);
                let detail = detail.or_else(|| self.registry.plugin_name(plugin, &locale));
                (title, detail, id.clone())
            })
            .collect();
        actions.sort_by_cached_key(|(title, ..)| title.to_lowercase());
        let items = actions.into_iter().map(|(title, detail, id)| {
            item(Label::Data(title), detail, PUT, &[(TO, to), (ACTION, &id)])
        });
        items.collect()
    }

    fn which_list(&self) -> Vec<PickItem> {
        let new = first("own_menus.new_list", NEW_LIST, &[]);
        let lists = lists(&self.settings).into_iter().map(|list| {
            let to = format!("{TO_A_LIST}{}", list.name);
            let titles = self.titles(&list.commands);
            let detail = (!titles.is_empty()).then_some(titles);
            item(Label::Data(list.name), detail, CHOOSE_ACTION, &[(TO, &to)])
        });
        [new].into_iter().chain(lists).collect()
    }

    /// What a list has, in a line.
    fn titles(&self, commands: &[String]) -> String {
        let titles = commands.iter();
        let titles = titles.filter_map(|command| title_of(&self.registry, command));
        titles.collect::<Vec<_>>().join(", ")
    }

    fn which_menu(&self) -> Vec<PickItem> {
        let menus = menus().map(|menu| {
            let label = match menu.as_str() {
                OF_THE_TEXT => Label::Message(message("own_menus.of_the_text")),
                OF_THE_PROJECT => Label::Message(message("own_menus.of_the_project")),
                of_the_bar => {
                    let title = table::names().find(|name| name.to_lowercase() == of_the_bar);
                    Label::Data(title.unwrap_or(of_the_bar).to_owned())
                }
            };
            let to = format!("{TO_A_MENU}{menu}");
            item(label, None, CHOOSE_ACTION, &[(TO, &to)])
        });
        menus.collect()
    }

    /// Every command of the menus, the hidden ones first.
    fn which_item(&self) -> Vec<PickItem> {
        let own = Own::of(&self.settings);
        let of_the_bar = table::commands().into_iter().map(str::to_owned);
        let of_the_right_button = self.registry.all::<MenuItem>().into_iter();
        let of_the_right_button = of_the_right_button
            .filter(|item| !matches!(item.value.menu, Menu::ToolWindowTitle(_)))
            .map(|item| item.value.command.clone());
        let added = texts(&self.settings, ADDED).into_iter();
        let added = added.filter_map(|line| Some(added_of(&line)?.1));
        let hidden = texts(&self.settings, HIDDEN).into_iter();
        let all = of_the_bar
            .chain(of_the_right_button)
            .chain(added)
            .chain(hidden);
        let all: BTreeSet<String> = all.collect();
        let mut items: Vec<(bool, String, String)> = all
            .into_iter()
            .filter_map(|command| {
                let title = title_of(&self.registry, &command)?;
                Some((!own.is_hidden(&command), title, command))
            })
            .collect();
        items.sort_by_cached_key(|(is_shown, title, _)| (*is_shown, title.to_lowercase()));
        let hidden = rust_i18n::t!("own_menus.hidden");
        let items = items.into_iter().map(|(is_shown, title, command)| {
            let detail = match is_shown {
                true => table::place_of(&command),
                false => Some(hidden.clone().into_owned()),
            };
            item(
                Label::Data(title),
                detail,
                TOGGLE_ITEM,
                &[(ACTION, &command)],
            )
        });
        items.collect()
    }

    /// What a quick list opens with. A command whose plugin is not there now has no item.
    fn of_a_list(&self, list: &QuickList) -> Vec<PickItem> {
        let keymap = self.keymap.keymap();
        let commands = list.commands.iter().filter_map(|command| {
            let title = title_of(&self.registry, command)?;
            Some(item(
                Label::Data(title),
                keys_of(&keymap, command),
                command,
                &[],
            ))
        });
        let items: Vec<PickItem> = commands.collect();
        match items.is_empty() {
            true => {
                let to = format!("{TO_A_LIST}{}", list.name);
                vec![first(
                    "own_menus.add_an_action",
                    CHOOSE_ACTION,
                    &[(TO, &to)],
                )]
            }
            false => items,
        }
    }
}

fn unexpected(what: &str) -> ApiError {
    ErrorCode::CommandsUnknown.error(
        what,
        "there is no such thing among the menus, the buttons and the quick lists of the person",
        "a quick list of the setting `ui.quick-lists`, `toolbar`, or a menu by its name",
        "look at the page Menus and Toolbars of the settings",
    )
}

impl CommandHandler for Handler {
    fn run(&self, command: String, args: Vec<Argument>) -> BoxFuture<'_, Result<(), ApiError>> {
        Box::pin(async move { self.do_it(&command, &args).await })
    }
}

impl PickListHandler for Handler {
    fn items(
        &self,
        list: String,
        context: Option<String>,
    ) -> BoxFuture<'_, Result<Vec<PickItem>, ApiError>> {
        let items = match list.as_str() {
            WHICH_LIST => Ok(self.which_list()),
            WHICH_MENU => Ok(self.which_menu()),
            WHICH_ACTION => Ok(self.actions(&context.unwrap_or_default())),
            WHICH_ITEM => Ok(self.which_item()),
            of_a_quick_list => {
                let lists = lists(&self.settings);
                let list = lists.iter().find(|it| pick_list_of(it) == of_a_quick_list);
                list.map(|list| self.of_a_list(list))
                    .ok_or_else(|| unexpected(&format!("list {of_a_quick_list}")))
            }
        };
        Box::pin(std::future::ready(items))
    }
}

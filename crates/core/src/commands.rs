//! The commands of the registry as the interface sees them: titles, availability, running.

use crate::{
    api::{
        commands::{Argument, Command, Parameter},
        errors::ApiError,
        menus::{Menu, MenuItem},
        settings::Settings,
        values::{Value, ValueKind},
    },
    call::{Call, Calls, unknown_command},
    condition::{Condition, ContextKeys},
    error::ErrorCode,
    id::PluginId,
    registry::{Entry, Registry},
};

/// Whether Find Action shows the command and keys can run it: both have no arguments to pass.
pub fn is_action(command: &Command) -> bool {
    command
        .parameters
        .iter()
        .all(|parameter| !parameter.required)
}

/// A command to show.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommandInfo {
    pub id: String,
    pub plugin: PluginId,
    pub title: String,
    /// See [`is_action`].
    pub is_action: bool,
    /// Whether it can be run in the context the list was made for.
    pub is_available: bool,
}

/// An item of a menu to show.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MenuEntry {
    pub command: String,
    pub title: String,
    /// Between the items of two groups there is a line.
    pub group: i32,
    /// Whether the command can be run in the context the menu was made for; otherwise the item is inactive.
    pub is_available: bool,
    /// Whether the command gets the id of the element of the tool window as the argument [`ELEMENT`].
    pub takes_element: bool,
    /// The setting whose value is the check mark of the item (`menus.title-item`).
    pub mark: Option<Mark>,
}

/// What gives an item its check mark.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mark {
    pub setting: String,
    /// The item is one of several to choose from: the setting is this text. Without it the setting is yes or no.
    pub value: Option<String>,
}

impl Mark {
    /// Whether the item has the mark; `None` if it is not one that can have it.
    pub fn is_on(&self, settings: &dyn Settings) -> Option<bool> {
        match (settings.get(self.setting.clone()), &self.value) {
            (Ok(Value::Boolean(is_on)), None) => Some(is_on),
            (Ok(Value::Text(chosen)), Some(value)) => Some(chosen == *value),
            _ => None,
        }
    }
}

/// Whether an item is of a menu: the ones in the title of a window are of the same menu whatever their marks are.
fn is_of(item: &Menu, menu: &Menu) -> bool {
    match (item, menu) {
        (Menu::ToolWindowTitle(item), Menu::ToolWindowTitle(menu)) => item.window == menu.window,
        _ => item == menu,
    }
}

/// The argument with the node or the list item that the menu of a tool window was opened for.
pub const ELEMENT: &str = "element";
/// The parameter that gets the ids of all the selected nodes when a person selected several (U10).
pub const ELEMENTS: &str = "elements";

/// The commands of a [`Registry`]. A clone is the same catalog.
///
/// The methods return at once and may be called on the thread that draws (AR-4).
#[derive(Clone)]
pub struct CommandCatalog {
    calls: Calls,
}

impl CommandCatalog {
    pub fn new(calls: Calls) -> Self {
        Self { calls }
    }

    pub fn registry(&self) -> &Registry {
        self.calls.registry()
    }

    /// All commands in the order they were registered.
    pub fn commands(&self, context: &ContextKeys, locale: &str) -> Vec<CommandInfo> {
        let commands = self.registry().all::<Command>().into_iter();
        commands
            .map(|entry| {
                let Command { id, title_key, .. } = &entry.value;
                CommandInfo {
                    id: id.clone(),
                    plugin: entry.plugin.clone(),
                    title: self
                        .registry()
                        .text(entry.plugin.as_str(), title_key, locale),
                    is_action: is_action(&entry.value),
                    is_available: check(&entry, context).is_ok(),
                }
            })
            .collect()
    }

    /// The commands that Find Action shows and that keys can run.
    pub fn actions(&self, context: &ContextKeys, locale: &str) -> Vec<CommandInfo> {
        let mut commands = self.commands(context, locale);
        commands.retain(|command| command.is_action);
        commands
    }

    /// The items that plugins add to a menu, in the order they are shown.
    pub fn menu(&self, menu: &Menu, context: &ContextKeys, locale: &str) -> Vec<MenuEntry> {
        let items = self.registry().all::<MenuItem>().into_iter();
        let mut items: Vec<_> = items.filter(|item| is_of(&item.value.menu, menu)).collect();
        items.sort_by_key(|item| (item.value.group, item.value.order));
        let entries = items.into_iter().filter_map(|item| {
            // The plugin that has the command may be absent.
            let entry = self.registry().find::<Command>(&item.value.command)?;
            let takes_element = |parameter: &Parameter| {
                !matches!(menu, Menu::Editor)
                    && parameter.name == ELEMENT
                    && parameter.kind == ValueKind::Text
            };
            let parameters = &entry.value.parameters;
            let mut required = parameters.iter().filter(|parameter| parameter.required);
            if !required.all(takes_element) {
                return None; // the menu has nothing to pass
            }
            let title = &entry.value.title_key;
            Some(MenuEntry {
                command: entry.value.id.clone(),
                title: self.registry().text(entry.plugin.as_str(), title, locale),
                group: item.value.group,
                is_available: check(&entry, context).is_ok(),
                takes_element: parameters.iter().any(takes_element),
                mark: match &item.value.menu {
                    Menu::ToolWindowTitle(item) => item.setting.clone().map(|setting| Mark {
                        setting,
                        value: item.value.clone(),
                    }),
                    Menu::Editor | Menu::ToolWindow(_) => None,
                },
            })
        });
        entries.collect()
    }

    /// Why a command cannot be run in this context.
    pub fn check(&self, command: &str, context: &ContextKeys) -> Result<(), ApiError> {
        match self.registry().find::<Command>(command) {
            Some(entry) => check(&entry, context),
            None => Err(unknown_command(command, self.registry())),
        }
    }

    /// Runs a command that is available in this context. The error means that it was not started;
    /// how it ended is in the [`Call`]. A command with the parameter [`ELEMENT`] gets the element of the
    /// context, unless `args` has one ([`takes_element`]).
    pub fn run(
        &self,
        command: &str,
        args: Vec<Argument>,
        context: &ContextKeys,
    ) -> Result<Call<()>, ApiError> {
        self.run_as(command, args, context, crate::call::Starter::Plugin)
    }

    /// The same for a command that a person started — its keys, a menu, Find Action, a button: the plugin that has
    /// it, and only that one, may ask them something for a while (docs/decisions/0084, 0087).
    pub fn run_by_person(
        &self,
        command: &str,
        args: Vec<Argument>,
        context: &ContextKeys,
    ) -> Result<Call<()>, ApiError> {
        self.run_as(command, args, context, crate::call::Starter::Person)
    }

    /// The same for a command an agent of the control API started (AG-3, docs/decisions/0097): it must be available
    /// in the context of the window of the project as a person's would; the plugin that has it asks nobody anything
    /// ([`Calls::run_command_by_agent`]). Whether the agent may run it at all the control API decides first.
    pub fn run_by_agent(
        &self,
        command: &str,
        args: Vec<Argument>,
        context: &ContextKeys,
    ) -> Result<Call<()>, ApiError> {
        self.run_as(command, args, context, crate::call::Starter::Agent)
    }

    fn run_as(
        &self,
        command: &str,
        args: Vec<Argument>,
        context: &ContextKeys,
        starter: crate::call::Starter,
    ) -> Result<Call<()>, ApiError> {
        let command = self.calls.command(command)?;
        check(&command.entry, context)?;
        let args = with_element(&command.entry, args, context);
        self.calls.run(command, args, starter)
    }

    /// Runs a command that is available in this context here and now, with code of the core instead of the
    /// handler of its plugin. The error means that it was not started; how it ended is in the result. For
    /// the commands that the core does itself in the main thread (docs/decisions/0022).
    pub fn run_here(
        &self,
        command: &str,
        args: Vec<Argument>,
        context: &ContextKeys,
        code: impl FnOnce(Vec<Argument>) -> Result<(), ApiError>,
    ) -> Result<Result<(), ApiError>, ApiError> {
        let command = self.calls.command(command)?;
        check(&command.entry, context)?;
        let args = with_element(&command.entry, args, context);
        self.calls.run_here(command, args, code)
    }

    /// What is wrong with the commands themselves: their conditions. Such a command is never
    /// available.
    pub fn problems(&self) -> Vec<ApiError> {
        let commands = self.registry().all::<Command>().into_iter();
        commands
            .filter_map(|entry| condition(&entry).err())
            .collect()
    }
}

/// Whether a command gets the node or the list item selected in a tool window: it has the parameter
/// [`ELEMENT`] of the kind `text` (`menus.wit`). Run by its keys, by a button of the window or from Find
/// Action while the focus is in the window, it gets the one of [`ContextKeys::element`].
pub fn takes_element(command: &Command) -> bool {
    let mut parameters = command.parameters.iter();
    parameters.any(|parameter| parameter.name == ELEMENT && parameter.kind == ValueKind::Text)
}

/// Whether a command gets all that is selected in a tool window where several can be: it has the parameter
/// [`ELEMENTS`] of the kind `texts` (U10, docs/decisions/0189).
pub fn takes_elements(command: &Command) -> bool {
    let mut parameters = command.parameters.iter();
    parameters.any(|parameter| parameter.name == ELEMENTS && parameter.kind == ValueKind::Texts)
}

/// The arguments with the element of the context, for a command that takes one and was not given one; with all the
/// selected ones when there are several and the command takes them.
fn with_element(
    entry: &Entry<Command>,
    mut args: Vec<Argument>,
    context: &ContextKeys,
) -> Vec<Argument> {
    let given = args.iter().any(|argument| argument.name == ELEMENT);
    if let Some(element) = context.element()
        && !given
        && takes_element(&entry.value)
    {
        args.push(Argument::new(ELEMENT, element));
        if takes_elements(&entry.value) && !context.elements().is_empty() {
            args.push(Argument::new(ELEMENTS, context.elements().to_vec()));
        }
    }
    args
}

fn check(entry: &Entry<Command>, context: &ContextKeys) -> Result<(), ApiError> {
    match condition(entry)? {
        Some(condition) if !condition.holds(context) => Err(ErrorCode::CommandsUnavailable.error(
            place(entry),
            "the command is not available here",
            format!("a context where `{condition}` holds"),
            "move the focus to where the command works",
        )),
        _ => Ok(()),
    }
}

/// Whether the condition of a command holds in this context; a condition that cannot be read never does.
pub fn is_available(entry: &Entry<Command>, context: &ContextKeys) -> bool {
    check(entry, context).is_ok()
}

fn condition(entry: &Entry<Command>) -> Result<Option<Condition>, ApiError> {
    let condition = entry.value.condition.as_deref().map(Condition::parse);
    condition
        .transpose()
        .map_err(|error| error.at(&format!("{}, condition", place(entry))))
}

fn place(entry: &Entry<Command>) -> String {
    format!("plugin {}, command {}", entry.plugin, entry.value.id)
}

#[cfg(test)]
mod tests;

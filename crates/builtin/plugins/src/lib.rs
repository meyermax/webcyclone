//! Built-in plugin: the window Plugins (PL-18, PL-19, PL-21, docs/decisions/0081).
//!
//! Of our crates it depends only on `webcyclone-plugin-api` (AR-3), and it draws nothing itself: the windows are a
//! table and a tree that the core draws, the same as a third-party plugin gets (AR-5, docs/decisions/0068). What
//! it shows and what it does to plugins is the service `plugins` of the contract, which the application gives
//! built-in plugins only.
//!
//! - The window Plugins ([`LIST`]): a row for each plugin of the project — its state, name, id, version, where it
//!   is from, whether it runs from its sources or its snapshot, and its account ([`table`]). It follows the
//!   service: a task waits for its changes and asks the core to show the rows again, which keeps the selection.
//! - The window Plugin ([`DETAILS`]): the details of the selected plugin ([`details`]).
//! - The actions on a plugin ([`actions`]): Reload, Disable, Enable, Freeze, Unfreeze, Review and Revoke
//!   Permissions, Show Plugin Folder, Show Plugin Log and Remove — commands with the id of a plugin, buttons of the
//!   window or in the menu of a row, and in Find Action, where without a plugin they show the plugins they fit.
//! - The setting [`PORT_THRESHOLD`]: from which time of its own code a plugin is said to be faster in Rust (AG-17).

// AR-3: no `unsafe`, so no `extern "C"`, and no path that crates/builtin/clippy.toml forbids; `forbid`
// cannot be undone by an `allow` below it (crates/app/tests/policy/disk.rs).
#![forbid(unsafe_code, clippy::disallowed_methods, clippy::disallowed_types)]

use std::sync::{Arc, Mutex, PoisonError};

use webcyclone_plugin_api::{
    BoxFuture, Handlers, Host, Plugin,
    background::BackgroundTask,
    background_handler::BackgroundHandler,
    command_handler::CommandHandler,
    commands::{Argument, Command, Parameter},
    diagnostics::Severity,
    dialogs::Confirmation,
    errors::ApiError,
    icons::{ActionIcon, Icon},
    manifest::{Contribution, Manifest, StringResource},
    menus::{Menu, MenuItem},
    notifications::Notification,
    pick_list_handler::PickListHandler,
    pick_lists::{PickItem, PickList},
    plugins::{ConsoleEntry, PluginAccount, PluginOrigin, PluginState, PluginSummary},
    settings::Setting,
    tool_window_handler::ToolWindowHandler,
    tool_windows::{
        ContentKind, Dock, FormContent, ListItem, TablePage, TableSort, ToolWindow,
        ToolWindowEvent, TreeNode, WindowAction,
    },
    values::{Value, ValueKind},
};

mod actions;
pub mod details;
pub mod table;
mod texts;

pub use actions::Action;

use table::{Shown, plugin_of, shown, sorted};

/// The window Plugins: the table.
pub const LIST: &str = "plugins.list";
/// The window Plugin: the details of the selected plugin.
pub const DETAILS: &str = "plugins.details";
/// Shows and hides the window Plugins.
pub const TOGGLE: &str = "plugins.toggle";
/// Shows and hides the window Plugin.
pub const TOGGLE_DETAILS: &str = "plugins.toggle-details";
/// The answer of the question of Unfreeze Plugin; the argument [`PLUGIN`] is required.
pub const UNFREEZE_CONFIRMED: &str = "plugins.unfreeze-confirmed";
/// The answer of the question of Revoke Plugin Permissions; the argument [`PLUGIN`] is required.
pub const REVOKE_CONFIRMED: &str = "plugins.revoke-confirmed";
/// The answer of the question of Remove Plugin; the arguments [`PLUGIN`] and [`ORIGIN`] are required.
pub const REMOVE_CONFIRMED: &str = "plugins.remove-confirmed";
/// The argument that says which of two plugins with one id: `global` or `project`.
pub const ORIGIN: &str = "origin";
/// The argument with the id of a plugin, as the API of control and other plugins give it.
pub const PLUGIN: &str = "plugin";
/// The argument that gets the selected row or node of a window (`menus.wit`).
pub const ELEMENT: &str = "element";
/// The threshold of a suggested port to Rust (AG-17, docs/decisions/0128): milliseconds of the busiest ten seconds of
/// the own code of a third-party plugin without a port — the waits for services are not in it — from which the window
/// says that a port would make the plugin faster, and `plugins.list` says `suggested`; 0 or less, of none. The service
/// `plugins` of the application reads it and applies it.
pub const PORT_THRESHOLD: &str = "plugins.port-threshold";
/// Half a second: one look of `acme.todo` at a project of about 1300 files, or one processor busy with the plugin for a
/// twentieth of ten seconds; the events of typing in the examples are far below it (docs/decisions/0128).
pub const PORT_THRESHOLD_DEFAULT: i64 = 500;

/// The task that follows the plugins.
const WATCH: &str = "plugins.watch";
/// How long the task waits after it showed the rows: the account changes with every call of every plugin.
const BETWEEN_LOOKS: u32 = 500;
/// The commands of the application that show the question about the permissions of a plugin and take them back
/// (docs/decisions/0078): a person runs them, this plugin is a part of the application that does.
const ASK_PERMISSIONS: &str = "app.plugin-permissions";
const REVOKE_PERMISSIONS: &str = "app.revoke-plugin-permissions";
/// The command of the application that begins the port of a plugin to Rust and starts Claude Code with its task
/// (docs/decisions/0130): a person runs it, by the button Port to Rust.
const PORT: &str = "app.port-plugin";
/// The command of the application that turns the version in Rust of a plugin on (docs/decisions/0133): a person runs
/// it, by the button Turn On the Rust Version.
const PORT_ACTIVATE: &str = "app.port-activate-plugin";
/// The commands of the application that ask for a folder and install the plugin in it, and that move the folder of a plugin
/// to the Trash (docs/decisions/0214).
const INSTALL: &str = "app.install-plugin";
const REMOVE: &str = "app.remove-plugin";
/// Shows the window Plugins on the plugin whose version in Rust fell back (AG-16, docs/decisions/0133): the button of
/// the notification of the fall-back, which runs it without an argument.
pub const SHOW_FELL_BACK: &str = "plugins.show-fell-back";
/// [`SHOW_FELL_BACK`] when no version in Rust of a plugin of the project fell back.
const NO_FELL_BACK: &str = "plugins.no-fell-back";
const OPEN_FILE: &str = "editor.open-file";

pub fn plugin(host: Host) -> Plugin {
    let plugins = Arc::new(Plugins {
        host,
        chosen: Mutex::default(),
        shown: Mutex::default(),
    });
    Plugin {
        manifest: manifest(),
        handlers: Handlers {
            command_handler: Some(plugins.clone()),
            tool_window_handler: Some(plugins.clone()),
            background_handler: Some(plugins.clone()),
            pick_list_handler: Some(plugins),
            ..Handlers::default()
        },
    }
}

fn manifest() -> Manifest {
    Manifest {
        id: "plugins".into(),
        name_key: "plugin.name".into(),
        version: env!("CARGO_PKG_VERSION").into(),
        api_version: "0.4.0".into(),
        contributions: contributions(),
        strings: vec![StringResource {
            locale: "en".into(),
            toml: texts::RESOURCES.into(),
        }],
        author: None,
        implementation: None,
        main: None,
        activation: Vec::new(),
        permissions: None,
    }
}

fn contributions() -> Vec<Contribution> {
    let parameter = |name: &str, required| Parameter {
        name: name.into(),
        kind: ValueKind::Text,
        required,
    };
    let command = |id: &str, title_key: &str, parameters| {
        Contribution::from(Command {
            id: id.into(),
            title_key: title_key.into(),
            condition: None,
            parameters,
        })
    };
    let button = |action: Action| WindowAction {
        command: action.command().into(),
        icon: action.icon(),
    };
    let mut contributions = vec![
        ToolWindow {
            id: LIST.into(),
            title_key: "tool_windows.list".into(),
            location: Dock::Bottom,
            icon: Some(Icon::Action(ActionIcon::Plugin)),
            toggle_command: TOGGLE.into(),
            content: ContentKind::Table(table::content()),
            open_at_start: false,
            actions: std::iter::once(WindowAction {
                command: INSTALL.into(),
                icon: Icon::Action(ActionIcon::Add),
            })
            .chain(Action::BUTTONS.map(button))
            .collect(),
        }
        .into(),
        ToolWindow {
            id: DETAILS.into(),
            title_key: "tool_windows.details".into(),
            location: Dock::Left,
            icon: Some(Icon::Action(ActionIcon::Script)),
            toggle_command: TOGGLE_DETAILS.into(),
            content: ContentKind::Tree,
            open_at_start: false,
            actions: [Action::ShowFolder, Action::Reload].map(button).into(),
        }
        .into(),
        // No shortcuts: the keymap data of the reference has no window of plugins (docs/decisions/0081).
        command(TOGGLE, "commands.toggle", Vec::new()),
        command(TOGGLE_DETAILS, "commands.toggle-details", Vec::new()),
        command(SHOW_FELL_BACK, "commands.show-fell-back", Vec::new()),
        command(
            UNFREEZE_CONFIRMED,
            "commands.unfreeze-confirmed",
            vec![parameter(PLUGIN, true)],
        ),
        command(
            REVOKE_CONFIRMED,
            "commands.revoke-confirmed",
            vec![parameter(PLUGIN, true)],
        ),
        command(
            REMOVE_CONFIRMED,
            "commands.remove-confirmed",
            vec![parameter(PLUGIN, true), parameter(ORIGIN, true)],
        ),
        // The rows of the table follow the plugins from the start of the project.
        BackgroundTask {
            id: WATCH.into(),
            at_start: true,
        }
        .into(),
        Confirmation {
            id: actions::CONFIRM_UNFREEZE.into(),
            title_key: "confirm.unfreeze-title".into(),
            text_key: "confirm.unfreeze-question".into(),
            confirm_key: "confirm.unfreeze-button".into(),
            command: UNFREEZE_CONFIRMED.into(),
        }
        .into(),
        Confirmation {
            id: actions::CONFIRM_REVOKE.into(),
            title_key: "confirm.revoke-title".into(),
            text_key: "confirm.revoke-question".into(),
            confirm_key: "confirm.revoke-button".into(),
            command: REVOKE_CONFIRMED.into(),
        }
        .into(),
        Confirmation {
            id: actions::CONFIRM_REMOVE.into(),
            title_key: "confirm.remove-title".into(),
            text_key: "confirm.remove-question".into(),
            confirm_key: "confirm.remove-button".into(),
            command: REMOVE_CONFIRMED.into(),
        }
        .into(),
        Setting {
            key: PORT_THRESHOLD.into(),
            kind: ValueKind::Integer,
            default: Value::Integer(PORT_THRESHOLD_DEFAULT),
            description_key: "settings.port-threshold".into(),
            choices: Vec::new(),
            // It starts no program and opens nothing: an agent that changes it changes only what the window suggests
            // to the person, and the change rolls back (docs/decisions/0128).
            program: false,
        }
        .into(),
    ];
    for action in Action::ALL {
        contributions.push(command(
            action.command(),
            action.title_key(),
            vec![parameter(PLUGIN, false), parameter(ELEMENT, false)],
        ));
        contributions.push(
            PickList {
                id: action.list().into(),
                title_key: action.list_title_key().into(),
                placeholder_key: Some("choose.placeholder".into()),
            }
            .into(),
        );
    }
    for (group, actions) in (10..).step_by(10).zip(Action::MENU) {
        contributions.extend(actions.iter().zip(1..).map(|(action, order)| {
            Contribution::from(MenuItem {
                command: action.command().into(),
                menu: Menu::ToolWindow(LIST.into()),
                group,
                order,
            })
        }));
    }
    let notification = |id: &str, text_key: &str| {
        Contribution::from(Notification {
            id: id.into(),
            severity: Severity::Information,
            text_key: text_key.into(),
            actions: Vec::new(),
        })
    };
    for action in Action::ALL {
        contributions.push(notification(&action.nothing(), "notifications.nothing"));
    }
    for (id, text_key) in actions::DONE {
        contributions.push(notification(id, text_key));
    }
    contributions.push(notification(NO_FELL_BACK, "notifications.no-fell-back"));
    contributions
}

pub(crate) struct Plugins {
    pub(crate) host: Host,
    /// The plugin the window Plugin shows: the row selected last.
    chosen: Mutex<Option<String>>,
    /// The plugins as the rows show them now, without the account of this plugin, which changes with every call of
    /// its windows: what the task compares to know that there is something new to show.
    shown: Mutex<Vec<PluginSummary>>,
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Plugins {
    /// The plugins as the windows show them, now.
    pub(crate) fn rows(&self) -> Result<Vec<Shown>, ApiError> {
        Ok(shown(self.host.plugins.all()?))
    }

    pub(crate) fn find(&self, id: &str) -> Result<Option<Shown>, ApiError> {
        let rows = self.rows()?;
        Ok(rows.into_iter().find(|row| row.summary.id == id))
    }

    /// The window Plugin shows this plugin from now on.
    pub(crate) fn choose(&self, id: &str) {
        let changed = lock(&self.chosen).replace(id.to_owned()).as_deref() != Some(id);
        if changed {
            // The window may be gone with the plugin of the core: nothing to show then.
            let _ = self.host.tool_windows.refresh(DETAILS.into(), None);
        }
    }

    fn refresh_windows(&self) {
        let _ = self.host.tool_windows.refresh(LIST.into(), None);
        let _ = self.host.tool_windows.refresh(DETAILS.into(), None);
    }

    /// Follows the plugins: shows the rows again when something of them changed. Ends when the service is not
    /// there, as in a build of the core for tests.
    async fn watch(&self) -> Result<(), ApiError> {
        let mut mark = 0;
        loop {
            mark = match self.host.plugins.changed(mark).await {
                Ok(mark) => mark,
                Err(error) if error.code == "host.not-connected" => return Ok(()),
                Err(error) => return Err(error),
            };
            let now = self.comparable(self.host.plugins.all()?);
            let changed = *lock(&self.shown) != now;
            if changed {
                *lock(&self.shown) = now;
                self.refresh_windows();
            }
            self.host.background.sleep(BETWEEN_LOOKS).await;
        }
    }

    /// What the rows show, but the account of this plugin: its own calls do not make it show the rows again.
    fn comparable(&self, mut summaries: Vec<PluginSummary>) -> Vec<PluginSummary> {
        for summary in &mut summaries {
            if summary.id == "plugins" && summary.origin == PluginOrigin::BuiltIn {
                summary.account = PluginAccount {
                    calls: 0,
                    errors: 0,
                    total_microseconds: 0,
                    worst_microseconds: 0,
                    memory_bytes: None,
                    reloads: 0,
                    last_error: None,
                    code_microseconds: None,
                    busiest_code_microseconds: None,
                };
            }
        }
        summaries
    }

    fn table_page(
        &self,
        sort: Option<&TableSort>,
        first: u32,
        count: u32,
    ) -> Result<TablePage, ApiError> {
        let rows = sorted(self.rows()?, sort);
        let total = u32::try_from(rows.len()).unwrap_or(u32::MAX);
        let page = rows
            .iter()
            .skip(first as usize)
            .take(count as usize)
            .map(table::row);
        Ok(TablePage {
            total,
            first,
            rows: page.collect(),
        })
    }

    fn details(&self, parent: Option<&str>) -> Result<Vec<TreeNode>, ApiError> {
        let chosen = lock(&self.chosen).clone();
        let shown = match &chosen {
            Some(id) => self.find(id)?,
            None => None,
        };
        let Some(parent) = parent else {
            return Ok(details::top(shown.as_ref(), chosen.as_deref()));
        };
        let Some(shown) = shown else {
            return Ok(Vec::new());
        };
        let part = details::part_of(parent);
        let console = match part {
            details::CONSOLE => self.console(&shown.summary)?,
            _ => Vec::new(),
        };
        Ok(details::children(&shown, part, &console))
    }

    fn console(&self, summary: &PluginSummary) -> Result<Vec<ConsoleEntry>, ApiError> {
        if summary.origin == PluginOrigin::BuiltIn {
            return Ok(Vec::new());
        }
        let lines = self
            .host
            .plugins
            .console(summary.id.clone(), details::CONSOLE_LINES);
        match lines {
            Ok(lines) => Ok(lines),
            // Gone meanwhile, or not registered: nothing written.
            Err(error) if error.code == "plugin.not-found" => Ok(Vec::new()),
            Err(error) => Err(error),
        }
    }

    /// Enter on a node of the details: the place of an error opens, the folder is shown.
    fn activated_detail(&self, node: &str) -> Result<(), ApiError> {
        let Some(shown) = self.find(plugin_of(node))? else {
            return Ok(());
        };
        if let Some(arguments) = details::open_arguments(&shown, node) {
            return self.host.commands.execute(OPEN_FILE.into(), arguments);
        }
        if details::part_of(node) == details::FOLDER {
            let arguments = vec![Argument::new(PLUGIN, shown.summary.id)];
            return self
                .host
                .commands
                .execute(Action::ShowFolder.command().into(), arguments);
        }
        Ok(())
    }
}

impl Plugins {
    /// The window Plugins on the plugin whose version in Rust fell back — the first of them when more did —, and the
    /// window Plugin on why; the window Plugins alone when none did any more.
    fn show_fell_back(&self) -> Result<(), ApiError> {
        let rows = self.rows()?;
        let fell = rows.iter().find(|row| {
            matches!(
                row.summary.port,
                webcyclone_plugin_api::plugins::PortState::FellBack(_)
            )
        });
        let Some(row) = fell else {
            let told = self
                .host
                .notifications
                .show(NO_FELL_BACK.into(), Vec::new());
            return told.map(|_| ());
        };
        self.host.tool_windows.show(LIST.into(), true)?;
        let id = row.summary.id.clone();
        self.choose(&id);
        self.host.tool_windows.select(LIST.into(), id.clone())?;
        self.host.tool_windows.show(DETAILS.into(), false)?;
        self.host
            .tool_windows
            .select(DETAILS.into(), details::node_id(&id, details::PORT))
    }
}

/// The text argument `name`.
fn text_of(args: &[Argument], name: &str) -> Option<String> {
    args.iter()
        .find_map(|arg| match (&*arg.name == name, &arg.value) {
            (true, Value::Text(text)) => Some(text.clone()),
            _ => None,
        })
}

impl CommandHandler for Plugins {
    fn run(&self, command: String, args: Vec<Argument>) -> BoxFuture<'_, Result<(), ApiError>> {
        Box::pin(async move {
            match command.as_str() {
                TOGGLE => self.host.tool_windows.toggle(LIST.into()),
                TOGGLE_DETAILS => self.host.tool_windows.toggle(DETAILS.into()),
                SHOW_FELL_BACK => self.show_fell_back(),
                UNFREEZE_CONFIRMED => {
                    let plugin = text_of(&args, PLUGIN).unwrap_or_default();
                    self.unfreeze_now(&plugin).await
                }
                REVOKE_CONFIRMED => {
                    let plugin = text_of(&args, PLUGIN).unwrap_or_default();
                    let arguments = vec![Argument::new(PLUGIN, plugin)];
                    self.host
                        .commands
                        .execute(REVOKE_PERMISSIONS.into(), arguments)
                }
                REMOVE_CONFIRMED => self.host.commands.execute(REMOVE.into(), args),
                command => match Action::of_command(command) {
                    Some(action) => {
                        let named = text_of(&args, PLUGIN);
                        let element = text_of(&args, ELEMENT);
                        self.act(action, named, element).await
                    }
                    None => Err(unexpected("command", command)),
                },
            }
        })
    }
}

impl ToolWindowHandler for Plugins {
    fn table_rows(
        &self,
        window: String,
        sort: Option<TableSort>,
        first: u32,
        count: u32,
    ) -> BoxFuture<'_, Result<TablePage, ApiError>> {
        Box::pin(async move {
            match window.as_str() {
                LIST => self.table_page(sort.as_ref(), first, count),
                _ => Err(unexpected("tool window", &window)),
            }
        })
    }

    fn tree_children(
        &self,
        window: String,
        parent: Option<String>,
    ) -> BoxFuture<'_, Result<Vec<TreeNode>, ApiError>> {
        Box::pin(async move {
            match window.as_str() {
                DETAILS => self.details(parent.as_deref()),
                _ => Err(unexpected("tool window", &window)),
            }
        })
    }

    /// Selecting a row shows its plugin in the window Plugin; Enter shows that window. Enter on an error of the
    /// details opens its place, through a command: the event does not wait for it.
    fn event(&self, window: String, event: ToolWindowEvent) -> BoxFuture<'_, Result<(), ApiError>> {
        Box::pin(async move {
            match (window.as_str(), event) {
                (LIST, ToolWindowEvent::Selected(row)) => {
                    self.choose(plugin_of(&row));
                    Ok(())
                }
                (LIST, ToolWindowEvent::Activated(row)) => {
                    self.choose(plugin_of(&row));
                    self.host.tool_windows.show(DETAILS.into(), true)
                }
                (DETAILS, ToolWindowEvent::Activated(node)) => self.activated_detail(&node),
                _ => Ok(()),
            }
        })
    }

    fn list_items(&self, window: String) -> BoxFuture<'_, Result<Vec<ListItem>, ApiError>> {
        Box::pin(async move { Err(unexpected("tool window", &window)) })
    }

    fn text(&self, window: String) -> BoxFuture<'_, Result<String, ApiError>> {
        Box::pin(async move { Err(unexpected("tool window", &window)) })
    }

    fn form(&self, window: String) -> BoxFuture<'_, Result<FormContent, ApiError>> {
        Box::pin(async move { Err(unexpected("tool window", &window)) })
    }
}

impl BackgroundHandler for Plugins {
    fn run(&self, task: String) -> BoxFuture<'_, Result<(), ApiError>> {
        Box::pin(async move {
            match task.as_str() {
                WATCH => self.watch().await,
                _ => Err(unexpected("background task", &task)),
            }
        })
    }
}

impl PickListHandler for Plugins {
    fn items(
        &self,
        list: String,
        _context: Option<String>,
    ) -> BoxFuture<'_, Result<Vec<PickItem>, ApiError>> {
        Box::pin(async move {
            match Action::of_list(&list) {
                Some(action) => Ok(actions::items(action, &self.rows()?)),
                None => Err(unexpected("pick list", &list)),
            }
        })
    }
}

/// The core calls only what the manifest contributes, so this is a defect of the plugin.
fn unexpected(what: &str, id: &str) -> ApiError {
    ApiError::new(
        "plugins.unexpected-call",
        format!("plugin plugins, {what} {id}"),
        "the plugin has nothing for this call",
        "a call for a contribution of the manifest",
        "make the manifest and the handlers of the plugin agree",
    )
}

/// Whether nothing of a plugin is read or run, whatever a person does to it now.
pub(crate) fn is_out_of_reach(summary: &PluginSummary) -> bool {
    matches!(
        summary.state,
        PluginState::SafeMode | PluginState::UntrustedProject
    )
}

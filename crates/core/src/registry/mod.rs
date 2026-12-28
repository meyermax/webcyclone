//! The registry of plugins and of what they contribute to the extension points.

use std::{
    collections::{BTreeMap, BTreeSet},
    sync::{Arc, Mutex, OnceLock, Weak},
};

use crate::{
    api::{
        Host, Plugin,
        errors::{ApiError, SourcePlace},
        languages::Language,
        manifest::{ClipboardAccess, Contribution, Manifest, Permissions},
        texts::{Message, MessageArgument},
    },
    error::ErrorCode,
    file_types::Associations,
    guard::guarded,
    id::{ContributionId, PluginId},
    lock,
    own::OwnServices,
    point::{ExtensionPoint, TrustLevel},
    runtime::Runtime,
    strings::{self, Strings},
};

mod check;
mod languages;
mod plugin;
mod subscription;
mod tables;
#[cfg(test)]
mod tests;

pub use check::{third_party_plugin_id, third_party_plugin_name};
pub use languages::{Contested, OfAPlugin};
use plugin::CallsEnded;
pub(crate) use plugin::PluginRecord;
pub use plugin::{PluginCode, PluginInfo, PluginStats, REQUESTED_DEPTH_HOLDS};
pub use subscription::{Change, Changes};
pub use tables::{Contributed, Entry};

use plugin::OwnedHandlers;
use subscription::Subscribers;
use tables::Tables;

/// The runtime that handlers are dropped on, once there is one.
type SharedRuntime = Arc<OnceLock<Arc<dyn Runtime>>>;

/// The plugins of the application and their contributions. A clone is the same registry.
///
/// All methods answer at once and may be called on any thread, on the one that draws too (AR-4).
/// None of them waits for code of a plugin: the handlers of a plugin that is removed or refused, which are
/// foreign code in their `drop` as well, are dropped by a task of the runtime of the first
/// [`Calls`](crate::Calls) over the registry, or by a thread if there are none yet. A panic stays there
/// (REL-1).
///
/// The handlers of a plugin hold the services of the host, and those usually hold the registry: it is
/// freed only after its plugins are unregistered.
#[derive(Clone)]
pub struct Registry {
    state: Arc<Mutex<State>>,
    runtime: SharedRuntime,
    required_trust: fn(ExtensionPoint) -> TrustLevel,
    /// The services that act for one plugin, once the application gave them; weakly: they hold the registry.
    own: Arc<OnceLock<Weak<OwnServices>>>,
    /// Who wants to know that a call of a plugin ended: its account changed (PL-18).
    calls: Arc<CallsEnded>,
    /// Who wants to know that what a person allowed a plugin changed: what it started with the permissions it
    /// lost ends (docs/decisions/0084).
    granted_changed: Arc<Mutex<Vec<async_channel::Sender<PluginId>>>>,
    /// The same for a plugin that was allowed more: what it could not start may start now (docs/decisions/0215).
    granted_more: Arc<Mutex<Vec<async_channel::Sender<PluginId>>>>,
    /// What is closed to an agent of the control API, as the application says ([`Registry::set_agent_rule`]).
    agent_rule: Arc<Mutex<Option<AgentRule>>>,
    /// Who draws the pictures of the plugins ([`Registry::set_who_draws`]).
    draws: Arc<OnceLock<DrawsPicture>>,
    /// Where the operations of the plugins of this registry go, once the application says (UI-10).
    operations: Arc<OnceLock<crate::operations::Operations>>,
    /// The languages the person gives files by their names ([`Registry::set_associations`]).
    associations: Arc<Mutex<Arc<Associations>>>,
}

/// Whether an agent of the control API may run a command, and why not (AG-5, docs/decisions/0097): the rule of the
/// control API, which the core does not know (AR-1).
pub type AgentRule = Arc<dyn Fn(&str) -> Result<(), ApiError> + Send + Sync>;

/// Whether the window can draw the text of a picture, and why not: it has rules of its own — how large, how many shapes —
/// that the core does not know (AR-1) and would have to repeat.
pub type DrawsPicture = Arc<dyn Fn(&str) -> Result<(), String> + Send + Sync>;

/// What a plugin may do beyond its contributions (PL-14).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Allowed {
    /// A built-in plugin: it is not checked.
    Everything,
    /// A third-party plugin: what a person allowed, and what its manifest asks for.
    Granted {
        granted: Arc<Permissions>,
        asked: Arc<Permissions>,
    },
}

#[derive(Default)]
struct State {
    plugins: BTreeMap<PluginId, Arc<PluginRecord>>,
    tables: Tables,
    /// Where each contribution is and whose it is.
    contributions: BTreeMap<ContributionId, (ExtensionPoint, PluginId)>,
    last_contribution: u64,
    subscribers: Subscribers,
    /// The pictures of the third-party plugins, by the plugin and the path of the file.
    pictures: BTreeMap<String, Pictures>,
    /// The languages of plugins that the person gave files of the program ([`Registry::give_the_files_to`]).
    given: BTreeSet<OfAPlugin>,
}

/// The pictures of a plugin by their paths in its folder, checked: `icons/words.svg` (docs/decisions/0216, section 5).
pub type Pictures = BTreeMap<String, Arc<[u8]>>;

impl Default for Registry {
    fn default() -> Self {
        Self::new()
    }
}

impl Registry {
    pub fn new() -> Self {
        Self::with_required_trust(ExtensionPoint::required_trust)
    }

    /// A registry whose points are open to other trust levels than [`ExtensionPoint::required_trust`]
    /// says.
    fn with_required_trust(required_trust: fn(ExtensionPoint) -> TrustLevel) -> Self {
        Self {
            state: Arc::default(),
            runtime: SharedRuntime::default(),
            required_trust,
            own: Arc::default(),
            calls: Arc::default(),
            granted_changed: Arc::default(),
            granted_more: Arc::default(),
            agent_rule: Arc::default(),
            draws: Arc::default(),
            operations: Arc::default(),
            associations: Arc::default(),
        }
    }

    /// Where the operations of the plugins go: the store of the process, as the one of this project
    /// ([`Operations::of_project`](crate::Operations::of_project)). Given once, before the plugins are registered; a
    /// second call changes nothing. Without it nothing a plugin does is an operation (UI-10).
    pub fn set_operations(&self, operations: crate::operations::Operations) {
        let _ = self.operations.set(operations);
    }

    /// The store of operations of this registry, once the application gave it.
    pub fn operations(&self) -> Option<crate::operations::Operations> {
        self.operations.get().cloned()
    }

    /// The services that act for one plugin in this registry (docs/decisions/0073): the store of its data, its
    /// secrets, its mark before leaving, its runs in the terminal. The application gives them once, before it
    /// registers the plugins, and keeps them; a second call changes nothing.
    pub fn set_own_services(&self, own: &Arc<OwnServices>) {
        let _ = self.own.set(Arc::downgrade(own));
    }

    /// The host of `plugin`: `host` with the services that know that `plugin` calls them
    /// ([`OwnServices::host_of`]), and the check of who calls in front of the services that name contributions
    /// and numbers (`permissions.foreign-contribution`, docs/decisions/0078). The one place where a plugin gets
    /// its own services: a built-in plugin with its id when it is created, a third-party one from the host of
    /// plugins. Without the own services, the ones of `host`, checked.
    pub fn host_of(&self, host: &Host, plugin: &str) -> Host {
        self.host_of_placed(host, plugin, false)
    }

    /// The same for a third-party plugin of the project of this registry when `of_project`: its data and secrets
    /// are of the plugin of this project, not of a plugin of another project with the same id
    /// (docs/decisions/0084).
    pub fn host_of_placed(&self, host: &Host, plugin: &str, of_project: bool) -> Host {
        let host = match self.own.get().and_then(Weak::upgrade) {
            Some(own) => own.host_of_placed(host, plugin, of_project),
            None => host.clone(),
        };
        crate::callers::checked(host, self, plugin)
    }

    /// Adds a plugin with everything its manifest contributes, or nothing: after an error the
    /// registry is the same as before.
    ///
    /// `trust` is what the caller knows about the plugin: the application registers the plugins it was
    /// built with as [`TrustLevel::BuiltIn`], the plugin host registers everything else as
    /// [`TrustLevel::ThirdParty`].
    pub fn register(&self, plugin: Plugin, trust: TrustLevel) -> Result<PluginId, ApiError> {
        self.register_with_problems(plugin, trust).map(|(id, _)| id)
    }

    /// The same, with what of the plugin is not registered while the rest of it is: the key bindings of a
    /// third-party plugin that cannot be given on this platform (`keymap.taken`, `keymap.too-many`,
    /// docs/decisions/0087), each a problem at its contribution, and the pictures the window cannot draw
    /// (`icons.invalid-picture`, docs/decisions/0216). The host of plugins shows them in the window Plugins.
    pub fn register_with_problems(
        &self,
        plugin: Plugin,
        trust: TrustLevel,
    ) -> Result<(PluginId, Vec<ApiError>), ApiError> {
        let Plugin { manifest, handlers } = plugin;
        // Before anything that can fail: from here on they are dropped with care.
        let handlers = OwnedHandlers::new(handlers, self.runtime.clone());
        let mut info = PluginInfo::new(
            &manifest.id,
            &manifest.name_key,
            &manifest.version,
            &manifest.api_version,
            trust,
        )?;
        check::third_party_id(&info)?;
        check::author(&manifest.id, manifest.author.as_deref(), trust)?;
        info.author = manifest.author.clone();
        if trust == TrustLevel::ThirdParty {
            check::too_many(&info.id, &manifest.contributions)?;
        }
        (info.code, info.permissions) = check::code(&manifest, trust)?;
        let Manifest {
            id,
            mut contributions,
            strings,
            ..
        } = manifest;
        let record = Arc::new(PluginRecord::new(
            info,
            Strings::parse(&strings, &id)?,
            handlers,
            self.calls.clone(),
        ));
        let plugin = record.info.id.clone();
        let mut problems = self.refuse_bindings(&record, &mut contributions);
        if trust == TrustLevel::ThirdParty {
            problems.extend(self.not_drawn(&plugin));
        }

        let mut state = lock(&self.state);
        if state.plugins.contains_key(&plugin) {
            return Err(ErrorCode::PluginDuplicate.error(
                format!("plugin {id}"),
                "a plugin with this id is already registered",
                "an id that no other plugin has",
                "change the id in the manifest or remove the other plugin",
            ));
        }
        check::namespace(state.plugins.keys(), &plugin)?;
        check::plugin(&record)?;
        check::activation_languages(&state.tables, &record, &contributions)?;
        // What a plugin of its trust level may not have at all is said first (AR-5).
        for contribution in &contributions {
            check::trust(&record, contribution, self.required_trust)?;
        }
        let mut keys = BTreeSet::new();
        for contribution in &contributions {
            self.check(&state, &record, contribution, &contributions)?;
            check::unique_in_manifest(&mut keys, &plugin, contribution)?;
        }

        state.plugins.insert(plugin.clone(), record);
        state
            .subscribers
            .notify(Change::PluginRegistered(plugin.clone()));
        for contribution in contributions {
            state.add(&plugin, contribution);
        }
        Ok((plugin, problems))
    }

    /// The pictures of a plugin that the window cannot draw, though they are pictures of shapes, as one problem: the icon of
    /// plugins stands in their place, and without this nobody would tell the author why (docs/decisions/0216, section 5).
    /// They are read outside of the lock of the registry, which the thread that draws takes (AR-4).
    fn not_drawn(&self, plugin: &PluginId) -> Option<ApiError> {
        let draws = self.draws.get()?;
        let pictures = lock(&self.state).pictures.get(plugin.as_str()).cloned()?;
        let mut bad = pictures.iter().filter_map(|(path, text)| {
            let why = match std::str::from_utf8(text) {
                Ok(text) => draws(text).err()?,
                Err(error) => error.to_string(),
            };
            Some((path, why))
        });
        let (path, why) = bad.next()?;
        let more = match bad.count() {
            0 => String::new(),
            more => format!("; and {more} more of the pictures of the plugin"),
        };
        let error = ErrorCode::IconsInvalidPicture.error(
            format!("plugin {plugin}, {path}"),
            format!("the window cannot draw it: {why}{more}"),
            "an SVG with a `viewBox` of 1 to 4096 a side, of at most 64 shapes",
            "correct the picture; until then the icon of plugins is in its place",
        );
        let start = crate::api::text::Position {
            line: 0,
            character: 0,
        };
        Some(error.at(SourcePlace::new(path.clone(), start)))
    }

    /// Takes the key bindings of a third-party plugin that cannot be given out of `contributions`: their problems.
    /// The check compares each one with the bindings of the core and of the built-in plugins: outside of the lock of
    /// the registry, which the thread that draws takes for every command (AR-4, docs/decisions/0087).
    fn refuse_bindings(
        &self,
        record: &PluginRecord,
        contributions: &mut Vec<Contribution>,
    ) -> Vec<ApiError> {
        let has_bindings = contributions
            .iter()
            .any(|contribution| matches!(contribution, Contribution::KeyBinding(_)));
        if record.info.trust != TrustLevel::ThirdParty || !has_bindings {
            return Vec::new();
        }
        let platform = crate::keymap::current_platform();
        let built_in = {
            let state = lock(&self.state);
            check::built_in_bindings(&state.plugins, &state.tables, platform)
        };
        let built_in = check::parsed_bindings(&built_in);
        let refused = check::refused_bindings(&record.info.id, contributions, &built_in, platform);
        let mut problems = Vec::new();
        for (index, problem) in refused.into_iter().rev() {
            contributions.remove(index);
            problems.push(problem);
        }
        problems.reverse();
        problems
    }

    /// Adds the plugin that `create` returns, the same way. `create` is code of the plugin: a panic of it
    /// becomes an error (REL-1). The plugin does not say its id then, so `name` is who it is for people.
    pub fn register_created(
        &self,
        name: &str,
        create: impl FnOnce() -> Plugin,
        trust: TrustLevel,
    ) -> Result<PluginId, ApiError> {
        let plugin = guarded(create).map_err(|panic| {
            ErrorCode::PluginPanic.error(
                format!("plugin {name}"),
                format!("the plugin panicked while it was created: {panic}"),
                "a plugin that is ready to be registered",
                "correct the plugin; a panic is always a defect of it",
            )
        })?;
        self.register(plugin, trust)
    }

    /// Removes a plugin with all its contributions. Calls of its handlers that are running end on
    /// their own; the ones that have not begun end with the error `call.cancelled`.
    pub fn unregister(&self, plugin: &str) -> Result<(), ApiError> {
        let mut state = lock(&self.state);
        let record = state.record(plugin)?;
        let waiting = record.events.close();
        state.remove_all(&record.info.id);
        state.plugins.remove(&record.info.id);
        let id = record.info.id.clone();
        state.subscribers.notify(Change::PluginUnregistered(id));
        drop(state);
        drop(waiting);
        // Its mark ends, its data is written.
        if let Some(own) = self.own.get().and_then(Weak::upgrade) {
            own.forget(plugin);
        }
        Ok(())
    }

    /// Adds one more contribution of a registered plugin.
    pub fn contribute(
        &self,
        plugin: &str,
        contribution: impl Into<Contribution>,
    ) -> Result<ContributionId, ApiError> {
        let contribution = contribution.into();
        let record = self.record(plugin)?;
        let mut contributions = vec![contribution];
        if let Some(problem) = self.refuse_bindings(&record, &mut contributions).pop() {
            return Err(problem);
        }
        let contribution = contributions.remove(0);
        let mut state = lock(&self.state);
        let record = state.record(plugin)?;
        self.check(&state, &record, &contribution, &[])?;
        Ok(state.add(&record.info.id, contribution))
    }

    /// Removes one contribution.
    pub fn withdraw(&self, contribution: ContributionId) -> Result<(), ApiError> {
        if lock(&self.state).remove(contribution) {
            return Ok(());
        }
        Err(ErrorCode::ContributionUnknown.error(
            "registry",
            "there is no such contribution",
            "an id of a contribution that was not removed yet",
            "do not withdraw a contribution twice or after its plugin was removed",
        ))
    }

    /// Removes all contributions of a plugin. The plugin stays registered and may contribute again.
    pub fn withdraw_all(&self, plugin: &str) -> Result<(), ApiError> {
        let mut state = lock(&self.state);
        let record = state.record(plugin)?;
        state.remove_all(&record.info.id);
        drop(state);
        Ok(())
    }

    /// The contribution to a point by its own id: `find::<Command>("themes.toggle")`, for a setting
    /// by its key. Key bindings have no ids.
    pub fn find<T: Contributed>(&self, id: &str) -> Option<Arc<Entry<T>>> {
        T::table(&lock(&self.state).tables).find(id)
    }

    /// The contribution to a point by the id the registry gave it.
    pub fn get<T: Contributed>(&self, id: ContributionId) -> Option<Arc<Entry<T>>> {
        T::table(&lock(&self.state).tables).get(id)
    }

    /// Everything contributed to a point, in the order it was added: `all::<Command>()`.
    pub fn all<T: Contributed>(&self) -> Vec<Arc<Entry<T>>> {
        T::table(&lock(&self.state).tables).all()
    }

    /// Everything a plugin contributes, in the order it was added.
    pub fn contributions(&self, plugin: &str) -> Vec<(ContributionId, ExtensionPoint)> {
        let state = lock(&self.state);
        let contributions = state.contributions.iter();
        contributions
            .filter(|(_, (_, owner))| owner.as_str() == plugin)
            .map(|(&id, &(point, _))| (id, point))
            .collect()
    }

    /// Whether a plugin written for this version of the API works with the one of the application (PL-4): the
    /// rule a manifest is registered by, for what is checked before, such as a frozen plugin (PL-21).
    pub fn supports_api(api_version: &str) -> bool {
        plugin::supports_api(api_version)
    }

    /// The registered plugins by id.
    pub fn plugins(&self) -> Vec<PluginInfo> {
        let state = lock(&self.state);
        let records = state.plugins.values();
        records.map(|record| record.info.clone()).collect()
    }

    pub fn plugin(&self, plugin: &str) -> Option<PluginInfo> {
        Some(self.record(plugin).ok()?.info.clone())
    }

    /// What a person allowed a registered third-party plugin, as the host of plugins says (PL-15,
    /// docs/decisions/0078); a call that needs more ends with `permissions.not-granted` from the next call on.
    /// `false`: the plugin is not registered.
    pub fn set_granted(&self, plugin: &str, granted: Permissions) -> bool {
        let Ok(record) = self.record(plugin) else {
            return false;
        };
        let before = crate::permissions::Permission::all(&record.granted());
        let after = crate::permissions::Permission::all(&granted);
        record.set_granted(granted);
        let is_less = before.iter().any(|permission| !permission.is_in(&after));
        let is_more = after.iter().any(|permission| !permission.is_in(&before));
        let changes = [
            (is_less, &self.granted_changed),
            (is_more, &self.granted_more),
        ];
        for (is_so, subscribers) in changes {
            if is_so {
                let id = record.info.id.clone();
                lock(subscribers).retain(|subscriber| subscriber.try_send(id.clone()).is_ok());
            }
        }
        true
    }

    /// The plugins whose permissions a person took back or narrowed, from now on: the processes, the runs in the
    /// terminal and the language servers they started with what they lost end (docs/decisions/0084).
    pub fn subscribe_narrowed(&self) -> async_channel::Receiver<PluginId> {
        let (sender, receiver) = async_channel::unbounded();
        lock(&self.granted_changed).push(sender);
        receiver
    }

    /// The plugins that a person allowed more than before, from now on: a language server whose program was refused may
    /// start (docs/decisions/0215).
    pub fn subscribe_widened(&self) -> async_channel::Receiver<PluginId> {
        let (sender, receiver) = async_channel::unbounded();
        lock(&self.granted_more).push(sender);
        receiver
    }

    /// What a plugin may do beyond its contributions: everything for a built-in one, what a person allowed for a
    /// third-party one; `None` for a plugin that is not registered.
    pub fn allowed(&self, plugin: &str) -> Option<Allowed> {
        let record = self.record(plugin).ok()?;
        Some(match record.info.trust {
            TrustLevel::BuiltIn => Allowed::Everything,
            TrustLevel::ThirdParty => Allowed::Granted {
                granted: record.granted(),
                asked: Arc::new(record.info.permissions.clone()),
            },
        })
    }

    /// Whether `plugin` may show the person what a call of an agent of the control API is refused — the secrets, what
    /// is in the clipboard (SEC-1, docs/decisions/0102): a third-party one that asks to read them or was allowed to.
    /// What it drew for the person an agent does not read from the screen (docs/decisions/0165).
    pub fn may_show_private(&self, plugin: &str) -> bool {
        let reads = |permissions: &Permissions| {
            permissions.secrets || permissions.clipboard.contains(&ClipboardAccess::Read)
        };
        // One that is not registered any more may have drawn what is still on the screen.
        self.record(plugin).map_or(true, |record| {
            record.info.trust == TrustLevel::ThirdParty
                && (reads(&record.info.permissions) || reads(&record.granted()))
        })
    }

    /// Whether `plugin` may run `program` as the description of a language server writes it (PL-11, PL-14,
    /// docs/decisions/0077, 0078): a built-in plugin may, a third-party one if a person allowed the program in
    /// `processes`. Whether a program of the project may run in a project that is not trusted is a question of
    /// the trust (SEC-2), not of this.
    pub fn may_run(&self, plugin: &str, program: &str) -> Result<(), ApiError> {
        let needed = crate::permissions::Permission::Process(program.to_owned());
        self.may(
            plugin,
            "language-servers.program",
            &format!("program {program}"),
            &needed,
            |granted| crate::permissions::allows_program(granted, program),
            &format!("run the program {program}"),
        )
    }

    /// Whether `plugin` may download from the host of `url` for a language server (PL-11, PL-14): a built-in
    /// plugin may, a third-party one if a person allowed the host in `network`.
    pub fn may_reach(&self, plugin: &str, url: &str) -> Result<(), ApiError> {
        let host = crate::permissions::host_of(url).unwrap_or_default();
        let needed = crate::permissions::Permission::Network(host.clone());
        self.may(
            plugin,
            "language-servers.download",
            &format!("link {url}"),
            &needed,
            |granted| !host.is_empty() && crate::permissions::allows_host(granted, &host),
            &format!("reach the host {host}"),
        )
    }

    fn may(
        &self,
        plugin: &str,
        function: &str,
        named: &str,
        needed: &crate::permissions::Permission,
        allows: impl Fn(&Permissions) -> bool,
        doing: &str,
    ) -> Result<(), ApiError> {
        let (granted, asked) = match self.allowed(plugin) {
            Some(Allowed::Everything) => return Ok(()),
            Some(Allowed::Granted { granted, asked }) => (granted, asked),
            None => return self.record(plugin).map(drop),
        };
        match allows(&granted) {
            true => Ok(()),
            false => Err(crate::permissions::not_granted(
                plugin,
                function,
                named,
                doing,
                Some(needed),
                allows(&asked),
            )),
        }
    }

    /// Whether `plugin` may name `command` — run it with `commands.execute`, or give it to the core to run when a
    /// person presses something, such as a result of a search or the item of a list (PL-14, AG-5,
    /// docs/decisions/0084). A built-in plugin may name any; a third-party one its own commands, the ones of
    /// [`SHOWING_COMMANDS`](crate::SHOWING_COMMANDS) and the ones a person allowed in `commands`, never one of
    /// the commands of a person ([`is_for_a_person`](crate::is_for_a_person)) nor the answer of a confirmation, whatever
    /// it is allowed. `function` names the call in the error; a plugin that is not registered may name none.
    pub fn may_name_command(
        &self,
        plugin: &str,
        command: &str,
        function: &str,
    ) -> Result<(), ApiError> {
        let (granted, asked) = match self.allowed(plugin) {
            Some(Allowed::Everything) => return Ok(()),
            Some(Allowed::Granted { granted, asked }) => (granted, asked),
            None => (Arc::default(), Arc::default()),
        };
        let named = format!("command {command}");
        if crate::permissions::is_for_a_person(command) {
            return Err(ErrorCode::PermissionsNotGranted.error(
                format!("plugin {plugin}, {function}, {named}"),
                format!(
                    "the plugin {plugin} may not run or name {command}: only a person does that, in the window \
                     Plugins and the questions of WebCyclone (AG-5)"
                ),
                "a command that a plugin may run",
                "remove it: no permission allows it to any plugin",
            ));
        }
        // The answer of a confirmation runs only from its question (review C, C-11): the error says how to ask it.
        let confirmations = self.all::<crate::api::dialogs::Confirmation>();
        if let Some(confirmation) = confirmations
            .iter()
            .find(|entry| entry.value.command == command)
        {
            let fix = match confirmation.plugin.as_str() == plugin {
                true => format!(
                    "ask with `dialogs.confirm(\"{}\", …)` in a command a person started: its button runs \
                     `{command}`",
                    confirmation.value.id
                ),
                false => "run the command that asks the question".to_owned(),
            };
            return Err(ErrorCode::CommandsConfirmationOnly.error(
                format!("plugin {plugin}, {function}, {named}"),
                format!(
                    "{command} is the answer of the confirmation {}: it runs when a person presses the button of \
                     the question, not otherwise",
                    confirmation.value.id
                ),
                "the question of the confirmation, which a person answers",
                fix,
            ));
        }
        let owner = self.find::<crate::api::commands::Command>(command);
        let owner = owner.map(|entry| entry.plugin.as_str().to_owned());
        if owner.as_deref() == Some(plugin)
            || crate::permissions::SHOWING_COMMANDS.contains(&command)
            || crate::permissions::allows_command(&granted, command)
        {
            return Ok(());
        }
        let of = owner.map_or("another plugin".to_owned(), |owner| {
            format!("the plugin {owner}")
        });
        Err(crate::permissions::not_granted(
            plugin,
            function,
            &named,
            &format!("run the command {command} of {of}"),
            Some(&crate::permissions::Permission::Command(command.to_owned())),
            crate::permissions::allows_command(&asked, command),
        ))
    }

    /// Whether `command` is what a confirmation runs when a person presses its button: only the question of the
    /// core runs it ([`Calls::run_confirmed`](crate::Calls::run_confirmed)).
    pub fn is_confirmation_answer(&self, command: &str) -> bool {
        let confirmations = self.all::<crate::api::dialogs::Confirmation>();
        confirmations
            .iter()
            .any(|entry| entry.value.command == command)
    }

    /// What is closed to an agent of the control API (AG-5, docs/decisions/0097): asked before a command runs that a
    /// plugin started in a call of an agent (`Calls::run_command_by_agent`), so the plugin does not do with its hands
    /// what the agent may not. The application sets it before an agent runs a command; until then nothing is.
    pub fn set_agent_rule(&self, rule: AgentRule) {
        *lock(&self.agent_rule) = Some(rule);
    }

    /// Whether an agent may run `command`, by the rule of [`Registry::set_agent_rule`]; an answer of a confirmation
    /// never (`commands.confirmation-only`, refused to every plugin already).
    pub(crate) fn may_agent_run(&self, command: &str) -> Result<(), ApiError> {
        let rule = lock(&self.agent_rule).clone();
        match rule {
            Some(rule) => rule(command),
            None => Ok(()),
        }
    }

    /// Whether a person started a command of `plugin` or did something in its window at most `within` ago: a
    /// third-party plugin asks only then (docs/decisions/0084).
    pub fn asked_by_person(&self, plugin: &str, within: std::time::Duration) -> bool {
        self.record(plugin)
            .is_ok_and(|record| record.asked_by_person(within))
    }

    /// A third-party plugin asked, from one of its calls `depth` deep, that the core call it back about `about` — show
    /// or refresh its window, show its list —: the call the core makes for that is `depth` deep too, and a window
    /// that refreshes itself from its own content, or from commands that start each other, ends at
    /// [`MAX_CALL_DEPTH`](crate::MAX_CALL_DEPTH) (docs/decisions/0087). Nothing for a plugin that is not registered.
    pub fn note_requested_depth(&self, plugin: &str, about: &str, depth: u32) {
        if let Ok(record) = self.record(plugin) {
            record.note_requested(about, depth);
        }
    }

    /// What the calls of the handlers of a plugin cost so far (PL-18).
    pub fn stats(&self, plugin: &str) -> Option<PluginStats> {
        Some(self.record(plugin).ok()?.stats())
    }

    /// A signal whenever a call of a plugin of the registry ends, and so its [`stats`](Self::stats) change
    /// (PL-18): the window Plugins shows them. A signal stands for any number of calls; dropping the receiver
    /// ends the subscription.
    pub fn calls_ended(&self) -> async_channel::Receiver<()> {
        self.calls.subscribe()
    }

    /// A text of a plugin in a language, else in English, else the key itself (QA-4).
    pub fn text(&self, plugin: &str, key: &str, locale: &str) -> String {
        let record = self.record(plugin);
        let text = record
            .as_ref()
            .ok()
            .and_then(|record| record.strings.text(key, locale));
        let text = text.unwrap_or(key);
        // A text of a third-party plugin may be megabytes, and so may be a key it has no text for.
        match is_of_the_program(&record) || text.len() <= crate::shown::SHOWN_TEXT {
            true => text.to_owned(),
            false => crate::strings::substitute_at_most(text, &[], crate::shown::SHOWN_TEXT),
        }
    }

    /// The window says which pictures it can draw. Given once, before the plugins are registered; a second call changes
    /// nothing. Without it nobody draws them, and every picture of shapes is fine.
    pub fn set_who_draws(&self, draws: DrawsPicture) {
        let _ = self.draws.set(draws);
    }

    /// The pictures of a third-party plugin from now on: the host has read and checked them, before it registers the
    /// plugin.
    pub fn set_pictures(&self, plugin: &str, pictures: Pictures) {
        let mut state = lock(&self.state);
        match pictures.is_empty() {
            true => state.pictures.remove(plugin),
            false => state.pictures.insert(plugin.to_owned(), pictures),
        };
    }

    /// The text of a picture that a third-party plugin names with `icons.icon.picture`, checked to be a picture of shapes;
    /// `None`: the plugin has no such picture.
    pub fn picture(&self, plugin: &str, path: &str) -> Option<Arc<[u8]>> {
        lock(&self.state).pictures.get(plugin)?.get(path).cloned()
    }

    /// The name of a plugin in a language.
    pub fn plugin_name(&self, plugin: &str, locale: &str) -> Option<String> {
        let info = self.plugin(plugin)?;
        Some(self.text(plugin, &info.name_key, locale))
    }

    /// The text of a message of a plugin in a language, with its arguments.
    pub fn message(&self, plugin: &str, message: &Message, locale: &str) -> String {
        let text = self.text(plugin, &message.key, locale);
        match is_of_the_program(&self.record(plugin)) {
            true => strings::substitute(&text, &message.arguments),
            false => {
                strings::substitute_at_most(&text, &message.arguments, crate::shown::SHOWN_TEXT)
            }
        }
    }

    /// The arguments of a message of a third-party plugin that the core keeps, as long as what is shown of them.
    pub(crate) fn bound_arguments(&self, plugin: &str, arguments: &mut Vec<MessageArgument>) {
        if is_of_the_program(&self.record(plugin)) {
            return;
        }
        arguments.truncate(crate::shown::SHOWN_ARGUMENTS);
        for argument in arguments {
            crate::shown::cut(&mut argument.value, crate::shown::SHOWN_TEXT);
            crate::shown::cut(&mut argument.name, crate::shown::SHOWN_TITLE);
        }
    }

    /// Whether the plugin has the text of a message (QA-4).
    pub(crate) fn check_message(
        &self,
        plugin: &str,
        message: &Message,
        place: &str,
    ) -> Result<(), ApiError> {
        let record = self.record(plugin)?;
        check::text(&record, place, &message.key)
    }

    /// The files the person gives languages by patterns of their names (L14): from now on they come before the names
    /// that the languages bring themselves.
    pub fn set_associations(&self, associations: Associations) {
        *lock(&self.associations) = Arc::new(associations);
    }

    /// Whether files may be in a language: a built-in one, or one that a plugin contributes.
    fn has_language(&self, language: &str) -> bool {
        crate::LANGUAGES.contains(&language) || self.find::<Language>(language).is_some()
    }

    /// The language of a file by its name and, when that says nothing, by its text: the program of the first line of a
    /// script, the settings of a tool in JSON or YAML (L14).
    pub fn language_of_text(&self, path: &str, text: &str) -> String {
        let language = self.language_of(path);
        if language != crate::languages::PLAIN_TEXT {
            return language;
        }
        let of_text = crate::file_types::of_text(path, text);
        let of_text = of_text.filter(|known| self.has_language(known));
        of_text.map_or(language, str::to_owned)
    }

    /// The language of a file by its name (`documents.language-of`): the one the person gives it, a built-in one, one that
    /// a plugin contributes, else `plaintext`.
    pub fn language_of(&self, path: &str) -> String {
        let associations = lock(&self.associations).clone();
        let of_the_person = associations.language_of(path);
        if let Some(language) = of_the_person.filter(|language| self.has_language(language)) {
            return language.to_owned();
        }
        let built_in = crate::language_of(path);
        if built_in != crate::languages::PLAIN_TEXT {
            return built_in.to_owned();
        }
        let languages = self.languages_by_rank();
        let found =
            crate::languages::language_of_plugins(path, languages.iter().map(|entry| &entry.value));
        let usual = || crate::file_types::usual(path).filter(|usual| self.has_language(usual));
        found.or_else(usual).unwrap_or(built_in).to_owned()
    }

    /// The changes from now on.
    pub fn subscribe(&self) -> Changes {
        lock(&self.state).subscribers.add()
    }

    /// The contribution to a point by its own id, together with the plugin that has it.
    pub(crate) fn look_up<T: Contributed>(&self, id: &str) -> Option<Found<T>> {
        let state = lock(&self.state);
        state.found(T::table(&state.tables).find(id)?)
    }

    /// The same by the id the registry gave to the contribution.
    pub(crate) fn look_up_by_id<T: Contributed>(&self, id: ContributionId) -> Option<Found<T>> {
        let state = lock(&self.state);
        state.found(T::table(&state.tables).get(id)?)
    }

    /// Everything contributed to a point together with the plugins, in the order it was added.
    pub(crate) fn look_up_all<T: Contributed>(&self) -> Vec<Found<T>> {
        let state = lock(&self.state);
        let entries = T::table(&state.tables).all().into_iter();
        entries.filter_map(|entry| state.found(entry)).collect()
    }

    /// The first one stays.
    pub(crate) fn set_runtime(&self, runtime: &Arc<dyn Runtime>) {
        self.runtime.get_or_init(|| runtime.clone());
    }

    fn record(&self, plugin: &str) -> Result<Arc<PluginRecord>, ApiError> {
        lock(&self.state).record(plugin)
    }

    /// Whether the contribution may be added. Duplicates are looked for among what is in the registry.
    /// `listed` is what is added together with it.
    fn check(
        &self,
        state: &State,
        record: &PluginRecord,
        contribution: &Contribution,
        listed: &[Contribution],
    ) -> Result<(), ApiError> {
        check::trust(record, contribution, self.required_trust)?;
        check::content(record, contribution)?;
        check::foreign_commands(record, contribution)?;
        check::named_commands(&state.tables, record, contribution, listed)?;
        check::known_languages(&state.tables, record, contribution, listed)?;
        check::language_taken(&state.tables, record, contribution, listed)?;
        check::unique(&state.tables, record, contribution)?;
        check::only_one(&state.tables, record, contribution, listed)
    }
}

/// How the errors of the registry name a contribution of a plugin: `plugin acme.todo, command acme.todo.toggle`.
/// The errors about a part of it go on after a comma.
pub fn contribution_place(plugin: &str, contribution: &Contribution) -> String {
    check::place(&PluginId::new(plugin), contribution)
}

/// A contribution and its plugin, taken at once: a moment later there may be another plugin with the
/// same id.
pub(crate) struct Found<T> {
    pub(crate) entry: Arc<Entry<T>>,
    pub(crate) record: Arc<PluginRecord>,
}

/// Whether the texts are the ones of a built-in plugin, which are as long as they are. What nobody knows is not.
fn is_of_the_program(record: &Result<Arc<PluginRecord>, ApiError>) -> bool {
    record
        .as_ref()
        .is_ok_and(|record| record.info.trust == TrustLevel::BuiltIn)
}

impl State {
    fn found<T>(&self, entry: Arc<Entry<T>>) -> Option<Found<T>> {
        let record = self.plugins.get(&entry.plugin)?.clone();
        Some(Found { entry, record })
    }

    fn record(&self, plugin: &str) -> Result<Arc<PluginRecord>, ApiError> {
        let record = self.plugins.get(&PluginId::new(plugin));
        record.cloned().ok_or_else(|| {
            ErrorCode::PluginUnknown.error(
                format!("plugin {plugin}"),
                "there is no such plugin",
                "the id of a registered plugin",
                "register the plugin first",
            )
        })
    }

    fn add(&mut self, plugin: &PluginId, contribution: Contribution) -> ContributionId {
        self.last_contribution += 1;
        let id = ContributionId(self.last_contribution);
        let point = ExtensionPoint::of(&contribution);
        self.tables.insert(id, plugin, contribution);
        if point == ExtensionPoint::Languages {
            self.rank_the_languages();
        }
        self.contributions.insert(id, (point, plugin.clone()));
        self.subscribers.notify(Change::Added {
            point,
            id,
            plugin: plugin.clone(),
        });
        id
    }

    fn remove(&mut self, id: ContributionId) -> bool {
        let Some((point, plugin)) = self.contributions.remove(&id) else {
            return false;
        };
        self.tables.remove(point, id);
        if point == ExtensionPoint::Languages {
            self.rank_the_languages();
        }
        self.subscribers
            .notify(Change::Removed { point, id, plugin });
        true
    }

    fn remove_all(&mut self, plugin: &PluginId) {
        let contributions = self.contributions.iter();
        let ids: Vec<_> = contributions
            .filter(|(_, (_, owner))| owner == plugin)
            .map(|(&id, _)| id)
            .collect();
        for id in ids {
            self.remove(id);
        }
    }
}

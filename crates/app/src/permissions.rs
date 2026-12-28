//! What a person answers about the permissions of a third-party plugin (PL-15, docs/decisions/0078).
//!
//! The question never jumps up by itself: while a plugin asks, the window shows a notification with a button, and the
//! button — or the command `app.plugin-permissions`, which the window Plugins gives with the id of a plugin — shows the
//! question: a card in the corner with a check box for each thing (`webcyclone_ui::consents`, docs/decisions/0214). It is
//! about the plugin as it is then: when its code, its request or the answer changes, it is asked anew, and an answer is
//! for the content of the folder that the question was about.
//!
//! No call of a plugin gives permissions (AG-5): the answer is a button of a window, not a command, and the two commands
//! here are refused to every plugin and every agent (`core::PERSON_ONLY_COMMANDS`).

use std::{
    collections::BTreeSet,
    io::ErrorKind,
    path::{Path, PathBuf},
    sync::Arc,
};

use rust_i18n::t;
use webcyclone_core::{
    GrantPlace, NotificationStore, Permission, Runtime, Scope,
    api::{
        commands::Argument, errors::ApiError, manifest::Permissions,
        notifications::Notifications as _, texts::MessageArgument, values::Value,
    },
    shown_text_problem,
};
use webcyclone_plugin_host::lifecycle::{Answers, Origin, PluginStatus, ProjectPlugins, Says};
use webcyclone_ui::{
    bell::Bell,
    consents::{self, Choice, Consent, Consents, Risk},
    messages::Messages,
};

use crate::{program::Program, projects::Application};

/// The command that shows the question about the permissions of a plugin: the one named by the argument `plugin`,
/// or the first that asks. A person may ask again a question they answered "Don't Allow".
pub const PLUGIN_PERMISSIONS: &str = "app.plugin-permissions";

/// The command that takes back everything a person allowed the plugin named by the argument `plugin`.
pub const REVOKE_PLUGIN_PERMISSIONS: &str = "app.revoke-plugin-permissions";

/// The notification of the window while a plugin asks; its button is [`PLUGIN_PERMISSIONS`].
pub const PLUGINS_ASK: &str = "app.plugins-ask";

/// The argument of both commands.
pub const PLUGIN_ARGUMENT: &str = "plugin";

/// What the questions of a project need.
#[derive(Clone)]
pub(crate) struct PluginPermissions {
    pub plugins: ProjectPlugins,
    pub answers: Answers,
    pub messages: Messages,
    pub runtime: Arc<dyn Runtime>,
    pub notifications: NotificationStore,
}

/// One line of the question.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PermissionLine {
    pub text: String,
    pub is_new: bool,
    pub is_dangerous: bool,
}

/// The lines of what a plugin asks for, in the order of their kinds; `new` are the ones a person has not allowed.
pub fn lines(requested: &Permissions, new: &BTreeSet<Permission>) -> Vec<PermissionLine> {
    lines_with_programs(requested, new, &[])
}

/// The same, where `programs` are the ones that come with the plugin, with their arguments: a language server it
/// runs from its own folder is its own code, and the line says so (docs/decisions/0084).
pub fn lines_with_programs(
    requested: &Permissions,
    new: &BTreeSet<Permission>,
    programs: &[(String, Vec<String>)],
) -> Vec<PermissionLine> {
    let scope = |scope: &Scope| match scope {
        Scope::Project => None,
        Scope::Path(path) => Some(path.clone()),
    };
    Permission::all(requested)
        .into_iter()
        .map(|permission| {
            let text = match &permission {
                Permission::ReadFiles(place) => match scope(place) {
                    None => t!("permissions.files_read_project").into_owned(),
                    Some(path) => t!("permissions.files_read_path", path = path).into_owned(),
                },
                Permission::WriteFiles(place) => match scope(place) {
                    None => t!("permissions.files_write_project").into_owned(),
                    Some(path) => t!("permissions.files_write_path", path = path).into_owned(),
                },
                Permission::Network(host) => t!("permissions.network", host = host).into_owned(),
                Permission::Process(program) => {
                    let mut own = programs.iter().filter(|(own, _)| own == program).peekable();
                    let is_own = own.peek().is_some();
                    let arguments = own.map(|(_, arguments)| arguments.join(" "));
                    let arguments: BTreeSet<String> = arguments
                        .filter(|arguments| !arguments.is_empty())
                        .map(|arguments| format!("\"{arguments}\""))
                        .collect();
                    let arguments = arguments.into_iter().collect::<Vec<_>>().join(", ");
                    match (is_own, arguments.is_empty()) {
                        (false, _) => t!("permissions.process", program = program),
                        (true, true) => t!("permissions.process_of_plugin", program = program),
                        (true, false) => t!(
                            "permissions.process_of_plugin_with",
                            program = program,
                            arguments = arguments
                        ),
                    }
                    .into_owned()
                }
                Permission::ReadClipboard => t!("permissions.clipboard_read").into_owned(),
                Permission::WriteClipboard => t!("permissions.clipboard_write").into_owned(),
                Permission::Secrets => t!("permissions.secrets").into_owned(),
                Permission::Command(command) => {
                    t!("permissions.command", command = command).into_owned()
                }
            };
            PermissionLine {
                text,
                is_new: new.contains(&permission),
                is_dangerous: permission.is_dangerous(),
            }
        })
        .collect()
}

/// The plugin a command names, or the first that asks.
fn plugin_of(args: &[Argument], statuses: &[PluginStatus]) -> Option<PluginStatus> {
    let named = args.iter().find(|arg| arg.name == PLUGIN_ARGUMENT);
    let named = named.and_then(|arg| match &arg.value {
        Value::Text(id) => Some(id.clone()),
        _ => None,
    });
    let mut known = statuses.iter().filter(|status| status.place.is_some());
    match named {
        // The global one is the one that runs (PL-20).
        Some(id) => known
            .filter(|status| status.id == id)
            .min_by_key(|status| status.origin)
            .cloned(),
        None => known.find(|status| status.asking.is_some()).cloned(),
    }
}

impl PluginPermissions {
    fn of(project: &Application, program: &Program) -> Self {
        Self {
            plugins: project.plugins.clone(),
            answers: program.answers.clone(),
            messages: project.messages.clone(),
            runtime: project.runtime.clone(),
            notifications: project.services.notifications.clone(),
        }
    }

    /// Shows the notification while a plugin of the project asks, hides it when none does.
    pub(crate) fn follow(&self) {
        let this = self.clone();
        let changes = self.plugins.subscribe();
        self.runtime.spawn(Box::pin(async move {
            loop {
                this.tell_who_asks();
                if changes.recv().await.is_err() {
                    return;
                }
            }
        }));
    }

    fn tell_who_asks(&self) {
        let statuses = self.plugins.statuses();
        // The id with the name, and whether an agent made it: a name alone may read as anything (PL-15, review A of
        // stage 5, docs/decisions/0102).
        let asking: Vec<String> = statuses
            .iter()
            .filter(|status| status.asking.is_some())
            .map(|status| self.asking_plugin(status))
            .collect();
        let told = match asking.is_empty() {
            true => self.notifications.hide(PLUGINS_ASK.into()),
            false => {
                let names = MessageArgument {
                    name: "names".into(),
                    value: asking.join(", "),
                };
                self.notifications.show(PLUGINS_ASK.into(), vec![names])
            }
        };
        if let Err(error) = told {
            self.messages.not_used(vec![error]);
        }
    }

    /// How the notification names a plugin that asks: its name and id, and that an agent made it.
    fn asking_plugin(&self, status: &PluginStatus) -> String {
        let name = status.name.clone().unwrap_or_else(|| status.id.clone());
        // Made by an agent says it all; else whether an agent changed its code.
        match (
            self.made_by_agent(status),
            self.code_changed_by_agent(status),
        ) {
            (true, _) => {
                t!("permissions.asking_of_agent", name = name, id = status.id).into_owned()
            }
            (false, true) => t!(
                "permissions.asking_changed_by_agent",
                name = name,
                id = status.id
            )
            .into_owned(),
            (false, false) => t!("permissions.asking", name = name, id = status.id).into_owned(),
        }
    }

    /// Whether an agent changed the code of the plugin since the person last answered (docs/decisions/0102).
    fn code_changed_by_agent(&self, status: &PluginStatus) -> bool {
        let Some(place) = &status.place else {
            return false;
        };
        self.answers
            .agent_mark(&status.id, place)
            .is_some_and(|mark| mark.code_changed)
    }

    /// Whether an agent of the control API made the plugin (`plugins.create`).
    fn made_by_agent(&self, status: &PluginStatus) -> bool {
        let Some(place) = &status.place else {
            return false;
        };
        self.answers
            .agent_mark(&status.id, place)
            .is_some_and(|mark| mark.created)
    }
}

/// What a person says about what a plugin asks for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Said {
    /// It may do these, and nothing else of what it asks for; `follows_edits`: whatever its code will be.
    Allowed {
        what: BTreeSet<Permission>,
        follows_edits: bool,
    },
    /// Nothing new: the code they allowed something keeps that.
    Refused,
    /// Nothing at all.
    TakenBack,
}

/// Why a plugin is asked about.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Why {
    /// A person never answered about it.
    First,
    /// Its code is another one than they answered about.
    OtherCode,
    /// It asks for more than before.
    More,
    /// Nothing is asked: the person looks at what they said.
    Review,
}

/// What the question about a plugin is about. Another one than the question shows makes another question.
#[derive(Clone, Debug, PartialEq)]
struct About {
    id: String,
    origin: Origin,
    name: String,
    version: String,
    author: Option<String>,
    folder: String,
    place: GrantPlace,
    code: String,
    requested: Permissions,
    programs: Vec<(String, Vec<String>)>,
    /// What it has, or had before its code changed.
    allowed: BTreeSet<Permission>,
    new: BTreeSet<Permission>,
    why: Why,
    /// What agents did to it: made it, changed its code.
    by_agents: (bool, bool),
    follows_edits: bool,
    says: Says,
}

/// The folder as a person writes it: from the home directory.
pub(crate) fn folder_of_a_person(folder: &Path) -> String {
    let home = std::env::home_dir();
    match home.and_then(|home| folder.strip_prefix(home).ok().map(ToOwned::to_owned)) {
        Some(inside) => format!("~/{}", inside.display()),
        None => folder.display().to_string(),
    }
}

/// The name of a plugin in a question of WebCyclone: its own, unless it reads as something else — the product, a line
/// break —, which the registry would refuse later: then its id.
pub(crate) fn name_to_ask(id: &str, name: Option<&str>) -> String {
    let name = name.filter(|name| webcyclone_core::third_party_plugin_name(name, id).is_ok());
    name.unwrap_or(id).to_owned()
}

/// The line of a question that says who made a plugin; nothing when it does not say, or says it as the program would.
pub(crate) fn made_by(id: &str, author: Option<&str>) -> Option<String> {
    let author = author.filter(|it| webcyclone_core::third_party_plugin_name(it, id).is_ok())?;
    Some(t!("permissions.author", author = author).into_owned())
}

impl PluginPermissions {
    /// What the plugin is asked about now; `None`: it is gone, off, not read, or asks for nothing.
    fn about(&self, id: &str, origin: Origin) -> Option<About> {
        let mut statuses = self.plugins.statuses().into_iter();
        let status = statuses.find(|status| status.id == id && status.origin == origin)?;
        let (place, code) = (status.place.clone()?, status.code.clone()?);
        let requested = status.requested.clone()?;
        let all = Permission::all(&requested);
        if all.is_empty() {
            return None;
        }
        let granted = Permission::all(&status.granted.clone().unwrap_or_default());
        let (why, allowed) = match &status.asking {
            Some(asking) if asking.meanwhile.is_none() => (Why::First, BTreeSet::new()),
            Some(asking) if !asking.before.is_empty() => (Why::OtherCode, asking.before.clone()),
            Some(_) => (Why::More, granted),
            None => (Why::Review, granted),
        };
        let new = match &status.asking {
            Some(asking) => asking.new.clone(),
            None => BTreeSet::new(),
        };
        let grant = self.answers.grant(id, &place);
        Some(About {
            name: name_to_ask(id, status.name.as_deref()),
            version: status.version.clone().unwrap_or_default(),
            author: status.author.clone(),
            folder: folder_of_a_person(&status.folder),
            by_agents: (
                self.made_by_agent(&status),
                self.code_changed_by_agent(&status),
            ),
            follows_edits: grant.is_some_and(|grant| grant.follows_edits),
            id: status.id,
            origin,
            place,
            code,
            requested,
            programs: status.programs,
            allowed,
            new,
            why,
            says: status.says,
        })
    }

    /// Shows the question until it is answered, closed, or there is nothing to ask any more.
    async fn ask(self, id: String, origin: Origin, consents: Consents, bell: Bell) {
        let changes = self.plugins.subscribe();
        let mut why = None;
        while let Some(about) = self.about(&id, origin) {
            // Answered in another window of the plugin meanwhile.
            if about.why == Why::Review && why.is_some_and(|why| why != Why::Review) {
                return;
            }
            why = Some(about.why);
            let waiting = consents.ask(about.consent(), bell.clone());
            let answered = async { Some(waiting.answer().await) };
            let changed = async {
                while changes.recv().await.is_ok() {
                    if self.about(&id, origin).as_ref() != Some(&about) {
                        break;
                    }
                }
                None
            };
            match futures_lite::future::or(answered, changed).await {
                Some(Some(answer)) => return self.write(&about, about.said(answer)),
                // Closed: it asks on, with its notification.
                Some(None) => return,
                None => {}
            }
        }
    }

    /// Keeps what the person said about the plugin as it was then. Writes a file: not on the thread that draws.
    fn write(&self, about: &About, said: Said) {
        let (id, place, code) = (&about.id, &about.place, &about.code);
        let (answers, requested) = (&self.answers, &about.requested);
        let written = match said {
            Said::Allowed {
                what,
                follows_edits,
            } => answers.answer(id, place, requested, &what, code, follows_edits),
            Said::Refused => answers.refuse(id, place, requested, code),
            Said::TakenBack => answers.revoke(id, place, requested, code),
        };
        if let Err(error) = written {
            self.messages.command_failed(error);
        }
    }
}

/// A program reaches everything the person does, whatever else was allowed or refused; the rest of what is dangerous
/// reaches what it names.
fn risk_of(permission: &Permission) -> Risk {
    match permission {
        Permission::Process(_) => Risk::High,
        permission if permission.is_dangerous() => Risk::Caution,
        _ => Risk::Ordinary,
    }
}

/// What the disk says of the place outside of the project that a permission names: it is not there — it may come, and then
/// it is allowed as well —, or a link leads from it, and what is allowed is where that leads. Looks at the disk.
fn mark_of_a_place(permission: &Permission) -> Option<String> {
    let (Permission::ReadFiles(Scope::Path(path)) | Permission::WriteFiles(Scope::Path(path))) =
        permission
    else {
        return None;
    };
    let place = match path.strip_prefix("~/") {
        // Where the home directory itself is says nothing of the place.
        Some(rest) => {
            let home = std::env::home_dir()?;
            std::fs::canonicalize(&home).unwrap_or(home).join(rest)
        }
        None => PathBuf::from(path),
    };
    let real = match std::fs::canonicalize(&place) {
        Ok(real) => real,
        Err(error) if error.kind() == ErrorKind::NotFound => {
            return Some(t!("permissions.not_there").into_owned());
        }
        Err(_) => return None,
    };
    // `/tmp` and `/etc` of macOS are in `/private`, and its disk does not tell the cases of a name apart.
    let is_the_place = [Path::new("/"), Path::new("/private")].iter().any(|root| {
        let place = root.join(place.strip_prefix("/").unwrap_or(&place));
        place.as_os_str().eq_ignore_ascii_case(real.as_os_str())
    });
    let leads = folder_of_a_person(&real);
    let leads = match shown_text_problem(&leads) {
        Some(_) => leads.escape_debug().to_string(),
        None => leads,
    };
    (!is_the_place).then(|| t!("permissions.leads_to", path = leads).into_owned())
}

impl About {
    /// The question. Looks at the disk: not on the thread that draws.
    fn consent(&self) -> Consent {
        let name = &self.name;
        let (title, note, refuse) = match self.why {
            Why::First => (
                t!("permissions.question", name = name),
                t!("permissions.note_first"),
                t!("permissions.dont_allow"),
            ),
            Why::OtherCode => (
                t!("permissions.question_changed", name = name),
                t!("permissions.note_changed"),
                t!("permissions.dont_allow"),
            ),
            Why::More => (
                t!("permissions.question_more", name = name),
                t!("permissions.note_more"),
                t!("permissions.keep_as_it_is"),
            ),
            Why::Review => (
                t!("permissions.question_review", name = name),
                t!("permissions.note_review"),
                t!("permissions.allow_nothing"),
            ),
        };
        let mut who = vec![
            t!(
                "permissions.who",
                name = name,
                id = self.id,
                version = self.version
            )
            .into_owned(),
        ];
        who.extend(made_by(&self.id, self.author.as_deref()));
        match self.by_agents {
            (true, _) => who.push(t!("permissions.made_by_an_agent").into_owned()),
            (false, true) => who.push(t!("permissions.changed_by_an_agent").into_owned()),
            (false, false) => {}
        }
        let folder = &self.folder;
        who.push(match self.origin {
            Origin::Global => t!("permissions.installed_global", folder = folder).into_owned(),
            Origin::Project => t!("permissions.installed_project", folder = folder).into_owned(),
        });
        let asked: Vec<Permission> = Permission::all(&self.requested).into_iter().collect();
        let lines = lines_with_programs(&self.requested, &self.new, &self.programs);
        let choices = asked.iter().zip(lines).map(|(permission, line)| {
            let mut choice = Choice::new(&line.text).with_words(self.says.about(permission));
            let is_allowed = permission.is_in(&self.allowed);
            if self.why == Why::More && line.is_new {
                choice.marks.push(t!("permissions.new").into_owned());
            }
            if self.why == Why::OtherCode && is_allowed {
                choice.marks.push(t!("permissions.before").into_owned());
            }
            choice.marks.extend(mark_of_a_place(permission));
            choice.risk = risk_of(permission);
            match choice.risk {
                Risk::High => choice.marks.push(t!("permissions.high_risk").into_owned()),
                Risk::Caution => choice.marks.push(t!("permissions.caution").into_owned()),
                Risk::Ordinary => {}
            }
            choice.is_ticked = is_allowed;
            // Who may change files may read them.
            if let Permission::ReadFiles(place) = permission {
                let writes = Permission::WriteFiles(place.clone());
                choice.comes_with = asked.iter().position(|other| *other == writes);
            }
            choice
        });
        Consent {
            about: about_a_plugin(&self.id),
            title: title.into_owned(),
            who,
            choices: choices.collect(),
            note: note.into_owned(),
            keeps: Some((
                t!("permissions.follows_edits").into_owned(),
                self.follows_edits,
            )),
            allow: t!("permissions.allow").into_owned(),
            refuse: refuse.into_owned(),
            ..Consent::default()
        }
    }

    /// The answer of the card in the words of the permissions.
    fn said(&self, answer: consents::Answer) -> Said {
        match answer {
            consents::Answer::Allowed(given) => {
                let asked = Permission::all(&self.requested).into_iter();
                let given_ones = asked.zip(given.choices).filter(|(_, is_given)| *is_given);
                Said::Allowed {
                    what: given_ones.map(|(permission, _)| permission).collect(),
                    follows_edits: given.keeps,
                }
            }
            consents::Answer::Refused if self.why == Why::Review => Said::TakenBack,
            consents::Answer::Refused => Said::Refused,
        }
    }
}

/// What the questions of the window call the one about the permissions of this plugin.
fn about_a_plugin(id: &str) -> String {
    format!("permissions {id}")
}

/// Shows the question about the plugin the command names, or about the first that asks ([`PLUGIN_PERMISSIONS`]).
pub(crate) fn ask(
    project: &Application,
    args: &[Argument],
    program: &Program,
    bell: Bell,
) -> Result<(), ApiError> {
    let named = args.iter().any(|arg| arg.name == PLUGIN_ARGUMENT);
    let Some(status) = plugin_of(args, &project.plugins.statuses()) else {
        return match named {
            true => Err(unknown_plugin(PLUGIN_PERMISSIONS, args)),
            // Whoever asked was answered meanwhile.
            false => Ok(()),
        };
    };
    let consents = project.consents.clone();
    if consents.raise(&about_a_plugin(&status.id)) {
        bell.ring();
        return Ok(());
    }
    let asking = PluginPermissions::of(project, program);
    let asked = asking.ask(status.id, status.origin, consents, bell);
    project.runtime.spawn(Box::pin(asked));
    Ok(())
}

/// What the person says about a plugin of the project in front, without the question: for the tests of what follows.
#[doc(hidden)]
pub fn answer(s: &webcyclone_ui::State, plugin: &str, said: impl FnOnce(&Permissions) -> Said) {
    let Some(project) = crate::projects::active_project(s) else {
        return;
    };
    let program = crate::program::of_window(s);
    let asking = PluginPermissions::of(&project, &program);
    let args = [Argument::new(PLUGIN_ARGUMENT, plugin)];
    let status = plugin_of(&args, &project.plugins.statuses());
    let about = status.and_then(|status| asking.about(&status.id, status.origin));
    if let Some(about) = about {
        let said = said(&about.requested);
        program.spawn(async move { asking.write(&about, said) });
    }
}

/// Takes back everything a person allowed the plugin the command names ([`REVOKE_PLUGIN_PERMISSIONS`]).
pub(crate) fn revoke(
    project: &Application,
    args: &[Argument],
    program: &Program,
) -> Result<(), ApiError> {
    let Some(status) = plugin_of(args, &project.plugins.statuses()) else {
        return Err(unknown_plugin(REVOKE_PLUGIN_PERMISSIONS, args));
    };
    let asking = PluginPermissions::of(project, program);
    let Some(about) = asking.about(&status.id, status.origin) else {
        return Ok(());
    };
    program.spawn(async move { asking.write(&about, Said::TakenBack) });
    Ok(())
}

pub(crate) fn unknown_plugin(command: &str, args: &[Argument]) -> ApiError {
    let named = args.iter().find(|arg| arg.name == PLUGIN_ARGUMENT);
    let named = named.map_or_else(String::new, |arg| format!("{:?}", arg.value));
    webcyclone_core::ErrorCode::PluginUnknown.error(
        t!("permissions.unknown_place", command = command),
        t!("permissions.unknown", plugin = named),
        t!("permissions.unknown_expected"),
        t!("permissions.unknown_fix"),
    )
}

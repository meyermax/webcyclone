//! What a person answers about the permissions of a third-party plugin (PL-15, docs/decisions/0078).
//!
//! The question never jumps up by itself: while a plugin asks, the window shows a notification with a button,
//! and the button — or the command `app.plugin-permissions`, which the window Plugins gives with the id of a
//! plugin — shows the question. It says who asks (the name, the id, the version, where the plugin is installed)
//! and what it asks for, a line of the resources for each permission, the dangerous ones — a program that runs any
//! code, files outside of the project, writing files, secrets — in the color of a warning, the ones a person has
//! not allowed yet marked "New".
//!
//! Drawn as the question of the trust of a project is (`trust.rs`): "Don't Allow" first, so the first Tab reaches
//! it, and Return presses it; Escape and a click outside close the question without an answer. Only a click on
//! "Allow", or Tab to it and Space, allows. An answer is written to the data directory in the background.
//!
//! No call of a plugin gives permissions (AG-5): the answer is a button of this dialog, not a command, and the two
//! commands here are refused to every plugin (`core::PERSON_ONLY_COMMANDS`).

use std::{cell::Cell, collections::BTreeSet, rc::Rc, sync::Arc};

use gpui_kit::{
    App, InteractiveElement as _, IntoElement, ParentElement as _, SharedString,
    StatefulInteractiveElement as _, Styled as _, TestSupportExt as _, Window, WindowId,
    component::{
        ActiveTheme as _, WindowExt as _,
        button::{Button, ButtonVariants as _},
        dialog::DialogFooter,
    },
    div,
};
use rust_i18n::t;
use webcyclone_core::{
    NotificationStore, Permission, Runtime, Scope,
    api::{
        commands::Argument, errors::ApiError, manifest::Permissions,
        notifications::Notifications as _, texts::MessageArgument, values::Value,
    },
};
use webcyclone_plugin_host::lifecycle::{Answers, Origin, PluginStatus, ProjectPlugins};
use webcyclone_ui::{Messages, commands};

/// The command that shows the question about the permissions of a plugin: the one named by the argument `plugin`,
/// or the first that asks. A person may ask again a question they answered "Don't Allow".
pub const PLUGIN_PERMISSIONS: &str = "app.plugin-permissions";

/// The command that takes back everything a person allowed the plugin named by the argument `plugin`.
pub const REVOKE_PLUGIN_PERMISSIONS: &str = "app.revoke-plugin-permissions";

/// The notification of the window while a plugin asks; its button is [`PLUGIN_PERMISSIONS`].
pub const PLUGINS_ASK: &str = "app.plugins-ask";

/// The argument of both commands.
pub const PLUGIN_ARGUMENT: &str = "plugin";

/// The question, for the tests and the screen reader: its label is the question.
pub const PERMISSIONS_QUESTION_ID: &str = "permissions-question";
/// The line that says who asks.
pub const PERMISSIONS_WHO_ID: &str = "permissions-who";
/// The lines of the permissions: `permissions-line-<number>`, each labelled with its text and its marks.
pub const PERMISSIONS_LINE_ID: &str = "permissions-line";
/// The button that allows.
pub const PERMISSIONS_ALLOW_ID: &str = "permissions-allow";
/// The button that does not allow.
pub const PERMISSIONS_DONT_ALLOW_ID: &str = "permissions-dont-allow";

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
                    let own = programs.iter().find(|(own, _)| own == program);
                    match own {
                        Some((_, arguments)) => {
                            let arguments = arguments.join(" ");
                            t!(
                                "permissions.process_of_plugin",
                                program = program,
                                arguments = arguments
                            )
                            .into_owned()
                        }
                        None => t!("permissions.process", program = program).into_owned(),
                    }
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

    /// The commands of the window of the project.
    pub(crate) fn add_commands(self, here: WindowId, cx: &mut App) {
        let asking = Rc::new(Cell::new(false));
        let this = self.clone();
        let ask = move |args: Vec<Argument>, window: &mut Window, cx: &mut App| {
            if asking.get() {
                return Ok(());
            }
            let Some(status) = plugin_of(&args, &this.plugins.statuses()) else {
                return Ok(());
            };
            this.ask(status, asking.clone(), window, cx);
            Ok(())
        };
        commands::add_window_command(here, PLUGIN_PERMISSIONS, ask, cx);
        let revoke = move |args: Vec<Argument>, _: &mut Window, _: &mut App| {
            let Some(status) = plugin_of(&args, &self.plugins.statuses()) else {
                return Err(unknown_plugin(&args));
            };
            let (Some(place), Some(requested)) = (status.place.clone(), status.requested.clone())
            else {
                return Ok(());
            };
            let this = self.clone();
            self.runtime.spawn(Box::pin(async move {
                if let Err(error) = this.answers.revoke(&status.id, &place, &requested) {
                    this.messages.command_failed(error);
                }
            }));
            Ok(())
        };
        commands::add_window_command(here, REVOKE_PLUGIN_PERMISSIONS, revoke, cx);
    }

    /// Shows the question about a plugin.
    fn ask(&self, status: PluginStatus, asking: Rc<Cell<bool>>, window: &mut Window, cx: &mut App) {
        let (Some(place), Some(requested)) = (status.place.clone(), status.requested.clone())
        else {
            return;
        };
        let new: BTreeSet<Permission> = match &status.asking {
            Some(asking) => asking.new.clone(),
            // Asked again after "Don't Allow": what it does not have.
            None => {
                let granted = Permission::all(&status.granted.clone().unwrap_or_default());
                let all = Permission::all(&requested);
                all.into_iter()
                    .filter(|permission| !permission.is_in(&granted))
                    .collect()
            }
        };
        let first = status.granted.is_none();
        let name = status.name.clone().unwrap_or_else(|| status.id.clone());
        let question = SharedString::from(match first {
            true => t!("permissions.question", name = name).into_owned(),
            false => t!("permissions.question_more", name = name).into_owned(),
        });
        let version = status.version.clone().unwrap_or_default();
        // Who asks: the name, the id, and that an agent made it (PL-15, docs/decisions/0102).
        let who = match self.made_by_agent(&status) {
            true => t!(
                "permissions.who_of_agent",
                name = name,
                id = status.id,
                version = version
            ),
            false if self.code_changed_by_agent(&status) => t!(
                "permissions.who_changed_by_agent",
                name = name,
                id = status.id,
                version = version
            ),
            false => t!(
                "permissions.who",
                name = name,
                id = status.id,
                version = version
            ),
        };
        let who = SharedString::from(who.into_owned());
        // The home directory as people write it.
        let folder =
            match std::env::home_dir().and_then(|home| status.folder.strip_prefix(home).ok()) {
                Some(inside) => format!("~/{}", inside.display()),
                None => status.folder.display().to_string(),
            };
        let place_line = SharedString::from(match status.origin {
            Origin::Global => t!("permissions.installed_global", folder = folder).into_owned(),
            Origin::Project => t!("permissions.installed_project", folder = folder).into_owned(),
        });
        let note = SharedString::from(match first {
            true => t!("permissions.note_first").into_owned(),
            false => t!("permissions.note_more").into_owned(),
        });
        let lines = lines_with_programs(&requested, &new, &status.programs);
        asking.set(true);
        let this = self.clone();
        let id = status.id.clone();
        window.open_dialog(cx, move |dialog, _, cx| {
            let (refusing, allowing, closed) = (asking.clone(), asking.clone(), asking.clone());
            let answer = |allow: bool| -> Rc<dyn Fn()> {
                let (this, id, place, requested) =
                    (this.clone(), id.clone(), place.clone(), requested.clone());
                Rc::new(move || {
                    let (this, id, place, requested) =
                        (this.clone(), id.clone(), place.clone(), requested.clone());
                    this.runtime.clone().spawn(Box::pin(async move {
                        let answered = match allow {
                            true => this.answers.allow(&id, &place, &requested),
                            false => this.answers.refuse(&id, &place, &requested),
                        };
                        if let Err(error) = answered {
                            this.messages.command_failed(error);
                        }
                    }));
                })
            };
            let refuse = answer(false);
            let refuse_on_return = refuse.clone();
            let allow = answer(true);
            // "Don't Allow" first: the first Tab reaches it, Return presses it.
            let dont_allow = Button::new(PERMISSIONS_DONT_ALLOW_ID)
                .label(t!("permissions.dont_allow").into_owned())
                .primary()
                .on_click(move |_, window, cx| {
                    refusing.set(false);
                    window.close_dialog(cx);
                    refuse();
                });
            let allow = Button::new(PERMISSIONS_ALLOW_ID)
                .label(t!("permissions.allow").into_owned())
                .outline()
                .on_click(move |_, window, cx| {
                    allowing.set(false);
                    window.close_dialog(cx);
                    allow();
                });
            let theme = cx.theme();
            let (warning, muted) = (theme.warning, theme.muted_foreground);
            let rows = lines.iter().enumerate().map(|(number, line)| {
                let mut label = line.text.clone();
                let mut marks = Vec::new();
                if line.is_new {
                    marks.push(t!("permissions.new").into_owned());
                }
                if line.is_dangerous {
                    marks.push(t!("permissions.caution").into_owned());
                }
                if !marks.is_empty() {
                    label = format!("{label} ({})", marks.join(", "));
                }
                let color = match line.is_dangerous {
                    true => warning,
                    false => theme.foreground,
                };
                // A long line wraps, its marks after it.
                div()
                    .id(SharedString::from(format!(
                        "{PERMISSIONS_LINE_ID}-{number}"
                    )))
                    .aria_label(SharedString::from(label))
                    .test_support()
                    .flex()
                    .flex_wrap()
                    .items_baseline()
                    .gap_x_2()
                    .text_sm()
                    .text_color(color)
                    .child(div().whitespace_normal().child(line.text.clone()))
                    .children(marks.into_iter().map(|mark| {
                        div()
                            .text_xs()
                            .text_color(muted)
                            .child(mark)
                            .into_any_element()
                    }))
            });
            dialog
                .title(
                    div()
                        .id(PERMISSIONS_QUESTION_ID)
                        .aria_label(question.clone())
                        .test_support()
                        .child(question.clone()),
                )
                .child(
                    div()
                        .id(PERMISSIONS_WHO_ID)
                        .aria_label(who.clone())
                        .test_support()
                        .text_sm()
                        .child(who.clone()),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(muted)
                        .whitespace_normal()
                        .child(place_line.clone()),
                )
                .child(div().flex().flex_col().gap_1().py_2().children(rows))
                .child(
                    div()
                        .text_xs()
                        .text_color(muted)
                        .whitespace_normal()
                        .child(note.clone()),
                )
                .footer(DialogFooter::new().child(dont_allow).child(allow))
                // Return: "Don't Allow".
                .on_ok(move |_, _, _| {
                    refuse_on_return();
                    true
                })
                // Escape or a click outside: no answer; the notification stays.
                .on_close(move |_, _, _| closed.set(false))
        });
    }
}

fn unknown_plugin(args: &[Argument]) -> ApiError {
    let named = args.iter().find(|arg| arg.name == PLUGIN_ARGUMENT);
    let named = named.map_or_else(String::new, |arg| format!("{:?}", arg.value));
    let command = REVOKE_PLUGIN_PERMISSIONS;
    webcyclone_core::ErrorCode::PluginUnknown.error(
        t!("permissions.unknown_place", command = command),
        t!("permissions.unknown", plugin = named),
        t!("permissions.unknown_expected"),
        t!("permissions.unknown_fix"),
    )
}

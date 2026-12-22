//! `keymap.*` (step 5 of stage 5, AG-3, AG-4, AG-5; docs/decisions/0092, 0097): the keys of the user. The store of the
//! keymap of the core writes `keymap.toml` in the turn of a change of the repository of the configuration
//! (`KeymapStore::bind_written`, `unbind_written`): the rest of the file stays, the commit is the text it wrote, the
//! keymap has it at once. The answer gives the keys of the command after the change and what the keymap says about
//! them — conflicts, keys the system or typing takes — in the words of the core.
//!
//! Keys may be bound to a command closed to an agent: a person presses them, and the command is theirs. Only keys the
//! person would press for nothing else — with Cmd or Ctrl, free in the keymap, not the system's: otherwise a key they
//! press for something else, or while they type, would run what only a person runs without them meaning it
//! (docs/decisions/0097, section 5). Keys of the default keymap and of the plugins stay taken when the file of the user
//! unbinds them, and a command only a person runs never takes keys a lower layer binds in force — also when a plugin
//! or a new default keymap binds them after the agent did (docs/decisions/0102).

use rust_i18n::t;
use webcyclone_config_repository::Written;
use webcyclone_control_api::{
    Call, Handlers, Pending,
    commands::acting,
    keymap::{KeymapAnswer, KeymapBind, KeymapBindInput, KeymapUnbind, Platform, refusals},
    policy::{self, Facts},
};
use webcyclone_core::{
    Condition, Keymap, Keys, NewBinding, api::commands::Command, api::keymap, current_platform,
    is_action, system_shortcuts,
};
use webcyclone_ui::State;

use super::{
    acting::{project_of, unless_not_registered, wait},
    commands::keys_of,
};
use crate::agent_changes;

const FILE: &str = "keymap.toml";

pub(super) fn register(handlers: &mut Handlers<State>) {
    handlers.long::<KeymapBind>(bind);
    handlers.long::<KeymapUnbind>(|cx, call, input| {
        let keys = match Keys::parse(&input.keys) {
            Ok(keys) => keys,
            Err(error) => {
                return Pending::ready(Err(refusals::syntax(error, "keymap.unbind", "keys")));
            }
        };
        let subject = t!(
            "agent_changes.unbound",
            keys = keys.to_string(),
            command = input.command
        )
        .into_owned();
        change(
            cx,
            call,
            "keymap.unbind",
            subject,
            input.command,
            move |store, command| store.unbind_written(command, &keys),
        )
    });
}

fn bind(cx: &mut State, call: Call, input: KeymapBindInput) -> Pending<KeymapAnswer> {
    let checked = (|| -> Result<Keys, webcyclone_core::api::errors::ApiError> {
        let app = project_of(cx, &call)?;
        let command = app
            .registry
            .find::<Command>(&input.command)
            .ok_or_else(|| unknown_command(&app, &input.command))?;
        if !is_action(&command.value) {
            return Err(refusals::not_an_action(&input.command));
        }
        let keys = Keys::parse(&input.keys)
            .map_err(|error| refusals::syntax(error, "keymap.bind", "keys"))?;
        if let Some(context) = &input.context {
            Condition::parse(context)
                .map_err(|error| refusals::syntax(error, "keymap.bind", "context"))?;
        }
        let facts = Facts {
            confirmation_answer: app.registry.is_confirmation_answer(&input.command),
            unsaved: false,
        };
        if policy::closed(&input.command, facts).is_some() {
            pressed_for_nothing_else(&app.keymap.keymap(), &input.command, &keys)?;
        }
        Ok(keys)
    })();
    let keys = match checked {
        Ok(keys) => keys,
        Err(error) => return Pending::ready(Err(error)),
    };
    let subject = t!(
        "agent_changes.bound",
        keys = keys.to_string(),
        command = input.command
    )
    .into_owned();
    let binding = NewBinding {
        command: input.command.clone(),
        keys,
        context: input.context,
        platforms: input
            .platforms
            .unwrap_or_default()
            .into_iter()
            .map(|platform| match platform {
                Platform::Macos => keymap::Platform::Macos,
                Platform::Linux => keymap::Platform::Linux,
                Platform::Windows => keymap::Platform::Windows,
            })
            .collect(),
    };
    change(
        cx,
        call,
        "keymap.bind",
        subject,
        input.command,
        move |store, _| store.bind_written(binding),
    )
}

/// Keys for a command closed to an agent: with Cmd or Ctrl in every keystroke, bound to nothing else — in force, or by
/// the default keymap or a plugin and taken away by the file of the user —, not a shortcut of the system; otherwise
/// the person would run it while meaning something else.
fn pressed_for_nothing_else(
    keymap: &Keymap,
    command: &str,
    keys: &Keys,
) -> Result<(), webcyclone_core::api::errors::ApiError> {
    let strokes = keys.keystrokes();
    let modified = !strokes.is_empty()
        && strokes
            .iter()
            .all(|stroke| stroke.modifiers.cmd || stroke.modifiers.ctrl);
    // Also keys the file of the user takes away from the default keymap or a plugin: the person presses them for
    // that, and an agent that unbinds them first does not free them (review A of stage 5, finding 4).
    let taken = keymap.is_occupied(keys);
    let system = system_shortcuts(current_platform())
        .iter()
        .any(|(shortcut, _)| shortcut == keys);
    match modified && !taken && !system {
        true => Ok(()),
        false => Err(refusals::closed_command_keys(command, &keys.to_string())),
    }
}

/// One change of the keymap file of the user: `edit` asks the store of the keymap of the project, on the thread of the
/// repository, in the turn of the change.
fn change(
    cx: &mut State,
    call: Call,
    method: &'static str,
    subject: String,
    command: String,
    edit: impl FnOnce(
        &webcyclone_core::KeymapStore,
        &str,
    )
        -> Result<webcyclone_core::Call<String>, webcyclone_core::api::errors::ApiError>
    + Send
    + 'static,
) -> Pending<KeymapAnswer> {
    let app = match project_of(cx, &call) {
        Ok(app) => app,
        Err(error) => return Pending::ready(Err(error)),
    };
    if app.registry.find::<Command>(&command).is_none() {
        return Pending::ready(Err(unknown_command(&app, &command)));
    }
    let store = app.keymap.clone();
    let writing = store.clone();
    let waiting = call.clone();
    let edited = command.clone();
    let changed = agent_changes::change(
        cx,
        &call,
        method,
        &subject,
        vec![FILE.to_owned()],
        move |_root| {
            if !waiting.may_start() {
                return Err(acting::not_started(&format!("{method} {edited}")));
            }
            let text = wait(edit(&writing, &edited)?)?;
            Ok(vec![Written {
                path: FILE.to_owned(),
                bytes: Some(text.into_bytes()),
            }])
        },
    );
    Pending::new(async move {
        let applied = changed.await?;
        let keymap = store.keymap();
        let keys = keys_of(&keymap, &command);
        let conflicts = keymap.conflicts().iter().filter(|conflict| {
            conflict.winner.command == command || conflict.loser.command == command
        });
        let clashes = keymap
            .clashes()
            .iter()
            .filter(|clash| clash.binding.command == command);
        let notes = conflicts
            .map(ToString::to_string)
            .chain(clashes.map(ToString::to_string))
            .collect();
        Ok(KeymapAnswer {
            command,
            keys,
            notes,
            change: applied.commit.unwrap_or_default(),
        })
    })
}

/// No command `command` in the registry of the project: of a plugin that is not registered, or with the nearest ids
/// (AG-6, review B of stage 5).
fn unknown_command(
    app: &crate::projects::Application,
    command: &str,
) -> webcyclone_core::api::errors::ApiError {
    let commands = app.registry.all::<Command>();
    let known = commands.iter().map(|entry| entry.value.id.as_str());
    let unknown = refusals::unknown_command(command, known);
    unless_not_registered(app, "command", command, "commands.list", unknown)
}

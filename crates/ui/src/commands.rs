//! The bridge between the commands of the core and GPUI (docs/decisions/0009).
//!
//! One GPUI action, [`RunCommand`], stands for every command: GPUI actions are static types, commands
//! come and go with plugins. [`init`] turns the [`Keymap`] of the core into GPUI key bindings, replaces
//! them when the keymap changes and runs the commands.
//!
//! What the conditions of commands and bindings ask about is what is focused: the key contexts that the
//! elements on the path to the focused one set with GPUI's own `key_context`. The bridge knows neither
//! the windows nor the names, see [`context_keys`].

use std::{cell::Cell, rc::Rc};

use gpui_kit::{Action, AnyWindowHandle, App, KeyBinding, Keystroke, Modifiers, SharedString};
use webcyclone_core::{Binding, Keymap, KeymapStore, Keys};

mod context;
mod runner;

pub use context::context_keys;
pub use runner::CommandRunner;

/// Runs a command of the registry without arguments. To run one from an element:
/// `window.dispatch_action(RunCommand::new(id).boxed_clone(), cx)`.
#[derive(Clone, Debug, PartialEq, Action)]
#[action(namespace = webcyclone, no_json)]
pub struct RunCommand {
    pub id: SharedString,
}

impl RunCommand {
    pub fn new(id: impl Into<SharedString>) -> Self {
        Self { id: id.into() }
    }
}

/// Makes the keys of `keymap` and [`RunCommand`] run commands with `runner`. Call once, after
/// `gpui_kit::init` and [`init`](crate::init): the keys of the keymap are stronger than the ones that
/// are bound earlier.
///
/// A command that is not available where the focus is leaves its keys to the next binding, so a refusal
/// concerns [`RunCommand`] that came from somewhere else.
pub fn init(runner: CommandRunner, keymap: KeymapStore, cx: &mut App) {
    run_commands(runner, cx);
    follow_keymap(keymap, cx);
}

/// Binds the keys of the keymap now and whenever it changes.
fn follow_keymap(keymap: KeymapStore, cx: &mut App) {
    let mut changes = keymap.subscribe();
    bind_keymap(&keymap.keymap(), cx);
    cx.spawn(async move |cx| {
        while changes.next().await.is_some() {
            cx.update(|cx| bind_keymap(&keymap.keymap(), cx));
        }
    })
    .detach();
}

/// Replaces the bindings of the previous keymap. The bindings of the components stay; the ones of the
/// keymap have priority over them.
pub fn bind_keymap(keymap: &Keymap, cx: &mut App) {
    let ours = keymap.bindings().iter();
    let ours: Vec<_> = ours
        .filter_map(|binding| key_binding(binding, cx))
        .collect();
    let others: Vec<_> = {
        let bindings = cx.key_bindings();
        let bindings = bindings.borrow();
        let others = bindings
            .bindings()
            .filter(|binding| !binding.action().as_any().is::<RunCommand>());
        others.cloned().collect()
    };
    cx.clear_key_bindings();
    // GPUI prefers the binding that was added later.
    cx.bind_keys(others.into_iter().chain(ours));
}

fn key_binding(binding: &Binding, cx: &App) -> Option<KeyBinding> {
    let action = RunCommand::new(binding.command.clone());
    let predicate = binding.when.as_ref().map(context::predicate);
    let keys = binding.keys.to_string();
    let binding = KeyBinding::load(
        &keys,
        Box::new(action),
        predicate.map(Rc::new),
        false,
        None,
        cx,
    );
    // GPUI reads everything the core reads, a test checks that.
    binding.ok()
}

/// The keys of a binding for the components that show them.
pub fn keystrokes(keys: &Keys) -> Vec<Keystroke> {
    let keystrokes = keys.keystrokes().iter();
    keystrokes
        .map(|keystroke| Keystroke {
            modifiers: Modifiers {
                control: keystroke.modifiers.ctrl,
                alt: keystroke.modifiers.alt,
                shift: keystroke.modifiers.shift,
                platform: keystroke.modifiers.cmd,
                function: keystroke.modifiers.function,
            },
            key: keystroke.key.clone(),
            key_char: None,
        })
        .collect()
}

fn run_commands(runner: CommandRunner, cx: &mut App) {
    // The window of the keystroke that is being handled. GPUI does not tell it to a global handler.
    let key_window: Rc<Cell<Option<AnyWindowHandle>>> = Rc::default();
    cx.intercept_keystrokes({
        let key_window = key_window.clone();
        move |_, window, cx| {
            key_window.set(Some(window.window_handle()));
            let key_window = key_window.clone();
            cx.defer(move |_| key_window.set(None));
        }
    })
    .detach();

    // A global handler works when nothing is focused too.
    cx.on_action(move |action: &RunCommand, cx| {
        let runner = runner.clone();
        let window = key_window.get().or_else(|| cx.active_window());
        let id = action.id.clone();
        // The window that handles the action cannot be looked at until it is done.
        cx.defer(move |cx| {
            let context = window.and_then(|window| {
                let context = window.update(cx, |_, window, _| context_keys(window));
                context.ok()
            });
            runner.run(&id, &context.unwrap_or_default());
        });
    });
}

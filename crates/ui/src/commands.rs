//! The bridge between the commands of the core and GPUI (docs/decisions/0009).
//!
//! One GPUI action, [`RunCommand`], stands for every command: GPUI actions are static types, commands
//! come and go with plugins. [`init`] turns the [`Keymap`] of the core into GPUI key bindings, replaces
//! them when the keymap changes and runs the commands.
//!
//! What the conditions of commands and bindings ask about is what is focused: the key contexts that the
//! elements on the path to the focused one set with GPUI's own `key_context`. The bridge knows neither
//! the windows nor the names, see [`context_keys`].

use std::{cell::Cell, rc::Rc, sync::Arc};

use gpui_kit::{
    Action, AnyWindowHandle, App, Div, Empty, Global, InteractiveElement as _, IntoElement,
    KeyBinding, Keystroke, Modifiers, Render, SharedString, Stateful, Task, Window, WindowId,
    base::{Root, RootPlugin},
};
use webcyclone_core::{Binding, ContextKeys, Keymap, KeymapStore, Keys};

use crate::{alive::Alive, double_tap, per_window};

mod context;
mod main_thread;
mod runner;

pub use context::context_keys;
pub(crate) use context::flat as context_of;
pub use main_thread::{
    AgentRun, MainThreadCommands, MainThreadRequests, add_command_without_window,
    add_main_thread_command, add_window_command, handles_key, main_thread_commands, on_run,
    pass_key, run, run_for_agent, serve,
};
pub use runner::CommandRunner;

pub(crate) use main_thread::{execute, is_main_thread_command};

#[cfg(test)]
pub(crate) use context::predicate as condition_predicate;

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

/// Makes the keys of `keymap` and [`RunCommand`] run commands with `runner` in every window that is not the
/// window of a project ([`connect_window`]). Call once, after `gpui_kit::init` and [`init`](crate::init):
/// the keys of the keymap are stronger than the ones that are bound earlier.
///
/// A command that is not available where the focus is leaves its keys to the next binding, so a refusal
/// concerns [`RunCommand`] that came from somewhere else.
pub fn init(runner: CommandRunner, keymap: KeymapStore, cx: &mut App) {
    install(cx);
    main_thread::set_runner(runner, cx);
    follow_keymap(Source::Process, keymap, cx);
}

/// The window of a project runs the commands with the runner of the project and binds the keys of its keymap
/// (UI-8). What it is connected with goes when the window closes.
///
/// GPUI has one set of bindings for the process: the keymap of the window where the last key was pressed.
/// The keymaps of two projects are the same while they have the same plugins; a key in a window of a project
/// whose keymap is another one binds that one first, so a plugin that one project lost takes its keys from
/// that project only.
pub fn connect_window(window: WindowId, runner: CommandRunner, keymap: KeymapStore, cx: &mut App) {
    install(cx);
    main_thread::set_window_runner(window, runner, cx);
    follow_keymap(Source::Window(window), keymap, cx);
}

/// Binds the keys of the keymap of the window of a project now, as its first keystroke would (UI-8): the menu of
/// the application shows them at once.
pub fn bind_keys_of(window: WindowId, cx: &mut App) {
    if per_window::get::<WindowKeymap>(window, cx).is_some() {
        bind_source(Source::Window(window), false, cx);
    }
}

/// What the keys of a window are bound by.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Source {
    /// The windows that are not the window of a project.
    Process,
    Window(WindowId),
}

/// The keymaps of the windows and the one GPUI has.
#[derive(Default)]
struct Bindings {
    process: Option<Arc<Keymap>>,
    /// The keymap that the bindings of GPUI are made of, and whose it is.
    bound: Option<(Source, Arc<Keymap>)>,
}

impl Global for Bindings {}

/// The keymap of the window of a project, as long as the window is there, and the task that follows it.
struct WindowKeymap {
    keymap: Arc<Keymap>,
    _following: Option<Task<()>>,
}

/// The process-wide parts: the handler of [`RunCommand`] and the look at every keystroke and every action of
/// a window. Once, before the first window: the look at the actions is a plugin of every root made after it.
/// [`init`] and [`connect_window`] call it too.
pub fn install(cx: &mut App) {
    struct Installed;
    impl Global for Installed {}
    if cx.has_global::<Installed>() {
        return;
    }
    cx.set_global(Installed);
    cx.default_global::<Bindings>();
    Root::register_plugin(cx, |_, _| DispatchedIn);
    run_commands(cx);
    // After the keys of the project of the window are bound: a view that takes the keys looks at them.
    crate::native_views::install_keys(cx);
    crate::native_views::install_failures(cx);
    crate::native_views::install_elements(cx);
    cx.on_window_closed(|cx, window| {
        // The keymap of another window, if there is one, so that GPUI does not keep the keys of a project
        // that is gone.
        let was_bound = matches!(
            cx.global::<Bindings>().bound,
            Some((Source::Window(bound), _)) if bound == window
        );
        if was_bound {
            cx.global_mut::<Bindings>().bound = None;
            let next = per_window::all::<WindowKeymap>(cx).find(|(other, _)| *other != window);
            let next = next.map(|(other, _)| Source::Window(other));
            if let Some(source) = next.or(Some(Source::Process)) {
                bind_source(source, false, cx);
            }
        }
    })
    .detach();
}

fn keymap_of(source: Source, cx: &App) -> Option<Arc<Keymap>> {
    match source {
        Source::Process => cx.global::<Bindings>().process.clone(),
        Source::Window(window) => {
            let own = per_window::get::<WindowKeymap>(window, cx);
            own.map(|own| own.keymap.clone())
        }
    }
}

/// The first shortcut of a command in the keymap of `window`, as a button shows it in its tooltip.
pub(crate) fn shortcut_in(id: &str, window: &Window, cx: &App) -> Option<Keys> {
    let here = window.window_handle().window_id();
    let keymap = match per_window::get::<WindowKeymap>(here, cx) {
        Some(own) => own.keymap.clone(),
        None => cx.try_global::<Bindings>()?.process.clone()?,
    };
    keymap.shortcuts(id).first().cloned()
}

/// The commands of the registry of the project of a window, as its runner has them (UI-24: the menu of a view of a
/// plugin greys what is not available where the focus is).
pub(crate) fn catalog_of(window: &Window, cx: &mut App) -> Option<webcyclone_core::CommandCatalog> {
    let here = window.window_handle().window_id();
    main_thread::runner(here, cx).map(|runner| runner.catalog().clone())
}

/// The source of the keys of a window: its project, else the process.
fn source_of(window: WindowId, cx: &App) -> Source {
    match per_window::get::<WindowKeymap>(window, cx) {
        Some(_) => Source::Window(window),
        None => Source::Process,
    }
}

/// Binds the keymap of the source. `always`: also when GPUI has the same bindings already. A change of the
/// keymap binds again in any case, as it did with one project: that puts the bindings of the keymap after the
/// ones that components added meanwhile, so the keymap is stronger.
fn bind_source(source: Source, always: bool, cx: &mut App) {
    let Some(keymap) = keymap_of(source, cx) else {
        return;
    };
    let bindings = cx.global::<Bindings>();
    let same = bindings.bound.as_ref().is_some_and(|(_, bound)| {
        Arc::ptr_eq(bound, &keymap) || bound.bindings() == keymap.bindings()
    });
    if always || !same {
        bind_keymap(&keymap, cx);
    }
    cx.global_mut::<Bindings>().bound = Some((source, keymap));
}

/// Binds the keys of the keymap now and whenever it changes.
fn follow_keymap(source: Source, keymap: KeymapStore, cx: &mut App) {
    let mut changes = keymap.subscribe();
    let first = keymap.keymap();
    // The keymap may change after the application is gone: the task ends then.
    let alive = Alive::of(cx);
    let following = cx.spawn(async move |cx| {
        while changes.next().await.is_some() {
            if !alive.is_alive() {
                return;
            }
            cx.update(|cx| changed(source, keymap.keymap(), cx));
        }
    });
    match source {
        // The task of a window goes with it.
        Source::Window(window) => {
            let own = WindowKeymap {
                keymap: first.clone(),
                _following: Some(following),
            };
            per_window::insert(window, own, cx);
        }
        Source::Process => {
            following.detach();
            cx.global_mut::<Bindings>().process = Some(first.clone());
        }
    }
    changed(source, first, cx);
}

/// The keymap of a source is another one: bound at once if GPUI has the keys of this source, or nobody's.
fn changed(source: Source, keymap: Arc<Keymap>, cx: &mut App) {
    match source {
        Source::Process => cx.global_mut::<Bindings>().process = Some(keymap),
        Source::Window(window) => match per_window::get_mut::<WindowKeymap>(window, cx) {
            Some(own) => own.keymap = keymap,
            None => return, // the window is closed
        },
    }
    let bound = cx
        .global::<Bindings>()
        .bound
        .as_ref()
        .map(|(bound, _)| *bound);
    if bound.is_none_or(|bound| bound == source) {
        bind_source(source, true, cx);
    }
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
    let observers = cx.try_global::<KeysBound>().map(|bound| bound.0.clone());
    for observer in observers.into_iter().flatten() {
        observer(cx);
    }
}

/// Who is told that the keys of GPUI were bound anew.
#[derive(Default)]
struct KeysBound(Vec<Rc<Observer>>);

type Observer = dyn Fn(&mut App);

impl Global for KeysBound {}

/// Tells `observer` every time the keys of a keymap are bound anew, such as the menu of the application,
/// whose items show the keys of their commands (UI-8). It is called while the keys are bound: what it does
/// with the windows or the system it should do later.
pub fn on_keys_bound(observer: impl Fn(&mut App) + 'static, cx: &mut App) {
    cx.default_global::<KeysBound>().0.push(Rc::new(observer));
}

fn key_binding(binding: &Binding, cx: &App) -> Option<KeyBinding> {
    let action = RunCommand::new(binding.command.clone());
    let predicate = binding.when.as_ref().map(context::predicate);
    let keys = gpui_keys(&binding.keys);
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

/// What GPUI binds for keys of the core: the same text, except for a double tap (NAV-6), which is one
/// keystroke of a key that [`double_tap`](crate::double_tap) dispatches.
pub fn gpui_keys(keys: &Keys) -> String {
    match double_tap::Modifier::of(keys) {
        Some(modifier) => double_tap::key(modifier).to_owned(),
        None => keys.to_string(),
    }
}

/// The keys of a binding for the components that show them. A double tap is two keystrokes of the
/// modifier alone: `Kbd` shows `⇧ ⇧`.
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

/// The window an action is dispatched in, while it is: a button, a menu, a notification bring no keystroke,
/// and GPUI does not tell the window to a global handler (UI-8).
#[derive(Default)]
struct Dispatched(Option<AnyWindowHandle>);

impl Global for Dispatched {}

/// A plugin of the root: the root is on the path of every action of the window, also when nothing has the
/// focus or a dialog has it, and its capture comes before every handler of the window.
struct DispatchedIn;

impl Render for DispatchedIn {
    fn render(&mut self, _: &mut Window, _: &mut gpui_kit::Context<Self>) -> impl IntoElement {
        Empty
    }
}

impl RootPlugin for DispatchedIn {
    fn style(&self, surface: &mut Stateful<Div>, _: &mut Window, _: &mut App) {
        surface
            .interactivity()
            .capture_action(|_: &RunCommand, window, cx| {
                cx.default_global::<Dispatched>().0 = Some(window.window_handle());
                cx.defer(|cx| cx.default_global::<Dispatched>().0 = None);
            });
    }
}

fn run_commands(cx: &mut App) {
    // The window of the keystroke that is being handled. GPUI does not tell it to a global handler.
    let key_window: Rc<Cell<Option<AnyWindowHandle>>> = Rc::default();
    cx.intercept_keystrokes({
        let key_window = key_window.clone();
        move |_, window, cx| {
            let handle = window.window_handle();
            // Before GPUI looks for the bindings of the keystroke: the ones of the project of this window.
            let source = source_of(handle.window_id(), cx);
            let bound = cx
                .global::<Bindings>()
                .bound
                .as_ref()
                .map(|(bound, _)| *bound);
            if bound != Some(source) {
                bind_source(source, false, cx);
            }
            key_window.set(Some(handle));
            let key_window = key_window.clone();
            cx.defer(move |_| key_window.set(None));
        }
    })
    .detach();

    // A global handler works when nothing is focused too. What the core does itself in the main thread, the
    // window does before this, see `run_in_window`.
    cx.on_action(move |action: &RunCommand, cx| {
        // The command of the core left its keystroke to the next binding.
        if main_thread::key_was_passed(cx) {
            cx.propagate();
            return;
        }
        let dispatched = cx
            .try_global::<Dispatched>()
            .and_then(|dispatched| dispatched.0);
        let window = key_window
            .get()
            .or(dispatched)
            .or_else(|| cx.active_window());
        let id = action.id.clone();
        // The window that handles the action cannot be looked at until it is done.
        cx.defer(move |cx| {
            let done = window.and_then(|window| {
                let done = window.update(cx, |_, window, cx| {
                    run(&id, &context_keys(window), window, cx);
                });
                done.ok()
            });
            // Without a window, such as an item of the menu after the last window closed: what the command of
            // the process does then, else the runner of the process, if there is one; a project has a window.
            if done.is_none()
                && !main_thread::run_without_window(&id, cx)
                && let Some(runner) = main_thread::process_runner(cx)
            {
                main_thread::tell_ran(&id, cx);
                runner.run(&id, &ContextKeys::default());
            }
        });
    });
}

/// For the root element of a window: does a command that the core does itself here and now, before the next
/// key and before what the rest of this one does. Everything else goes on, and so does a keystroke that the
/// command leaves to the next binding ([`pass_key`]).
pub(crate) fn run_in_window(action: &RunCommand, window: &mut Window, cx: &mut App) {
    match is_main_thread_command(&action.id, window, cx) {
        true => {
            if main_thread::run_for_key(&action.id, &context_keys(window), window, cx) {
                cx.propagate();
            }
        }
        false => cx.propagate(),
    }
}

//! Commands that the core does itself in the main thread: the ones of the editor and of the window
//! (docs/decisions/0022).
//!
//! Such a command is done while its keystroke is handled, so it keeps its place among the keys: what is
//! typed after it is typed after it. A command of a plugin runs in the background and comes later.

use std::{
    collections::HashMap,
    panic::{AssertUnwindSafe, catch_unwind},
    rc::Rc,
};

use gpui_kit::{App, Global, SharedString, Window, WindowId};
use webcyclone_core::{
    ContextKeys, ErrorCode,
    api::{commands::Argument, errors::ApiError},
};

use super::CommandRunner;
use crate::per_window;

// They live in `webcyclone-view-api`: the handler of a plugin with native views passes the commands of its
// views to the window the same way (docs/decisions/0052).
pub use webcyclone_view_api::{MainThreadCommands, MainThreadRequests, main_thread_commands};

type Command = dyn Fn(Vec<Argument>, &mut Window, &mut App) -> Result<(), ApiError>;

type WithoutWindow = dyn Fn(Vec<Argument>, &mut App) -> Result<(), ApiError>;

/// Who runs the commands and what the core does itself: in one window, or in every other one.
#[derive(Default)]
struct Commands {
    runner: Option<CommandRunner>,
    commands: HashMap<SharedString, Rc<Command>>,
}

#[derive(Default)]
struct MainThread {
    /// For the windows that are not the window of a project: one runner and one set of commands for the
    /// process, as [`init`](super::init) sets them. A command of the process, such as quitting, is here
    /// for the windows of projects too.
    process: Commands,
    /// A command is being done for a keystroke that the window handles.
    in_key: bool,
    /// The command of that keystroke left it to the next binding ([`pass_key`]).
    passed: bool,
    /// The window let the keystroke go on: the global handler of `RunCommand` must not run it again.
    key_passed: bool,
    /// What a command of the process does when there is no window: an item of the menu of the application
    /// with every window closed (UI-8).
    without_window: HashMap<SharedString, Rc<WithoutWindow>>,
}

impl Global for MainThread {}

type Observer = dyn Fn(&str, &mut App);

/// Who is told of each command that runs for the user (UI-1): by keys, from a menu, a palette or a button, in a
/// window or without one. A command that a plugin runs is not told.
#[derive(Default)]
struct Ran(Vec<Rc<Observer>>);

impl Global for Ran {}

/// Tells `observer` the id of each command that runs for the user, before it runs: by keys, from a menu, a
/// palette or a button, in a window or without one ([`run`]). A command that a plugin runs is not told.
pub fn on_run(observer: impl Fn(&str, &mut App) + 'static, cx: &mut App) {
    cx.default_global::<Ran>().0.push(Rc::new(observer));
}

pub(super) fn tell_ran(id: &str, cx: &mut App) {
    let observers = cx.try_global::<Ran>().map(|ran| ran.0.clone());
    for observer in observers.into_iter().flatten() {
        observer(id, cx);
    }
}

/// The commands of the window of one project and its runner (UI-8): a window finds its own, whatever
/// window was opened last.
struct WindowCommands(Commands);

/// Says what a command of the core does in every window. It is contributed like any other, and its handler
/// is [`MainThreadCommands`]: for whoever runs it elsewhere, such as a plugin. What a window of a project
/// says itself ([`add_window_command`]) is stronger there.
///
/// `command` must not take long (AR-4). No entity is being updated when it is called.
pub fn add_main_thread_command(
    id: impl Into<SharedString>,
    command: impl Fn(Vec<Argument>, &mut Window, &mut App) -> Result<(), ApiError> + 'static,
    cx: &mut App,
) {
    let commands = &mut cx.default_global::<MainThread>().process.commands;
    commands.insert(id.into(), Rc::new(command));
}

/// Says what a command of the process does when no window is there to run it in, such as an item of the menu
/// of the application after the last window closed (UI-8). The runner of the process runs it ([`init`]
/// (super::init)), with the condition of no place. `command` must not take long (AR-4).
pub fn add_command_without_window(
    id: impl Into<SharedString>,
    command: impl Fn(Vec<Argument>, &mut App) -> Result<(), ApiError> + 'static,
    cx: &mut App,
) {
    let commands = &mut cx.default_global::<MainThread>().without_window;
    commands.insert(id.into(), Rc::new(command));
}

/// Runs a command of the process without a window, if there is a way to; `false` when there is none.
pub(super) fn run_without_window(id: &str, cx: &mut App) -> bool {
    let Some(runner) = process_runner(cx) else {
        return false;
    };
    let main_thread = cx.default_global::<MainThread>();
    let Some(command) = main_thread.without_window.get(id).cloned() else {
        return false;
    };
    tell_ran(id, cx);
    runner.run_here(id, &ContextKeys::default(), |args| command(args, cx));
    true
}

/// Says what a command of the core does in one window, the window of a project (UI-8): the closure works
/// with the parts of that project. It goes with the window.
pub fn add_window_command(
    window: WindowId,
    id: impl Into<SharedString>,
    command: impl Fn(Vec<Argument>, &mut Window, &mut App) -> Result<(), ApiError> + 'static,
    cx: &mut App,
) {
    window_commands(window, cx)
        .commands
        .insert(id.into(), Rc::new(command));
}

/// The runner of the commands of the window of a project.
pub(super) fn set_window_runner(window: WindowId, runner: CommandRunner, cx: &mut App) {
    window_commands(window, cx).runner = Some(runner);
}

fn window_commands(window: WindowId, cx: &mut App) -> &mut Commands {
    if per_window::get::<WindowCommands>(window, cx).is_none() {
        per_window::insert(window, WindowCommands(Commands::default()), cx);
    }
    let commands = per_window::get_mut::<WindowCommands>(window, cx);
    &mut commands.expect("inserted above").0
}

/// Whether the command that is being done came by a keystroke, which [`pass_key`] can leave to the next
/// binding. A command from a palette, a menu or a plugin did not.
pub fn handles_key(cx: &App) -> bool {
    cx.try_global::<MainThread>()
        .is_some_and(|main_thread| main_thread.in_key)
}

/// Called by a command of the core while it is done for a keystroke ([`handles_key`]): the command does not
/// apply where the focus is, so the keystroke goes on to the next binding, such as the one of the text field
/// that has the focus. Elsewhere it changes nothing.
pub fn pass_key(cx: &mut App) {
    let main_thread = cx.default_global::<MainThread>();
    if main_thread.in_key {
        main_thread.passed = true;
    }
}

/// Does a command for a keystroke that the window handles; `true` when the command left the keystroke to
/// the next binding. The global handler of `RunCommand` is told to let it go too ([`key_was_passed`]).
pub(super) fn run_for_key(
    id: &str,
    context: &ContextKeys,
    window: &mut Window,
    cx: &mut App,
) -> bool {
    let main_thread = cx.default_global::<MainThread>();
    (
        main_thread.in_key,
        main_thread.passed,
        main_thread.key_passed,
    ) = (true, false, false);
    run(id, context, window, cx);
    let main_thread = cx.default_global::<MainThread>();
    main_thread.in_key = false;
    let passed = std::mem::take(&mut main_thread.passed);
    main_thread.key_passed = passed;
    passed
}

/// Whether the window let the keystroke of this action go on ([`run_for_key`]); asked once.
pub(super) fn key_was_passed(cx: &mut App) -> bool {
    std::mem::take(&mut cx.default_global::<MainThread>().key_passed)
}

pub(super) fn set_runner(runner: CommandRunner, cx: &mut App) {
    cx.default_global::<MainThread>().process.runner = Some(runner);
}

/// Runs a command without arguments if it is available in this context: here and now if the core does it
/// itself, otherwise in the background. The runner and the commands are the ones of this window.
pub fn run(id: &str, context: &ContextKeys, window: &mut Window, cx: &mut App) {
    let here = window.window_handle().window_id();
    let Some(runner) = runner(here, cx) else {
        return; // before `init`
    };
    tell_ran(id, cx);
    match find(id, here, cx) {
        Some(command) => runner.run_here(id, context, |args| command(args, window, cx)),
        None => runner.run(id, context),
    }
}

/// How a command an agent of the control API started goes ([`run_for_agent`]).
pub enum AgentRun {
    /// The core did it here and now: how it ended.
    Done(Result<(), ApiError>),
    /// A command of a plugin runs: it ends with the call.
    Started(webcyclone_core::Call<()>),
}

/// Runs a command for an agent of the control API in the window of a project (AG-3, docs/decisions/0097): with its
/// arguments, if it is available in `context` — the keys of the window where the person is, which the agent does not
/// move —; here and now if the core does it itself, otherwise the command of its plugin, which asks nobody anything
/// (`CommandCatalog::run_by_agent`). Nobody else is told, and Find Action does not count it as the person's: the
/// error is the agent's. Whether the agent may run the command at all the control API decides first.
pub fn run_for_agent(
    id: &str,
    args: Vec<Argument>,
    context: &ContextKeys,
    window: &mut Window,
    cx: &mut App,
) -> Result<AgentRun, ApiError> {
    let here = window.window_handle().window_id();
    let Some(runner) = runner(here, cx) else {
        return Err(unknown(id)); // before `init`
    };
    match find(id, here, cx) {
        Some(command) => {
            let catalog = runner.catalog();
            let done = catalog.run_here(id, args, context, |args| command(args, window, cx))?;
            Ok(AgentRun::Done(done))
        }
        None => Ok(AgentRun::Started(
            runner.catalog().run_by_agent(id, args, context)?,
        )),
    }
}

/// Runs a command of a plugin with arguments for the user, as the button of a form does (PL-9): in the
/// background, as a plugin runs one (`commands.execute`), and the user is told why it did not run or what went
/// wrong with it (REL-1). The runner is the one of this window.
pub(crate) fn execute(id: &str, args: Vec<Argument>, window: &Window, cx: &mut App) {
    let here = window.window_handle().window_id();
    let Some(runner) = runner(here, cx) else {
        return; // before `init`
    };
    tell_ran(id, cx);
    runner.run_with(id, args);
}

/// Who runs the commands of a window: the runner of its project, else the one of the process.
pub(super) fn runner(window: WindowId, cx: &mut App) -> Option<CommandRunner> {
    let own = per_window::get::<WindowCommands>(window, cx);
    let own = own.and_then(|commands| commands.0.runner.clone());
    own.or_else(|| cx.default_global::<MainThread>().process.runner.clone())
}

/// The runner of the windows that are not the window of a project, if [`init`](super::init) set one.
pub(super) fn process_runner(cx: &App) -> Option<CommandRunner> {
    let main_thread = cx.try_global::<MainThread>()?;
    main_thread.process.runner.clone()
}

/// Whether the core does the command itself in the main thread of this window.
pub(crate) fn is_main_thread_command(id: &str, window: &Window, cx: &mut App) -> bool {
    find(id, window.window_handle().window_id(), cx).is_some()
}

fn find(id: &str, window: WindowId, cx: &mut App) -> Option<Rc<Command>> {
    let own = per_window::get::<WindowCommands>(window, cx);
    if let Some(command) = own.and_then(|commands| commands.0.commands.get(id)) {
        return Some(command.clone());
    }
    let main_thread = cx.default_global::<MainThread>();
    main_thread.process.commands.get(id).cloned()
}

/// Does the commands that are asked for in this window, as long as it is there.
pub fn serve(requests: MainThreadRequests, window: &Window, cx: &App) {
    window
        .spawn(cx, async move |cx| {
            while let Some(request) = requests.next().await {
                let (command, args, answer) = request.into_parts();
                let done = cx.update(|window, cx| {
                    match find(&command, window.window_handle().window_id(), cx) {
                        // A panic must not end the application (REL-1).
                        Some(code) => {
                            let done = catch_unwind(AssertUnwindSafe(|| code(args, window, cx)));
                            done.unwrap_or_else(|_| Err(panicked(&command)))
                        }
                        None => Err(unknown(&command)),
                    }
                });
                let Ok(done) = done else {
                    return; // the window is closed
                };
                answer.send(done);
            }
        })
        .detach();
}

fn panicked(command: &str) -> ApiError {
    ErrorCode::CallPanic.error(
        format!("command {command}"),
        "the command panicked",
        "a command that returns a result or an error",
        "correct the command; a panic is always a defect",
    )
}

fn unknown(command: &str) -> ApiError {
    ApiError {
        code: "ui.unknown-command".into(),
        place: format!("command {command}"),
        message: "the window does not know the command".into(),
        expected: "a command that was added to the main thread".into(),
        fix: "make the manifest of the plugin and the window agree".into(),
        source: None,
    }
}

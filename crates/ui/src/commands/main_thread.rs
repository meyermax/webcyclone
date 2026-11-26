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

use async_channel::{Receiver, Sender};
use gpui_kit::{App, Global, SharedString, Window};
use webcyclone_core::{
    ContextKeys, ErrorCode,
    api::{commands::Argument, errors::ApiError},
};

use super::CommandRunner;

type Command = dyn Fn(Vec<Argument>, &mut Window, &mut App) -> Result<(), ApiError>;

#[derive(Default)]
struct MainThread {
    runner: Option<CommandRunner>,
    commands: HashMap<SharedString, Rc<Command>>,
}

impl Global for MainThread {}

/// Says what a command of the core does. It is contributed like any other, and its handler is
/// [`MainThreadCommands`]: for whoever runs it elsewhere, such as a plugin.
///
/// `command` must not take long (AR-4). No entity is being updated when it is called.
pub fn add_main_thread_command(
    id: impl Into<SharedString>,
    command: impl Fn(Vec<Argument>, &mut Window, &mut App) -> Result<(), ApiError> + 'static,
    cx: &mut App,
) {
    let commands = &mut cx.default_global::<MainThread>().commands;
    commands.insert(id.into(), Rc::new(command));
}

pub(super) fn set_runner(runner: CommandRunner, cx: &mut App) {
    cx.default_global::<MainThread>().runner = Some(runner);
}

/// Runs a command without arguments if it is available in this context: here and now if the core does it
/// itself, otherwise in the background.
pub fn run(id: &str, context: &ContextKeys, window: &mut Window, cx: &mut App) {
    let Some(runner) = cx.default_global::<MainThread>().runner.clone() else {
        return; // before `init`
    };
    match find(id, cx) {
        Some(command) => runner.run_here(id, context, |args| command(args, window, cx)),
        None => runner.run(id, context),
    }
}

/// Whether the core does the command itself in the main thread.
pub(crate) fn is_main_thread_command(id: &str, cx: &mut App) -> bool {
    find(id, cx).is_some()
}

fn find(id: &str, cx: &mut App) -> Option<Rc<Command>> {
    let main_thread = cx.default_global::<MainThread>();
    main_thread.commands.get(id).cloned()
}

/// Asks the main thread to do the commands of a plugin of the core.
pub struct MainThreadCommands(Sender<Request>);

struct Request {
    command: String,
    args: Vec<Argument>,
    answer: Sender<Result<(), ApiError>>,
}

/// What [`MainThreadCommands`] asks for, for [`serve`].
pub struct MainThreadRequests(Receiver<Request>);

/// For the handler of a plugin of the core, and for the window that does its commands.
pub fn main_thread_commands() -> (MainThreadCommands, MainThreadRequests) {
    let (sender, requests) = async_channel::unbounded();
    (MainThreadCommands(sender), MainThreadRequests(requests))
}

impl MainThreadCommands {
    /// Ends when the command is done.
    pub async fn run(&self, command: String, args: Vec<Argument>) -> Result<(), ApiError> {
        let (answer, answers) = async_channel::bounded(1);
        let place = format!("command {command}");
        let request = Request {
            command,
            args,
            answer,
        };
        // A request that cannot be sent is dropped together with the sender of the answer.
        let _ = self.0.try_send(request);
        answers.recv().await.unwrap_or_else(|_| {
            Err(ApiError {
                code: "ui.no-window".into(),
                place,
                message: "there is no window to run the command in".into(),
                expected: "an open window of the project".into(),
                fix: "open the project first".into(),
            })
        })
    }
}

/// Does the commands that are asked for in this window, as long as it is there.
pub fn serve(requests: MainThreadRequests, window: &Window, cx: &App) {
    window
        .spawn(cx, async move |cx| {
            while let Ok(request) = requests.0.recv().await {
                let Request {
                    command,
                    args,
                    answer,
                } = request;
                let done = cx.update(|window, cx| match find(&command, cx) {
                    // A panic must not end the application (REL-1).
                    Some(code) => {
                        let done = catch_unwind(AssertUnwindSafe(|| code(args, window, cx)));
                        done.unwrap_or_else(|_| Err(panicked(&command)))
                    }
                    None => Err(unknown(&command)),
                });
                let Ok(done) = done else {
                    return; // the window is closed
                };
                // Nobody may be waiting.
                let _ = answer.try_send(done);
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
    }
}

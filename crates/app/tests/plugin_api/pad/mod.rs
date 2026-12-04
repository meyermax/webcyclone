//! The sample of a built-in plugin with native views (docs/decisions/0052): `pad`, which draws a tool window
//! that takes the keys, as the terminal does, and the tabs of its pages, as a difference is.
//!
//! As a crate in `crates/builtin` this file is its `lib.rs`: the manifest, the handler of the commands and
//! the state, without GPUI. `views.rs` is its module `views`, the only one with GPUI. The plugin depends on
//! `webcyclone-plugin-api`, `webcyclone-view-api` and gpui-kit. The tests are in
//! `crates/app/tests/application/native_views.rs`.

pub mod views;

use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};

use webcyclone_plugin_api::{
    BoxFuture, Handlers, Host, Plugin,
    command_handler::CommandHandler,
    commands::{Argument, Command, Parameter},
    errors::ApiError,
    keymap::KeyBinding,
    manifest::{Contribution, Manifest, StringResource},
    native_views::EditorView,
    tool_windows::{ContentKind, Dock, NativeContent, ToolWindow},
    values::{Value, ValueKind},
};
use webcyclone_view_api::{MainThreadCommands, NativeViews};

/// The tool window and the editor view: the ids of the contributions and of their factories.
pub const BOARD: &str = "pad.board";
pub const PAGE: &str = "pad.page";

pub const TOGGLE_BOARD: &str = "pad.toggle-board";
pub const OPEN_PAGE: &str = "pad.open-page";
pub const CLOSE_PAGE: &str = "pad.close-page";
/// Commands of the views: done in the main thread, in the view with the focus.
pub const CLEAR: &str = "pad.clear";
pub const NEXT_LINE: &str = "pad.next-line";
/// A command without a condition on `ctrl-m`: the board takes that key from it.
pub const COUNT: &str = "pad.count";

/// The key context of the board: while the focus is in it, the board gets the keys before the bindings,
/// except the ones whose condition names this key.
pub const KEYS: &str = "pad-board";

pub const NAME: &str = "name";
pub const BACKGROUND: &str = "background";

/// What the plugin and its views share. No GPUI here: the views read it in the main thread.
#[derive(Default)]
pub struct Pad {
    /// How many views the factories made.
    pub made: AtomicUsize,
    /// How many times `pad.count` ran.
    pub counted: AtomicUsize,
}

pub fn plugin(host: Host) -> (Plugin, NativeViews) {
    let pad = Arc::new(Pad::default());
    let views = views::views(pad.clone(), host.clone());
    let handler = Arc::new(Handler {
        host,
        pad,
        main_thread: views.main_thread(),
    });
    let plugin = Plugin {
        manifest: manifest(),
        handlers: Handlers {
            command_handler: Some(handler),
            ..Handlers::default()
        },
    };
    (plugin, views)
}

struct Handler {
    host: Host,
    pad: Arc<Pad>,
    main_thread: MainThreadCommands,
}

impl CommandHandler for Handler {
    fn run(&self, command: String, args: Vec<Argument>) -> BoxFuture<'_, Result<(), ApiError>> {
        Box::pin(async move {
            match command.as_str() {
                TOGGLE_BOARD => self.host.tool_windows.toggle(BOARD.into()),
                OPEN_PAGE => {
                    let focus = !matches!(argument(&args, BACKGROUND), Some(Value::Boolean(true)));
                    self.host
                        .native_views
                        .open(PAGE.into(), name(&args)?, focus)
                }
                CLOSE_PAGE => self.host.native_views.close(PAGE.into(), name(&args)?),
                COUNT => {
                    self.pad.counted.fetch_add(1, Ordering::SeqCst);
                    Ok(())
                }
                // What a view does, when another plugin runs it: the window of the view does it.
                CLEAR | NEXT_LINE => self.main_thread.run(command, args).await,
                _ => Err(unexpected(&command)),
            }
        })
    }
}

fn argument<'a>(args: &'a [Argument], name: &str) -> Option<&'a Value> {
    let mut args = args.iter();
    args.find(|argument| argument.name == name)
        .map(|argument| &argument.value)
}

fn name(args: &[Argument]) -> Result<String, ApiError> {
    match argument(args, NAME) {
        Some(Value::Text(name)) => Ok(name.clone()),
        _ => Err(unexpected(OPEN_PAGE)),
    }
}

fn unexpected(command: &str) -> ApiError {
    ApiError {
        code: "pad.unexpected-call".into(),
        place: format!("command {command}"),
        message: "the plugin has no such command or the arguments do not fit".into(),
        expected: "a command of the manifest with its arguments".into(),
        fix: "call it as the manifest says".into(),
        source: None,
    }
}

fn manifest() -> Manifest {
    Manifest {
        id: "pad".into(),
        name_key: "plugin.name".into(),
        version: "0.1.0".into(),
        api_version: "0.4.0".into(),
        contributions: contributions(),
        strings: vec![StringResource {
            locale: "en".into(),
            toml: include_str!("en.toml").into(),
        }],
        implementation: None,
        main: None,
        activation: Vec::new(),
        permissions: None,
    }
}

fn command(id: &str, title_key: &str, condition: Option<&str>) -> Command {
    Command {
        id: id.into(),
        title_key: title_key.into(),
        condition: condition.map(Into::into),
        parameters: Vec::new(),
    }
}

fn keys(command: &str, keys: &str, context: Option<&str>) -> Contribution {
    KeyBinding {
        command: command.into(),
        keys: keys.into(),
        platforms: Vec::new(),
        context: context.map(Into::into),
    }
    .into()
}

fn contributions() -> Vec<Contribution> {
    let name = Parameter {
        name: NAME.into(),
        kind: ValueKind::Text,
        required: true,
    };
    let background = Parameter {
        name: BACKGROUND.into(),
        kind: ValueKind::Boolean,
        required: false,
    };
    vec![
        ToolWindow {
            id: BOARD.into(),
            title_key: "tool_windows.board".into(),
            location: Dock::Bottom,
            icon: None,
            toggle_command: TOGGLE_BOARD.into(),
            // The plugin draws it and it takes the keys: the factory of `BOARD` makes its view.
            content: ContentKind::Native(NativeContent {
                key_context: Some(KEYS.into()),
            }),
            open_at_start: false,
            actions: Vec::new(),
        }
        .into(),
        EditorView { id: PAGE.into() }.into(),
        command(TOGGLE_BOARD, "commands.toggle_board", None).into(),
        Command {
            parameters: vec![name.clone(), background],
            ..command(OPEN_PAGE, "commands.open_page", None)
        }
        .into(),
        Command {
            parameters: vec![name],
            ..command(CLOSE_PAGE, "commands.close_page", None)
        }
        .into(),
        // The conditions say where the focus is: in the board, in a page.
        command(CLEAR, "commands.clear", Some("tool-window == pad.board")).into(),
        command(NEXT_LINE, "commands.next_line", Some("view == pad.page")).into(),
        command(COUNT, "commands.count", None).into(),
        keys(TOGGLE_BOARD, "alt-8", None),
        // In the board the keys are its own, except the ones whose binding names its key: `alt-8` hides it
        // there too, `ctrl-l` clears it.
        keys(TOGGLE_BOARD, "alt-8", Some(KEYS)),
        keys(CLEAR, "ctrl-l", Some(KEYS)),
        keys(NEXT_LINE, "f7", None),
        keys(COUNT, "ctrl-m", None),
    ]
}

//! An application for the tests: the core with the plugin `sample` and the plugin `test`, the bridge
//! and a window with two places to focus.

use std::{
    cell::RefCell,
    path::PathBuf,
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicU32, Ordering},
    },
};

use gpui_kit::{
    AnyWindowHandle, AppContext as _, Context, FocusHandle, InteractiveElement as _, IntoElement,
    KeyBinding as GpuiBinding, KeyContext, ParentElement as _, Render, Styled as _, TestAppContext,
    Window, WindowOptions, actions, div, test::TestWindowExt as _,
};
use webcyclone_core::{
    Calls, CommandCatalog, KeymapStore, Registry, TrustLevel,
    api::{
        BoxFuture, Handlers, Plugin,
        command_handler::CommandHandler,
        commands::{Argument, Command},
        errors::ApiError,
        keymap::{KeyBinding, Platform},
        manifest::{Contribution, Manifest, StringResource},
    },
};
use webcyclone_ui::commands;

use crate::{
    gpui_runtime::GpuiRuntime,
    host::{self, Log, MemoryProject, MemorySettings},
    sample,
};

// What a component binds for itself.
actions!(component, [Component]);

pub struct Application {
    pub registry: Registry,
    pub keymap: KeymapStore,
    pub window: AnyWindowHandle,
    pub log: Log,
    /// The codes of refused commands.
    pub refused: Rc<RefCell<Vec<String>>>,
    editor: FocusHandle,
    tree: FocusHandle,
    directory: PathBuf,
}

/// `contributions` are of the plugin `test`.
pub fn application(contributions: Vec<Contribution>, cx: &mut TestAppContext) -> Application {
    static NUMBER: AtomicU32 = AtomicU32::new(0);
    let number = NUMBER.fetch_add(1, Ordering::Relaxed);
    let name = format!("webcyclone-commands-{}-{number}", std::process::id());
    let directory = std::env::temp_dir().join(name);
    std::fs::create_dir_all(&directory).unwrap();

    let registry = Registry::new();
    let runtime = Arc::new(GpuiRuntime(cx.executor()));
    let calls = Calls::new(registry.clone(), runtime.clone());
    let log = Log::default();
    let settings = MemorySettings {
        registry: registry.clone(),
        values: Arc::default(),
    };
    let host = host::host(&calls, MemoryProject::default(), &settings, &log);
    for plugin in [sample::plugin(host), test_plugin(contributions, &log)] {
        registry.register(plugin, TrustLevel::BuiltIn).unwrap();
    }

    let file = directory.join("keymap.toml");
    let keymap = KeymapStore::new(registry.clone(), runtime, Platform::Macos, file);
    let refused: Rc<RefCell<Vec<String>>> = Rc::default();
    let (window, view) = cx
        .update(|cx| {
            gpui_kit::init(cx);
            cx.bind_keys([
                GpuiBinding::new("f1", Component, Some("editor")),
                GpuiBinding::new("f9", Component, None),
            ]);
            let refused = refused.clone();
            let catalog = CommandCatalog::new(calls);
            let on_refused =
                move |error: ApiError, _: &mut _| refused.borrow_mut().push(error.code);
            commands::init(catalog, keymap.clone(), on_refused, cx);

            let log = log.clone();
            gpui_kit::open_window(WindowOptions::default(), cx, |_, cx| {
                cx.new(|cx| View {
                    editor: cx.focus_handle(),
                    tree: cx.focus_handle(),
                    log,
                })
            })
        })
        .expect("the window opens");
    let (editor, tree) = view.read_with(cx, |view, _| (view.editor.clone(), view.tree.clone()));
    let app = Application {
        registry,
        keymap,
        window,
        log,
        refused,
        editor,
        tree,
        directory,
    };
    cx.run_until_parked();
    app
}

impl Application {
    pub fn focus_editor(&self, cx: &mut TestAppContext) {
        self.focus(&self.editor, cx);
    }

    pub fn focus_tree(&self, cx: &mut TestAppContext) {
        self.focus(&self.tree, cx);
    }

    fn focus(&self, handle: &FocusHandle, cx: &mut TestAppContext) {
        cx.update_window(self.window, |_, window, cx| {
            handle.focus(window, cx);
            window.render_frame(cx);
        })
        .unwrap();
    }

    /// Presses keys one after another and says what they did.
    pub fn press(&self, keys: &str, cx: &mut TestAppContext) -> Vec<String> {
        for key in keys.split(' ') {
            cx.update_window(self.window, |_, window, cx| window.press(key, cx))
                .unwrap();
        }
        self.done(cx)
    }

    /// What was done since the last call.
    pub fn done(&self, cx: &mut TestAppContext) -> Vec<String> {
        cx.run_until_parked();
        host::take(&self.log)
    }

    /// Writes the keymap file of the user and has it read.
    pub fn use_file(&self, text: &str, cx: &mut TestAppContext) {
        std::fs::write(self.directory.join("keymap.toml"), text).unwrap();
        self.keymap.reload().detach();
        cx.run_until_parked();
    }
}

impl Drop for Application {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.directory);
    }
}

/// A command of the plugin `test`.
pub fn command(id: &str, condition: Option<&str>) -> Contribution {
    Command {
        id: id.into(),
        title_key: "title".into(),
        condition: condition.map(str::to_owned),
        parameters: Vec::new(),
    }
    .into()
}

pub fn binding(keys: &str, command: &str, context: Option<&str>) -> Contribution {
    KeyBinding {
        command: command.into(),
        keys: keys.into(),
        platforms: Vec::new(),
        context: context.map(str::to_owned),
    }
    .into()
}

pub fn user_binding(keys: &str, command: &str) -> String {
    format!("[[bindings]]\nkeys = \"{keys}\"\ncommand = \"{command}\"\n")
}

/// Its commands write their ids to the log; `test.hang` never ends.
fn test_plugin(contributions: Vec<Contribution>, log: &Log) -> Plugin {
    struct Handler(Log);

    impl CommandHandler for Handler {
        fn run(&self, command: String, _: Vec<Argument>) -> BoxFuture<'_, Result<(), ApiError>> {
            self.0.lock().unwrap().push(command.clone());
            match command.as_str() {
                "test.hang" => Box::pin(std::future::pending()),
                _ => Box::pin(std::future::ready(Ok(()))),
            }
        }
    }

    Plugin {
        manifest: Manifest {
            id: "test".into(),
            version: "0.1.0".into(),
            api_version: "0.1.0".into(),
            contributions,
            strings: vec![StringResource {
                locale: "en".into(),
                toml: "title = \"Title\"".into(),
            }],
        },
        handlers: Handlers {
            command_handler: Some(Arc::new(Handler(log.clone()))),
            ..Handlers::default()
        },
    }
}

/// `app > (editor mode=full | tree)`
struct View {
    editor: FocusHandle,
    tree: FocusHandle,
    log: Log,
}

impl Render for View {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let log = self.log.clone();
        let mut editor = KeyContext::default();
        editor.add("editor");
        editor.set("mode", "full");
        let place = |focus: &FocusHandle, context: KeyContext| {
            div().track_focus(focus).key_context(context).size_10()
        };
        div()
            .size_full()
            .key_context("app")
            .on_action(move |_: &Component, _, _| log.lock().unwrap().push("component".into()))
            .child(place(&self.editor, editor))
            .child(place(&self.tree, KeyContext::parse("tree").unwrap()))
    }
}
